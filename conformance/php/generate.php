<?php

declare(strict_types=1);

namespace Resend {
    function time(): int
    {
        return \ConformanceClock::$now;
    }
}

namespace {
    require __DIR__ . '/vendor/autoload.php';

    use Composer\InstalledVersions;
    use GuzzleHttp\Psr7\Response as Psr7Response;
    use Illuminate\Config\Repository as ConfigRepository;
    use Illuminate\Container\Container;
    use Illuminate\Events\Dispatcher as EventDispatcher;
    use Illuminate\Http\Request as IlluminateRequest;
    use Illuminate\Http\Response as IlluminateResponse;
    use Illuminate\Support\Facades\Config;
    use Illuminate\Support\Facades\Event;
    use Illuminate\Support\Facades\Facade;
    use Psr\Http\Client\ClientInterface;
    use Psr\Http\Message\RequestInterface;
    use Psr\Http\Message\ResponseInterface;
    use Resend\Client;
    use Resend\Contracts\Client as ClientContract;
    use Resend\Exceptions\ErrorException;
    use Resend\Exceptions\UnserializableResponse;
    use Resend\Exceptions\WebhookSignatureVerificationException;
    use Resend\Laravel\Http\Controllers\WebhookController;
    use Resend\Laravel\Http\Middleware\VerifyWebhookSignature;
    use Resend\Laravel\Transport\ResendTransportFactory;
    use Resend\Transporters\HttpTransporter;
    use Resend\ValueObjects\ApiKey;
    use Resend\ValueObjects\Transporter\BaseUri;
    use Resend\ValueObjects\Transporter\Headers;
    use Resend\WebhookSignature;
    use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;
    use Symfony\Component\Mailer\Envelope;
    use Symfony\Component\Mailer\Exception\TransportException;
    use Symfony\Component\Mailer\Header\MetadataHeader;
    use Symfony\Component\Mailer\SentMessage;
    use Symfony\Component\Mime\Address;
    use Symfony\Component\Mime\Email as SymfonyEmail;
    use Symfony\Component\Mime\Part\DataPart;

    final class ConformanceClock
    {
        public static int $now = 1750000000;
    }

    final class RecordingHttpClient implements ClientInterface
    {
        /** @var list<RequestInterface> */
        public array $requests = [];
        public ?ResponseInterface $nextResponse = null;

        public function sendRequest(RequestInterface $request): ResponseInterface
        {
            $this->requests[] = $request;
            if ($this->nextResponse !== null) {
                $resp = $this->nextResponse;
                $this->nextResponse = null;
                return $resp;
            }

            return new Psr7Response(
                200,
                ['Content-Type' => 'application/json'],
                json_encode(['id' => 're_mock_01', 'object' => 'mock'], JSON_THROW_ON_ERROR)
            );
        }
    }

    final class CapturingResendClient implements ClientContract
    {
        /** @var array<string, mixed>|null */
        public ?array $lastParams = null;
        /** @var array<string, mixed>|null */
        public ?array $lastOptions = null;
        public object $emails;

        /** @param array<string, mixed> $mockResponse */
        public function __construct(array $mockResponse = ['id' => 'em_transport_01'])
        {
            $parent = $this;
            $this->emails = new class($parent, $mockResponse) {
                public function __construct(
                    private readonly CapturingResendClient $parent,
                    private readonly array $mockResponse,
                ) {}

                public function send(array $parameters, array $options = []): object
                {
                    $this->parent->lastParams = $parameters;
                    $this->parent->lastOptions = $options;

                    return (object) $this->mockResponse;
                }
            };
        }

        public function __get(string $name)
        {
            return $this->{$name};
        }
    }

    /**
     * @param array<string, mixed> $data
     */
    function writeFixtureJson(string $path, array $data): void
    {
        $json = json_encode($data, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR);
        file_put_contents($path, $json . "\n");
    }

