use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::sync::Arc;

use http_body_util::{BodyExt as _, LengthLimitError};
use laravel::axum::body::Body;
use laravel::http::header::CONTENT_TYPE;
use laravel::http::{HeaderMap, Middleware, Next, Request, Response, StatusCode};

use crate::{
    DEFAULT_MAX_WEBHOOK_BODY_BYTES, DEFAULT_WEBHOOK_TOLERANCE_SECS, ResendConfig, WebhookHeaders,
    WebhookSignature, WebhookVerificationError,
};

pub(crate) const SVIX_HEADERS: [&str; 3] = ["svix-id", "svix-timestamp", "svix-signature"];

/// The authenticated headers from PHP's `VerifyWebhookSignature`, attached to the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedWebhookHeaders {
    headers: WebhookHeaders,
}

impl VerifiedWebhookHeaders {
    /// Returns PHP's `svix-id`, which listeners can use to deduplicate deliveries.
    pub fn id(&self) -> &str {
        self.headers.id()
    }

    /// Returns PHP's `svix-timestamp` as supplied by the sender.
    pub fn timestamp(&self) -> &str {
        self.headers.timestamp()
    }

    /// Returns PHP's `svix-signature` header.
    pub fn signature(&self) -> &str {
        self.headers.signature()
    }

    /// Copies the headers in the format of PHP's `WebhookController::extractHeaders()`.
    pub fn as_map(&self) -> BTreeMap<String, String> {
        SVIX_HEADERS
            .into_iter()
            .zip([self.id(), self.timestamp(), self.signature()])
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }
}

/// Authenticates raw webhook bodies as PHP's `VerifyWebhookSignature` does.
///
/// A missing secret results in HTTP 403 by default. Accepting unsigned requests
/// requires explicitly enabling [`ResendConfig::allow_unverified_webhooks`].
///
/// ```
/// use laravel_rust_resend::VerifyWebhookSignature;
/// let middleware = VerifyWebhookSignature::new("whsec_c2VjcmV0")
///     .with_tolerance(60)
///     .with_max_body_bytes(64 * 1024);
/// ```
#[derive(Clone)]
pub struct VerifyWebhookSignature {
    secret: Option<Arc<str>>,
    allow_unverified: bool,
    tolerance: u64,
    max_body_bytes: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct WebhookGatePassed(usize);

impl WebhookGatePassed {
    pub(crate) fn body_limit(self) -> usize {
        self.0
    }
}

impl fmt::Debug for VerifyWebhookSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VerifyWebhookSignature")
            .field("secret", &"[REDACTED]")
            .field("allow_unverified", &self.allow_unverified)
            .field("tolerance", &self.tolerance)
            .field("max_body_bytes", &self.max_body_bytes)
            .finish()
    }
}

impl VerifyWebhookSignature {
    /// Creates the PHP middleware equivalent using a Svix signing secret.
    pub fn new(secret: impl Into<String>) -> Self {
        Self {
            secret: Some(secret.into().into()),
            allow_unverified: false,
            tolerance: DEFAULT_WEBHOOK_TOLERANCE_SECS,
            max_body_bytes: DEFAULT_MAX_WEBHOOK_BODY_BYTES,
        }
    }

    /// Sets PHP's `resend.webhook.tolerance`, in seconds.
    #[must_use]
    pub const fn with_tolerance(mut self, secs: u64) -> Self {
        self.tolerance = secs;
        self
    }

    /// Limits how many bytes the PHP middleware equivalent reads from a request.
    #[must_use]
    pub const fn with_max_body_bytes(mut self, bytes: usize) -> Self {
        self.max_body_bytes = bytes;
        self
    }

    /// Creates the middleware from the Rust equivalent of PHP's `config/resend.php`.
    pub fn from_config(config: &ResendConfig) -> Self {
        Self {
            secret: config.webhook_secret.as_deref().map(Arc::from),
            allow_unverified: config.allow_unverified_webhooks,
            tolerance: config.webhook_tolerance,
            max_body_bytes: config.max_webhook_body_bytes,
        }
    }

