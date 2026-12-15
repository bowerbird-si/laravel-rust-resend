use std::fmt;

use laravel::config::mail::{MailerConfig, Resend as MailerSettings};
use laravel::config::{Config, Section};

use crate::{BaseUri, WebhookSecret};

/// Default value of PHP's `resend.path` setting.
pub const DEFAULT_WEBHOOK_PATH: &str = "resend";
/// Default value of PHP's `resend.webhook.tolerance` setting, in seconds.
pub const DEFAULT_WEBHOOK_TOLERANCE_SECS: u64 = 300;
/// Default request size limit for the Rust equivalent of PHP's webhook controller.
pub const DEFAULT_MAX_WEBHOOK_BODY_BYTES: usize = 1024 * 1024;

/// Settings corresponding to PHP's `config/resend.php`.
///
/// ```
/// use laravel_rust_resend::ResendConfig;
/// let mut config = ResendConfig::default();
/// config.path = "incoming/resend".into();
/// config.validate()?;
/// # Ok::<(), laravel_rust_resend::ConfigError>(())
/// ```
#[derive(Clone, Section)]
#[non_exhaustive]
pub struct ResendConfig {
    /// PHP's `resend.api_key` (`RESEND_API_KEY`).
    #[env("RESEND_API_KEY")]
    pub api_key: Option<String>,
    /// PHP SDK's `RESEND_BASE_URL` override.
    #[env("RESEND_BASE_URL")]
    pub base_url: Option<String>,
    /// PHP's `resend.routes` (`RESEND_ROUTES`), enabled by default.
    #[env("RESEND_ROUTES", default = true)]
    pub routes: bool,
    /// PHP's `resend.domain` (`RESEND_DOMAIN`), for example `hooks.example.com`.
    #[env("RESEND_DOMAIN")]
    pub domain: Option<String>,
    /// PHP's `resend.path` (`RESEND_PATH`), for example `incoming/resend`.
    #[env("RESEND_PATH", default = DEFAULT_WEBHOOK_PATH.to_owned())]
    pub path: String,
    /// PHP's `resend.webhook.secret` (`RESEND_WEBHOOK_SECRET`).
    ///
    /// Laravel reads a blank environment value as unset. An empty string explicitly
    /// assigned in application configuration fails validation.
    #[env("RESEND_WEBHOOK_SECRET")]
    pub webhook_secret: Option<String>,
    /// PHP's `resend.webhook.tolerance` (`RESEND_WEBHOOK_TOLERANCE`), in seconds.
    #[env("RESEND_WEBHOOK_TOLERANCE", default = DEFAULT_WEBHOOK_TOLERANCE_SECS)]
    pub webhook_tolerance: u64,
    /// Allow unsigned requests when no secret is configured (`RESEND_ALLOW_UNVERIFIED_WEBHOOKS`).
    #[env("RESEND_ALLOW_UNVERIFIED_WEBHOOKS", default = false)]
    pub allow_unverified_webhooks: bool,
    /// Maximum raw bytes accepted by the webhook endpoint (`RESEND_MAX_WEBHOOK_BODY_BYTES`).
    #[env("RESEND_MAX_WEBHOOK_BODY_BYTES", default = DEFAULT_MAX_WEBHOOK_BODY_BYTES)]
    pub max_webhook_body_bytes: usize,
}

impl fmt::Debug for ResendConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResendConfig")
            .field("api_key", &"[REDACTED]")
            .field("base_url_configured", &self.base_url.is_some())
            .field("routes", &self.routes)
            .field("domain", &self.domain)
            .field("path", &self.path)
            .field("webhook_secret", &"[REDACTED]")
            .field("webhook_tolerance", &self.webhook_tolerance)
            .field("allow_unverified_webhooks", &self.allow_unverified_webhooks)
            .field("max_webhook_body_bytes", &self.max_webhook_body_bytes)
            .finish()
    }
}

impl ResendConfig {
    /// Resolves PHP's `resend.api_key` with the equivalent of `services.resend.key` as fallback.
    pub fn effective_api_key<'a>(&'a self, config: &'a Config) -> Option<&'a str> {
        self.effective_client_credentials(config).map(|(key, _)| key)
    }

    pub(crate) fn effective_client_credentials<'a>(
        &'a self,
        config: &'a Config,
    ) -> Option<(&'a str, Option<&'a str>)> {
        let endpoint = self.base_url.as_deref();
        if let Some(key) = self.api_key.as_deref().filter(|key| !key.is_empty()) {
            return Some((key, endpoint));
        }
        let mailer = fallback_mailer(config)?;
        let mailer_endpoint = (!mailer.endpoint.is_empty()).then_some(mailer.endpoint.as_str());
        Some((&mailer.key, endpoint.or(mailer_endpoint)))
    }

    /// Checks the endpoint, route settings and signing secret from PHP's `config/resend.php`.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.path.is_empty() || self.path.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(ConfigError::Path);
        }
        if let Some(base_url) = &self.base_url {
            BaseUri::new(base_url).map_err(|_| ConfigError::BaseUrl)?;
        }
        if let Some(secret) = &self.webhook_secret {
            WebhookSecret::new(secret).map_err(|_| ConfigError::WebhookSecret)?;
        }
        if self.domain.as_ref().is_some_and(|domain| {
            domain.is_empty() || domain.chars().any(|c| c.is_control() || c.is_whitespace())
        }) {
            return Err(ConfigError::Domain);
        }
        Ok(())
    }
}

fn fallback_mailer(config: &Config) -> Option<&MailerSettings> {
    if let Some(MailerConfig::Resend(settings)) = config.mail.mailers.get("resend")
        && !settings.key.is_empty()
    {
        return Some(settings);
    }
    config.mail.mailers.values().find_map(|mailer| match mailer {
        MailerConfig::Resend(settings) if !settings.key.is_empty() => Some(settings),
        _ => None,
    })
}

/// PHP's `Resend\Laravel\Exceptions\ApiKeyIsMissing`, with Rust configuration instructions.
#[derive(Debug, Clone, Default, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
#[error("The Resend API key is missing. Set RESEND_API_KEY or configure a Resend mailer key.")]
pub struct ApiKeyIsMissing;

impl ApiKeyIsMissing {
    /// Creates PHP's missing API key exception equivalent.
    pub const fn new() -> Self {
        Self
    }
}

/// Invalid settings for the Rust equivalent of PHP's `config/resend.php`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ConfigError {
    /// PHP's `resend.path` is empty or contains whitespace or controls.
    #[error("RESEND_PATH must be non-empty and contain no whitespace or control characters")]
    Path,
    /// The PHP SDK endpoint override is invalid.
    #[error("RESEND_BASE_URL must be a valid Resend endpoint URL")]
    BaseUrl,
    /// PHP's `resend.webhook.secret` is empty or invalid base64.
    #[error("RESEND_WEBHOOK_SECRET must be a non-empty base64 signing secret")]
    WebhookSecret,
    /// PHP's `resend.domain` is empty or contains whitespace or controls.
    #[error("RESEND_DOMAIN must be non-empty and contain no whitespace or control characters")]
    Domain,
}
