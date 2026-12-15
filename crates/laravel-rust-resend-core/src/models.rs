use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    ResendError,
    client::{header_text, network_url},
};

/// The default decoded attachment budget for one PHP `Email::send()` message.
pub const DEFAULT_MAX_ATTACHMENT_BYTES: usize = 40 * 1024 * 1024;

/// JSON returned by PHP's API key creation, webhook creation, or signing secret rotation equivalents.
#[derive(Clone)]
#[non_exhaustive]
pub struct SensitiveResponse(Value);

impl SensitiveResponse {
    pub(crate) fn new(value: Value) -> Self {
        Self(value)
    }

    /// Returns the ID of the API key or webhook when present.
    pub fn id(&self) -> Option<&str> {
        self.0.get("id").and_then(Value::as_str)
    }

    /// Exposes the newly issued API key token when present.
    pub fn token(&self) -> Option<&str> {
        self.0.get("token").and_then(Value::as_str)
    }

    /// Exposes the newly issued webhook signing secret when present.
    pub fn signing_secret(&self) -> Option<&str> {
        self.0.get("signing_secret").and_then(Value::as_str)
    }

    /// Borrows the full response, including credentials.
    pub fn expose_value(&self) -> &Value {
        &self.0
    }

    /// Consumes the wrapper and returns the full response, including credentials.
    pub fn into_value(self) -> Value {
        self.0
    }
}

impl std::fmt::Debug for SensitiveResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SensitiveResponse([REDACTED])")
    }
}

impl std::fmt::Display for SensitiveResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// A single address or a list, as accepted by PHP's `Email::send()`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum Recipients {
    /// An address supplied as a JSON string.
    One(String),
    /// Addresses supplied as a JSON array.
    Many(Vec<String>),
}

impl From<String> for Recipients {
    fn from(value: String) -> Self {
        Self::One(value)
    }
}

impl From<&str> for Recipients {
    fn from(value: &str) -> Self {
        Self::One(value.to_owned())
    }
}

impl From<Vec<String>> for Recipients {
    fn from(value: Vec<String>) -> Self {
        Self::Many(value)
    }
}

/// A name and value from PHP's `Email::send()` `tags` array.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Tag {
    name: String,
    value: String,
}

impl Tag {
    /// Builds a tag, for example `Tag::new("category", "receipts")`.
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }
}

/// An attachment from PHP's `Email::send()` `attachments` array.
#[derive(Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EmailAttachment {
    filename: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    content_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    content_id: Option<String>,
}

impl EmailAttachment {
    /// Creates an attachment with PHP's base64 `content` field and the default byte limit.
    pub fn from_bytes(
        filename: impl Into<String>,
        bytes: &[u8],
        content_type: impl Into<String>,
    ) -> Result<Self, ResendError> {
        Self::from_bytes_with_limit(filename, bytes, content_type, DEFAULT_MAX_ATTACHMENT_BYTES)
    }

    /// Creates an attachment with PHP's base64 `content` field and an explicit byte limit.
    pub fn from_bytes_with_limit(
        filename: impl Into<String>,
        bytes: &[u8],
        content_type: impl Into<String>,
        max_bytes: usize,
    ) -> Result<Self, ResendError> {
        enforce_limit(bytes.len(), max_bytes)?;
        Self::inline(filename.into(), STANDARD.encode(bytes), content_type.into())
    }

    /// Validates PHP's base64 `content` field using the default byte limit.
    pub fn from_base64(
        filename: impl Into<String>,
        content: impl Into<String>,
        content_type: impl Into<String>,
    ) -> Result<Self, ResendError> {
        Self::from_base64_with_limit(filename, content, content_type, DEFAULT_MAX_ATTACHMENT_BYTES)
    }

    /// Validates PHP's base64 `content` field using an explicit byte limit.
    pub fn from_base64_with_limit(
        filename: impl Into<String>,
        content: impl Into<String>,
        content_type: impl Into<String>,
        max_bytes: usize,
    ) -> Result<Self, ResendError> {
        let content = content.into();
        base64_size(&content, max_bytes)?;
        Self::inline(filename.into(), content, content_type.into())
    }

