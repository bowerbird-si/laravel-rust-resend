use std::fmt;

use serde_json::Value;

use crate::WebhookVerificationError;

/// An API failure corresponding to PHP's `Resend\Exceptions\ErrorException`.
#[derive(Clone, PartialEq, Eq, thiserror::Error)]
#[error("Resend API error ({status_code})")]
#[non_exhaustive]
pub struct ApiError {
    /// Resend's `code` or `statusCode`, falling back to the HTTP status.
    pub status_code: u16,
    /// Resend's `type` or `name`, including names introduced by newer API versions.
    pub error_type: String,
    /// Resend's `message`. The client redacts any echo of its credential.
    pub message: String,
}

impl fmt::Debug for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiError")
            .field("status_code", &self.status_code)
            .finish_non_exhaustive()
    }
}

/// A Resend client or webhook failure, including PHP's transporter exceptions.
#[derive(thiserror::Error)]
#[non_exhaustive]
pub enum ResendError {
    /// An API response recognized by PHP's `ErrorException`.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// A response that cannot be read as JSON, corresponding to PHP's `UnserializableResponse`.
    #[error("Could not decode Resend response (HTTP {status_code})")]
    UnserializableResponse {
        /// The HTTP response status.
        status_code: u16,
        /// The media type reported by the server.
        content_type: String,
        /// The parser diagnosis, with credentials redacted by the client.
        message: String,
    },
    /// A request or connection failure, corresponding to PHP's `TransporterException`.
    #[error("Resend HTTP transport failed")]
    Transport {
        /// The operation that failed.
        message: String,
    },
    /// A request rejected before sending, corresponding to PHP's `InvalidArgumentException`.
    #[error("{0}")]
    InvalidInput(String),
    /// A failure from PHP's `WebhookSignature::verify()`.
    #[error(transparent)]
    WebhookVerification(#[from] WebhookVerificationError),
}

impl fmt::Debug for ResendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Api(error) => f.debug_tuple("Api").field(error).finish(),
            Self::UnserializableResponse { status_code, .. } => f
                .debug_struct("UnserializableResponse")
                .field("status_code", status_code)
                .finish_non_exhaustive(),
            Self::Transport { .. } => f.debug_struct("Transport").finish_non_exhaustive(),
            Self::InvalidInput(message) => f.debug_tuple("InvalidInput").field(message).finish(),
            Self::WebhookVerification(error) => f.debug_tuple("WebhookVerification").field(error).finish(),
        }
    }
}

impl ResendError {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::InvalidInput(message.into())
    }

    pub(crate) fn transport(message: &str) -> Self {
        Self::Transport {
            message: message.to_owned(),
        }
    }
}

const RESEND_ERROR_NAMES: &[&str] = &[
    "application_error",
    "concurrent_idempotent_requests",
    "daily_quota_exceeded",
    "internal_server_error",
    "invalid_access",
    "invalid_api_key",
    "invalid_attachment",
    "invalid_from_address",
    "invalid_idempotency_key",
    "invalid_idempotent_request",
    "invalid_parameter",
    "invalid_region",
    "method_not_allowed",
    "missing_api_key",
    "missing_required_field",
    "monthly_quota_exceeded",
    "not_found",
    "rate_limit_exceeded",
    "restricted_api_key",
    "security_error",
    "validation_error",
];

/// Decodes a response as PHP's `HttpTransporter::request()` does.
///
/// ```
/// use laravel_rust_resend_core::parse_api_response;
/// let email = parse_api_response(200, "application/json", br#"{"id":"em_example"}"#)?;
/// assert_eq!(email["id"], "em_example");
/// # Ok::<(), laravel_rust_resend_core::ResendError>(())
/// ```
pub fn parse_api_response(status_code: u16, content_type: &str, body: &[u8]) -> Result<Value, ResendError> {
    parse_response(status_code, content_type, body, None, false)
}

pub(crate) fn redact(value: &str, key: Option<&str>) -> String {
    match key {
        Some(key) => value.replace(key, "[REDACTED]"),
        None => value.to_owned(),
    }
}

pub(crate) fn api_error(error: &Value, status_code: u16, key: Option<&str>, sensitive: bool) -> ApiError {
    let error_type = error
        .get("type")
        .filter(|value| !value.is_null())
        .or_else(|| error.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("application_error");
    if sensitive {
        let error_type = if RESEND_ERROR_NAMES.contains(&error_type) {
            error_type
        } else {
            "application_error"
        };
        return ApiError {
            status_code,
            error_type: redact(error_type, key),
            message: "Resend rejected the credential request".to_owned(),
        };
    }

    let message = error
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str());
    let message = match message {
        Some(message) => redact(message, key),
        None if !error.is_object() => redact(&error.to_string(), key),
        None => "Resend rejected the request".to_owned(),
    };
    ApiError {
        status_code,
        error_type: redact(error_type, key),
        message,
    }
}

pub(crate) fn parse_response(
    status_code: u16,
    content_type: &str,
    body: &[u8],
    key: Option<&str>,
    sensitive: bool,
) -> Result<Value, ResendError> {
    let decode_error = |message| ResendError::UnserializableResponse {
        status_code,
        content_type: if sensitive {
            String::new()
        } else {
            redact(content_type, key)
        },
        message,
    };
    if !content_type
        .split(';')
        .next()
        .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
    {
        let message = if sensitive {
            "Unexpected Content-Type".to_owned()
        } else {
            format!("Unexpected Content-Type '{}'", redact(content_type, key))
        };
        return Err(decode_error(message));
    }
    if body.iter().all(u8::is_ascii_whitespace) {
        return Err(decode_error("Empty response body".to_owned()));
    }
    let decoded: Value = serde_json::from_slice(body).map_err(|_| decode_error("Syntax error".to_owned()))?;
    if status_code >= 400 {
        let error = decoded.get("error").filter(|value| !value.is_null()).or_else(|| {
            let has_known_name = decoded
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| RESEND_ERROR_NAMES.contains(&name));
            let has_error_fields = decoded.get("name").and_then(Value::as_str).is_some()
                || decoded.get("type").and_then(Value::as_str).is_some()
                || decoded.get("message").and_then(Value::as_str).is_some();
            (has_known_name || has_error_fields).then_some(&decoded)
        });
        if let Some(error) = error {
            let code = error
                .get("code")
                .filter(|value| !value.is_null())
                .or_else(|| error.get("statusCode"))
                .and_then(|value| {
                    value
                        .as_u64()
                        .and_then(|code| u16::try_from(code).ok())
                        .or_else(|| value.as_str().and_then(|code| code.parse().ok()))
                });
            return Err(api_error(error, code.unwrap_or(status_code), key, sensitive).into());
        }
        return Err(api_error(&Value::Object(Default::default()), status_code, key, sensitive).into());
    }
    if !(200..300).contains(&status_code) {
        return Err(ApiError {
            status_code,
            error_type: "unexpected_http_status".to_owned(),
            message: "Resend returned an unexpected HTTP status".to_owned(),
        }
        .into());
    }
    if !decoded.is_object() && !decoded.is_array() {
        return Err(decode_error("Expected a JSON object or array".to_owned()));
    }
    Ok(decoded)
}
