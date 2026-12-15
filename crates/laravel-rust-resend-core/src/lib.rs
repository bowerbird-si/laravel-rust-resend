//! Async Resend API client and Svix webhook verification.
//!
//! The service methods follow the PHP SDK under `Resend::client()`.
//! Successful responses retain all fields as JSON. Credential-issuing operations return a redacted wrapper.
//!
//! ```no_run
//! # async fn send() -> Result<(), laravel_rust_resend_core::ResendError> {
//! use laravel_rust_resend_core::{ResendClient, SendEmailOptions, SendEmailRequest};
//!
//! let client = ResendClient::from_env()?;
//! let email = SendEmailRequest::new("sender@example.com", "reader@example.com", "Hello")
//!     .text("Welcome!");
//! let response = client.emails().send(&email, &SendEmailOptions::default()).await?;
//! println!("{}", response["id"]);
//! # Ok(())
//! # }
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod client;
mod error;
mod models;
mod services;
pub mod webhook_signature;

pub use client::{
    ApiKey, BaseUri, ClientConfig, DEFAULT_MAX_BATCH_BYTES, DEFAULT_MAX_BATCH_SIZE,
    DEFAULT_MAX_RESPONSE_BYTES, ResendClient,
};
pub use error::{ApiError, ResendError, parse_api_response};
pub use models::*;
pub use services::*;
pub use webhook_signature::{WebhookHeaders, WebhookSecret, WebhookSignature, WebhookVerificationError};