    /**
     * @return array<string, mixed>
     */
    function captureRequest(RequestInterface $request): array
    {
        $uri = $request->getUri();
        $headers = [];
        foreach ($request->getHeaders() as $name => $values) {
            $lower = strtolower($name);
            if ($lower === 'host') {
                continue;
            }
            $value = implode(', ', $values);
            if ($lower === 'authorization') {
                $value = str_starts_with($value, 'Bearer ') ? 'Bearer <REDACTED>' : '<REDACTED>';
            } elseif ($lower === 'content-type' && str_starts_with($value, 'multipart/form-data; boundary=')) {
                $value = 'multipart/form-data; boundary=<BOUNDARY>';
            }
            $headers[$lower] = $value;
        }
        ksort($headers);

        $rawBody = (string) $request->getBody();
        $body = null;
        $multipartParts = null;

        if ($rawBody !== '') {
            $contentType = $request->getHeaderLine('Content-Type');
            if (str_starts_with($contentType, 'multipart/form-data; boundary=')) {
                $boundary = substr($contentType, strlen('multipart/form-data; boundary='));
                $chunks = explode('--' . $boundary, $rawBody);
                $multipartParts = [];
                foreach ($chunks as $chunk) {
                    $trimmed = trim($chunk);
                    if ($trimmed === '' || $trimmed === '--') {
                        continue;
                    }
                    [$rawPartHeaders, $partContent] = explode("\r\n\r\n", ltrim($chunk, "\r\n"), 2);
                    $partContent = preg_replace('/\r\n$/', '', $partContent);
                    $partName = null;
                    $filename = null;
                    if (preg_match('/name="([^"]+)"/', $rawPartHeaders, $m)) {
                        $partName = $m[1];
                    }
                    if (preg_match('/filename="([^"]+)"/', $rawPartHeaders, $m)) {
                        $filename = $m[1];
                    }
                    $part = [
                        'name' => $partName,
                        'contents' => $partContent,
                    ];
                    if ($filename !== null) {
                        $part['filename'] = $filename;
                    }
                    $multipartParts[] = $part;
                }
            } else {
                $body = json_decode($rawBody, true, 512, JSON_THROW_ON_ERROR);
            }
        }

        $record = [
            'method' => $request->getMethod(),
            'path' => $uri->getPath(),
            'query' => $uri->getQuery(),
            'headers' => $headers,
            'body' => $body,
        ];
        if ($multipartParts !== null) {
            $record['multipart_parts'] = $multipartParts;
        }

        return $record;
    }

    function computeSvixSignature(string $secret, string $id, int $timestamp, string $payload): string
    {
        if (str_starts_with($secret, 'whsec_')) {
            $secret = substr($secret, 6);
        }
        $key = base64_decode($secret);
        $toSign = "{$id}.{$timestamp}.{$payload}";
        return base64_encode(pack('H*', hash_hmac('sha256', $toSign, $key)));
    }

    $root = dirname(__DIR__, 2);
    $casesDir = $root . '/conformance/cases';
    $fixturesDir = $root . '/conformance/fixtures';
    $vendorLaravelDir = __DIR__ . '/vendor/resend/resend-laravel';

    if (!is_dir($fixturesDir)) {
        mkdir($fixturesDir, 0777, true);
    }

    // Clear RESEND_* env vars for deterministic config defaults.
    foreach (array_keys($_ENV) as $key) {
        if (str_starts_with((string) $key, 'RESEND_')) {
            unset($_ENV[$key]);
            putenv($key);
        }
    }
    foreach (array_keys($_SERVER) as $key) {
        if (str_starts_with((string) $key, 'RESEND_')) {
            unset($_SERVER[$key]);
        }
    }

    $syntheticApiKey = 're_test_synthetic_0000000000000000';

