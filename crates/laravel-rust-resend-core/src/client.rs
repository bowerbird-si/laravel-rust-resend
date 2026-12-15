use std::time::Duration;
use std::{fmt, io};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_encode, utf8_percent_encode};
use reqwest::{
    Method,
    header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue},
    multipart::Form,
};
use serde::Serialize;
use serde_json::{Value, json};
use subtle::ConstantTimeEq;
use url::Url;

use crate::ResendError;
use crate::error::{api_error, parse_response, redact};
use crate::models::{
    DEFAULT_MAX_ATTACHMENT_BYTES, ListOptions, SendEmailOptions, SensitiveResponse, validate_payload,
};

/// Maximum response body size by default for PHP's `Resend::client()` equivalent.
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024;
/// Maximum number of messages by default for PHP's `Batch::send()` equivalent.
pub const DEFAULT_MAX_BATCH_SIZE: usize = 100;
/// Maximum serialized request size by default for PHP's `Batch::send()` equivalent.
pub const DEFAULT_MAX_BATCH_BYTES: usize = 40 * 1024 * 1024;

/// Bearer credential for PHP's `Resend::client($apiKey)`.
#[derive(Clone)]
pub struct ApiKey(String);

impl ApiKey {
    /// Validates a bearer credential without including its value in any error.
    pub fn new(key: impl Into<String>) -> Result<Self, ResendError> {
        let key = key.into();
        if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(ResendError::invalid("Invalid Resend API key"));
        }
        Ok(Self(key))
    }

    fn expose_secret(&self) -> &str {
        &self.0
    }
}

impl PartialEq for ApiKey {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_bytes().ct_eq(other.0.as_bytes()).into()
    }
}

impl Eq for ApiKey {}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(\"[REDACTED]\")")
    }
}

impl fmt::Display for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// The API base URL from PHP's `Resend\ValueObjects\Transporter\BaseUri`.
#[derive(Clone, Eq, PartialEq)]
pub struct BaseUri(Url);

impl BaseUri {
    /// Parses a bare host or an HTTP(S) URL and ensures a trailing slash.
    ///
    /// ```
    /// let uri = laravel_rust_resend_core::BaseUri::new("api.resend.com")?;
    /// assert_eq!(uri.as_str(), "https://api.resend.com/");
    /// # Ok::<(), laravel_rust_resend_core::ResendError>(())
    /// ```
    pub fn new(input: &str) -> Result<Self, ResendError> {
        let https;
        let input = if input.contains("://") {
            input
        } else {
            // A bare host may carry a port. Reject scheme-like inputs such as
            // `mailto:42` and malformed HTTP URLs such as `https:/host`.
            let host_port = input.split(['/', '?', '#']).next().unwrap_or_default();
            if let Some((host, port)) = host_port.split_once(':')
                && !host_port.starts_with('[')
                && (!(host.contains('.') || host.eq_ignore_ascii_case("localhost"))
                    || port.is_empty()
                    || !port.bytes().all(|byte| byte.is_ascii_digit()))
            {
                return Err(ResendError::invalid("Invalid HTTP URL scheme or port"));
            }
            https = format!("https://{input}");
            &https
        };
        let mut url = network_url(input)?;
        if url.query().is_some() || url.fragment().is_some() {
            return Err(ResendError::invalid(
                "The Resend base URL cannot contain a query or fragment",
            ));
        }
        if !url.path().ends_with('/') {
            let path = format!("{}/", url.path());
            url.set_path(&path);
        }
        Ok(Self(url))
    }

    /// Returns PHP `BaseUri::toString()`'s normalized endpoint.
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Debug for BaseUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BaseUri").finish_non_exhaustive()
    }
}

pub(crate) fn network_url(input: &str) -> Result<Url, ResendError> {
    let invalid = || ResendError::invalid("Invalid HTTP URL or embedded credentials");
    let (scheme, rest) = input.split_once("://").ok_or_else(invalid)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || authority.is_empty()
        || authority.contains('@')
        || input.contains('\\')
        || input.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(invalid());
    }
    let url = Url::parse(input).map_err(|_| invalid())?;
    if url.host().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(invalid());
    }
    Ok(url)
}

/// Transport options for PHP's `Resend::client()` equivalent.
///
/// Configure an endpoint explicitly here, or use [`ResendClient::new`] to read `RESEND_BASE_URL`.
#[derive(Clone)]
#[non_exhaustive]
pub struct ClientConfig {
    api_key: ApiKey,
    base_uri: Option<BaseUri>,
    user_agent: String,
    connect_timeout: Duration,
    request_timeout: Duration,
    max_attachment_bytes: usize,
    max_response_bytes: usize,
    max_batch_size: usize,
    max_batch_bytes: usize,
}

