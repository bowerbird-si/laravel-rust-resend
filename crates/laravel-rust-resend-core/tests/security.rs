//! Security properties of the Resend transport and webhook verifier.

mod support;

use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use laravel_rust_resend_core::*;
use serde_json::{Value, json};
use tokio::time::timeout;
use tracing::instrument::WithSubscriber;

const SECRET: &str = "whsec_dGVzdC13ZWJob29rLXNlY3JldA==";

fn email() -> SendEmailRequest {
    SendEmailRequest::new("sender@example.com", "reader@example.com", "Hello").text("Welcome")
}

fn assert_invalid(result: Result<Value, ResendError>, context: &str) {
    assert!(
        matches!(result, Err(ResendError::InvalidInput(_))),
        "{context}: {result:?}"
    );
}

#[derive(Clone, Default)]
struct TraceBuffer(Arc<Mutex<Vec<u8>>>);

impl io::Write for TraceBuffer {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("trace buffer lock poisoned"))?
            .extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn api_key_redaction_in_formatting_and_tracing() {
    let key = ApiKey::new(support::TEST_KEY).unwrap();
    assert!(key == key.clone());
    assert!(key != ApiKey::new("test-only-other-credential").unwrap());
    assert_eq!(format!("{key:?}"), "ApiKey(\"[REDACTED]\")");
    assert_eq!(format!("{key}"), "ApiKey(\"[REDACTED]\")");
    for invalid in ["", " ", "key\r", "key\n", "key\0", "key\t"] {
        assert!(ApiKey::new(invalid).is_err());
    }

    let listener = support::listener().await;
    let config = support::config(&listener);
    let client = ResendClient::with_config(config.clone()).unwrap();
    let body =
        json!({"error": {"name": support::TEST_KEY, "message": format!("Bearer {}", support::TEST_KEY)}});
    let server = support::serve(
        listener,
        "api-key-redaction",
        400,
        "Content-Type: application/json\r\n".to_owned(),
        &body.to_string(),
    );

    let output = TraceBuffer::default();
    let writer = output.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .finish();
    let error = async {
        tracing::info!(?client, ?config, ?key, display = %key, "request started");
        let error = client.emails().list(&ListOptions::default()).await.unwrap_err();
        tracing::info!(?error, display = %error, "request failed");
        error
    }
    .with_subscriber(subscriber)
    .await;

    let request = server.await.unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(request.target, "/emails");
    assert!(request.body.is_empty());
    assert!(request.headers.contains_key("authorization"));
    assert!(!format!("{error} {error:?} {config:?} {client:?}").contains(support::TEST_KEY));
    let ResendError::Api(error) = error else {
        panic!("expected API error")
    };
    assert_eq!(error.error_type, "[REDACTED]");
    assert_eq!(error.message, "Bearer [REDACTED]");
    let trace = output.0.lock().unwrap();
    let trace = String::from_utf8_lossy(&trace);
    assert!(trace.contains("request started") && trace.contains("request failed"));
    assert!(!trace.contains(support::TEST_KEY));
}

#[tokio::test]
async fn non_json_and_transport_errors_keep_credentials_private() {
    let (client, server) = support::mock("non-json-redaction", 502, "text/plain", support::TEST_KEY).await;
    let error = client.usage().get().await.unwrap_err();
    server.await.unwrap();
    assert!(!format!("{error} {error:?}").contains(support::TEST_KEY));
    assert!(matches!(
        error,
        ResendError::UnserializableResponse { message, .. }
            if !message.contains(support::TEST_KEY) && message == "Unexpected Content-Type 'text/plain'"
    ));

    let listener = support::listener().await;
    let config = support::config(&listener);
    let client = ResendClient::with_config(config).unwrap();
    let disconnect = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        drop(socket);
    });
    let error = client.usage().get().await.unwrap_err();
    disconnect.await.unwrap();
    assert!(matches!(error, ResendError::Transport { .. }));
    let formatted = format!("{error} {error:?}");
    assert!(!formatted.contains(support::TEST_KEY) && !formatted.contains("Authorization"));
}

