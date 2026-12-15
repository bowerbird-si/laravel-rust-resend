# Cookbook

Task-oriented, end-to-end recipes for transactional mail, batch sending, idempotent webhook processing, custom route groups, and framework-free workers.

## Send a transactional email with a hosted template and idempotency key

**Goal:** Send an order confirmation using a Resend hosted template and a deterministic idempotency key so queue retries never duplicate the email.

**Setup:** Register `ResendServiceProvider` and set `RESEND_API_KEY` and `MAIL_MAILER=resend`.

```rust
use laravel::mail::{
    self, Message,
    resend::{Template, Topic},
};
use laravel_rust_resend::{IdempotencyKey, ScheduledAt};

pub async fn send_order_confirmation(
    from: &str,
    order_id: &str,
    customer_address: &str,
) -> laravel::Result<Option<String>> {
    let message = Message::new()
        .from(from)
        .subject(format!("Order #{order_id} confirmed"))
        .with(
            Template::new("order-confirmed")
                .variable("ORDER_ID", order_id)
                .variable("SUPPORT_URL", "https://example.com/support"),
        )
        .with(Topic::new("order-updates"))
        .with(IdempotencyKey::new(format!("order-confirm-{order_id}")))
        .with(ScheduledAt::new("in 5 minutes"));

    let sent = mail::mailer("resend")
        .to(customer_address)
        .send(message)
        .await?;

    Ok(sent.id().map(str::to_owned))
}
```

**How it works and pitfalls:** Hosted templates supply the message body, so do not also call `.html(...)` or `.text(...)` on the same `Message` — doing so returns `ResendError::InvalidInput`. `IdempotencyKey` overrides both `Resend-Idempotency-Key` headers and Laravel's automatic message ID.

## Send a batch of emails with permissive validation

**Goal:** Dispatch multiple distinct messages in one HTTP request and allow valid entries to succeed even if one entry fails validation.

**Setup:** Resolve `Resend::client()` inside a Laravel application scope or construct `ResendClient` from `laravel-rust-resend-core`.

```rust
use laravel_rust_resend::{
    BatchOptions, BatchValidation, Resend, SendEmailRequest,
};

pub async fn send_digest_batch(
    from: &str,
    recipients: &[&str],
    batch_id: &str,
) -> laravel::Result<serde_json::Value> {
    let client = Resend::client().await?;
    let emails: Vec<SendEmailRequest> = recipients
        .iter()
        .map(|recipient| {
            SendEmailRequest::new(from, *recipient, "Weekly digest")
                .html("<p>Here is your weekly summary.</p>")
                .text("Here is your weekly summary.")
        })
        .collect();

    let options = BatchOptions::default()
        .idempotency_key(format!("digest-{batch_id}"))
        .validation(BatchValidation::Permissive);

    let response = client.batch().send(&emails, &options).await?;
    Ok(response)
}
```

**How it works and pitfalls:** `BatchOptions::default()` sends `x-batch-validation: strict`, matching PHP's `Resend\Service\Batch`. Each email in the batch is validated individually for header injection and attachment size before the HTTP request is sent.

## Deduplicate Resend webhook deliveries by `svix-id`

**Goal:** Handle `email.bounced` webhooks idempotently so Svix retries do not run side effects twice.

**Setup:** Register `ResendServiceProvider` and configure `RESEND_WEBHOOK_SECRET`.

```rust
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use laravel::Application;
use laravel::event::Event;
use laravel_rust_resend::{EmailBounced, ResendServiceProvider};

pub fn build_app_with_dedup(seen_ids: Arc<Mutex<HashSet<String>>>) -> Application {
    Application::configure()
        .with_providers(|providers| {
            providers.add(ResendServiceProvider::new());
        })
        .with_events(move |events, _config| {
            let seen = Arc::clone(&seen_ids);
            events.listen(move |event: Event<EmailBounced>| {
                let seen = Arc::clone(&seen);
                async move {
                    let Some(svix_id) = event.svix_id().map(str::to_owned) else {
                        return;
                    };
                    let is_new = seen
                        .lock()
                        .map(|mut guard| guard.insert(svix_id.clone()))
                        .unwrap_or(false);
                    if !is_new {
                        return;
                    }
                    let email_id = event.payload["data"]["email_id"].as_str().unwrap_or("");
                    tracing::warn!(svix_id, email_id, "Processed bounce webhook once");
                }
            });
        })
        .create()
}
```

**How it works and pitfalls:** In production, store `svix_id` in a shared cache or database table with a TTL rather than an in-memory `HashSet`, so deduplication survives restarts and multiple instances.

## Verify a webhook on a custom route without automatic routes

**Goal:** Mount the signed webhook handler under a dedicated domain and path with `VerifyWebhookSignature`.

**Setup:** Disable automatic routes with `RESEND_ROUTES=false`.

```rust
use laravel::Application;
use laravel_rust_resend::{ResendConfig, ResendServiceProvider, register_webhook_routes};

pub fn build_custom_webhook_app() -> Application {
    Application::configure()
        .with_providers(|providers| {
            providers.add(ResendServiceProvider::new());
        })
        .with_config(|config, _env| {
            let resend = config.section_mut::<ResendConfig>();
            resend.routes = false;
            resend.domain = Some("hooks.example.com".into());
            resend.path = "v1/resend".into();
        })
        .with_routing(|routes, config| {
            let resend = config.section::<ResendConfig>().clone();
            routes.routes(move |router| {
                register_webhook_routes(router, &resend);
            });
        })
        .create()
}
```

**How it works and pitfalls:** Mount webhook routes with `routes.routes(...)` rather than `routes.web(...)` so session and CSRF middleware do not reject external Resend POST deliveries.

## Use the framework-free core client in a standalone worker

**Goal:** Manage domains and send emails from a background binary or CLI without pulling in `laravel-rust`.

**Setup:** Depend only on `laravel-rust-resend-core`.

```rust
use std::time::Duration;

use laravel_rust_resend_core::{
    ApiKey, ClientConfig, CreateDomainRequest, ResendClient, ResendError,
};

pub async fn provision_domain(api_key: &str, domain: &str) -> Result<String, ResendError> {
    let config = ClientConfig::new(ApiKey::new(api_key)?)
        .connect_timeout(Duration::from_secs(5))
        .request_timeout(Duration::from_secs(15));
    let client = ResendClient::with_config(config)?;

    let created = client
        .domains()
        .create(&CreateDomainRequest::new(domain).region("eu-west-1"))
        .await?;

    Ok(created["id"].as_str().unwrap_or_default().to_owned())
}
```

**How it works and pitfalls:** `ApiKey::new` validates the API key immediately and redacts it from `Debug` and `Display`. HTTP redirects are disabled to prevent leaking `Authorization` headers.
