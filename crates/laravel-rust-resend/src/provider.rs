use std::sync::Arc;
use std::time::Duration;

use laravel::config::mail::{MailerConfig, Resend as MailerSettings};
use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use laravel::http::middleware::PreventRequestForgery;
use laravel::routing::Router;

use crate::{
    ApiKey, ApiKeyIsMissing, BaseUri, ClientConfig, ResendClient, ResendConfig, ResendTransport,
    VerifyWebhookSignature,
};

/// PHP's `Resend\Laravel\ResendServiceProvider` for Laravel for Rust.
///
/// ```
/// use laravel::Application;
/// use laravel_rust_resend::ResendServiceProvider;
/// let _app = Application::configure()
///     .with_providers(|providers| { providers.add(ResendServiceProvider::new()); });
/// ```
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct ResendServiceProvider;

impl ResendServiceProvider {
    /// Creates the provider that binds the SDK client, transport and webhook route.
    pub const fn new() -> Self {
        Self
    }
}

const DEFAULT_ENDPOINT: &str = "https://api.resend.com";
const DEFAULT_MAILER_TIMEOUT: Duration = Duration::from_secs(10);

fn custom_endpoint(mailer: &MailerSettings) -> Option<&str> {
    (!mailer.endpoint.is_empty() && mailer.endpoint != DEFAULT_ENDPOINT).then_some(mailer.endpoint.as_str())
}

fn build_client(
    key: &str,
    endpoint: Option<&str>,
    mailer: Option<&MailerSettings>,
) -> laravel::Result<ResendClient> {
    let mut settings = ClientConfig::new(ApiKey::new(key)?);
    if let Some(endpoint) = endpoint {
        settings = settings.base_uri(BaseUri::new(endpoint)?);
    }
    if let Some(mailer) = mailer {
        settings = settings.request_timeout(mailer.timeout.into());
    }
    Ok(ResendClient::with_config(settings)?)
}

impl ServiceProvider for ResendServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.singleton(async |app: Container| {
            let config = app.config();
            let resend = config.section::<ResendConfig>();
            let (key, endpoint) = resend
                .effective_client_credentials(config)
                .ok_or_else(ApiKeyIsMissing::new)?;
            build_client(key, endpoint, None)
        });

        app.mail().extend("resend", async |app, definition| {
            if let MailerConfig::Resend(mailer) = definition.config() {
                let config = app.config();
                let resend = config.section::<ResendConfig>();
                let global_key = resend.api_key.as_deref().filter(|key| !key.is_empty());
                let own_key = (!mailer.key.is_empty()).then_some(mailer.key.as_str());
                let endpoint = custom_endpoint(mailer);
                let own_timeout = Duration::from(mailer.timeout) != DEFAULT_MAILER_TIMEOUT;

                if own_key.is_some() || endpoint.is_some() || own_timeout {
                    let (key, resolved_endpoint) = if let Some(key) = own_key {
                        (key, endpoint.or(resend.base_url.as_deref()))
                    } else if let Some(custom) = endpoint {
                        // A keyless mailer with its own endpoint may use the explicit global key,
                        // never a credential borrowed from an unrelated sibling mailer.
                        let key = global_key.ok_or_else(ApiKeyIsMissing::new)?;
                        (key, Some(custom))
                    } else {
                        resend
                            .effective_client_credentials(config)
                            .ok_or_else(ApiKeyIsMissing::new)?
                    };
                    let client = build_client(key, resolved_endpoint, Some(mailer))?;
                    return Ok(ResendTransport::new(Arc::new(client)));
                }
            }

            Ok(ResendTransport::new(app.resolve::<ResendClient>().await?))
        });

        let config = app.config().section::<ResendConfig>().clone();
        if config.routes {
            app.routing()
                .routes(move |router| register_webhook_routes(router, &config));
        }
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.config().section::<ResendConfig>().validate()?;
        Ok(())
    }
}

/// Mounts PHP's `resend.webhook` route, even when automatic registration is disabled.
///
/// To add middleware, mount this function inside a Laravel route group. The route
/// verifies the configured Svix signature and bypasses browser CSRF protection.
///
/// ```
/// # use laravel::routing::Router;
/// use laravel_rust_resend::{ResendConfig, register_webhook_routes};
/// fn routes(router: &mut Router) {
///     register_webhook_routes(router, &ResendConfig::default());
/// }
/// ```
pub fn register_webhook_routes(router: &mut Router, config: &ResendConfig) {
    let path = config.path.trim_matches('/');
    let path = if path.is_empty() {
        "/webhook".to_owned()
    } else {
        format!("/{path}/webhook")
    };
    let register = |router: &mut Router| {
        router
            .post(&path, crate::webhook::handle_raw_webhook)
            .without_middleware::<PreventRequestForgery>()
            .middleware(VerifyWebhookSignature::from_config(config));
    };
    if let Some(domain) = &config.domain {
        router.domain(domain).group(register);
    } else {
        register(router);
    }
}