#[test]
fn webhook_secret_redaction() {
    let secret = WebhookSecret::new(SECRET).unwrap();
    assert_eq!(format!("{secret:?}"), "WebhookSecret(\"[REDACTED]\")");
    assert_eq!(format!("{secret}"), "WebhookSecret(\"[REDACTED]\")");
    let headers = WebhookHeaders::new("msg_example", "42", "v1,invalid");
    let error = WebhookSignature::verify_at(b"{}", &headers, SECRET, 0, 42).unwrap_err();
    let error = ResendError::from(error);
    let formatted = format!("{error:?} {error}");
    assert!(!formatted.contains(SECRET) && !formatted.contains("test-webhook-secret"));
}

#[tokio::test]
async fn redirect_does_not_send_credentials_to_target() {
    let target = support::listener().await;
    let origin = support::listener().await;
    let client = ResendClient::with_config(support::config(&origin)).unwrap();
    let headers = format!(
        "Location: http://{}/redirect\r\nContent-Type: application/json\r\n",
        target.local_addr().unwrap()
    );
    let server = support::serve(origin, "redirect-origin", 302, headers, "{}");
    assert!(client.usage().get().await.is_err());
    let origin_request = server.await.unwrap();
    assert!(
        origin_request
            .headers
            .get("authorization")
            .is_some_and(|header| header.starts_with("Bearer "))
    );
    assert!(
        timeout(Duration::from_millis(100), target.accept())
            .await
            .is_err(),
        "redirect target received a connection"
    );
}

#[tokio::test]
async fn mail_header_injection_is_rejected_before_io() {
    let local = support::listener().await;
    let client = ResendClient::with_config(support::config(&local)).unwrap();
    for field in ["from", "to", "cc", "bcc", "reply_to", "subject"] {
        for injection in [
            "\rBcc: other@example.com",
            "\nBcc: other@example.com",
            "\0",
            "\x01",
            "\x7f",
        ] {
            let mut input = serde_json::to_value(email()).unwrap();
            input[field] = json!(format!("reader@example.com{injection}"));
            let email = serde_json::from_value(input).unwrap();
            assert_invalid(
                client.emails().send(&email, &SendEmailOptions::default()).await,
                field,
            );
        }
    }

    for (name, value) in [
        ("X-Test:Extra", "value"),
        ("X-Te\rst", "value"),
        ("X-Test\n", "value"),
        ("X-Te\0st", "value"),
        ("X-Test", "a\nInjected"),
        ("X-Test", "a\rInjected"),
        ("X-Test", "a\0b"),
        ("X-Test", "a\x01b"),
    ] {
        let email = email().headers(
            [(name.to_owned(), json!(value))]
                .into_iter()
                .collect::<serde_json::Map<_, _>>(),
        );
        assert_invalid(
            client.emails().create(&email, &SendEmailOptions::default()).await,
            "custom header",
        );
    }

    for injection in ["idem\r", "idem\n", "idem\0", "idem\x01", "idem\t"] {
        let options = SendEmailOptions::default().idempotency_key(injection);
        assert_invalid(client.emails().send(&email(), &options).await, "idempotency key");
        let options = BatchOptions::default().idempotency_key(injection);
        assert_invalid(
            client.batch().send(&[email()], &options).await,
            "batch idempotency key",
        );
        assert!(serde_json::from_value::<BatchOptions>(json!({"batch_validation": injection})).is_err());
    }

    for field in ["filename", "content_type", "content_id"] {
        for injection in ["bad\r", "bad\n", "bad\0", "bad\x01"] {
            let mut attachment =
                json!({"filename":"report.txt", "content":"SGVsbG8=", "content_type":"text/plain"});
            attachment[field] = json!(injection);
            let attachment = serde_json::from_value(attachment).unwrap();
            let email = email().attachments(vec![attachment]);
            assert_invalid(
                client.emails().send(&email, &SendEmailOptions::default()).await,
                field,
            );
        }
    }
    assert!(timeout(Duration::from_millis(100), local.accept()).await.is_err());
}

