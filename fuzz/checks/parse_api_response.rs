use laravel_rust_resend_core::{ResendError, parse_api_response};

pub fn check(data: &[u8]) {
    let mut fields = data.splitn(3, |byte| *byte == b'\n');
    let status = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let status = status.parse().unwrap_or(200);
    let content_type = String::from_utf8_lossy(fields.next().unwrap_or_default());
    let body = fields.next().unwrap_or_default();
    let result = parse_api_response(status, &content_type, body);
    if status >= 400 {
        assert!(result.is_err());
    }
    let is_json = content_type
        .split(';')
        .next()
        .is_some_and(|media_type| media_type.trim().eq_ignore_ascii_case("application/json"));
    if !is_json {
        // A non-JSON decode error must be identical for any body, including an empty one.
        let Err(ResendError::UnserializableResponse {
            status_code,
            content_type: reported_type,
            message,
        }) = result
        else {
            panic!("expected a non-JSON decode error");
        };
        let empty = parse_api_response(status, &content_type, b"");
        assert!(matches!(empty, Err(ResendError::UnserializableResponse {
            status_code: empty_status, content_type: empty_type, message: empty_message,
        }) if status_code == empty_status && reported_type == empty_type && message == empty_message));
    }
}
