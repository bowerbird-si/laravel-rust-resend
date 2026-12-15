//! Svix signing and verification, corresponding to PHP's `Resend\WebhookSignature`.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use subtle::{Choice, ConstantTimeEq};

/// A verification failure from PHP's `Resend\WebhookSignature::verify()`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum WebhookVerificationError {
    /// At least one of the three required headers is missing or empty.
    #[error("Missing required headers")]
    MissingHeaders,
    /// More than one value was supplied for a Svix header name.
    #[error("Duplicate Svix header")]
    DuplicateHeader,
    /// The timestamp is outside the range of signed decimal Unix seconds or has invalid syntax.
    #[error("Invalid timestamp")]
    InvalidTimestamp,
    /// The timestamp precedes the inclusive lower tolerance boundary.
    #[error("Message timestamp too old")]
    TimestampTooOld,
    /// The timestamp follows the inclusive upper tolerance boundary.
    #[error("Message timestamp too new")]
    TimestampTooNew,
    /// The signing secret is empty or uses invalid standard base64.
    #[error("Invalid webhook signing secret")]
    InvalidSecret,
    /// None of the version-one signatures matched.
    #[error("No signatures found matching the expected signature")]
    SignatureMismatch,
    /// The system clock could not be represented in Unix seconds.
    #[error("Invalid system clock")]
    InvalidClock,
}

/// Signing secret accepted by PHP's `Resend\WebhookSignature`.
#[derive(Clone)]
pub struct WebhookSecret(Vec<u8>);

impl WebhookSecret {
    /// Decodes a standard base64 secret with an optional `whsec_` prefix.
    ///
    /// ```
    /// assert!(laravel_rust_resend_core::WebhookSecret::new("whsec_c2VjcmV0").is_ok());
    /// ```
    pub fn new(secret: &str) -> Result<Self, WebhookVerificationError> {
        let decoded = STANDARD
            .decode(secret.strip_prefix("whsec_").unwrap_or(secret))
            .map_err(|_| WebhookVerificationError::InvalidSecret)?;
        if decoded.is_empty() {
            return Err(WebhookVerificationError::InvalidSecret);
        }
        Ok(Self(decoded))
    }

    fn mac(&self, id: &str, timestamp: &str, payload: &[u8]) -> Result<[u8; 32], WebhookVerificationError> {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.0).map_err(|_| WebhookVerificationError::InvalidSecret)?;
        mac.update(id.as_bytes());
        mac.update(b".");
        mac.update(timestamp.as_bytes());
        mac.update(b".");
        mac.update(payload);
        Ok(mac.finalize().into_bytes().into())
    }
}

impl fmt::Debug for WebhookSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WebhookSecret(\"[REDACTED]\")")
    }
}

impl fmt::Display for WebhookSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// Headers passed to PHP's `Resend\WebhookSignature::verify()`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebhookHeaders {
    id: String,
    timestamp: String,
    signature: String,
}

impl WebhookHeaders {
    /// Constructs the headers from the message ID, timestamp and signature values.
    pub fn new(id: impl Into<String>, timestamp: impl Into<String>, signature: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            timestamp: timestamp.into(),
            signature: signature.into(),
        }
    }

    /// Returns the `svix-id` header value.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Returns the `svix-timestamp` header value.
    #[must_use]
    pub fn timestamp(&self) -> &str {
        &self.timestamp
    }

    /// Returns the `svix-signature` header value.
    #[must_use]
    pub fn signature(&self) -> &str {
        &self.signature
    }

    /// Reads case-insensitive header pairs and rejects repeated `svix-*` names.
    ///
    /// ```
    /// use laravel_rust_resend_core::WebhookHeaders;
    /// assert!(WebhookHeaders::from_pairs([
    ///     ("Svix-Id", "msg_example"),
    ///     ("Svix-Timestamp", "1750000000"),
    ///     ("Svix-Signature", "v1,example"),
    /// ]).is_ok());
    /// ```
    pub fn from_pairs<K, V>(pairs: impl IntoIterator<Item = (K, V)>) -> Result<Self, WebhookVerificationError>
    where
        K: AsRef<str>,
        V: AsRef<str>,
    {
        let mut seen = std::collections::HashSet::new();
        let (mut id, mut timestamp, mut signature) = (None, None, None);
        for (key, value) in pairs {
            let name = key.as_ref().to_ascii_lowercase();
            let slot = match name.as_str() {
                "svix-id" => Some(&mut id),
                "svix-timestamp" => Some(&mut timestamp),
                "svix-signature" => Some(&mut signature),
                _ => None,
            };
            if name.starts_with("svix-") && !seen.insert(name) {
                return Err(WebhookVerificationError::DuplicateHeader);
            }
            if let Some(slot) = slot {
                *slot = Some(value.as_ref().to_owned());
            }
        }
        let (Some(id), Some(timestamp), Some(signature)) = (id, timestamp, signature) else {
            return Err(WebhookVerificationError::MissingHeaders);
        };
        let headers = Self::new(id, timestamp, signature);
        headers.require_values()?;
        Ok(headers)
    }

    fn require_values(&self) -> Result<(), WebhookVerificationError> {
        if self.id.is_empty() || self.signature.is_empty() {
            return Err(WebhookVerificationError::MissingHeaders);
        }
        Ok(())
    }
}