#[tokio::test]
async fn custom_header_values_allow_horizontal_tabs() {
    let (client, server) = support::mock("custom-header-tab", 200, "application/json", "{}").await;
    let headers: serde_json::Map<String, Value> =
        serde_json::from_value(json!({"X-Category": "first\tsecond"})).unwrap();
    client
        .emails()
        .send(&email().headers(headers), &SendEmailOptions::default())
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&server.await.unwrap().body).unwrap();
    assert_eq!(body["headers"]["X-Category"], "first\tsecond");
}

#[tokio::test]
async fn attachment_encoding_limits_and_urls() {
    assert!(EmailAttachment::from_bytes_with_limit("a.txt", b"four", "text/plain", 3).is_err());
    assert!(EmailAttachment::from_base64_with_limit("a.txt", "Zm91cg==", "text/plain", 3).is_err());
    for invalid in [
        "SGVsbG8",
        "SGVsbG8=\n",
        "SGVsbG8=\r",
        "SGVsbG8= ",
        "Zh==",
        "abc_",
        "====",
    ] {
        assert!(
            EmailAttachment::from_base64("a.txt", invalid, "text/plain").is_err(),
            "{invalid:?}"
        );
    }
    for invalid in [
        "http://files.example.com/report",
        "ftp://files.example.com/report",
        "https://a:b@files.example.com/report",
        "https://@files.example.com/report",
        "https://files.example.com/rep\nort",
    ] {
        assert!(EmailAttachment::from_url("a.txt", invalid, "text/plain").is_err());
    }
    assert!(EmailAttachment::from_url("a.txt", "https://files.example.com/report", "text/plain").is_ok());
    assert!(EmailAttachment::from_bytes("bad\nname", b"x", "text/plain").is_err());
    assert!(EmailAttachment::from_bytes("a.txt", b"x", "text/plain\r").is_err());
    assert!(
        EmailAttachment::from_bytes("a.txt", b"x", "text/plain")
            .unwrap()
            .content_id("bad\0id")
            .is_err()
    );

    let local = support::listener().await;
    let client = ResendClient::with_config(support::config(&local).max_attachment_bytes(5)).unwrap();
    let attachment = EmailAttachment::from_bytes("a.txt", b"abc", "text/plain").unwrap();
    let email_with_many = email().attachments(vec![attachment.clone(), attachment]);
    let email_with_one = email().attachments(vec![
        EmailAttachment::from_bytes("a.txt", b"abcdef", "text/plain").unwrap(),
    ]);
    let unvalidated = serde_json::from_value(json!({"filename":"a.txt","content":"invalid=="})).unwrap();
    assert_invalid(
        client
            .emails()
            .send(
                &email().attachments(vec![unvalidated]),
                &SendEmailOptions::default(),
            )
            .await,
        "attachment deserialized from JSON",
    );
    assert_invalid(
        client
            .emails()
            .send(&email_with_many, &SendEmailOptions::default())
            .await,
        "cumulative attachment bytes",
    );
    assert_invalid(
        client
            .emails()
            .send(&email_with_one, &SendEmailOptions::default())
            .await,
        "single attachment bytes",
    );
    assert_invalid(
        client
            .batch()
            .send(&[email(), email_with_many], &BatchOptions::default())
            .await,
        "batch cumulative attachment bytes",
    );
    assert!(timeout(Duration::from_millis(100), local.accept()).await.is_err());

    let (client, server) = support::mock("valid-attachments", 200, "application/json", "{}").await;
    let body = "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n";
    let calendar = EmailAttachment::from_text_calendar("invite.ics", body).unwrap();
    let inline = EmailAttachment::from_bytes("inline.txt", b"Hello", "text/plain")
        .unwrap()
        .content_id("message")
        .unwrap();
    client
        .emails()
        .send(
            &email().attachments(vec![calendar, inline]),
            &SendEmailOptions::default(),
        )
        .await
        .unwrap();
    let sent: Value = serde_json::from_slice(&server.await.unwrap().body).unwrap();
    assert_eq!(sent["attachments"][0]["content"], body);
    assert_eq!(sent["attachments"][0]["content_type"], "text/calendar");
    assert_eq!(sent["attachments"][1]["content"], "SGVsbG8=");
    assert_eq!(sent["attachments"][1]["content_id"], "message");
}

