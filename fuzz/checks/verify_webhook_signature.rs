use laravel_rust_resend_core::{WebhookHeaders, WebhookSignature, WebhookVerificationError};

pub fn check(data: &[u8]) {
    let mut fields = data.splitn(7, |byte| *byte == b'\n');
    let secret = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let id = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let timestamp = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let signature = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let tolerance = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let now = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let payload = fields.next().unwrap_or_default();

    let pairs = [
        ("Svix-Id", id.as_ref()),
        ("sVix-Timestamp", timestamp.as_ref()),
        ("SVIX-SIGNATURE", signature.as_ref()),
    ];
    for duplicate in ["SVIX-ID", "svix-timestamp", "svix-SIGNATURE"] {
        let with_duplicate = pairs.into_iter().chain([(duplicate, "")]);
        assert_eq!(
            WebhookHeaders::from_pairs(with_duplicate),
            Err(WebhookVerificationError::DuplicateHeader)
        );
    }

    let now = now.parse().unwrap_or(42);
    if let Ok(headers) = WebhookHeaders::from_pairs(pairs) {
        let _ =
            WebhookSignature::verify_at(payload, &headers, &secret, tolerance.parse().unwrap_or(300), now);
        assert!(WebhookSignature::verify_at(payload, &headers, "%%%", u64::MAX, now).is_err());
    }

    let signed = WebhookSignature::sign("dGVzdA==", "fuzz", now, payload)
        .unwrap_or_else(|error| panic!("fixture signing failed: {error}"));
    let headers = WebhookHeaders::new("fuzz", now.to_string(), signed);
    assert_eq!(
        WebhookSignature::verify_at(payload, &headers, "d3Jvbmc=", 0, now),
        Err(WebhookVerificationError::SignatureMismatch)
    );
}