impl ClientConfig {
    /// Supplies the API key used by PHP's `Resend::client()` with the default transport settings.
    pub fn new(api_key: ApiKey) -> Self {
        Self {
            api_key,
            base_uri: None,
            user_agent: concat!("laravel-rust-resend/", env!("CARGO_PKG_VERSION")).to_owned(),
            connect_timeout: Duration::from_secs(10),
            request_timeout: Duration::from_secs(30),
            max_attachment_bytes: DEFAULT_MAX_ATTACHMENT_BYTES,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            max_batch_size: DEFAULT_MAX_BATCH_SIZE,
            max_batch_bytes: DEFAULT_MAX_BATCH_BYTES,
        }
    }

    /// Overrides the endpoint used by PHP's `Resend::client()` equivalent.
    pub fn base_uri(mut self, base_uri: BaseUri) -> Self {
        self.base_uri = Some(base_uri);
        self
    }

    /// Overrides the User-Agent set by PHP's `Headers::withUserAgent()`.
    pub fn user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// Overrides the connection timeout for the PHP `HttpTransporter` equivalent.
    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// Overrides the full request timeout for the PHP `HttpTransporter` equivalent.
    pub fn request_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// Caps the decoded attachment bytes per message sent through PHP's `Email::send()` equivalent.
    pub fn max_attachment_bytes(mut self, bytes: usize) -> Self {
        self.max_attachment_bytes = bytes;
        self
    }

    /// Caps response body bytes read by the PHP `HttpTransporter` equivalent.
    pub fn max_response_bytes(mut self, bytes: usize) -> Self {
        self.max_response_bytes = bytes;
        self
    }

    /// Caps the number of messages accepted by the PHP `Batch::send()` equivalent.
    pub fn max_batch_size(mut self, count: usize) -> Self {
        self.max_batch_size = count;
        self
    }

    /// Caps serialized JSON bytes for the PHP `Batch::send()` equivalent.
    pub fn max_batch_bytes(mut self, bytes: usize) -> Self {
        self.max_batch_bytes = bytes;
        self
    }
}

impl fmt::Debug for ClientConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientConfig")
            .field("api_key", &self.api_key)
            .field("connect_timeout", &self.connect_timeout)
            .field("request_timeout", &self.request_timeout)
            .field("max_attachment_bytes", &self.max_attachment_bytes)
            .finish_non_exhaustive()
    }
}

/// Async service client corresponding to PHP's `Resend::client()`.
#[derive(Clone)]
pub struct ResendClient {
    http: reqwest::Client,
    config: ClientConfig,
    base_uri: BaseUri,
}