#[tokio::test]
async fn attachment_budget_is_per_email_in_batch() {
    let local = support::listener().await;
    let client = ResendClient::with_config(support::config(&local).max_attachment_bytes(3)).unwrap();
    let server = support::serve(
        local,
        "batch-attachment-limit",
        200,
        "Content-Type: application/json\r\n".to_owned(),
        "{}",
    );
    let attachment = EmailAttachment::from_bytes("a.txt", b"abc", "text/plain").unwrap();
    let email = email().attachments(vec![attachment]);
    client
        .batch()
        .create(
            &[email.clone(), email],
            &BatchOptions::default().validation(BatchValidation::Permissive),
        )
        .await
        .unwrap();
    let request = server.await.unwrap();
    assert_eq!(request.headers["x-batch-validation"], "permissive");
}

#[tokio::test]
async fn resource_paths_reject_traversal_and_encode_identifiers() {
    let local = support::listener().await;
    let client = ResendClient::with_config(support::config(&local)).unwrap();
    for id in [
        "", " ", ".", "..", "../x", "a/b", "a\\b", "id\0", "id\r", "id\u{85}", "%2e%2e", "%2F", "%5c", "%0A",
    ] {
        assert_invalid(client.emails().get(id).await, id);
        assert_invalid(
            client
                .inboxes()
                .threads()
                .emails()
                .get(id, "thread", "email")
                .await,
            id,
        );
        assert_invalid(
            client
                .inboxes()
                .threads()
                .emails()
                .get("inbox", "thread", id)
                .await,
            id,
        );
        assert_invalid(
            client
                .contacts()
                .list(&ListOptions::default().segment_id(id))
                .await,
            id,
        );
    }
    assert!(timeout(Duration::from_millis(100), local.accept()).await.is_err());

    let (client, server) = support::mock("encoded-inbox", 200, "application/json", "{}").await;
    client
        .inboxes()
        .agent()
        .get("inbox+tag@example.com")
        .await
        .unwrap();
    assert_eq!(
        server.await.unwrap().target,
        "/inboxes/inbox%2Btag%40example.com/agent"
    );
}

#[test]
fn unsafe_base_urls_are_rejected() {
    for input in [
        "",
        "file:///etc/hosts",
        "ftp://api.example.com",
        "https://@api.example.com",
        "https://user:pass@api.example.com",
        "https://api.example.com\n",
        "http:api.example.com",
        "https://api.example.com?key=value",
        "https://api.example.com/#fragment",
        "https:///api.example.com",
    ] {
        assert!(BaseUri::new(input).is_err(), "{input:?}");
    }
    assert_eq!(
        BaseUri::new("api.example.com:8443/v1").unwrap().as_str(),
        "https://api.example.com:8443/v1/"
    );
}

#[test]
fn webhook_headers_and_signatures_reject_invalid_values() {
    for name in ["Svix-Id", "svix-TIMESTAMP", "SVIX-SIGNATURE"] {
        let pairs = [
            ("svix-id", "msg_example"),
            ("svix-timestamp", "42"),
            ("svix-signature", "v1,test"),
            (name, "duplicate"),
        ];
        assert!(matches!(
            WebhookHeaders::from_pairs(pairs),
            Err(WebhookVerificationError::DuplicateHeader)
        ));
    }
    let headers = WebhookHeaders::new("msg_example", "42", "v1");
    assert_eq!(
        WebhookSignature::verify_at(b"{}", &headers, SECRET, 0, 42),
        Err(WebhookVerificationError::SignatureMismatch)
    );
    for secret in [
        "",
        "whsec_",
        "whsec_invalid???",
        "dGVzdA",
        "dGVzdA==\r\n",
        "dGVzdB==",
    ] {
        assert_eq!(
            WebhookSignature::verify_at(b"{}", &headers, secret, 0, 42),
            Err(WebhookVerificationError::InvalidSecret)
        );
    }

    let matching = WebhookSignature::sign(SECRET, "msg_example", 42, b"{}").unwrap();
    for signature in [
        format!("v1,invalid {matching} v1,{}", "x".repeat(44)),
        format!("{matching} v1 v2,ignored v1,invalid"),
        format!("v1, {matching}"),
    ] {
        let headers = WebhookHeaders::new("msg_example", "42", signature);
        assert!(WebhookSignature::verify_at(b"{}", &headers, SECRET, 0, 42).is_ok());
    }
}

