use std::fmt;
use std::sync::Arc;

use laravel::mail::resend::{Template, Topic};
use laravel::mail::{Address, Attachment, Email, SentMessage, Transport, TransportOption};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{EmailAttachment, ResendClient, ResendError, SendEmailOptions, SendEmailRequest, Tag};

/// The PHP SDK's `scheduled_at` send parameter, for example `ScheduledAt::new("in 1 hour")`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ScheduledAt(String);

impl ScheduledAt {
    /// Sets the time expression accepted by Resend.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Returns the configured value.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TransportOption for ScheduledAt {
    const NAME: &'static str = "resend.scheduled_at";
}

/// Overrides PHP's `Resend-Idempotency-Key` mail header when attached to a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct IdempotencyKey(String);

impl IdempotencyKey {
    /// Sets the stable key for repeated sends.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Returns the configured value.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TransportOption for IdempotencyKey {
    const NAME: &'static str = "resend.idempotency_key";
}

/// Sends mail through `POST /emails`, corresponding to PHP's `ResendTransportFactory`.
///
/// The provider installs this transport under Laravel's `resend` driver.
pub struct ResendTransport {
    client: Arc<ResendClient>,
}

impl ResendTransport {
    /// Creates PHP's Resend transport equivalent using a shared SDK client.
    pub fn new(client: impl Into<Arc<ResendClient>>) -> Self {
        Self {
            client: client.into(),
        }
    }
}

impl fmt::Debug for ResendTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResendTransport").finish_non_exhaustive()
    }
}

impl Transport for ResendTransport {
    async fn send(&self, email: &Email) -> laravel::Result<SentMessage> {
        let (request, options) = build_send_request(email).await?;
        let response = self.client.emails().send(&request, &options).await?;
        self.client.check_mail_response(&response)?;
        let id = response
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty() && !id.chars().any(char::is_control))
            .ok_or_else(|| {
                ResendError::InvalidInput("Resend returned an invalid or missing email ID".into())
            })?;
        Ok(SentMessage::new(id))
    }
}

fn format_address(address: &Address) -> String {
    match address.name().filter(|name| !name.is_empty()) {
        Some(name) => {
            let name = name.replace('\\', "\\\\").replace('"', "\\\"");
            format!("\"{name}\" <{}>", address.email())
        }
        None => address.email().to_owned(),
    }
}

async fn prepare_attachment(attachment: &Attachment) -> laravel::Result<EmailAttachment> {
    let filename = attachment.file_name();
    let mime_type = attachment.mime_type();
    let prepared = if let Some(url) = attachment.url() {
        EmailAttachment::from_url(filename, url, mime_type)?
    } else {
        let bytes = attachment.bytes().await?;
        if mime_type.eq_ignore_ascii_case("text/calendar")
            && let Ok(text) = std::str::from_utf8(&bytes)
        {
            EmailAttachment::from_text_calendar(filename, text)?
        } else {
            EmailAttachment::from_bytes(filename, &bytes, mime_type)?
        }
    };
    Ok(match attachment.content_id() {
        Some(id) => prepared.content_id(id)?,
        None => prepared,
    })
}

/// Converts Laravel mail to the parameters and options sent by PHP's `ResendTransportFactory::doSend()`.
///
/// An explicit [`IdempotencyKey`] takes precedence over the custom header and Laravel's email ID.
/// Hosted templates supply the body, so a message using one cannot also set HTML or text.
pub async fn build_send_request(email: &Email) -> laravel::Result<(SendEmailRequest, SendEmailOptions)> {
    let addresses = |list: &[Address]| list.iter().map(format_address).collect::<Vec<_>>();
    let to = addresses(email.to());
    let from = format_address(email.from());
    let template = email.option::<Template>()?;
    let mut request = if let Some(template) = template {
        if email.html().is_some() || email.text().is_some() {
            return Err(ResendError::InvalidInput(
                "A Resend template cannot be combined with HTML or text".into(),
            )
            .into());
        }
        let template = serde_json::to_value(template)?;
        let mut request = SendEmailRequest::from_template(to, option_id(&template)?)
            .from(from)
            .template(template);
        if !email.subject().is_empty() {
            request = request.subject(email.subject());
        }
        request
    } else {
        SendEmailRequest::new(from, to, email.subject())
    };

    if !email.cc().is_empty() {
        request = request.cc(addresses(email.cc()));
    }
    if !email.bcc().is_empty() {
        request = request.bcc(addresses(email.bcc()));
    }
    if !email.reply_to().is_empty() {
        request = request.reply_to(addresses(email.reply_to()));
    }
    if let Some(html) = email.html() {
        request = request.html(html);
    }
    if let Some(text) = email.text() {
        request = request.text(text);
    }
    if let Some(ScheduledAt(scheduled_at)) = email.option::<ScheduledAt>()? {
        request = request.scheduled_at(scheduled_at);
    }
    if let Some(topic) = email.option::<Topic>()? {
        let topic = serde_json::to_value(topic)?;
        request = request.with_field("topic_id", option_id(&topic)?)?;
    }
    if !email.tags().is_empty() {
        request = request.tags(
            email
                .tags()
                .iter()
                .map(|(name, value)| Tag::new(name, value))
                .collect::<Vec<_>>(),
        );
    }

    let mut header_key = None;
    for (name, value) in email.headers() {
        match name.to_ascii_lowercase().as_str() {
            "resend-idempotency-key" => {
                header_key.get_or_insert(value);
            }
            "from" | "to" | "cc" | "bcc" | "subject" | "content-type" | "sender" | "reply-to"
            | "x-resend-email-id" => {}
            _ => request = request.header(name, value),
        }
    }
    let key = email
        .option::<IdempotencyKey>()?
        .map(|key| key.0)
        .or_else(|| header_key.cloned())
        .or_else(|| (!email.id().is_empty()).then(|| email.id().to_owned()));
    let mut options = SendEmailOptions::default();
    if let Some(key) = key {
        options = options.idempotency_key(key);
    }
    if !email.attachments().is_empty() {
        let mut attachments = Vec::with_capacity(email.attachments().len());
        for attachment in email.attachments() {
            attachments.push(prepare_attachment(attachment).await?);
        }
        request = request.attachments(attachments);
    }

    Ok((request, options))
}

fn option_id(option: &Value) -> Result<&str, ResendError> {
    option
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| ResendError::InvalidInput("Resend mail option has no ID".into()))
}
