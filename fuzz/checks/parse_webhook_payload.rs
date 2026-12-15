use laravel_rust_resend::parse_webhook_payload;

pub fn check(data: &[u8]) {
    if let Some(payload) = parse_webhook_payload(data) {
        assert!(payload.get("type").and_then(|kind| kind.as_str()).is_some());
    }
}