#[test]
fn webhook_timestamps_enforce_strict_decimal_and_wide_tolerance() {
    for invalid in [
        "",
        "42.0",
        "42e0",
        " 42",
        "42\t",
        "４２",
        "+42",
        "9223372036854775808",
        "-9223372036854775809",
    ] {
        let headers = WebhookHeaders::new("msg_example", invalid, "v1,invalid");
        assert_eq!(
            WebhookSignature::verify_at(b"{}", &headers, SECRET, u64::MAX, 42),
            Err(WebhookVerificationError::InvalidTimestamp),
            "{invalid:?}"
        );
    }
    for (time, now, expected) in [
        (i64::MAX, i64::MIN, WebhookVerificationError::TimestampTooNew),
        (i64::MIN, i64::MAX, WebhookVerificationError::TimestampTooOld),
    ] {
        let sig = WebhookSignature::sign(SECRET, "msg_example", time, b"{}").unwrap();
        let headers = WebhookHeaders::new("msg_example", time.to_string(), sig);
        assert_eq!(
            WebhookSignature::verify_at(b"{}", &headers, SECRET, u64::MAX - 1, now),
            Err(expected)
        );
        assert!(WebhookSignature::verify_at(b"{}", &headers, SECRET, u64::MAX, now).is_ok());
    }
}

#[test]
fn recognized_api_error_names_and_wrapped_code_type() {
    let names = [
        "application_error",
        "concurrent_idempotent_requests",
        "daily_quota_exceeded",
        "internal_server_error",
        "invalid_access",
        "invalid_api_key",
        "invalid_attachment",
        "invalid_from_address",
        "invalid_idempotency_key",
        "invalid_idempotent_request",
        "invalid_parameter",
        "invalid_region",
        "method_not_allowed",
        "missing_api_key",
        "missing_required_field",
        "monthly_quota_exceeded",
        "not_found",
        "rate_limit_exceeded",
        "restricted_api_key",
        "security_error",
        "validation_error",
    ];
    for name in names {
        let body = json!({"name": name, "message": "Fixture", "statusCode": 400});
        let error = parse_api_response(
            400,
            "application/json; charset=utf-8",
            body.to_string().as_bytes(),
        )
        .unwrap_err();
        assert!(
            matches!(error, ResendError::Api(ref error) if error.error_type == name && error.message == "Fixture" && error.status_code == 400),
            "{name}"
        );
    }
    let error = parse_api_response(
        400,
        "application/json",
        br#"{"error":{"code":422,"type":"future_error","message":"Fixture"}}"#,
    )
    .unwrap_err();
    assert!(
        matches!(error, ResendError::Api(error) if error.status_code == 422 && error.error_type == "future_error")
    );
}

