# Configuration

Configure `laravel-rust-resend` with `RESEND_*` environment variables or by mutating `ResendConfig` in `Application::configure().with_config(...)`, and tune HTTP timeouts in `ClientConfig`.

## Environment variables

`ResendServiceProvider` discovers `ResendConfig` automatically from the environment before application config callbacks run.

| Variable | Field on `ResendConfig` | Default | Purpose |
| --- | --- | --- | --- |
| `RESEND_API_KEY` | `api_key` | `None` | Resend API key. Falls back to a configured Laravel Resend mailer key when unset. |
| `RESEND_BASE_URL` | `base_url` | `None` | Optional API base URL override (defaults to `https://api.resend.com/`). |
| `RESEND_ROUTES` | `routes` | `true` | Mount `POST /<path>/webhook` automatically during provider registration. |
| `RESEND_DOMAIN` | `domain` | `None` | Optional host/subdomain constraint for the webhook route. |
| `RESEND_PATH` | `path` | `"resend"` | Route prefix for the webhook endpoint (`POST /<path>/webhook`). |
| `RESEND_WEBHOOK_SECRET` | `webhook_secret` | `None` | Svix signing secret (`whsec_...` or standard base64) used to verify incoming webhooks. |
| `RESEND_WEBHOOK_TOLERANCE` | `webhook_tolerance` | `300` | Maximum allowed clock drift in seconds for `svix-timestamp`. |
| `RESEND_ALLOW_UNVERIFIED_WEBHOOKS` | `allow_unverified_webhooks` | `false` | Explicit opt-in to accept unsigned webhook requests when `webhook_secret` is unset. |
| `RESEND_MAX_WEBHOOK_BODY_BYTES` | `max_webhook_body_bytes` | `1048576` | Maximum raw webhook request body size in bytes (1 MiB default). |

Boolean flags accept `1`, `true`, `on`, and `yes` for `true`, and `0`, `false`, `off`, `no`, and empty string for `false` (ASCII case-insensitive).

## Configuring in Rust code

Override any setting inside `with_config`:

```rust
use laravel::Application;
use laravel_rust_resend::{ResendConfig, ResendServiceProvider};

let _app = Application::configure()
    .with_providers(|providers| {
        providers.add(ResendServiceProvider::new());
    })
    .with_config(|config, _env| {
        let resend = config.section_mut::<ResendConfig>();
        resend.path = "hooks/resend".into();
        resend.webhook_tolerance = 120;
        resend.max_webhook_body_bytes = 256 * 1024;
    })
    .create();
```

## API key resolution order

1. `ResendConfig::api_key` (`RESEND_API_KEY`) when set and non-empty.
2. Any Laravel `config.mail` mailer configured as `MailerConfig::Resend` with a non-empty `key`.
3. If neither is set, resolving `ResendClient` or sending mail returns `ApiKeyIsMissing`.

Resolution is lazy, so an application that only verifies webhooks does not fail at boot when `RESEND_API_KEY` is unset.

## Boot validation (`ConfigError`)

`ResendServiceProvider::boot` validates `ResendConfig` and stops boot with `ConfigError` when a value is malformed:

| Variant | Cause |
| --- | --- |
| `ConfigError::BaseUrl` | `base_url` uses a non-HTTP(S) scheme, embeds credentials, or contains control characters. |
| `ConfigError::Path` | `path` is empty, contains whitespace, or contains control characters. |
| `ConfigError::Domain` | `domain` is empty or contains whitespace or control characters. |
| `ConfigError::WebhookSecret` | `webhook_secret` is empty or is not valid standard base64 (after optional `whsec_` prefix). |

## Core client settings (`ClientConfig`)

When using `laravel-rust-resend-core` directly, build a `ClientConfig` to tune timeouts, base URL, user agent, or the per-email attachment budget:

- `connect_timeout`: defaults to 10 seconds.
- `request_timeout`: defaults to 30 seconds.
- `max_attachment_bytes`: defaults to 40 MiB (`DEFAULT_MAX_ATTACHMENT_BYTES`).
- HTTP redirects are always disabled so credentials cannot follow a redirect to another host.