    /// Creates a raw `text/calendar` attachment as PHP's `ResendTransportFactory` does.
    pub fn from_text_calendar(
        filename: impl Into<String>,
        body: impl Into<String>,
    ) -> Result<Self, ResendError> {
        Self::from_text_calendar_with_limit(filename, body, DEFAULT_MAX_ATTACHMENT_BYTES)
    }

    /// Creates a PHP-style raw `text/calendar` attachment with an explicit byte limit.
    pub fn from_text_calendar_with_limit(
        filename: impl Into<String>,
        body: impl Into<String>,
        max_bytes: usize,
    ) -> Result<Self, ResendError> {
        let body = body.into();
        enforce_limit(body.len(), max_bytes)?;
        Self::inline(filename.into(), body, "text/calendar".to_owned())
    }

    fn inline(filename: String, content: String, content_type: String) -> Result<Self, ResendError> {
        header_text(&filename, false)?;
        header_text(&content_type, false)?;
        Ok(Self {
            filename,
            content: Some(content),
            path: None,
            content_type: Some(content_type),
            content_id: None,
        })
    }

    /// Sets PHP's remote attachment `path` field to a credential-free HTTPS URL.
    pub fn from_url(
        filename: impl Into<String>,
        https_url: impl Into<String>,
        content_type: impl Into<String>,
    ) -> Result<Self, ResendError> {
        let filename = filename.into();
        let content_type = content_type.into();
        let path = https_url.into();
        check_attachment_url(&path)?;
        header_text(&filename, false)?;
        header_text(&content_type, false)?;
        Ok(Self {
            filename,
            content: None,
            path: Some(path),
            content_type: Some(content_type),
            content_id: None,
        })
    }

    /// Sets PHP's inline attachment `content_id`.
    pub fn content_id(mut self, id: impl Into<String>) -> Result<Self, ResendError> {
        let id = id.into();
        header_text(&id, false)?;
        self.content_id = Some(id);
        Ok(self)
    }
}

fn enforce_limit(bytes: usize, limit: usize) -> Result<(), ResendError> {
    if bytes > limit {
        return Err(ResendError::invalid(
            "Attachment payload exceeds the decoded byte limit",
        ));
    }
    Ok(())
}

fn base64_size(content: &str, limit: usize) -> Result<usize, ResendError> {
    // At most two bytes of a complete quartet can be padding.
    enforce_limit((content.len() / 4 * 3).saturating_sub(2), limit)?;
    let bytes = STANDARD
        .decode(content)
        .map_err(|_| ResendError::invalid("Attachment content must use strict standard base64"))?
        .len();
    enforce_limit(bytes, limit)?;
    Ok(bytes)
}

fn check_attachment_url(url: &str) -> Result<(), ResendError> {
    if network_url(url)?.scheme() != "https" {
        return Err(ResendError::invalid("Attachment URL must use HTTPS"));
    }
    Ok(())
}

