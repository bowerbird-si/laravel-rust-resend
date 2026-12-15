# Getting started

Install `laravel-rust-resend`, register `ResendServiceProvider` on your Laravel for Rust application, send your first email through the Resend mailer, and verify incoming webhooks.

## Prerequisites

- Rust 1.99 or newer (edition 2024)
- Laravel for Rust `0.3`
- A Resend API key for live sends (tests use local mock HTTP servers)

## Install

Add the Laravel adapter crate to your application:

```shellscript
cargo add --git https://github.com/bowerbird-si/laravel-rust-resend laravel-rust-resend
```

If you only need the framework-free API client and Svix webhook verifier in a worker or CLI, add `laravel-rust-resend-core` instead:

```shellscript
cargo add --git https://github.com/bowerbird-si/laravel-rust-resend laravel-rust-resend-core
```

## Register the service provider

Add `ResendServiceProvider` in `Application::configure()`. The provider registers the `ResendConfig` section, binds a shared `ResendClient`, installs the `resend` mail transport driver, and mounts `POST /resend/webhook`.

```rust
use laravel::{
    Application,
    mail::{self, Message},
};
use laravel_rust_resend::{Resend, ResendServiceProvider, SendEmailOptions, SendEmailRequest};

async fn send_examples(from: &str, to: &str) -> laravel::Result<()> {
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(ResendServiceProvider::new());
        })
        .create();

    app.boot().await?;
    app.scope(async || {
        let sent = mail::mailer("resend")
            .to(to)
            .send(
                Message::new()
                    .from(from)
                    .subject("Welcome")
                    .text("Hello!"),
            )
            .await?;
        println!("Mail ID: {:?}", sent.id());

        let client = Resend::client().await?;
        let email = SendEmailRequest::new(from, to, "SDK example")
            .text("Hello from the Resend SDK!");
        let response = client.emails().send(&email, &SendEmailOptions::default()).await?;
        println!("API ID: {}", response["id"]);
        Ok::<(), laravel::Error>(())
    })
    .await?;

    Ok(())
}
```

Set `RESEND_API_KEY` (and `RESEND_WEBHOOK_SECRET` if you receive webhooks) in your environment before running against Resend.

## Verify a webhook signature directly

You can also verify Svix signatures without booting an application:

```rust
use laravel_rust_resend::{WebhookHeaders, WebhookSignature};

fn verify_example() -> Result<(), laravel_rust_resend::WebhookVerificationError> {
    let body = br#"{"type":"email.delivered"}"#;
    let secret = "whsec_c2VjcmV0";
    let signature = WebhookSignature::sign(secret, "msg_example", 42, body)?;
    let headers = WebhookHeaders::new("msg_example", "42", signature);

    WebhookSignature::verify_at(body, &headers, secret, 300, 42)
}
```

## Next steps

- Configure environment variables and limits in [Configuration](configuration.md).
- Explore mail transport options and the 18 SDK services in [Mail and API client](mail-and-api.md).
- Listen for Resend webhook events in [Webhooks](webhooks.md).