    // -----------------------------------------------------------------------
    // 1. config-defaults.json
    // -----------------------------------------------------------------------
    $defaultConfig = require $vendorLaravelDir . '/config/resend.php';
    $configInput = json_decode(file_get_contents($casesDir . '/config-defaults.json'), true, 512, JSON_THROW_ON_ERROR);
    $configCases = [];
    foreach ($configInput['cases'] as $case) {
        $val = $defaultConfig;
        foreach ($case['path'] as $segment) {
            $val = $val[$segment];
        }
        $configCases[] = [
            'id' => $case['id'],
            'path' => $case['path'],
            'default' => $val,
        ];
    }
    writeFixtureJson($fixturesDir . '/config-defaults.json', [
        'schema' => 1,
        'cases' => $configCases,
    ]);

    // -----------------------------------------------------------------------
    // 2. client-requests.json
    // -----------------------------------------------------------------------
    $reqInput = json_decode(file_get_contents($casesDir . '/client-requests.json'), true, 512, JSON_THROW_ON_ERROR);

    $baseUriFixtures = [];
    foreach ($reqInput['base_uri_cases'] as $bc) {
        $baseUriFixtures[] = [
            'id' => $bc['id'],
            'input' => $bc['input'],
            'normalized' => BaseUri::from($bc['input'])->toString(),
        ];
    }

    $reqFixtures = [];
    foreach ($reqInput['cases'] as $case) {
        $mock = new RecordingHttpClient();
        $transporter = new HttpTransporter(
            $mock,
            BaseUri::from('api.resend.com'),
            Headers::withAuthorization(ApiKey::from($syntheticApiKey))
        );
        $client = new Client($transporter);

        // Traverse dotted service path (e.g. emails.receiving.attachments).
        $target = $client;
        foreach (explode('.', $case['service']) as $prop) {
            $target = $target->{$prop};
        }

        $args = $case['args'];
        $tempStream = null;
        if (!empty($case['multipart'])) {
            $tempStream = fopen('php://memory', 'r+');
            fwrite($tempStream, $args[0]['file_contents']);
            rewind($tempStream);
            $params = $args[0];
            unset($params['file_contents']);
            $params['file'] = $tempStream;
            $args = [$params];
        }

        // Return a Collection response when the PHP method's return type is Collection.
        $refMethod = new ReflectionMethod($target, $case['method']);
        $retType = $refMethod->getReturnType();
        if ($retType instanceof ReflectionNamedType && $retType->getName() === \Resend\Collection::class) {
            $mock->nextResponse = new Psr7Response(
                200,
                ['Content-Type' => 'application/json'],
                json_encode(['object' => 'list', 'data' => []], JSON_THROW_ON_ERROR)
            );
        }

        $expectException = !empty($case['expect_exception']);
        try {
            $target->{$case['method']}(...$args);
            if ($expectException) {
                throw new RuntimeException("Case {$case['id']} expected an exception but succeeded");
            }
            $recorded = captureRequest($mock->requests[0]);
            $reqFixtures[] = [
                'id' => $case['id'],
                'service' => $case['service'],
                'method' => $case['method'],
                'args' => $case['args'],
                'request' => $recorded,
            ];
        } catch (Throwable $e) {
            if (!$expectException) {
                throw new RuntimeException("Case {$case['id']} threw unexpectedly: " . $e->getMessage(), 0, $e);
            }
            $reqFixtures[] = [
                'id' => $case['id'],
                'service' => $case['service'],
                'method' => $case['method'],
                'args' => $case['args'],
                'error' => [
                    'class' => $e::class,
                    'message' => $e->getMessage(),
                ],
            ];
        } finally {
            if (is_resource($tempStream)) {
                fclose($tempStream);
            }
        }
    }

    writeFixtureJson($fixturesDir . '/client-requests.json', [
        'schema' => 1,
        'base_uri_cases' => $baseUriFixtures,
        'cases' => $reqFixtures,
    ]);

