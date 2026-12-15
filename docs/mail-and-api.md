# Mail and API client

Send transactional emails through Laravel's `resend` mailer or call all 18 Resend REST API services using `Resend::client()` or the framework-free `laravel-rust-resend-core` crate.

## Sending mail through Laravel

Once `ResendServiceProvider` is registered, configure `MAIL_MAILER=resend` (or select `mail::mailer("resend")`) and send standard `laravel::mail::Message` or `Mailable` values.

```rust
use laravel::mail::{
    self, Attachment, Message,
    resend::{Template, Topic},
};
use laravel_rust_resend::{IdempotencyKey, ScheduledAt};

async fn send_transactional(from: &str, to: &str) -> laravel::Result<Option<String>> {
    let message = Message::new()
        .from(from)
        .subject("Receipt #1042")
        .html("<p>Your receipt is attached.</p>")
        .text("Your receipt is attached.")
        .header("X-Entity-Ref-ID", "receipt-1042")
        .tag("category", "billing")
        .attach(Attachment::from_bytes(b"Receipt text".to_vec(), "receipt.txt"))
        .with(IdempotencyKey("receipt-1042".into()))
        .with(ScheduledAt("in 10 minutes".into()))
        .with(Topic::new("billing-updates"));

    let sent = mail::mailer("resend")
        .to(to)
        .send(message)
        .await?;

    let _hosted = Message::new()
        .from(from)
        .with(Template::new("welcome-template").variable("NAME", "Alex"));

    Ok(sent.id().map(str::to_owned))
}
```

### Transport options and headers

- **`IdempotencyKey`**: sets the `Idempotency-Key` request header. Takes precedence over the `Resend-Idempotency-Key` custom header and Laravel's automatic message ID.
- **`ScheduledAt`**: sets `scheduled_at` on the Resend API payload.
- **`laravel::mail::resend::Template`**: sends a hosted Resend template. Combining a template with `html` or `text` returns `ResendError::InvalidInput`.
- **`laravel::mail::resend::Topic`**: sets `topic_id` on the payload.
- **Attachments**: binary attachments are standard base64 encoded without line breaks, `text/calendar` UTF-8 attachments are sent as raw calendar text, URL attachments are passed via `path`, and inline attachments preserve `content_id`.
- **Bypassed headers**: `from`, `to`, `cc`, `bcc`, `subject`, `content-type`, `sender`, `reply-to`, `resend-idempotency-key`, and `x-resend-email-id` are never forwarded in custom `headers`.

## Using the Resend SDK client

Inside a Laravel application context, call `Resend::client().await?` to obtain the shared `Arc<ResendClient>`. Outside Laravel, construct `ResendClient::from_env()?` or `ResendClient::with_config(...)` from `laravel-rust-resend-core`.

### Available services

Every service from `resend/resend-php` v1.20.0 is exposed as a typed accessor on `ResendClient`:

| Service accessor | Endpoints covered |
| --- | --- |
| `client.emails()` | `send`, `create`, `get`, `list`, `update`, `cancel`, `share`, `metrics`, `attachments()`, `receiving()` |
| `client.batch()` | `send`, `create` (with `BatchValidation::Strict` / `Permissive` and `Idempotency-Key`) |
| `client.domains()` | `create`, `get`, `list`, `update`, `remove`, `verify`, `claims()`, `forge()` |
| `client.api_keys()` | `create`, `list`, `update`, `remove` |
| `client.audiences()` | `create`, `get`, `list`, `remove` |
| `client.contacts()` | `create`, `get`, `list` (with `segment_id`), `update`, `remove`, `imports()` (multipart), `segments()`, `topics()` |
| `client.contact_properties()` | `create`, `get`, `list`, `update`, `remove` |
| `client.segments()` | `create`, `get`, `list`, `update`, `remove` |
| `client.topics()` | `create`, `get`, `list`, `update`, `remove` |
| `client.broadcasts()` | `create`, `get`, `list`, `recipients`, `update`, `send`, `cancel`, `duplicate`, `remove`, `clicked_links()` |
| `client.templates()` | `create`, `get`, `list`, `update`, `remove`, `publish`, `duplicate` |
| `client.webhooks()` | `create`, `get`, `list`, `update`, `remove`, `rotate_signing_secret`, `verify`, `verify_at`, `events()` |
| `client.automations()` | `create`, `get`, `list`, `update`, `remove`, `duplicate`, `stop`, `runs()` |
| `client.events()` | `create`, `get`, `list`, `update`, `remove`, `send` |
| `client.inboxes()` | `create`, `get`, `list`, `update`, `remove`, `agent()`, `drafts()`, `labels()`, `threads()` |
| `client.logs()` | `get`, `list` |
| `client.suppressions()` | `get`, `add`, `list`, `remove`, `batch()` |
| `client.usage()` | `get` |

## Error handling

All core client methods return `Result<serde_json::Value, ResendError>`:

- `ResendError::Api(ApiError)` — Resend returned an HTTP 4xx or 5xx error with `status_code`, `error_type`, and `message`.
- `ResendError::UnserializableResponse` — unexpected `Content-Type`, empty body, or invalid JSON (raw response bodies are omitted to avoid credential leakage).
- `ResendError::Transport` — network, timeout, or redirect failure.
- `ResendError::InvalidInput` — pre-flight validation failure (empty resource ID, header injection, attachment size or URL violation, conflicting metrics dimensions).
- `ResendError::WebhookVerification(WebhookVerificationError)` — Svix signature verification error.
