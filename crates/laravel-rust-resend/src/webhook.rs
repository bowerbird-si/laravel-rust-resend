use laravel::axum::extract::Request as RawRequest;
use laravel::http::{Request, Response, StatusCode};
use serde_json::Value;

use crate::middleware::{SVIX_HEADERS, WebhookGatePassed, read_body};
use crate::{VerifiedWebhookHeaders, events};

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
    let Some(gate) = request.extension::<WebhookGatePassed>().copied() else {
        return Ok(Response::new(StatusCode::FORBIDDEN));
    };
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

    let body = match read_body(request.into_http().into_body(), gate.body_limit()).await {
        Ok(body) => body,
        Err(StatusCode::BAD_REQUEST) => {
            return Ok(Response::new((StatusCode::BAD_REQUEST, "Invalid payload")));
        }
        Err(status) => return Ok(Response::new(status)),
    };
    let Some(payload) = parse_webhook_payload(&body) else {
        return Ok(Response::new((StatusCode::BAD_REQUEST, "Invalid payload")));
    };

    let handled = events::dispatch(payload, headers).await?;
    Ok(Response::new(if handled { "Webhook handled" } else { "" }))
}

/// Parses a webhook JSON object with a string event type for dispatch.
#[doc(hidden)]
pub fn parse_webhook_payload(bytes: &[u8]) -> Option<Value> {
    let payload: Value = serde_json::from_slice(bytes).ok()?;
    payload.get("type")?.as_str()?;
    Some(payload)
}

pub(crate) async fn handle_raw_webhook(request: RawRequest) -> laravel::Result<Response> {
    handle_webhook(Request::from_http(request)).await
}
