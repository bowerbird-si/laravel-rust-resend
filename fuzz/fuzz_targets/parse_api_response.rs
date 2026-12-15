#![no_main]

use laravel_rust_resend_core::parse_api_response;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let mut fields = data.splitn(3, |byte| *byte == b'\n');
    let status = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let content_type = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let body = fields.next().unwrap_or_default();
    let _ = parse_api_response(status.parse().unwrap_or(200), &content_type, body);
});