#[test]
fn non_json_errors_omit_raw_body_and_unknown_4xx_fails_closed() {
    let body = br#"{"token":"re_new_credential_12345","signing_secret":"whsec_new_secret_67890"}"#;
    let error = parse_api_response(502, "text/plain; charset=utf-8", body).unwrap_err();
    let rendered = format!("{error} | {error:?}");
    assert!(!rendered.contains("re_new_credential_12345"));
    assert!(!rendered.contains("whsec_new_secret_67890"));
    assert!(matches!(
        error,
        ResendError::UnserializableResponse { ref message, .. }
            if !message.contains("re_new_credential_12345") && !message.contains("whsec_new_secret_67890")
    ));

    let error = parse_api_response(
        422,
        "application/json",
        br#"{"name":"unlisted_future_error","message":"Rejected by newer API"}"#,
    )
    .unwrap_err();
    assert!(matches!(
        error,
        ResendError::Api(api)
            if api.status_code == 422
                && api.error_type == "unlisted_future_error"
                && api.message == "Rejected by newer API"
    ));

    let error = parse_api_response(403, "application/json", br#"{"detail":"denied"}"#).unwrap_err();
    assert!(matches!(
        error,
        ResendError::Api(api) if api.status_code == 403 && api.error_type == "application_error"
    ));
}

#[test]
fn client_new_reads_base_url_in_isolated_process() {
    const CHILD: &str = "RESEND_TEST_BASE_URL_CHILD";
    const OVERRIDE: &str = "https://resend.example.test/v1/";
    const DEFAULT_URL: &str = "https://api.resend.com/";

    if std::env::var_os(CHILD).is_some() {
        let expected = if std::env::var("RESEND_BASE_URL").unwrap().is_empty() {
            DEFAULT_URL
        } else {
            OVERRIDE
        };
        let key = ApiKey::new(support::TEST_KEY).unwrap();
        assert_eq!(
            ResendClient::new(key.clone()).unwrap().base_uri().as_str(),
            expected
        );
        assert_eq!(
            ResendClient::with_config(ClientConfig::new(key))
                .unwrap()
                .base_uri()
                .as_str(),
            DEFAULT_URL
        );
        return;
    }

    for base in [OVERRIDE, ""] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "client_new_reads_base_url_in_isolated_process"])
            .env(CHILD, "1")
            .env("RESEND_BASE_URL", base)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
}

#[tokio::test]
async fn response_budget_applies_to_declared_and_chunked_bodies() {
    for status in [200, 500] {
        for (size_headers, body) in [
            // No body is sent, so a client attempting to read it reports a transport error.
            ("Content-Length: 17", ""),
            (
                "Transfer-Encoding: chunked",
                "8\r\n12345678\r\n9\r\n987654321\r\n0\r\n\r\n",
            ),
        ] {
            let local = support::listener().await;
            let client = ResendClient::with_config(support::config(&local).max_response_bytes(16)).unwrap();
            let server = support::serve_raw(
                local,
                "response-limit",
                format!(
                    "HTTP/1.1 {status} Fixture\r\nContent-Type: application/json\r\n{size_headers}\r\nConnection: close\r\n\r\n{body}"
                ),
            );
            let error = client.emails().get("em_fixture").await.unwrap_err();
            assert!(
                matches!(
                    error,
                    ResendError::UnserializableResponse { status_code, content_type, message }
                        if status_code == status && content_type == "application/json"
                            && message == "Resend response exceeded maximum allowed size"
                ),
                "{status} {size_headers}"
            );
            server.await.unwrap();
        }
    }
}