pub(crate) fn validate_payload(value: &Value, max_attachment_bytes: usize) -> Result<(), ResendError> {
    match value {
        Value::Array(values) => {
            for value in values {
                validate_payload(value, max_attachment_bytes)?;
            }
        }
        Value::Object(object) => {
            for name in ["from", "to", "cc", "bcc", "reply_to", "subject"] {
                if let Some(value) = object.get(name) {
                    if let Some(addresses) = value.as_array() {
                        for value in addresses {
                            validate_text_value(value, false)?;
                        }
                    } else {
                        validate_text_value(value, false)?;
                    }
                }
            }
            if let Some(headers) = object.get("headers").filter(|value| !value.is_null()) {
                let headers = headers
                    .as_object()
                    .ok_or_else(|| ResendError::invalid("Expected a headers object"))?;
                for (name, value) in headers {
                    reqwest::header::HeaderName::from_bytes(name.as_bytes())
                        .map_err(|_| ResendError::invalid("Invalid email header name"))?;
                    validate_text_value(value, true)?;
                }
            }
            if let Some(attachments) = object.get("attachments").filter(|value| !value.is_null()) {
                let attachments = attachments
                    .as_array()
                    .ok_or_else(|| ResendError::invalid("Expected an attachments array"))?;
                let mut remaining = max_attachment_bytes;
                for attachment in attachments {
                    remaining -= attachment_size(attachment, remaining)?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_text_value(value: &Value, allow_tab: bool) -> Result<(), ResendError> {
    let value = value
        .as_str()
        .ok_or_else(|| ResendError::invalid("Expected a string header value"))?;
    header_text(value, allow_tab)
}

fn attachment_size(value: &Value, limit: usize) -> Result<usize, ResendError> {
    let invalid = || ResendError::invalid("Invalid attachment fields");
    let attachment = value.as_object().ok_or_else(invalid)?;
    for name in ["filename", "content_type", "content_id"] {
        if let Some(value) = attachment.get(name) {
            validate_text_value(value, false)?;
        }
    }
    match (attachment.get("content"), attachment.get("path")) {
        (Some(Value::String(content)), None) => {
            if attachment.get("content_type").and_then(Value::as_str) == Some("text/calendar") {
                enforce_limit(content.len(), limit)?;
                Ok(content.len())
            } else {
                base64_size(content, limit)
            }
        }
        (None, Some(Value::String(path))) => {
            check_attachment_url(path)?;
            Ok(0)
        }
        _ => Err(invalid()),
    }
}

/// Write options accepted by PHP's `Payload::create()` and `Email::send()`.
#[derive(Clone, Default, Deserialize)]
#[non_exhaustive]
pub struct SendEmailOptions {
    /// The request's `Idempotency-Key` value.
    pub(crate) idempotency_key: Option<String>,
}

impl SendEmailOptions {
    /// Sets PHP `Payload::create()`'s `idempotency_key` option.
    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }
}

/// The `batch_validation` option of PHP's `Batch::send()`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum BatchValidation {
    /// Rejects the whole batch when any entry is invalid.
    #[default]
    Strict,
    /// Lets Resend process valid entries when some entries are invalid.
    Permissive,
}

impl BatchValidation {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Strict => "strict",
            Self::Permissive => "permissive",
        }
    }
}

/// Options for PHP's `Batch::send()` or `Batch::create()`.
#[derive(Clone, Default, Deserialize)]
#[non_exhaustive]
pub struct BatchOptions {
    #[serde(flatten)]
    pub(crate) send: SendEmailOptions,
    #[serde(default, rename = "batch_validation")]
    pub(crate) validation: BatchValidation,
}

impl BatchOptions {
    /// Sets PHP `Batch::send()`'s `idempotency_key` option.
    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.send = self.send.idempotency_key(key);
        self
    }

    /// Sets PHP `Batch::send()`'s `batch_validation` option, which defaults to strict.
    pub fn validation(mut self, mode: BatchValidation) -> Self {
        self.validation = mode;
        self
    }
}

/// Ordered list filters, corresponding to PHP's `Payload::list()` options.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(transparent)]
#[non_exhaustive]
pub struct ListOptions(Map<String, Value>);

impl ListOptions {
    /// Sets PHP `Payload::list()`'s maximum page size.
    pub fn limit(self, limit: u32) -> Self {
        self.filter("limit", limit)
    }

    /// Sets the cursor for the next page, like PHP `Payload::list()`'s `after`.
    pub fn after(self, cursor: impl Into<String>) -> Self {
        self.filter("after", cursor.into())
    }

    /// Sets the cursor for the previous page, like PHP `Payload::list()`'s `before`.
    pub fn before(self, cursor: impl Into<String>) -> Self {
        self.filter("before", cursor.into())
    }

    /// Sets PHP `Payload::list()`'s `status` filter.
    pub fn status(self, status: impl Into<String>) -> Self {
        self.filter("status", status.into())
    }

    /// Sets PHP `Payload::list()`'s `origin` filter.
    pub fn origin(self, origin: impl Into<String>) -> Self {
        self.filter("origin", origin.into())
    }

    /// Sets a service-specific PHP list filter, for example `filter("read", false)`.
    /// The service only forwards keys it supports.
    pub fn filter(mut self, name: impl Into<String>, value: impl Into<Value>) -> Self {
        self.0.insert(name.into(), value.into());
        self
    }

    /// Routes PHP `Contact::list()` to contacts in the given segment.
    pub fn segment_id(self, id: impl Into<String>) -> Self {
        self.filter("segment_id", id.into())
    }