    // -----------------------------------------------------------------------
    // 3. client-errors.json
    // -----------------------------------------------------------------------
    $errInput = json_decode(file_get_contents($casesDir . '/client-errors.json'), true, 512, JSON_THROW_ON_ERROR);
    $errFixtures = [];
    foreach ($errInput['cases'] as $case) {
        $mock = new RecordingHttpClient();
        $transporter = new HttpTransporter(
            $mock,
            BaseUri::from('api.resend.com'),
            Headers::withAuthorization(ApiKey::from($syntheticApiKey))
        );
        $client = new Client($transporter);

        try {
            if ($case['kind'] === 'http_response') {
                $mock->nextResponse = new Psr7Response(
                    $case['status'],
                    ['Content-Type' => $case['content_type']],
                    $case['body']
                );
                $client->emails->get('em_error_case');
                throw new RuntimeException("Error case {$case['id']} did not throw");
            } elseif ($case['kind'] === 'empty_id') {
                $client->{$case['resource']}->get($case['id_arg']);
                throw new RuntimeException("Error case {$case['id']} did not throw");
            }
        } catch (ErrorException $e) {
            $errFixtures[] = [
                'id' => $case['id'],
                'kind' => $case['kind'],
                'input' => $case,
                'exception' => [
                    'class' => ErrorException::class,
                    'error_type' => $e->getErrorType(),
                    'error_message' => $e->getErrorMessage(),
                    'error_code' => $e->getErrorCode(),
                ],
            ];
        } catch (UnserializableResponse $e) {
            $errFixtures[] = [
                'id' => $case['id'],
                'kind' => $case['kind'],
                'input' => $case,
                'exception' => [
                    'class' => UnserializableResponse::class,
                    'message' => $e->getMessage(),
                ],
            ];
        } catch (InvalidArgumentException $e) {
            $errFixtures[] = [
                'id' => $case['id'],
                'kind' => $case['kind'],
                'input' => $case,
                'exception' => [
                    'class' => InvalidArgumentException::class,
                    'message' => $e->getMessage(),
                ],
            ];
        }
    }

    writeFixtureJson($fixturesDir . '/client-errors.json', [
        'schema' => 1,
        'cases' => $errFixtures,
    ]);

    // -----------------------------------------------------------------------
    // 4. webhook-signature.json
    // -----------------------------------------------------------------------
    $whInput = json_decode(file_get_contents($casesDir . '/webhook-signature.json'), true, 512, JSON_THROW_ON_ERROR);
    ConformanceClock::$now = (int) $whInput['now'];
    $whFixtures = [];

    foreach ($whInput['cases'] as $case) {
        $mode = $case['mode'];
        $timestampStr = $mode === 'raw_timestamp'
            ? (string) $case['timestamp_raw']
            : (string) (ConformanceClock::$now + (int) $case['timestamp_offset']);
        $timestampInt = $mode === 'raw_timestamp'
            ? ConformanceClock::$now
            : (ConformanceClock::$now + (int) $case['timestamp_offset']);

        $validSig = computeSvixSignature($case['signing_secret'], $case['svix_id'], $timestampInt, $case['payload']);
        $sigHeader = match ($mode) {
            'valid', 'raw_timestamp', 'omit_svix_id', 'omit_svix_timestamp', 'omit_svix_signature' => "v1,{$validSig}",
            'prepend_wrong_v1' => "v1,AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= v1,{$validSig}",
            'prepend_v2' => "v2,ignoredsig v1,{$validSig}",
            'only_v2' => "v2,{$validSig}",
            'wrong_signature' => 'v1,AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=',
            default => throw new RuntimeException("Unknown mode {$mode}"),
        };

        $headers = [
            'svix-id' => $case['svix_id'],
            'svix-timestamp' => $timestampStr,
            'svix-signature' => $sigHeader,
        ];
        if ($mode === 'omit_svix_id') {
            unset($headers['svix-id']);
        } elseif ($mode === 'omit_svix_timestamp') {
            unset($headers['svix-timestamp']);
        } elseif ($mode === 'omit_svix_signature') {
            unset($headers['svix-signature']);
        }

        $verifyPayload = $case['tampered_payload'] ?? $case['payload'];
        $verified = false;
        $errorMessage = null;
        try {
            $verified = WebhookSignature::verify($verifyPayload, $headers, $case['secret'], $case['tolerance']);
        } catch (WebhookSignatureVerificationException $e) {
            $errorMessage = $e->getMessage();
        }

        $whFixtures[] = [
            'id' => $case['id'],
            'now' => ConformanceClock::$now,
            'secret' => $case['secret'],
            'tolerance' => $case['tolerance'],
            'headers' => $headers,
            'payload' => $verifyPayload,
            'verified' => $verified,
            'error' => $errorMessage,
        ];
    }

