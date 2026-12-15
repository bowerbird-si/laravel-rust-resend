# Security

Understand the trust boundaries enforced by `laravel-rust-resend` and `laravel-rust-resend-core`, what protections are built in, and what remains the application's responsibility.

## Trust boundaries

- **Trusted:** Application configuration (`ResendConfig`, `ClientConfig`), signing secrets, and API keys supplied by the operator.
- **Untrusted:** User-supplied email fields (addresses, subjects, custom headers, attachment filenames/URLs), incoming HTTP webhook requests (headers, timestamps, signatures, body bytes), and raw HTTP responses from upstream gateways or proxies.

## What the package enforces

- **Credential redaction:** `ApiKey`, `WebhookSecret`, `ResendConfig`, `VerifyWebhookSignature`, `ResendClient`, `ResendTransport`, and `ResendError` redact API keys and webhook secrets from `Debug`, `Display`, error messages, and `tracing` output. Unexpected non-JSON responses never echo raw response body snippets into decode errors.
- **No credential-leaking redirects:** The HTTP client disables automatic redirects (`redirect::Policy::none()`), so an `Authorization: Bearer` header is never forwarded to another host.
- **Header injection checks:** Email addresses (`from`, `to`, `cc`, `bcc`, `reply_to`), `subject`, custom header names and values, `Idempotency-Key`, `x-batch-validation`, and attachment metadata reject CR, LF, NUL, and control characters before sending. Incoming `X-Resend-Email-ID` headers are stripped on send, and returned email IDs are rejected if they contain control characters.
- **Attachment bounds and URL checks:** Attachment payloads are base64-validated and checked against a configurable per-email byte budget (40 MiB default in core; Laravel enforces 25 MiB in the mail pipeline). Remote attachment URLs must use `https://` without embedded credentials.
- **Constant-time Svix verification:** `WebhookSignature::verify` decodes `whsec_` / standard base64 secrets strictly, enforces strict signed decimal Unix timestamps with overflow-safe tolerance bounds, rejects duplicate `svix-*` headers, and compares all `v1` signatures in constant time with `subtle::ConstantTimeEq`.
- **Fail-closed defaults:** Missing `RESEND_WEBHOOK_SECRET` returns HTTP `403 Forbidden` unless `RESEND_ALLOW_UNVERIFIED_WEBHOOKS=true` is explicitly set. Every HTTP 4xx/5xx API response returns an error. Webhook middleware enforces a 1 MiB body limit by default (`413 Payload Too Large`) and rejects HTTP trailers (`400 Bad Request`).
- **Path segment safety:** Resource identifiers reject empty strings, whitespace-only values, path separators, `..` traversal, and control characters, and percent-encode email identifiers safely.

## What your application must still do

- **Deduplicate deliveries:** Signature verification prevents tampering and stale replays outside the tolerance window, but Svix may redeliver a valid event within the window. Store `event.svix_id()` in a shared store to guarantee idempotent processing.
- **Rate-limit the webhook route:** Mount rate-limiting middleware around `register_webhook_routes` or at your reverse proxy.
- **Protect secrets at rest and in transit:** Terminate TLS at your edge for incoming webhooks, rotate API keys and webhook signing secrets regularly, and never commit live keys.

## Further reading

- Read the full threat model in [design/threat-model.md](../design/threat-model.md).
- Report security vulnerabilities privately via [SECURITY.md](../SECURITY.md).