    pub(crate) fn segment(&self) -> Result<Option<&str>, ResendError> {
        self.0
            .get("segment_id")
            .filter(|value| !value.is_null())
            .map(|value| {
                value
                    .as_str()
                    .ok_or_else(|| ResendError::invalid("Expected a segment ID string"))
            })
            .transpose()
    }

    pub(crate) fn filtered(&self, extra: &[&str]) -> Result<Vec<(&str, String)>, ResendError> {
        let common = ["limit", "after", "before", "status", "origin"];
        let mut query = Vec::new();
        for (key, value) in &self.0 {
            if value.is_null() || !(common.contains(&key.as_str()) || extra.contains(&key.as_str())) {
                continue;
            }
            let value = match value {
                Value::Array(values) => values
                    .iter()
                    .map(query_scalar)
                    .collect::<Result<Vec<_>, _>>()?
                    .join(","),
                value => query_scalar(value)?,
            };
            query.push((key.as_str(), value));
        }
        Ok(query)
    }
}

fn query_scalar(value: &Value) -> Result<String, ResendError> {
    match value {
        Value::String(value) => Ok(value.clone()),
        Value::Bool(_) | Value::Number(_) => Ok(value.to_string()),
        _ => Err(ResendError::invalid("Expected a scalar query value")),
    }
}

/// Filters from PHP's `Email::metrics()`.
#[derive(Clone, Debug, Default, Deserialize)]
#[non_exhaustive]
pub struct MetricsOptions {
    start_date: Option<String>,
    end_date: Option<String>,
    timezone: Option<String>,
    granularity: Option<String>,
    #[serde(default)]
    metrics: Vec<String>,
    #[serde(default)]
    dimensions: Vec<String>,
    #[serde(default)]
    domain_id: Vec<String>,
    #[serde(default)]
    email_id: Vec<String>,
    #[serde(default)]
    broadcast_id: Vec<String>,
}

macro_rules! setters {
    ($php:literal; $($field:ident : $kind:ty),* $(,)?) => {
        $(
            #[doc = concat!("Sets the `", stringify!($field), "` parameter of PHP's `", $php, "`.")]
            pub fn $field(mut self, value: impl Into<$kind>) -> Self {
                self.$field = Some(value.into());
                self
            }
        )*
    };
}

macro_rules! metric_lists {
    ($($field:ident),* $(,)?) => {
        $(
            #[doc = concat!("Sets PHP `Email::metrics()`'s `", stringify!($field), "` filter.")]
            pub fn $field(mut self, values: impl IntoIterator<Item = impl Into<String>>) -> Self {
                self.$field = values.into_iter().map(Into::into).collect();
                self
            }
        )*
    };
}

impl MetricsOptions {
    setters!("Email::metrics()"; start_date: String, end_date: String, timezone: String, granularity: String);
    metric_lists!(metrics, dimensions, domain_id, email_id, broadcast_id);

    pub(crate) fn query(&self) -> Result<Vec<(&'static str, String)>, ResendError> {
        let email = !self.email_id.is_empty() || self.dimensions.iter().any(|name| name == "email");
        let broadcast =
            !self.broadcast_id.is_empty() || self.dimensions.iter().any(|name| name == "broadcast");
        if email && broadcast {
            return Err(ResendError::invalid(
                "The `broadcast` dimension/`broadcast_id` filter cannot be combined with the `email` dimension/`email_id` filter.",
            ));
        }
        let scalars = [
            ("start_date", &self.start_date),
            ("end_date", &self.end_date),
            ("timezone", &self.timezone),
            ("granularity", &self.granularity),
        ];
        let lists = [
            ("metrics", &self.metrics),
            ("dimensions", &self.dimensions),
            ("domain_id", &self.domain_id),
            ("email_id", &self.email_id),
            ("broadcast_id", &self.broadcast_id),
        ];
        Ok(scalars
            .into_iter()
            .filter_map(|(name, value)| {
                value
                    .as_ref()
                    .filter(|value| !value.is_empty())
                    .map(|value| (name, value.clone()))
            })
            .chain(
                lists
                    .into_iter()
                    .filter(|(_, values)| !values.is_empty())
                    .map(|(name, values)| (name, values.join(","))),
            )
            .collect())
    }
}

