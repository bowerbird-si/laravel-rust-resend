# Troubleshooting

Diagnose common setup, mail transport, API client, and webhook verification failures with concrete causes and fixes, plus how to test against a local mock server.

## Common failures

### `ApiKeyIsMissing` when resolving `Resend::client()` or sending mail

- **Cause:** Neither `RESEND_API_KEY` (`ResendConfig::api_key`) nor a Laravel `MailerConfig::Resend` key is set.
- **Fix:** Set `RESEND_API_KEY` in your environment or assign `config.section_mut::<ResendConfig>().api_key = Some(...)` in `with_config`.

### Webhook endpoint returns `403 Forbidden`

- **Cause 1:** `RESEND_WEBHOOK_SECRET` is unset and `RESEND_ALLOW_UNVERIFIED_WEBHOOKS` is `false` (default).
- **Fix 1:** Configure `RESEND_WEBHOOK_SECRET` with the `whsec_...` secret from your Resend webhook endpoint.
- **Cause 2:** A reverse proxy or middleware modified the raw request body, stripped or duplicated `svix-*` headers, or your server clock drifted past `RESEND_WEBHOOK_TOLERANCE` (300 seconds default).
- **Fix 2:** Pass raw UTF-8/byte JSON bodies directly to `VerifyWebhookSignature`, ensure `svix-id`, `svix-timestamp`, and `svix-signature` appear once each, and sync system time via NTP.

### Webhook endpoint returns `413 Payload Too Large`

- **Cause:** The incoming webhook request body exceeded `RESEND_MAX_WEBHOOK_BODY_BYTES` (1 MiB default).
- **Fix:** Raise `RESEND_MAX_WEBHOOK_BODY_BYTES` or `ResendConfig::max_webhook_body_bytes` if your endpoint legitimately receives larger payloads.

### Webhook endpoint returns `400 Bad Request` (`Invalid payload`)

- **Cause:** The verified body was not a valid JSON object containing a string `"type"` field, or the request sent HTTP trailers.
- **Fix:** Confirm the sender posts a standard JSON webhook event body with `"type"` and no trailing headers.

### `ResendError::InvalidInput` before any HTTP request is sent

- **Cause:** Pre-flight validation caught an empty or path-traversal resource ID, CR/LF/control characters in an email header or address, an attachment exceeding `max_attachment_bytes` (40 MiB default), a non-HTTPS or credentialed attachment URL, or combining `email` and `broadcast` filters in `emails().metrics(...)`.
- **Fix:** Inspect the error message and sanitize inputs before calling the client.

### `ResendError::Api` vs `ResendError::UnserializableResponse`

- **Cause:** `ResendError::Api(ApiError)` means Resend returned a 4xx or 5xx JSON error (`status_code`, `error_type`, `message`). `ResendError::UnserializableResponse` means an upstream proxy or gateway returned a non-JSON `Content-Type`, empty body, or truncated JSON.
- **Fix:** Match on `ApiError::error_type` (for example `"rate_limit_exceeded"` or `"validation_error"`) and retry only transient 408/409/429/5xx failures using a stable `Idempotency-Key`.

### Boot fails with `ConfigError`

- **Cause:** `ResendServiceProvider::boot` detected an invalid `RESEND_BASE_URL`, `RESEND_PATH`, `RESEND_DOMAIN`, or malformed base64 in `RESEND_WEBHOOK_SECRET`.
- **Fix:** Check the environment values against [Configuration](configuration.md#boot-validation-configerror).

## Testing without calling the live Resend API

Point `RESEND_BASE_URL` (or `ClientConfig::base_uri`) at a local `tokio::net::TcpListener` bound to `127.0.0.1:0` and use a synthetic key such as `re_test_synthetic`. Never use a live API key in automated tests. For webhook tests, generate signatures locally with `WebhookSignature::sign` and verify them with `VerifyWebhookSignature::verify_request_at` or `WebhookSignature::verify_at` at a fixed timestamp.
