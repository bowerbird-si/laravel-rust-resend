# Resend package threat model

The client sends a bearer credential and message data to the configured Resend
endpoint. It also parses remote API responses and verifies webhook requests
before the application processes their payloads.

| Boundary | Risk | Control |
| --- | --- | --- |
| API endpoint | Redirects or injected credentials route the bearer key to a different host | The client rejects embedded URL credentials and disables redirects. The default endpoint uses TLS. |
| Client diagnostics | Logs or error displays disclose the bearer key, newly issued tokens, or signing secrets | Secret wrappers redact both display formats. The Authorization header is sensitive. Non-JSON decode errors omit raw response body excerpts. Credential-bearing operations (`api_keys.create`, `webhooks.create`, `webhooks.get`, `webhooks.rotate_signing_secret`) return a wrapper that redacts response values in both display formats and use fixed API error messages. Other API errors scrub the configured bearer key from remote error details. Every HTTP 4xx/5xx JSON response fails closed as an API error regardless of error name allowlist. |
| API response bodies | Upstream responses exhaust memory | The client caps declared and streamed body bytes before parsing. |
| Batch requests | An aggregate payload exhausts memory | The client checks message count and encoded size before assembling the request. |
| Resource paths | Identifiers alter the endpoint, query, or resource addressed | Each identifier is validated and encoded as one path segment. |
| Message data | Newlines or controls inject header fields | Header names use HTTP token syntax. Header values and address inputs reject control characters. Custom header values permit horizontal tabs. |
| Attachments | Invalid base64 or excessive decoded data reaches the API | The client enforces a per-message budget before sending. Remote attachments use credential-free HTTPS URLs. |
| Webhook requests | Payload tampering, duplicate headers, replay, or signature timing exposes a verifier weakness | The verifier authenticates the original bytes with HMAC-SHA256. It rejects duplicate Svix headers, checks the timestamp against an inclusive tolerance, and compares every version-one signature without an early match exit. |

Treat the base URL as trusted configuration. Explicit HTTP endpoints send the
bearer credential over plaintext. Remote attachment bytes are fetched by Resend
and do not count toward the client's inline byte budget.

Timestamp tolerance limits replay age. Applications that need once-only
processing must deduplicate webhook message IDs during that window. Verify
against the original request body before JSON parsing.

## Laravel adapter

| Boundary | Risk | Control |
| --- | --- | --- |
| Public webhook route | Requests reach event listeners without a configured signing secret | The webhook route uses Svix authentication without the browser CSRF middleware. A missing secret returns HTTP 403 by default. An application can explicitly allow unsigned deliveries when it has no signing secret. |
| Webhook body | Excessive buffering, untrusted trailers, or parsing changes the signed data | The signature middleware counts raw frame bytes and rejects excess with HTTP 413. Read failures and trailers return HTTP 400. Verification uses the original bytes, which are passed unchanged to the handler. The middleware rejects URL-encoded and multipart forms with HTTP 415 before reading the body. The handler requires a private gate marker from the middleware and returns HTTP 403 when it is absent. |
| Signature headers | Repeated header lines create disagreement about the message being verified | The middleware rejects duplicate `svix-*` headers, verifies the initial headers and attaches their authenticated values to the request. The controller forwards those values to listeners. |
| Message mapping | Header overrides alter envelope fields, spoof `X-Resend-Email-ID`, or leak an idempotency key into the delivered message | The adapter skips envelope, content, and `X-Resend-Email-ID` headers in the custom header map, validates returned email IDs against control characters, and passes the Resend idempotency key only as an API option. The SDK validates outgoing header names and values. |
| Mail attachments | Malformed attachment metadata, unsafe URLs or large inline data reaches the provider | The transport delegates attachment validation to the SDK, keeps inline content IDs and sends remote attachments as credential-free HTTPS URLs. Laravel's mail pipeline also limits the local and storage attachments it loads. |
| Configuration and errors | Diagnostics reveal an API key or signing secret | Adapter configuration, signature middleware and transport redact secret fields in debug output. Configuration validation uses fixed diagnostic text. The SDK scrubs echoed API keys from remote errors. |

Mount the controller behind the signature middleware. Trust the endpoint configuration for named mailers as well as the
singleton client. A mailer-specific endpoint receives only its own configured key or the explicit global key, never a
sibling mailer's key. Event listeners still need application-level deduplication for
operations that must run once.

Send Resend webhooks as `application/json`. Under Laravel 0.3's default global
middleware stack, `SpoofMethods` runs before route middleware on form-encoded
POSTs. If you need trailer or size rejection before global form inspection,
enforce JSON-only webhook requests and body limits at ingress or remove
`SpoofMethods` globally.
