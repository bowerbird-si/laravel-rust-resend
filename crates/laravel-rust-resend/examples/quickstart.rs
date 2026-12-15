//! Configure a Laravel application and use Resend inside its scope.

use laravel::{
    Application,
    mail::{self, Message},
};
use laravel_rust_resend::{
    Resend, ResendServiceProvider, ScheduledAt, SendEmailOptions, SendEmailRequest, WebhookHeaders,
    WebhookSignature,
};

#[tokio::main]
async fn main() -> laravel::Result<()> {
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(ResendServiceProvider::new());
        })
        .create();

    // Run with --send and RESEND_API_KEY to send both example messages.
    if std::env::args().any(|arg| arg == "--send") {
        app.boot().await?;
        app.scope(async || {
            let sent = mail::mailer("resend")
                .to("reader@example.com")
                .send(
                    Message::new()
                        .from("sender@example.com")
                        .subject("Welcome")
                        .with(ScheduledAt::new("in 5 minutes"))
                        .text("Hello!"),
                )
                .await?;
            println!("{:?}", sent.id());

            let client = Resend::client().await?;
            let email = SendEmailRequest::new("sender@example.com", "reader@example.com", "SDK example")
                .text("Hello from the Resend SDK!");
            let sent = client.emails().send(&email, &SendEmailOptions::default()).await?;
            println!("{}", sent["id"]);
            Ok::<(), laravel::Error>(())
        })
        .await?;
    }

    let body = br#"{"type":"email.delivered"}"#;
    let secret = "whsec_c2VjcmV0";
    let signature = WebhookSignature::sign(secret, "msg_example", 42, body)?;
    let headers = WebhookHeaders::new("msg_example", "42", signature);
    WebhookSignature::verify_at(body, &headers, secret, 300, 42)?;
    Ok(())
}
