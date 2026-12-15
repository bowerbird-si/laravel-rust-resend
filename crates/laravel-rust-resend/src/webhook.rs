use laravel::axum::extract::Request as RawRequest;
use laravel::context::Context;
use laravel::http::{Request, Response, StatusCode};
use serde_json::Value;

use crate::middleware::{SVIX_HEADERS, WebhookBodyLimit, read_body};
use crate::{DEFAULT_MAX_WEBHOOK_BODY_BYTES, ResendConfig, VerifiedWebhookHeaders, events};

/// Dispatches typed events like PHP's `WebhookController::handleWebhook()`.
///
/// Mount this handler behind [`crate::VerifyWebhookSignature`] to authenticate
/// incoming deliveries. [`crate::register_webhook_routes`] installs both together.
///
/// ```
/// # use laravel::{http::Request, routing::Router};
/// use laravel_rust_resend::{VerifyWebhookSignature, handle_webhook};
/// fn routes(router: &mut Router, secret: String) {
///     router.post("/incoming/resend", |raw| handle_webhook(Request::from_http(raw)))
///         .middleware(VerifyWebhookSignature::new(secret));
/// }
/// ```
pub async fn handle_webhook(request: Request) -> laravel::Result<Response> {
    let cap = request
        .extension::<WebhookBodyLimit>()
        .map(|limit| limit.0)
        .unwrap_or_else(|| {
            Context::current()
                .and_then(|_| {
                    laravel::config()
                        .get::<ResendConfig>()
                        .map(|config| config.max_webhook_body_bytes)
                })
                .unwrap_or(DEFAULT_MAX_WEBHOOK_BODY_BYTES)
        });
    let headers = request
        .extension::<VerifiedWebhookHeaders>()
        .map(VerifiedWebhookHeaders::as_map)
        .unwrap_or_else(|| {
            SVIX_HEADERS
                .into_iter()
                .filter_map(|name| {
                    request
                        .header(name)
                        .filter(|value| !value.is_empty() && *value != "0")
                        .map(|value| (name.to_owned(), value.to_owned()))
                })
                .collect()
        });

    let body = match read_body(request.into_http().into_body(), cap).await {
        Ok(body) => body,
        Err(StatusCode::BAD_REQUEST) => {
            return Ok(Response::new((StatusCode::BAD_REQUEST, "Invalid payload")));
        }
        Err(status) => return Ok(Response::new(status)),
    };
    let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
        return Ok(Response::new((StatusCode::BAD_REQUEST, "Invalid payload")));
    };
    if payload.get("type").and_then(Value::as_str).is_none() {
        return Ok(Response::new((StatusCode::BAD_REQUEST, "Invalid payload")));
    }

    let handled = events::dispatch(payload, headers).await?;
    Ok(Response::new(if handled { "Webhook handled" } else { "" }))
}

pub(crate) async fn handle_raw_webhook(request: RawRequest) -> laravel::Result<Response> {
    handle_webhook(Request::from_http(request)).await
}