/// Svix signing and verification from PHP's `Resend\WebhookSignature`.
pub struct WebhookSignature;

impl WebhookSignature {
    /// Verifies the original payload using PHP's `WebhookSignature::verify()` and the system clock.
    pub fn verify(
        payload: &[u8],
        headers: &WebhookHeaders,
        secret: &str,
        tolerance_secs: u64,
    ) -> Result<(), WebhookVerificationError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
            .ok_or(WebhookVerificationError::InvalidClock)?;
        Self::verify_at(payload, headers, secret, tolerance_secs, now)
    }

    /// Verifies a signature with a fixed clock for PHP `WebhookSignature::verify()` parity.
    ///
    /// The whole timestamp window is inclusive. Like PHP, this signs the
    /// parsed timestamp as decimal seconds together with the original payload bytes.
    pub fn verify_at(
        payload: &[u8],
        headers: &WebhookHeaders,
        secret: &str,
        tolerance_secs: u64,
        now_unix: i64,
    ) -> Result<(), WebhookVerificationError> {
        headers.require_values()?;
        let digits = headers.timestamp.strip_prefix('-').unwrap_or(&headers.timestamp);
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(WebhookVerificationError::InvalidTimestamp);
        }
        let timestamp = headers
            .timestamp
            .parse::<i64>()
            .map_err(|_| WebhookVerificationError::InvalidTimestamp)?;
        // A difference of two i64 values and any u64 tolerance both fit in i128.
        let age = i128::from(now_unix) - i128::from(timestamp);
        let tolerance = i128::from(tolerance_secs);
        if age > tolerance {
            return Err(WebhookVerificationError::TimestampTooOld);
        }
        if age < -tolerance {
            return Err(WebhookVerificationError::TimestampTooNew);
        }

        let secret = WebhookSecret::new(secret)?;
        let expected = STANDARD.encode(secret.mac(&headers.id, &timestamp.to_string(), payload)?);
        let mut matched = Choice::from(0);
        for entry in headers.signature.split(' ') {
            if let Some(signature) = entry.strip_prefix("v1,") {
                // Canonical base64 has a fixed length. Compare exactly that many
                // bytes for each entry, including truncated and malformed entries.
                let mut candidate = [0; 44];
                let copied = signature.len().min(candidate.len());
                candidate[..copied].copy_from_slice(&signature.as_bytes()[..copied]);
                matched |= candidate.ct_eq(expected.as_bytes())
                    & Choice::from(u8::from(signature.len() == candidate.len()));
            }
        }
        if bool::from(matched) {
            Ok(())
        } else {
            Err(WebhookVerificationError::SignatureMismatch)
        }
    }

    /// Signs a payload in the format consumed by PHP's `WebhookSignature::verify()`.
    ///
    /// ```
    /// use laravel_rust_resend_core::{WebhookHeaders, WebhookSignature};
    /// let secret = "whsec_c2VjcmV0";
    /// let signed = WebhookSignature::sign(secret, "msg_example", 42, b"{}")?;
    /// let headers = WebhookHeaders::new("msg_example", "42", signed);
    /// WebhookSignature::verify_at(b"{}", &headers, secret, 0, 42)?;
    /// # Ok::<(), laravel_rust_resend_core::WebhookVerificationError>(())
    /// ```
    pub fn sign(
        secret: &str,
        msg_id: &str,
        timestamp: i64,
        payload: &[u8],
    ) -> Result<String, WebhookVerificationError> {
        let mac = WebhookSecret::new(secret)?.mac(msg_id, &timestamp.to_string(), payload)?;
        Ok(format!("v1,{}", STANDARD.encode(mac)))
    }
}