    writeFixtureJson($fixturesDir . '/webhook-signature.json', [
        'schema' => 1,
        'now' => ConformanceClock::$now,
        'cases' => $whFixtures,
    ]);

    // -----------------------------------------------------------------------
    // 5. laravel-adapter.json
    // -----------------------------------------------------------------------
    $adapterInput = json_decode(file_get_contents($casesDir . '/laravel-adapter.json'), true, 512, JSON_THROW_ON_ERROR);
    ConformanceClock::$now = (int) $adapterInput['now'];

    // Boot minimal Laravel container for Config & Event facades.
    $container = new Container();
    $configRepo = new ConfigRepository(['resend' => $defaultConfig]);
    $events = new EventDispatcher($container);
    $container->instance('config', $configRepo);
    $container->instance('events', $events);
    Container::setInstance($container);
    Facade::setFacadeApplication($container);

    // 5a. Mail transport cases
    $transportFixtures = [];
    foreach ($adapterInput['transport_cases'] as $tc) {
        $mockResp = $tc['mock_error'] ?? ['id' => 'em_sent_01'];
        $fakeClient = new CapturingResendClient($mockResp);
        $transport = new ResendTransportFactory($fakeClient);

        $email = (new SymfonyEmail())
            ->from(Address::create($tc['from']))
            ->subject($tc['subject']);
        foreach ($tc['to'] as $addr) {
            $email->addTo(Address::create($addr));
        }
        foreach ($tc['cc'] ?? [] as $addr) {
            $email->addCc(Address::create($addr));
        }
        foreach ($tc['bcc'] ?? [] as $addr) {
            $email->addBcc(Address::create($addr));
        }
        foreach ($tc['reply_to'] ?? [] as $addr) {
            $email->addReplyTo(Address::create($addr));
        }
        if (isset($tc['html'])) {
            $email->html($tc['html']);
        }
        if (isset($tc['text'])) {
            $email->text($tc['text']);
        }
        foreach ($tc['headers'] ?? [] as $hName => $hVal) {
            $email->getHeaders()->addTextHeader($hName, $hVal);
        }
        foreach ($tc['tags'] ?? [] as $tag) {
            $email->getHeaders()->add(new MetadataHeader($tag['name'], $tag['value']));
        }
        foreach ($tc['attachments'] ?? [] as $att) {
            $part = new DataPart($att['body'], $att['filename'], $att['content_type']);
            if (!empty($att['inline'])) {
                $part->asInline();
                if (isset($att['content_id'])) {
                    $part->setContentId($att['content_id']);
                }
            }
            $email->addPart($part);
        }

        $sentMessage = null;
        $error = null;
        try {
            $sentMessage = $transport->send($email);
        } catch (TransportException $e) {
            $error = $e->getMessage();
        }

        $originalMsg = $sentMessage?->getOriginalMessage();
        $resendEmailIdHeader = ($originalMsg instanceof SymfonyEmail && $originalMsg->getHeaders()->has('X-Resend-Email-ID'))
            ? $originalMsg->getHeaders()->get('X-Resend-Email-ID')->getBodyAsString()
            : null;
        $record = [
            'id' => $tc['id'],
            'input' => $tc,
            'sent_params' => $fakeClient->lastParams,
            'sent_options' => $fakeClient->lastOptions,
            'resend_email_id_header' => $resendEmailIdHeader,
            'error' => $error,
        ];
        $transportFixtures[] = $record;
    }