#[tokio::test]
async fn credential_responses_and_errors_redact_bearer_and_issued_secrets() {
    const ISSUED: &str = "synthetic-new-credential";
    for (operation, field) in [
        ("create-key", "token"),
        ("create-webhook", "signing_secret"),
        ("get-webhook", "signing_secret"),
        ("rotate", "signing_secret"),
    ] {
        for status in [200, 400, 500] {
            let name = if status == 400 { "validation_error" } else { ISSUED };
            let body = json!({
                "id": "issued_id",
                (field): ISSUED,
                "metadata": {"secret": ISSUED, "api_key": support::TEST_KEY, "key": ISSUED},
                "name": name,
                "message": format!("{ISSUED} {}", support::TEST_KEY),
            });
            let (client, server) =
                support::mock(operation, status, "application/json", &body.to_string()).await;
            let result = match operation {
                "create-key" => {
                    client
                        .api_keys()
                        .create(&CreateApiKeyRequest::new("fixture"))
                        .await
                }
                "create-webhook" => {
                    client
                        .webhooks()
                        .create(&CreateWebhookRequest::new(
                            "https://webhooks.example.test",
                            vec!["email.delivered".to_owned()],
                        ))
                        .await
                }
                "get-webhook" => client.webhooks().get("wh_fixture").await,
                _ => client.webhooks().rotate_signing_secret("wh_fixture").await,
            };
            assert_eq!(
                server.await.unwrap().headers["authorization"],
                format!("Bearer {}", support::TEST_KEY)
            );

            let formatted = if status == 200 {
                let response = result.unwrap();
                assert_eq!(response.id(), Some("issued_id"));
                match field {
                    "token" => assert_eq!(response.token(), Some(ISSUED)),
                    _ => assert_eq!(response.signing_secret(), Some(ISSUED)),
                }
                assert_eq!(response.expose_value(), &body);
                let formatted = format!("{response:?} {response}");
                assert!(formatted.contains("[REDACTED]"));
                assert_eq!(response.into_value(), body);
                formatted
            } else {
                let error = result.unwrap_err();
                let ResendError::Api(api) = &error else {
                    panic!("expected API error, got {error:?}");
                };
                assert_eq!(api.message, "Resend rejected the credential request");
                assert_eq!(
                    api.error_type,
                    if status == 400 { name } else { "application_error" }
                );
                format!("{error:?} {error}")
            };
            assert!(!formatted.contains(ISSUED));
            assert!(!formatted.contains(support::TEST_KEY));
        }
    }
}

#[tokio::test]
async fn batch_limits_apply_to_message_count_and_encoded_bytes() {
    let local = support::listener().await;
    let client = ResendClient::with_config(support::config(&local)).unwrap();
    let options = BatchOptions::default();
    let too_many = vec![email(); DEFAULT_MAX_BATCH_SIZE + 1];
    let result = client.batch().send(&too_many, &options).await;
    assert!(matches!(result, Err(ResendError::InvalidInput(message)) if message.contains("message count")));

    let client = ResendClient::with_config(support::config(&local).max_batch_size(1)).unwrap();
    assert_invalid(
        client.batch().send(&[email(), email()], &options).await,
        "custom batch count",
    );

    let attachment = EmailAttachment::from_bytes("a.txt", b"abc", "text/plain").unwrap();
    let message = email()
        .html("<p>Some \"escaped\" HTML</p>")
        .header("X-Test", "a\tb")
        .attachments(vec![attachment]);
    let messages = &[message.clone(), message];
    let encoded = serde_json::to_vec(messages).unwrap();
    let client = ResendClient::with_config(
        support::config(&local)
            .max_batch_bytes(encoded.len() - 1)
            .max_attachment_bytes(3),
    )
    .unwrap();
    let result = client.batch().send(messages, &options).await;
    assert!(matches!(result, Err(ResendError::InvalidInput(message)) if message.contains("encoded size")));
    assert!(timeout(Duration::from_millis(100), local.accept()).await.is_err());

    let client = ResendClient::with_config(
        support::config(&local)
            .max_batch_bytes(encoded.len())
            .max_attachment_bytes(3),
    )
    .unwrap();
    let server = support::serve(
        local,
        "batch-limit",
        200,
        "Content-Type: application/json\r\n".into(),
        "{}",
    );
    client.batch().send(messages, &options).await.unwrap();
    assert_eq!(server.await.unwrap().body, encoded);
}

#[path = "../../../fuzz/checks/parse_api_response.rs"]
mod api_response_fuzz;
#[path = "../../../fuzz/checks/verify_webhook_signature.rs"]
mod signature_fuzz;

#[test]
fn replays_api_response_and_signature_fuzz_corpora() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/corpus");
    for (target, check) in [
        ("parse_api_response", api_response_fuzz::check as fn(&[u8])),
        ("verify_webhook_signature", signature_fuzz::check),
    ] {
        let mut seeds = 0;
        for entry in std::fs::read_dir(corpus.join(target)).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() && !path.file_name().unwrap().to_string_lossy().starts_with('.') {
                check(&std::fs::read(&path).unwrap());
                seeds += 1;
            }
        }
        assert!(seeds > 0, "empty corpus for {target}");
    }
}
