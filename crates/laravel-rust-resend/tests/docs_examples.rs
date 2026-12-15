//! Compile-checks and exercises the code recipes published in `docs/` and `docs/home.toml`.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use laravel::Application;
use laravel::event::Event;
use laravel::mail::{
    self, Attachment, Message,
    resend::{Template, Topic},
};
use laravel_rust_resend::{
    ApiKey, BatchOptions, BatchValidation, ClientConfig, EmailBounced, EmailDelivered, IdempotencyKey,
    Resend, ResendClient, ResendConfig, ResendError, ResendServiceProvider, ScheduledAt, SendEmailOptions,
    SendEmailRequest, WebhookHeaders, WebhookSignature, WebhookVerificationError, register_webhook_routes,
};
use laravel_rust_resend_core::CreateDomainRequest;

#[allow(dead_code)]
async fn send_order_confirmation(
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
        .with(IdempotencyKey(format!("order-confirm-{order_id}")))
        .with(ScheduledAt("in 5 minutes".into()));

    let sent = mail::mailer("resend").to(customer_address).send(message).await?;

    Ok(sent.id().map(str::to_owned))
}

#[allow(dead_code)]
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

    let sent = mail::mailer("resend").to(to).send(message).await?;
    Ok(sent.id().map(str::to_owned))
}

#[allow(dead_code)]
async fn send_digest_batch(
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

    Ok(client.batch().send(&emails, &options).await?)
}

#[allow(dead_code)]
async fn provision_domain(api_key: &str, domain: &str) -> Result<String, ResendError> {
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

#[allow(dead_code)]
async fn send_direct(from: &str, to: &str) -> Result<serde_json::Value, ResendError> {
    let client = ResendClient::from_env()?;
    let email = SendEmailRequest::new(from, to, "Hello").text("Welcome!");
    client.emails().send(&email, &SendEmailOptions::default()).await
}

#[test]
fn docs_webhook_and_configuration_recipes_compile_and_run() -> Result<(), WebhookVerificationError> {
    let body = br#"{"type":"email.delivered"}"#;
    let secret = "whsec_c2VjcmV0";
    let signature = WebhookSignature::sign(secret, "msg_example", 42, body)?;
    let headers = WebhookHeaders::new("msg_example", "42", signature);
    WebhookSignature::verify_at(body, &headers, secret, 300, 42)?;

    let seen_ids: Arc<Mutex<HashSet<String>>> = Arc::default();
    let _app_dedup = Application::configure()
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
                    let _ = seen.lock().map(|mut guard| guard.insert(svix_id));
                }
            });
            events.listen(|event: Event<EmailDelivered>| async move {
                let _dedup = event.svix_id().unwrap_or("");
            });
        })
        .create();

    let _app_custom = Application::configure()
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
        .create();

    Ok(())
}
