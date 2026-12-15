use std::fmt;
use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_encode, utf8_percent_encode};
use reqwest::{
    Method,
    header::{AUTHORIZATION, HeaderValue},
    multipart::Form,
};
use serde::Serialize;
use serde_json::{Value, json};
use subtle::ConstantTimeEq;
use url::Url;

use crate::ResendError;
use crate::error::parse_response;
use crate::models::{DEFAULT_MAX_ATTACHMENT_BYTES, ListOptions, SendEmailOptions, validate_payload};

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

/// Transport options for PHP's `Resend\Factory` and `HttpTransporter`.
#[derive(Clone)]
#[non_exhaustive]
pub struct ClientConfig {
    api_key: ApiKey,
    base_uri: Option<BaseUri>,
    user_agent: String,
    connect_timeout: Duration,
    request_timeout: Duration,
    max_attachment_bytes: usize,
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
        }
    }

    /// Overrides the endpoint, like PHP's `Factory::withBaseUri()`.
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
    /// Builds a PHP `Resend::client()` equivalent with the default transport settings.
    pub fn new(api_key: ApiKey) -> Result<Self, ResendError> {
        Self::with_config(ClientConfig::new(api_key))
    }

    /// Builds a configured client with redirects disabled.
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
        use std::env::{VarError, var};

        let key = var("RESEND_API_KEY")
            .map_err(|_| ResendError::invalid("RESEND_API_KEY is missing or invalid"))?;
        let mut config = ClientConfig::new(ApiKey::new(key)?);
        match var("RESEND_BASE_URL") {
            Ok(base) => config = config.base_uri(BaseUri::new(&base)?),
            Err(VarError::NotPresent) => {}
            Err(VarError::NotUnicode(_)) => return Err(ResendError::invalid("RESEND_BASE_URL is invalid")),
        }
        Self::with_config(config)
    }

    fn request(&self, method: Method, path: &str) -> Result<reqwest::RequestBuilder, ResendError> {
        let url = self
            .base_uri
            .0
            .join(path)
            .map_err(|_| ResendError::invalid("Invalid Resend resource URL"))?;
        Ok(self.http.request(method, url))
    }

    async fn execute(&self, request: reqwest::RequestBuilder) -> Result<Value, ResendError> {
        let response = request.send().await.map_err(|error| {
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
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let body = response
            .bytes()
            .await
            .map_err(|_| ResendError::transport("Could not read response body"))?;
        parse_response(
            status,
            &content_type,
            &body,
            Some(self.config.api_key.expose_secret()),
        )
    }

    pub(crate) async fn read(&self, method: Method, path: &str) -> Result<Value, ResendError> {
        self.execute(self.request(method, path)?).await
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
        self.execute(request).await
    }

    pub(crate) async fn empty_post(&self, path: &str) -> Result<Value, ResendError> {
        self.write(Method::POST, path, &json!({}), None).await
    }

    pub(crate) async fn batch_send(
        &self,
        emails: &[crate::SendEmailRequest],
        options: &crate::BatchOptions,
    ) -> Result<Value, ResendError> {
        let request = self.json_request(Method::POST, "emails/batch", &emails, Some(&options.send))?;
        self.execute(request.header("x-batch-validation", options.validation.as_str()))
            .await
    }

    fn json_request(
        &self,
        method: Method,
        path: &str,
        data: &impl Serialize,
        options: Option<&SendEmailOptions>,
    ) -> Result<reqwest::RequestBuilder, ResendError> {
        let mut value = serde_json::to_value(data)
            .map_err(|_| ResendError::invalid("Invalid JSON request parameters"))?;
        validate_payload(&value, self.config.max_attachment_bytes)?;
        // PHP Payload::toRequest serializes an empty PHP array as a JSON object.
        if value.as_array().is_some_and(Vec::is_empty) {
            value = json!({});
        }
        let mut request = self.request(method, path)?;
        if let Some(key) = options.and_then(|options| options.idempotency_key.as_deref()) {
            let mut value = http_header(key)?;
            value.set_sensitive(true);
            request = request.header("Idempotency-Key", value);
        }
        Ok(request.json(&value))
    }

    pub(crate) async fn upload(&self, path: &str, form: Form) -> Result<Value, ResendError> {
        self.execute(self.request(Method::POST, path)?.multipart(form))
            .await
    }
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