    // 5b. Webhook controller cases (all 37 events + edge cases)
    $controllerFixtures = [];
    $dispatched = [];
    $events->listen('*', static function (string $eventName, array $data) use (&$dispatched): void {
        $dispatched[] = [
            'event' => $eventName,
            'payload' => $data[0]->payload ?? null,
            'headers' => $data[0]->headers ?? null,
        ];
    });

    $controller = new WebhookController();
    foreach ($adapterInput['webhook_events'] as $eventType) {
        $dispatched = [];
        $payloadArr = [
            'id' => 're_evt_01',
            'type' => $eventType,
            'data' => ['email_id' => 'em_01'],
        ];
        $request = IlluminateRequest::create(
            '/resend/webhook',
            'POST',
            [],
            [],
            [],
            [
                'CONTENT_TYPE' => 'application/json',
                'HTTP_SVIX_ID' => 'msg_123456789',
                'HTTP_SVIX_TIMESTAMP' => (string) ConformanceClock::$now,
                'HTTP_SVIX_SIGNATURE' => 'v1,exampleSignature',
            ],
            json_encode($payloadArr, JSON_THROW_ON_ERROR)
        );
        $response = $controller->handleWebhook($request);
        $controllerFixtures[] = [
            'id' => 'webhook-event-' . str_replace(['.', '_'], '-', $eventType),
            'event_type' => $eventType,
            'status' => $response->getStatusCode(),
            'body' => $response->getContent(),
            'dispatched' => $dispatched,
        ];
    }

    // Edge cases: no svix headers, unknown event, invalid JSON, missing type
    $edgeCases = [
        [
            'id' => 'webhook-controller-no-svix-headers',
            'headers' => ['CONTENT_TYPE' => 'application/json'],
            'body' => json_encode(['id' => 're_evt_02', 'type' => 'email.sent'], JSON_THROW_ON_ERROR),
        ],
        [
            'id' => 'webhook-controller-unknown-event',
            'headers' => ['CONTENT_TYPE' => 'application/json', 'HTTP_SVIX_ID' => 'msg_unknown'],
            'body' => json_encode(['id' => 're_evt_03', 'type' => 'email.unknown_future_event'], JSON_THROW_ON_ERROR),
        ],
        [
            'id' => 'webhook-controller-invalid-json',
            'headers' => ['CONTENT_TYPE' => 'application/json'],
            'body' => '{not-json',
        ],
        [
            'id' => 'webhook-controller-missing-type',
            'headers' => ['CONTENT_TYPE' => 'application/json'],
            'body' => json_encode(['id' => 're_evt_04'], JSON_THROW_ON_ERROR),
        ],
    ];
    foreach ($edgeCases as $ec) {
        $dispatched = [];
        $request = IlluminateRequest::create('/resend/webhook', 'POST', [], [], [], $ec['headers'], $ec['body']);
        $response = $controller->handleWebhook($request);
        $controllerFixtures[] = [
            'id' => $ec['id'],
            'request_body' => $ec['body'],
            'status' => $response->getStatusCode(),
            'body' => $response->getContent(),
            'dispatched' => $dispatched,
        ];
    }

    // 5c. VerifyWebhookSignature middleware cases
    $mwSecret = 'whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw';
    $configRepo->set('resend.webhook.secret', $mwSecret);
    $configRepo->set('resend.webhook.tolerance', 300);
    $middleware = new VerifyWebhookSignature();

    $mwPayload = json_encode(['type' => 'email.delivered', 'data' => ['email_id' => 'em_mw_01']], JSON_THROW_ON_ERROR);
    $mwValidSig = computeSvixSignature($mwSecret, 'msg_mw_01', ConformanceClock::$now, $mwPayload);
    $mwStaleTs = ConformanceClock::$now - 400;
    $mwStaleSig = computeSvixSignature($mwSecret, 'msg_mw_02', $mwStaleTs, $mwPayload);

