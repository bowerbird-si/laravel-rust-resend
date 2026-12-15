# Security

Understand the trust boundaries enforced by `laravel-rust-resend` and `laravel-rust-resend-core`, what protections are built in, and what remains the application's responsibility.

## Trust boundaries

- **Trusted:** Application configuration (`ResendConfig`, `ClientConfig`), signing secrets, and API keys supplied by the operator.
- **Untrusted:** User-supplied email fields (addresses, subjects, custom headers, attachment filenames/URLs), incoming HTTP webhook requests (headers, timestamps, signatures, body bytes), and raw HTTP responses from upstream gateways or proxies.

## What the package enforces

- **Credential redaction.** `SensitiveResponse` redacts newly issued API tokens and active or newly issued webhook signing secrets in `Debug` and `Display`. Errors on those credential-bearing endpoints use fixed messages. Other API operations return `serde_json::Value`, and the client scrubs the configured bearer key from upstream error details. Non-JSON decode errors omit response body excerpts.
- **No credential-leaking redirects:** The HTTP client disables automatic redirects (`redirect::Policy::none()`), so an `Authorization: Bearer` header is never forwarded to another host.
- **Header injection checks.** Email addresses, subjects, custom headers, idempotency keys, and attachment metadata reject control characters. Custom header values permit horizontal tabs (`\t`). The Laravel mail transport strips reserved headers from the custom header map and rejects returned email IDs that contain control characters.
- **Attachment bounds and URL checks:** Attachment payloads are base64-validated and checked against a configurable per-email byte budget (40 MiB default in core; Laravel enforces 25 MiB in the mail pipeline). Remote attachment URLs must use `https://` without embedded credentials.
- **Constant-time Svix verification:** `WebhookSignature::verify` decodes `whsec_` / standard base64 secrets strictly, enforces strict signed decimal Unix timestamps with overflow-safe tolerance bounds, rejects duplicate `svix-*` headers, and compares all `v1` signatures in constant time with `subtle::ConstantTimeEq`.
- **Fail-closed defaults:** Missing `RESEND_WEBHOOK_SECRET` returns HTTP `403 Forbidden` unless `RESEND_ALLOW_UNVERIFIED_WEBHOOKS=true` is explicitly set. Every HTTP 4xx/5xx API response returns an error. Webhook middleware enforces a 1 MiB body limit by default (`413 Payload Too Large`) and rejects HTTP trailers (`400 Bad Request`).
- **API and batch limits.** The client caps response bodies at 10 MiB and batches at 100 messages and 40 MiB of serialized JSON by default.
- **Path segment safety:** Resource identifiers reject empty strings, whitespace-only values, path separators, `..` traversal, and control characters, and percent-encode email identifiers safely.

Send Resend webhooks as `application/json`. `VerifyWebhookSignature` rejects URL-encoded and multipart forms with HTTP 415 before reading the body. The handler requires the middleware to accept the request before it parses JSON or dispatches events.

Under Laravel 0.3's default global middleware stack, `SpoofMethods` runs before route middleware on form-encoded POSTs. If you need trailer or size rejection before global form inspection, enforce JSON-only webhook requests and body limits at ingress or remove `SpoofMethods` globally.

## What your application must still do

- **Deduplicate deliveries:** Signature verification prevents tampering and stale replays outside the tolerance window, but Svix may redeliver a valid event within the window. Store `event.svix_id()` in a shared store to guarantee idempotent processing.
- **Rate-limit the webhook route:** Mount rate-limiting middleware around `register_webhook_routes` or at your reverse proxy.
- **Protect secrets at rest and in transit:** Terminate TLS at your edge for incoming webhooks, rotate API keys and webhook signing secrets regularly, and never commit live keys.

## Further reading

- Read the full threat model in [design/threat-model.md](../design/threat-model.md).
- Report security vulnerabilities privately via [SECURITY.md](../SECURITY.md).
