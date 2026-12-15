# Migrating from PHP

Map calls, configuration keys, mail headers, and webhook events from `resend/resend-laravel` and `resend/resend-php` to `laravel-rust-resend`.

## Call and config mapping

| PHP (`resend-laravel` / `resend-php`) | Rust (`laravel-rust-resend`) |
| --- | --- |
| `Resend::client($apiKey)` | `ResendClient::new(ApiKey::new(api_key)?)` or `ResendClient::from_env()` |
| `Resend\Laravel\Facades\Resend` | `Resend::client().await` inside the application context |
| `Resend\Laravel\ResendServiceProvider` | `ResendServiceProvider::new()` in `with_providers` |
| `config('resend.api_key')` | `ResendConfig::api_key` (`RESEND_API_KEY`) |
| `config('services.resend.key')` | Configured Laravel `MailerConfig::Resend` key fallback |
| `config('resend.routes', 'resend.domain', 'resend.path')` | `ResendConfig::{routes, domain, path}` (`RESEND_ROUTES`, `RESEND_DOMAIN`, `RESEND_PATH`) |
| `config('resend.middleware')` | Route group around `register_webhook_routes` (with `routes = false`) |
| `config('resend.webhook.secret', 'resend.webhook.tolerance')` | `ResendConfig::{webhook_secret, webhook_tolerance}` (`RESEND_WEBHOOK_SECRET`, `RESEND_WEBHOOK_TOLERANCE`) |
| `$resend->emails->send($params, $options)` | `client.emails().send(&request, &options).await` |
| `$resend->batch->send($emails, $options)` | `client.batch().send(&emails, &options).await` |
| `$resend->webhooks->verify(...)` / `WebhookSignature::verify(...)` | `client.webhooks().verify(...)` / `WebhookSignature::verify(...)` |
| `Resend-Idempotency-Key` mail header | `Resend-Idempotency-Key` header or `IdempotencyKey` transport option |
| `X-Resend-Email-ID` header on sent message | `SentMessage::id()` |
| `Resend\Laravel\Events\*` (37 events) | `laravel_rust_resend::events::*` (re-exported at crate root) |

## Before and after

PHP:

```php
use Resend\Laravel\Facades\Resend;

$email = Resend::emails()->send([
    'from' => $fromAddress,
    'to' => [$recipientAddress],
    'subject' => 'Welcome',
    'html' => '<p>Hello!</p>',
], [
    'idempotency_key' => 'welcome-42',
]);
```

Rust:

```rust
use laravel_rust_resend::{Resend, SendEmailOptions, SendEmailRequest};

async fn send_welcome(from: &str, to: &str) -> laravel::Result<serde_json::Value> {
    let client = Resend::client().await?;
    let email = SendEmailRequest::new(from, to, "Welcome")
        .html("<p>Hello!</p>");
    let options = SendEmailOptions::default().idempotency_key("welcome-42");

    Ok(client.emails().send(&email, &options).await?)
}
```

## Deliberate differences

- Configure a typed `ResendConfig` through `RESEND_*` environment variables and application code.
- For custom route middleware, set `routes = false` and mount `register_webhook_routes` inside a route group. Address the route by handler or path.
- Non-JSON decode errors omit response body excerpts. Credential-issuing API errors use fixed messages. Every JSON response with HTTP status 4xx or 5xx returns an API error.
- Svix verification compares HMAC-SHA256 signatures in constant time, decodes signing secrets as strict standard base64, parses timestamps as strict signed decimal Unix seconds, and rejects duplicate `svix-*` headers.
- The webhook handler requires the signature middleware. The middleware rejects unsigned requests by default, enforces a 1 MiB body limit by default, rejects trailers with HTTP 400, and rejects form media types with HTTP 415. Set `RESEND_ALLOW_UNVERIFIED_WEBHOOKS=true` to accept unsigned deliveries when a signing secret is unset.

## Migration traps

- **Inline attachment content IDs:** Laravel for Rust 0.3 restricts inline attachment content IDs to ASCII letters, digits, underscores, and hyphens (`[A-Za-z0-9_-]`), so `@`-style RFC 2392 IDs are rejected by `Message::embed`. Use matching token IDs such as `logo-cid` in both `Message::embed` and `cid:logo-cid`.
- **Hosted templates and bodies:** Resend hosted templates (`laravel::mail::resend::Template`) cannot be combined with `.html(...)` or `.text(...)` on the same message.
- **No CSRF exclusion step needed:** `ResendServiceProvider` mounts the webhook route outside the `web` middleware group automatically.
