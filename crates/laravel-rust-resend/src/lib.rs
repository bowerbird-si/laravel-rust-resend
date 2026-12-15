//! Rust port of resend/resend-laravel: send Resend mail and handle signed webhook events.
//!
//! Register the provider in your Laravel application. Set `RESEND_API_KEY` for
//! outbound mail and `RESEND_WEBHOOK_SECRET` to authenticate webhook deliveries.
//!
//! ```no_run
//! # async fn example() -> laravel::Result<()> {
//! use laravel::{Application, mail::{self, Message}};
//! use laravel_rust_resend::ResendServiceProvider;
//!
//! let app = Application::configure()
//!     .with_providers(|providers| { providers.add(ResendServiceProvider::new()); })
//!     .create();
//! app.boot().await?;
//! app.scope(async || {
//!     mail::mailer("resend").to("reader@example.com")
//!         .send(Message::new().subject("Welcome").text("Hello!")).await?;
//!     Ok(())
//! }).await
//! # }
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod config;
pub mod events;
mod facade;
mod middleware;
mod provider;
mod transport;
mod webhook;

pub use config::{
    ApiKeyIsMissing, ConfigError, DEFAULT_MAX_WEBHOOK_BODY_BYTES, DEFAULT_WEBHOOK_PATH,
    DEFAULT_WEBHOOK_TOLERANCE_SECS, ResendConfig,
};
pub use events::*;
pub use facade::Resend;
pub use laravel_rust_resend_core as core;
pub use laravel_rust_resend_core::*;
pub use middleware::{VerifiedWebhookHeaders, VerifyWebhookSignature};
pub use provider::{ResendServiceProvider, register_webhook_routes};
pub use transport::{IdempotencyKey, ResendTransport, ScheduledAt, build_send_request};
pub use webhook::{handle_webhook, parse_webhook_payload};

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_resend::version().is_empty());
/// ```
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