impl fmt::Debug for ResendClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResendClient")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl ResendClient {
    /// Builds a PHP `Resend::client()` equivalent using the optional `RESEND_BASE_URL` override.
    pub fn new(api_key: ApiKey) -> Result<Self, ResendError> {
        let mut config = ClientConfig::new(api_key);
        match std::env::var("RESEND_BASE_URL") {
            Ok(base) if !base.is_empty() => config = config.base_uri(BaseUri::new(&base)?),
            Ok(_) | Err(std::env::VarError::NotPresent) => {}
            Err(std::env::VarError::NotUnicode(_)) => {
                return Err(ResendError::invalid("RESEND_BASE_URL is invalid"));
            }
        }
        Self::with_config(config)
    }

    /// Builds a configured client with redirects disabled and without reading environment variables.
    pub fn with_config(config: ClientConfig) -> Result<Self, ResendError> {
        let base_uri = match &config.base_uri {
            Some(base_uri) => base_uri.clone(),
            None => BaseUri::new("https://api.resend.com")?,
        };
        let mut authorization = HeaderValue::from_str(&format!("Bearer {}", config.api_key.expose_secret()))
            .map_err(|_| ResendError::invalid("Invalid Resend API key"))?;
        authorization.set_sensitive(true);
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(AUTHORIZATION, authorization);
        let http = reqwest::Client::builder()
            .default_headers(headers)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(config.connect_timeout)
            .timeout(config.request_timeout)
            .user_agent(http_header(&config.user_agent)?)
            .build()
            .map_err(|_| ResendError::transport("Could not build HTTP client"))?;
        Ok(Self {
            http,
            config,
            base_uri,
        })
    }

    /// Builds the PHP `Resend::client()` equivalent from `RESEND_API_KEY` and optional `RESEND_BASE_URL`.
    pub fn from_env() -> Result<Self, ResendError> {
        let key = std::env::var("RESEND_API_KEY")
            .map_err(|_| ResendError::invalid("RESEND_API_KEY is missing or invalid"))?;
        Self::new(ApiKey::new(key)?)
    }

    /// Returns the effective endpoint for the PHP `Resend::client()` equivalent.
    pub fn base_uri(&self) -> &BaseUri {
        &self.base_uri
    }

    fn request(&self, method: Method, path: &str) -> Result<reqwest::RequestBuilder, ResendError> {
        let url = self
            .base_uri
            .0
            .join(path)
            .map_err(|_| ResendError::invalid("Invalid Resend resource URL"))?;
        Ok(self.http.request(method, url))
    }

    async fn execute(&self, request: reqwest::RequestBuilder, sensitive: bool) -> Result<Value, ResendError> {
        let mut response = request.send().await.map_err(|error| {
            let message = if error.is_timeout() {
                "Request timed out"
            } else {
                "Request failed"
            };
            ResendError::transport(message)
        })?;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let key = Some(self.config.api_key.expose_secret());
        let oversized = || ResendError::UnserializableResponse {
            status_code: status,
            content_type: if sensitive {
                String::new()
            } else {
                redact(&content_type, key)
            },
            message: "Resend response exceeded maximum allowed size".to_owned(),
        };
        let limit = self.config.max_response_bytes;
        if response.content_length().is_some_and(|len| len > limit as u64) {
            return Err(oversized());
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| ResendError::transport("Could not read response body"))?
        {
            if chunk.len() > limit - body.len() {
                return Err(oversized());
            }
            body.extend_from_slice(&chunk);
        }
        parse_response(status, &content_type, &body, key, sensitive)
    }

    /// Rejects an error status reported in a successful HTTP mail response.
    #[doc(hidden)]
    pub fn check_mail_response(&self, response: &Value) -> Result<(), ResendError> {
        for field in ["statusCode", "code"] {
            if let Some(code) = response.get(field) {
                let numeric = code
                    .as_f64()
                    .or_else(|| code.as_str().and_then(|value| value.parse::<f64>().ok()));
                if let Some(num) = numeric
                    && num >= 400.0
                {
                    let status = code
                        .as_u64()
                        .or_else(|| code.as_str().and_then(|value| value.parse::<u64>().ok()))
                        .and_then(|value| u16::try_from(value).ok())
                        .unwrap_or(500);
                    return Err(api_error(
                        response,
                        status,
                        Some(self.config.api_key.expose_secret()),
                        false,
                    )
                    .into());
                }
            }
        }
        Ok(())
    }

    pub(crate) async fn read(&self, method: Method, path: &str) -> Result<Value, ResendError> {
        self.execute(self.request(method, path)?, false).await
    }

    pub(crate) async fn read_sensitive(&self, path: &str) -> Result<SensitiveResponse, ResendError> {
        self.execute(self.request(Method::GET, path)?, true)
            .await
            .map(SensitiveResponse::new)
    }

    pub(crate) async fn list(
        &self,
        path: &str,
        options: &ListOptions,
        extra: &[&str],
    ) -> Result<Value, ResendError> {
        self.query(path, options.filtered(extra)?).await
    }

    pub(crate) async fn query(&self, path: &str, query: Vec<(&str, String)>) -> Result<Value, ResendError> {
        if query.is_empty() {
            return self.read(Method::GET, path).await;
        }
        let query = query
            .iter()
            .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
            .collect::<Vec<_>>()
            .join("&");
        self.read(Method::GET, &format!("{path}?{query}")).await
    }

    pub(crate) async fn write(
        &self,
        method: Method,
        path: &str,
        data: &impl Serialize,
        options: Option<&SendEmailOptions>,
    ) -> Result<Value, ResendError> {
        let request = self.json_request(method, path, data, options)?;
        self.execute(request, false).await
    }

    pub(crate) async fn issue_credential(
        &self,
        path: &str,
        data: &impl Serialize,
    ) -> Result<SensitiveResponse, ResendError> {
        let request = self.json_request(Method::POST, path, data, None)?;
        self.execute(request, true).await.map(SensitiveResponse::new)
    }

    pub(crate) async fn empty_post(&self, path: &str) -> Result<Value, ResendError> {
        self.write(Method::POST, path, &json!({}), None).await
    }

    pub(crate) async fn batch_send(
        &self,
        emails: &[crate::SendEmailRequest],
        options: &crate::BatchOptions,
    ) -> Result<Value, ResendError> {
        if emails.len() > self.config.max_batch_size {
            return Err(ResendError::invalid(
                "Resend batch exceeds the maximum message count",
            ));
        }
        // Preserve the empty PHP array's wire representation as a JSON object.
        let body = if emails.is_empty() {
            encode_batch(&json!({}), self.config.max_batch_bytes)?
        } else {
            // Count the exact encoded size without allocating the complete JSON body or tree.
            check_batch_size(&emails, self.config.max_batch_bytes)?;
            for email in emails {
                let value = request_value(email)?;
                validate_payload(&value, self.config.max_attachment_bytes)?;
            }
            encode_batch(&emails, self.config.max_batch_bytes)?
        };
        let request = with_send_options(self.request(Method::POST, "emails/batch")?, Some(&options.send))?
            .header(CONTENT_TYPE, "application/json")
            .header("x-batch-validation", options.validation.as_str())
            .body(body);
        self.execute(request, false).await
    }

    fn json_request(
        &self,
        method: Method,
        path: &str,
        data: &impl Serialize,
        options: Option<&SendEmailOptions>,
    ) -> Result<reqwest::RequestBuilder, ResendError> {
        let mut value = request_value(data)?;
        validate_payload(&value, self.config.max_attachment_bytes)?;
        // PHP Payload::toRequest serializes an empty PHP array as a JSON object.
        if value.as_array().is_some_and(Vec::is_empty) {
            value = json!({});
        }
        Ok(with_send_options(self.request(method, path)?, options)?.json(&value))
    }

    pub(crate) async fn upload(&self, path: &str, form: Form) -> Result<Value, ResendError> {
        self.execute(self.request(Method::POST, path)?.multipart(form), false)
            .await
    }
}