/// Multipart parameters for PHP's `Contacts\Import::create()`.
#[derive(Clone, Deserialize)]
#[non_exhaustive]
pub struct ContactImportRequest {
    #[serde(rename = "file_contents", deserialize_with = "csv_bytes")]
    csv: Vec<u8>,
    #[serde(flatten)]
    fields: Map<String, Value>,
}

fn csv_bytes<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    String::deserialize(deserializer).map(String::into_bytes)
}

impl ContactImportRequest {
    /// Builds a contact import from CSV bytes, like PHP's multipart `file` parameter.
    pub fn new(csv: impl Into<Vec<u8>>) -> Self {
        Self {
            csv: csv.into(),
            fields: Map::new(),
        }
    }

    /// Sets PHP's `segment_ids` multipart field.
    pub fn segment_ids(self, ids: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.field(
            "segment_ids",
            Value::Array(ids.into_iter().map(|id| Value::String(id.into())).collect()),
        )
    }

    /// Adds a multipart field to PHP's `Contacts\Import::create()` equivalent.
    pub fn field(mut self, name: impl Into<String>, value: impl Into<Value>) -> Self {
        self.fields.insert(name.into(), value.into());
        self
    }

    pub(crate) fn form(&self) -> Result<reqwest::multipart::Form, ResendError> {
        use reqwest::multipart::{Form, Part};

        let mut form = Form::new();
        for (name, value) in &self.fields {
            header_text(name, false)?;
            if name == "file" || name.is_empty() {
                return Err(ResendError::invalid("Invalid multipart field name"));
            }
            let value = match value {
                Value::String(value) => value.clone(),
                Value::Bool(value) => {
                    if *value {
                        "1".to_owned()
                    } else {
                        String::new()
                    }
                }
                Value::Null => String::new(),
                value => value.to_string(),
            };
            form = form.text(name.clone(), value);
        }
        Ok(form.part("file", Part::bytes(self.csv.clone()).file_name("file")))
    }
}

macro_rules! empty_model_default {
    ($name:ident;) => {
        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
    };
    ($name:ident; $($required:ident),+) => {};
}

macro_rules! model_constructor {
    ($php:literal, $required:tt, $optional:tt) => {
        model_constructor!(@define $php, pub, new, $required, $optional);
    };
    ($php:literal, $required:tt, $optional:tt, $constructor:ident) => {
        model_constructor!(@define $php, , $constructor, $required, $optional);
    };
    (@define $php:literal, $vis:vis, $constructor:ident,
        [$($required:ident: $required_type:ty),*], [$($optional:ident),*]) => {
        #[doc = concat!("Builds the parameters for PHP's `", $php, "`.")]
        $vis fn $constructor($($required: impl Into<$required_type>),*) -> Self {
            Self {
                $($required: $required.into(),)*
                $($optional: None,)*
                extra: Map::new(),
            }
        }
    };
}

