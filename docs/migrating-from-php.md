# Migrating from PHP

This page lists each resend/resend-laravel call and its Rust equivalent, for code moving from PHP.

| PHP | Rust |
| --- | --- |
| `Resend\Laravel\Facades\Resend` | `Resend::client().await` inside the application |
| `Resend\Laravel\ResendServiceProvider` | `ResendServiceProvider::new()` in `with_providers` |
| `config('resend.api_key')` | `ResendConfig::api_key` or `RESEND_API_KEY` |
| `config('services.resend.key')` | A configured Laravel Resend mailer key, used as fallback |
| `config('resend.routes', 'resend.domain', 'resend.path')` | `ResendConfig` route settings |
| `config('resend.middleware')` | A Laravel route group around `register_webhook_routes` |
| `config('resend.webhook.secret', 'resend.webhook.tolerance')` | `ResendConfig` signing settings |
| `Resend-Idempotency-Key` | The custom header or the `IdempotencyKey` mail option |
| `X-Resend-Email-ID` on a sent message | `SentMessage::id()` |
| `Resend\Laravel\Events\EmailDelivered` and other typed events | `EmailDelivered` and the other structs in `laravel_rust_resend::events` |

## Configuration and verification differences

Laravel for Rust reads the typed `ResendConfig` section from `RESEND_*`
environment variables and application configuration. Use
`config.section_mut::<ResendConfig>()` in `with_config` to set application-specific
values. PHP initializes these settings with a publishable `resend.php` file.

The webhook route returns HTTP 403 when a signing secret is missing.
Set `RESEND_WEBHOOK_SECRET` to enable signature verification. If your application
explicitly accepts unsigned deliveries, set
`RESEND_ALLOW_UNVERIFIED_WEBHOOKS=true` and leave the signing secret unset.
PHP accepts unsigned deliveries automatically when its signing secret is empty.

The route accepts up to 1 MiB by default. Set `RESEND_MAX_WEBHOOK_BODY_BYTES` to
change this limit. Oversized requests return HTTP 413. Duplicate Svix headers in
signed requests return HTTP 403. Listeners can use the event's `svix_id()` to
deduplicate deliveries.

For inline attachments, Laravel for Rust 0.3 accepts content IDs containing
ASCII letters, digits, underscores, and hyphens. Use the same ID in
`Message::embed` and in the HTML `cid:` URL. For example, use `logo-cid`
for both the embed call and `cid:logo-cid`.
