#![no_main]

use laravel_rust_resend_core::{WebhookHeaders, WebhookSignature};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let mut fields = data.splitn(7, |byte| *byte == b'\n');
    let secret = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let id = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let timestamp = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let signature = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let tolerance = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let now = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let payload = fields.next().unwrap_or_default();

    let headers = WebhookHeaders::new(id, timestamp, signature);
    let _ = WebhookSignature::verify_at(
        payload,
        &headers,
        &secret,
        tolerance.parse().unwrap_or(300),
        now.parse().unwrap_or(42),
    );
});