macro_rules! model {
    (
        $name:ident => $php:literal;
        required { $($required:ident : $required_type:ty),* $(,)? }
        $(constructor $constructor:ident;)?
        optional { $($(#[$attr:meta])* $field:ident : $kind:ty),* $(,)? }
    ) => {
        #[doc = concat!("Request parameters for PHP's `", $php, "`.")]
        #[derive(Clone, Serialize, Deserialize)]
        #[non_exhaustive]
        pub struct $name {
            $($required: $required_type,)*
            $(
                $(#[$attr])*
                #[serde(skip_serializing_if = "Option::is_none")]
                $field: Option<$kind>,
            )*
            #[serde(flatten)]
            extra: Map<String, Value>,
        }

        empty_model_default!($name; $($required),*);

        impl $name {
            model_constructor!($php, [$($required: $required_type),*], [$($field),*] $(, $constructor)?);

            setters!($php; $($field: $kind),*);

            /// Adds a server parameter that has no typed setter in this SDK version.
            pub fn with_field(mut self, name: impl Into<String>, value: impl Into<Value>) -> Result<Self, ResendError> {
                let name = name.into();
                if matches!(name.as_str(), $(stringify!($required) |)* $(stringify!($field) |)* "") {
                    return Err(ResendError::invalid("Use the typed parameter for a known request field"));
                }
                self.extra.insert(name, value.into());
                Ok(self)
            }
        }
    };
}

model!(SendEmailRequest => "Email::send()";
    required { to: Recipients }
    constructor addressed_to;
    optional {
        from: String, subject: String, cc: Recipients, bcc: Recipients, reply_to: Recipients, html: String, text: String,
        scheduled_at: String, headers: Map<String, Value>, tags: Vec<Tag>,
        attachments: Vec<EmailAttachment>, template: Value,
    }
);
impl SendEmailRequest {
    /// Builds a message for PHP's `Email::send()` with an explicit sender and subject.
    pub fn new(from: impl Into<String>, to: impl Into<Recipients>, subject: impl Into<String>) -> Self {
        Self::addressed_to(to).from(from).subject(subject)
    }

    /// Builds a message for PHP's `Email::send()` using a published template's default sender and subject.
    ///
    /// ```
    /// use laravel_rust_resend_core::SendEmailRequest;
    /// let request = SendEmailRequest::from_template("reader@example.com", "tpl_example");
    /// assert_eq!(serde_json::to_value(request)?["template"]["id"], "tpl_example");
    /// # Ok::<(), serde_json::Error>(())
    /// ```
    pub fn from_template(to: impl Into<Recipients>, template_id: impl Into<String>) -> Self {
        Self::addressed_to(to).template(serde_json::json!({"id": template_id.into()}))
    }

    /// Adds one header to PHP's `Email::send()` parameters, for example `header("X-Category", "Receipts")`.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers
            .get_or_insert_with(Map::new)
            .insert(name.into(), Value::String(value.into()));
        self
    }
}

model!(UpdateEmailRequest => "Email::update()"; required { scheduled_at: String } optional {});
model!(CreateDomainRequest => "Domain::create()";
    required { name: String }
    optional { region: String, custom_return_path: String, capabilities: Value }
);
model!(UpdateDomainRequest => "Domain::update()";
    required {}
    optional { open_tracking: bool, click_tracking: bool, tls: String, capabilities: Value, tracking_subdomain: String }
);
model!(CreateApiKeyRequest => "ApiKey::create()"; required { name: String } optional { permission: String, domain_id: String });
model!(UpdateApiKeyRequest => "ApiKey::update()"; required {} optional { name: String, permission: String, domain_id: String });
model!(CreateAudienceRequest => "Audience::create()"; required { name: String } optional {});
model!(CreateContactRequest => "Contact::create()";
    required { email: String }
    optional { first_name: String, last_name: String, unsubscribed: bool, properties: Value, segments: Value, topics: Value, audience_id: String }
);
model!(UpdateContactRequest => "Contact::update()";
    required {}
    optional { first_name: String, last_name: String, unsubscribed: bool, properties: Value, audience_id: String }
);
model!(CreateBroadcastRequest => "Broadcast::create()";
    required {}
    optional { segment_id: String, audience_id: String, from: String, subject: String, html: String, text: String, reply_to: Recipients, name: String, preview_text: String, send: bool, scheduled_at: String, template: Value }
);
model!(UpdateBroadcastRequest => "Broadcast::update()";
    required {}
    optional { segment_id: String, audience_id: String, from: String, subject: String, html: String, text: String, reply_to: Recipients, name: String, preview_text: String, template: Value }
);
model!(SendBroadcastRequest => "Broadcast::send()"; required {} optional { scheduled_at: String });
model!(CreateWebhookRequest => "Webhook::create()"; required { endpoint: String, events: Vec<String> } optional {});
model!(UpdateWebhookRequest => "Webhook::update()"; required {} optional { endpoint: String, events: Vec<String>, status: String });
model!(CreateSegmentRequest => "Segment::create()"; required { name: String } optional {});
model!(UpdateSegmentRequest => "Segment::update()"; required { name: String } optional {});
model!(CreateTopicRequest => "Topic::create()"; required { name: String } optional { default_subscription: String, description: String, visibility: String });
model!(UpdateTopicRequest => "Topic::update()"; required {} optional { name: String, default_subscription: String, description: String, visibility: String });