    $middlewareCasesInput = [
        [
            'id' => 'webhook-middleware-valid-signature',
            'svix_id' => 'msg_mw_01',
            'svix_timestamp' => (string) ConformanceClock::$now,
            'svix_signature' => "v1,{$mwValidSig}",
        ],
        [
            'id' => 'webhook-middleware-invalid-signature',
            'svix_id' => 'msg_mw_01',
            'svix_timestamp' => (string) ConformanceClock::$now,
            'svix_signature' => 'v1,AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=',
        ],
        [
            'id' => 'webhook-middleware-stale-timestamp',
            'svix_id' => 'msg_mw_02',
            'svix_timestamp' => (string) $mwStaleTs,
            'svix_signature' => "v1,{$mwStaleSig}",
        ],
    ];

    $middlewareFixtures = [];
    foreach ($middlewareCasesInput as $mc) {
        $request = IlluminateRequest::create(
            '/resend/webhook',
            'POST',
            [],
            [],
            [],
            [
                'CONTENT_TYPE' => 'application/json',
                'HTTP_SVIX_ID' => $mc['svix_id'],
                'HTTP_SVIX_TIMESTAMP' => $mc['svix_timestamp'],
                'HTTP_SVIX_SIGNATURE' => $mc['svix_signature'],
            ],
            $mwPayload
        );
        try {
            $resp = $middleware->handle($request, static fn () => new IlluminateResponse('OK', 200));
            $middlewareFixtures[] = [
                'id' => $mc['id'],
                'secret' => $mwSecret,
                'tolerance' => 300,
                'now' => ConformanceClock::$now,
                'payload' => $mwPayload,
                'headers' => [
                    'svix-id' => $mc['svix_id'],
                    'svix-timestamp' => $mc['svix_timestamp'],
                    'svix-signature' => $mc['svix_signature'],
                ],
                'status' => $resp->getStatusCode(),
                'body' => $resp->getContent(),
                'error' => null,
            ];
        } catch (AccessDeniedHttpException $e) {
            $middlewareFixtures[] = [
                'id' => $mc['id'],
                'secret' => $mwSecret,
                'tolerance' => 300,
                'now' => ConformanceClock::$now,
                'payload' => $mwPayload,
                'headers' => [
                    'svix-id' => $mc['svix_id'],
                    'svix-timestamp' => $mc['svix_timestamp'],
                    'svix-signature' => $mc['svix_signature'],
                ],
                'status' => $e->getStatusCode(),
                'body' => null,
                'error' => $e->getMessage(),
            ];
        }
    }

    writeFixtureJson($fixturesDir . '/laravel-adapter.json', [
        'schema' => 1,
        'now' => ConformanceClock::$now,
        'transport_cases' => $transportFixtures,
        'controller_cases' => $controllerFixtures,
        'middleware_cases' => $middlewareFixtures,
    ]);

    // -----------------------------------------------------------------------
    // 6. manifest.json (provenance)
    // -----------------------------------------------------------------------
    $trackedPackages = [
        'guzzlehttp/guzzle',
        'guzzlehttp/psr7',
        'laravel/framework',
        'resend/resend-laravel',
        'resend/resend-php',
        'symfony/mailer',
        'symfony/mime',
    ];
    $packageVersions = [];
    foreach ($trackedPackages as $pkg) {
        $packageVersions[$pkg] = InstalledVersions::getPrettyVersion($pkg);
    }
    ksort($packageVersions);

    $fileCounts = [
        'config-defaults.json' => count($configCases),
        'client-requests.json' => count($baseUriFixtures) + count($reqFixtures),
        'client-errors.json' => count($errFixtures),
        'webhook-signature.json' => count($whFixtures),
        'laravel-adapter.json' => count($transportFixtures) + count($controllerFixtures) + count($middlewareFixtures),
    ];
    ksort($fileCounts);

    writeFixtureJson($fixturesDir . '/manifest.json', [
        'format_version' => 1,
        'generator' => 'conformance/php/generate.php',
        'php' => PHP_VERSION,
        'packages' => $packageVersions,
        'files' => $fileCounts,
        'total_cases' => array_sum($fileCounts),
    ]);

    echo 'Generated ' . array_sum($fileCounts) . " conformance fixtures.\n";
}
