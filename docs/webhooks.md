# Webhooks

Receive Resend webhooks at `POST /resend/webhook`, authenticate Svix HMAC-SHA256 signatures with `VerifyWebhookSignature`, and handle all 37 typed Laravel events.

## Automatic route registration

When `ResendConfig::routes` is `true` (the default), `ResendServiceProvider` mounts `POST /<path>/webhook` without web CSRF middleware and attaches `VerifyWebhookSignature::from_config(...)`.

Set `RESEND_WEBHOOK_SECRET` to the `whsec_...` signing secret from your Resend dashboard:

```shellscript
RESEND_WEBHOOK_SECRET="<provision-from-resend-dashboard>"
```

Generate a unique signing secret per endpoint in the Resend dashboard and store it in a secret manager.

Send webhook deliveries as `application/json`. `VerifyWebhookSignature` rejects
`application/x-www-form-urlencoded` and `multipart/form-data` with HTTP 415 before
reading the body. Under Laravel 0.3's default global middleware stack,
`SpoofMethods` runs before route middleware on form-encoded POSTs. If you need
trailer or size rejection before global form inspection, enforce JSON-only
webhook requests and body limits at ingress or remove `SpoofMethods` globally.

When `RESEND_WEBHOOK_SECRET` is unset, the route fails closed with HTTP `403 Forbidden`. Set `RESEND_ALLOW_UNVERIFIED_WEBHOOKS=true` only in isolated local development or tests where unsigned requests are intentional.

## Listening for typed events

Every Resend webhook event type dispatches a dedicated Rust struct carrying `payload: serde_json::Value` and `headers: BTreeMap<String, String>`. Call `event.svix_id()` to retrieve the `svix-id` header for deduplication.

```rust
use laravel::Application;
use laravel::event::Event;
use laravel_rust_resend::{EmailBounced, EmailDelivered, ResendServiceProvider};

let _app = Application::configure()
    .with_providers(|providers| {
        providers.add(ResendServiceProvider::new());
    })
    .with_events(|events, _config| {
        events.listen(|event: Event<EmailDelivered>| async move {
            let dedup_key = event.svix_id().unwrap_or("unknown");
            let email_id = event.payload["data"]["email_id"].as_str().unwrap_or("");
            tracing::info!(dedup_key, email_id, "Resend email delivered");
        });

        events.listen(|event: Event<EmailBounced>| async move {
            let email_id = event.payload["data"]["email_id"].as_str().unwrap_or("");
            tracing::warn!(email_id, "Resend email bounced");
        });
    })
    .create();
```

## Supported webhook events

All 37 events from `resend/resend-laravel` v1.7.0 are supported:

| Event `type` | Rust event struct |
| --- | --- |
| `contact.created`, `contact.deleted`, `contact.topics.updated`, `contact.updated` | `ContactCreated`, `ContactDeleted`, `ContactTopicsUpdated`, `ContactUpdated` |
| `domain.created`, `domain.deleted`, `domain.updated` | `DomainCreated`, `DomainDeleted`, `DomainUpdated` |
| `email.bounced`, `email.clicked`, `email.complained`, `email.delivered`, `email.delivery_delayed`, `email.failed`, `email.opened`, `email.received`, `email.scheduled`, `email.sent`, `email.suppressed` | `EmailBounced`, `EmailClicked`, `EmailComplained`, `EmailDelivered`, `EmailDeliveryDelayed`, `EmailFailed`, `EmailOpened`, `EmailReceived`, `EmailScheduled`, `EmailSent`, `EmailSuppressed` |
| `inbox.created`, `inbox.deleted`, `inbox.updated` | `InboxCreated`, `InboxDeleted`, `InboxUpdated` |
| `inbox.draft.created`, `inbox.draft.deleted`, `inbox.draft.sent`, `inbox.draft.updated` | `InboxDraftCreated`, `InboxDraftDeleted`, `InboxDraftSent`, `InboxDraftUpdated` |
| `inbox.email.received`, `inbox.email.sent` | `InboxEmailReceived`, `InboxEmailSent` |
| `inbox.thread.assigned`, `inbox.thread.created`, `inbox.thread.folder.updated`, `inbox.thread.labels.updated`, `inbox.thread.unassigned` | `InboxThreadAssigned`, `InboxThreadCreated`, `InboxThreadFolderUpdated`, `InboxThreadLabelsUpdated`, `InboxThreadUnassigned` |
| `suppression.added`, `suppression.removed` | `SuppressionAdded`, `SuppressionRemoved` |
| `topic.created`, `topic.deleted`, `topic.updated` | `TopicCreated`, `TopicDeleted`, `TopicUpdated` |

## HTTP status codes

- `200 OK` (`"Webhook handled"`) — signature verified and a known event was dispatched.
- `200 OK` (empty body) — signature verified for an unrecognized future event type (no event dispatched).
- `400 Bad Request` (`"Invalid payload"`) — malformed JSON, non-object JSON, missing string `type`, or unexpected HTTP trailers.
- `403 Forbidden` — missing signing secret (when fail-closed), missing or duplicate `svix-*` headers, invalid or out-of-tolerance `svix-timestamp`, no matching `v1` signature, or a request that bypassed the signature middleware.
- `413 Payload Too Large` — raw request body exceeds `max_webhook_body_bytes` (1 MiB default).
- `415 Unsupported Media Type` — URL-encoded or multipart form data.

## Manual route mounting

To attach custom middleware (such as rate limiting) or place the route inside a custom group, set `RESEND_ROUTES=false` and call `register_webhook_routes(router, &config)` inside `with_routing`:

```rust
use laravel::Application;
use laravel_rust_resend::{ResendConfig, ResendServiceProvider, register_webhook_routes};

let _app = Application::configure()
    .with_providers(|providers| {
        providers.add(ResendServiceProvider::new());
    })
    .with_config(|config, _env| {
        config.section_mut::<ResendConfig>().routes = false;
    })
    .with_routing(|routes, config| {
        let resend = config.section::<ResendConfig>().clone();
        routes.routes(move |router| {
            router
                .prefix("/internal")
                .group(|group| register_webhook_routes(group, &resend));
        });
    })
    .create();
```