    /// Runs PHP-style verification with an explicit Unix clock and restores the request body.
    ///
    /// Returns the same HTTP status codes as this middleware on rejection.
    pub async fn verify_request_at(&self, request: Request, now_unix: i64) -> Result<Request, StatusCode> {
        self.authenticate(request, |payload, headers, secret| {
            WebhookSignature::verify_at(payload, headers, secret, self.tolerance, now_unix)
        })
        .await
    }

    async fn authenticate(
        &self,
        request: Request,
        verify: impl FnOnce(&[u8], &WebhookHeaders, &str) -> Result<(), WebhookVerificationError> + Send,
    ) -> Result<Request, StatusCode> {
        let mut request = request.into_http();
        for value in request.headers().get_all(CONTENT_TYPE) {
            let media_type = value
                .as_bytes()
                .split(|byte| *byte == b';')
                .next()
                .unwrap_or_default();
            if media_type
                .trim_ascii()
                .eq_ignore_ascii_case(b"application/x-www-form-urlencoded")
                || media_type
                    .trim_ascii()
                    .eq_ignore_ascii_case(b"multipart/form-data")
            {
                return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
            }
        }
        let forbidden = StatusCode::FORBIDDEN;
        let signing = match self.secret.as_deref() {
            Some(secret) => Some((secret, signing_headers(request.headers())?)),
            None if self.allow_unverified => None,
            None => return Err(forbidden),
        };
        let payload = read_body(std::mem::take(request.body_mut()), self.max_body_bytes).await?;
        if let Some((secret, headers)) = signing {
            verify(&payload, &headers, secret).map_err(|_| forbidden)?;
            request
                .extensions_mut()
                .insert(VerifiedWebhookHeaders { headers });
        }
        request
            .extensions_mut()
            .insert(WebhookGatePassed(self.max_body_bytes));
        *request.body_mut() = payload.into();
        Ok(Request::from_http(request))
    }
}

impl Middleware for VerifyWebhookSignature {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        match self
            .authenticate(request, |payload, headers, secret| {
                WebhookSignature::verify(payload, headers, secret, self.tolerance)
            })
            .await
        {
            Ok(request) => Ok(next.run(request).await),
            Err(status) => Ok(Response::new(status)),
        }
    }
}

fn signing_headers(headers: &HeaderMap) -> Result<WebhookHeaders, StatusCode> {
    let forbidden = StatusCode::FORBIDDEN;
    let mut pairs = Vec::new();
    for name in headers.keys().filter(|name| name.as_str().starts_with("svix-")) {
        let mut values = headers.get_all(name).iter();
        let value = values.next().ok_or(forbidden)?;
        if values.next().is_some() {
            return Err(forbidden);
        }
        if SVIX_HEADERS.contains(&name.as_str()) {
            pairs.push((name.as_str(), value.to_str().map_err(|_| forbidden)?));
        }
    }
    WebhookHeaders::from_pairs(pairs).map_err(|_| forbidden)
}

pub(crate) async fn read_body(mut body: Body, cap: usize) -> Result<Vec<u8>, StatusCode> {
    let mut payload = Vec::new();
    while let Some(frame) = body.frame().await {
        let data = frame
            .map_err(|error| {
                let mut source: Option<&(dyn Error + 'static)> = Some(&error);
                while let Some(error) = source {
                    if error.is::<LengthLimitError>() {
                        return StatusCode::PAYLOAD_TOO_LARGE;
                    }
                    source = error.source();
                }
                StatusCode::BAD_REQUEST
            })?
            .into_data()
            .map_err(|_| StatusCode::BAD_REQUEST)?;
        if data.len() > cap - payload.len() {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        payload.extend_from_slice(&data);
    }
    Ok(payload)
}