fn request_value(data: &impl Serialize) -> Result<Value, ResendError> {
    serde_json::to_value(data).map_err(|_| ResendError::invalid("Invalid JSON request parameters"))
}

fn with_send_options(
    mut request: reqwest::RequestBuilder,
    options: Option<&SendEmailOptions>,
) -> Result<reqwest::RequestBuilder, ResendError> {
    if let Some(key) = options.and_then(|options| options.idempotency_key.as_deref()) {
        let mut value = http_header(key)?;
        value.set_sensitive(true);
        request = request.header("Idempotency-Key", value);
    }
    Ok(request)
}

struct BatchSizeCounter(usize);

impl io::Write for BatchSizeCounter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(bytes.len())
            .ok_or(io::ErrorKind::FileTooLarge)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn batch_too_large() -> ResendError {
    ResendError::invalid("Resend batch exceeds the maximum encoded size")
}

fn check_batch_size(data: &impl Serialize, limit: usize) -> Result<(), ResendError> {
    serde_json::to_writer(BatchSizeCounter(limit), data).map_err(|error| {
        if error.io_error_kind() == Some(io::ErrorKind::FileTooLarge) {
            batch_too_large()
        } else {
            ResendError::invalid("Invalid JSON request parameters")
        }
    })
}

fn encode_batch(data: &impl Serialize, limit: usize) -> Result<Vec<u8>, ResendError> {
    let encoded =
        serde_json::to_vec(data).map_err(|_| ResendError::invalid("Invalid JSON request parameters"))?;
    if encoded.len() > limit {
        return Err(batch_too_large());
    }
    Ok(encoded)
}

fn form_encode(input: &str) -> String {
    const FORM: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_');
    utf8_percent_encode(input, FORM).to_string().replace("%20", "+")
}

pub(crate) fn http_header(input: &str) -> Result<HeaderValue, ResendError> {
    header_text(input, false)?;
    HeaderValue::from_str(input).map_err(|_| ResendError::invalid("Invalid HTTP header value"))
}

pub(crate) fn header_text(input: &str, allow_tab: bool) -> Result<(), ResendError> {
    if input
        .chars()
        .any(|ch| ch.is_control() && !(ch == '\t' && allow_tab))
    {
        return Err(ResendError::invalid("Control character in header value"));
    }
    Ok(())
}

pub(crate) fn id_segment(id: &str, resource: &str, encode_at: bool) -> Result<String, ResendError> {
    const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    const WITH_AT: &AsciiSet = &UNRESERVED.remove(b'@');
    if id.trim().is_empty() {
        return Err(ResendError::invalid(format!(
            "The {resource} ID must be a non-empty string."
        )));
    }
    let decoded = percent_encoding::percent_decode_str(id).collect::<Vec<_>>();
    if id.chars().any(char::is_control)
        || id == "."
        || id.contains("..")
        || decoded
            .iter()
            .any(|byte| byte.is_ascii_control() || matches!(byte, b'/' | b'\\'))
        || decoded == b"."
        || decoded.windows(2).any(|pair| pair == b"..")
    {
        return Err(ResendError::invalid("Invalid characters in resource ID"));
    }
    Ok(percent_encode(id.as_bytes(), if encode_at { UNRESERVED } else { WITH_AT }).to_string())
}
