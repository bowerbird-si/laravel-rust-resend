//! Exercises the adapter through the Laravel application, mailer and HTTP pipeline.

mod support;

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use http_body_util::{BodyExt as _, Full};
use laravel::axum::{body::Body, extract::Request as RawRequest};
use laravel::config::mail::Resend as MailerSettings;
use laravel::event;
use laravel::http::{HeaderMap, HeaderValue, Middleware, Next, Request, Response, StatusCode};
use laravel::mail::{
    self, Attachment, Message,
    resend::{Template, Topic},
};
use laravel::testing::{MakesHttpRequests, TestRequest};
use laravel_rust_resend::{
    ApiKeyIsMissing, ConfigError, EmailDelivered, IdempotencyKey, Resend, ResendConfig, ScheduledAt,
    SendEmailOptions, SendEmailRequest, VerifyWebhookSignature, WebhookSignature, register_webhook_routes,
};
use serde_json::json;

use support::{MockResend, TEST_KEY, app_builder};

const TEST_SECRET: &str = "whsec_c2VjcmV0";
const DELIVERY: &str = r#"{ "type": "email.delivered", "data": {"email_id":"em_example"} }"#;

fn email() -> Message {
    Message::new()
        .from("sender@example.com")
        .subject("Welcome")
        .text("Hello!")
}

fn signed(request: TestRequest, body: &'static str, valid: bool) -> TestRequest {
    let now: i64 = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_else(|error| panic!("clock precedes Unix epoch: {error}"))
        .as_secs()
        .try_into()
        .unwrap_or_else(|error| panic!("clock exceeds i64 Unix seconds: {error}"));
    let signed_body = if valid { body } else { "{}" };
    request
        .header("content-type", "application/json")
        .header("svix-id", "msg_example")
        .header("svix-timestamp", now.to_string())
        .header(
            "svix-signature",
            WebhookSignature::sign(TEST_SECRET, "msg_example", now, signed_body.as_bytes())
                .unwrap_or_else(|error| panic!("test webhook signing failed: {error}")),
        )
        .body(body)
}

#[tokio::test]
async fn provider_mail_and_facade_send() {
    let case = "provider-mail-and-facade";
    let mut mock = MockResend::new(case, StatusCode::OK, json!({"id": "em_example"})).await;
    let endpoint = mock.url.clone();
    let app = app_builder()
        .with_config(move |config, _| {
            let resend = config.section_mut::<ResendConfig>();
            resend.api_key = Some(TEST_KEY.into());
            resend.base_url = Some(endpoint.clone());
        })
        .create();

    app.boot().await.unwrap();
    let bound = Arc::from(app.resolve::<laravel_rust_resend::ResendClient>().await);
    app.scope(async || {
        let sent = mail::mailer("resend")
            .to("reader@example.com")
            .send(email())
            .await
            .unwrap();
        assert_eq!(sent.id(), Some("em_example"));
        let client = Resend::client().await.unwrap();
        assert!(Arc::ptr_eq(&client, &bound));
        let sent = client
            .emails()
            .send(
                &SendEmailRequest::new("sender@example.com", "reader@example.com", "Direct").text("Hello!"),
                &SendEmailOptions::default(),
            )
            .await
            .unwrap();
        assert_eq!(sent["id"], "em_example");
    })
    .await;

    for subject in ["Welcome", "Direct"] {
        let request = mock.received(case).await;
        assert_eq!(request.body["subject"], subject);
        assert_eq!(request.headers["authorization"], format!("Bearer {TEST_KEY}"));
    }
}

#[tokio::test]
async fn missing_key_is_lazy_and_mail_config_is_a_fallback() {
    let case = "mail-config-key-and-endpoint-fallback";
    let app = app_builder()
        .with_config(|config, _| {
            config.section_mut::<ResendConfig>().api_key = None;
            config.mail.add_mailer("resend", MailerSettings::new(""));
        })
        .create();
    app.boot().await.unwrap();
    app.scope(async || {
        let error = Resend::client().await.unwrap_err();
        assert!(
            error.downcast_ref::<ApiKeyIsMissing>().is_some()
                || error.chain().any(|cause| cause.is::<ApiKeyIsMissing>())
        );
        assert!(format!("{error:#}").contains("RESEND_API_KEY"));
    })
    .await;

    let mut mock = MockResend::new(case, StatusCode::OK, json!({"id": "em_fallback"})).await;
    let fallback_endpoint = mock.url.clone();
    let app = app_builder()
        .with_config(move |config, _| {
            let resend = config.section_mut::<ResendConfig>();
            resend.api_key = Some(String::new());
            resend.base_url = None;
            config.mail.add_mailer(
                "resend",
                MailerSettings::new(TEST_KEY).endpoint(&fallback_endpoint),
            );
        })
        .create();
    assert_eq!(
        app.config()
            .section::<ResendConfig>()
            .effective_api_key(app.config()),
        Some(TEST_KEY)
    );
    app.scope(async || {
        let client = Resend::client().await.unwrap();
        let request =
            SendEmailRequest::new("sender@example.com", "reader@example.com", "Fallback").text("Hello!");
        let sent = client
            .emails()
            .send(&request, &SendEmailOptions::default())
            .await
            .unwrap();
        assert_eq!(sent["id"], "em_fallback");
    })
    .await;
    assert_eq!(
        mock.received(case).await.headers["authorization"],
        format!("Bearer {TEST_KEY}")
    );
}

#[tokio::test]
async fn mailer_overrides_and_transport_options() {
    let case = "mailer-overrides-and-transport-options";
    let mut mock = MockResend::new(case, StatusCode::OK, json!({"id": "em_options"})).await;
    let endpoint = mock.url.clone();
    let app = app_builder()
        .with_config(move |config, _| {
            let resend = config.section_mut::<ResendConfig>();
            resend.api_key = Some("test-only-global-key".into());
            resend.base_url = Some("http://127.0.0.1:1".into());
            let mut settings = MailerSettings::new(TEST_KEY).endpoint(&endpoint);
            settings.timeout = Duration::from_secs(2).into();
            config.mail.add_mailer("transactional", settings);
        })
        .create();

    app.scope(async || {
        let template = Template::new("tpl_example").variable("NAME", "Reader");
        let message = Message::new()
            .from("sender@example.com")
            .with(template.clone())
            .with(Topic::new("topic_example"))
            .with(ScheduledAt::new("in 1 hour"))
            .with(IdempotencyKey::new("transport-key"))
            .header("rEsEnD-IdEmPoTeNcY-kEy", "header-key")
            .attach(Attachment::from_url("https://example.com/report.pdf").content_type("application/pdf"))
            .attach(Attachment::from_bytes(vec![0xff, 0x00], "encoded.ics").content_type("text/calendar"));
        let sent = mail::mailer("transactional")
            .to("reader@example.com")
            .send(message)
            .await
            .unwrap();
        assert_eq!(sent.id(), Some("em_options"));
        let error = mail::mailer("transactional")
            .to("reader@example.com")
            .send(email().with(template))
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("cannot be combined with HTML or text"));
    })
    .await;

    let request = mock.received(case).await;
    assert_eq!(request.headers["authorization"], format!("Bearer {TEST_KEY}"));
    assert_eq!(request.headers["idempotency-key"], "transport-key");
    assert_eq!(
        request.body["template"],
        json!({"id": "tpl_example", "variables": {"NAME": "Reader"}})
    );
    assert_eq!(request.body["topic_id"], "topic_example");
    assert_eq!(request.body["scheduled_at"], "in 1 hour");
    assert_eq!(
        request.body["attachments"][0]["path"],
        "https://example.com/report.pdf"
    );
    assert_eq!(request.body["attachments"][1]["content"], "/wA=");
    assert_eq!(request.body["attachments"][1]["content_type"], "text/calendar");
    assert!(request.body.get("headers").is_none());
    assert!(request.body.get("subject").is_none());
}

#[tokio::test]
async fn invalid_email_id_and_echoed_key() {
    let case = "invalid-email-id";
    let mut mock = MockResend::new(case, StatusCode::OK, json!({"id": ""})).await;
    let endpoint = mock.url.clone();
    let app = app_builder()
        .with_config(move |config, _| {
            config
                .mail
                .add_mailer("resend", MailerSettings::new(TEST_KEY).endpoint(&endpoint));
        })
        .create();
    app.scope(async || {
        let error = mail::mailer("resend")
            .to("reader@example.com")
            .send(email())
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("email ID") || format!("{error:#}").contains("resource ID"));
    })
    .await;
    let request = mock.received(case).await;
    assert_eq!(request.headers["authorization"], format!("Bearer {TEST_KEY}"));

    let case = "echoed-key";
    let mut mock = MockResend::new(
        case,
        StatusCode::UNPROCESSABLE_ENTITY,
        json!({
            "name": "validation_error",
            "message": format!("Rejected: {TEST_KEY}"),
        }),
    )
    .await;
    let endpoint = mock.url.clone();
    let app = app_builder()
        .with_config(move |config, _| {
            config
                .mail
                .add_mailer("resend", MailerSettings::new(TEST_KEY).endpoint(&endpoint));
        })
        .create();
    app.scope(async || {
        let error = mail::mailer("resend")
            .to("reader@example.com")
            .send(email())
            .await
            .unwrap_err();
        assert!(!format!("{error:#} {error:?}").contains(TEST_KEY));
    })
    .await;
    let request = mock.received(case).await;
    assert_eq!(request.headers["authorization"], format!("Bearer {TEST_KEY}"));
}

#[tokio::test]
async fn signed_webhook_dispatches_and_invalid_signature_does_not() {
    let app = app_builder()
        .with_config(|config, _| {
            config.section_mut::<ResendConfig>().webhook_secret = Some(TEST_SECRET.into());
        })
        .create();
    app.scope(async || {
        let fake = event::fake();
        let path = "/resend/webhook";
        signed(app.post(path), DELIVERY, false).await.assert_forbidden();
        fake.assert_nothing_dispatched();
        let response = signed(app.post(path), DELIVERY, true).await;
        response.assert_ok();
        assert_eq!(response.text(), "Webhook handled");
        let delivered = fake.dispatched::<EmailDelivered>();
        assert_eq!(delivered.len(), 1);
        assert_eq!(delivered[0].svix_id(), Some("msg_example"));
        assert_eq!(delivered[0].payload["data"]["email_id"], "em_example");
        let invalid_json = signed(app.post(path), "{not-json", true).await;
        assert_eq!(invalid_json.status(), StatusCode::BAD_REQUEST);
        assert_eq!(invalid_json.text(), "Invalid payload");
        fake.assert_dispatched_times::<EmailDelivered>(1);
    })
    .await;
}

#[tokio::test]
async fn missing_webhook_secret_requires_explicit_opt_in() {
    for allow_unverified in [false, true] {
        let app = app_builder()
            .with_config(move |config, _| {
                let resend = config.section_mut::<ResendConfig>();
                resend.webhook_secret = None;
                resend.allow_unverified_webhooks = allow_unverified;
            })
            .create();
        app.scope(async || {
            let fake = event::fake();
            let response = app.post("/resend/webhook").body(DELIVERY).await;
            if allow_unverified {
                response.assert_ok();
                let events = fake.dispatched::<EmailDelivered>();
                assert_eq!(events.len(), 1);
                assert!(events[0].headers.is_empty());
            } else {
                response.assert_forbidden();
                fake.assert_nothing_dispatched();
            }
        })
        .await;
    }
}

#[derive(Clone)]
struct RepeatSignature;

impl Middleware for RepeatSignature {
    async fn handle(&self, mut request: Request, next: Next) -> laravel::Result<Response> {
        if request.header("x-test-repeat").is_some() {
            request
                .headers_mut()
                .append("svix-signature", HeaderValue::from_static("v1,duplicate"));
        }
        Ok(next.run(request).await)
    }
}

#[tokio::test]
async fn webhook_rejects_oversize_and_duplicate_signature() {
    let app = app_builder()
        .with_config(|config, _| {
            let resend = config.section_mut::<ResendConfig>();
            resend.webhook_secret = Some(TEST_SECRET.into());
            resend.max_webhook_body_bytes = DELIVERY.len();
        })
        .with_middleware(|middleware, _| {
            middleware.append(RepeatSignature);
        })
        .create();
    app.scope(async || {
        let fake = event::fake();
        let path = "/resend/webhook";
        let response = signed(
            app.post(path),
            concat!(
                r#"{ "type": "email.delivered", "data": {"email_id":"em_example"} }"#,
                " "
            ),
            true,
        )
        .await;
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        signed(app.post(path).header("x-test-repeat", "1"), DELIVERY, true)
            .await
            .assert_forbidden();
        fake.assert_nothing_dispatched();
        signed(app.post(path), DELIVERY, true).await.assert_ok();
        fake.assert_dispatched_times::<EmailDelivered>(1);
    })
    .await;
}

#[tokio::test]
async fn webhook_rejects_trailers() {
    let body =
        Full::new(DELIVERY.as_bytes().into()).with_trailers(std::future::ready(Some(Ok(HeaderMap::new()))));
    let now = 42;
    let signature = WebhookSignature::sign(TEST_SECRET, "msg_example", now, DELIVERY.as_bytes()).unwrap();
    let request = RawRequest::builder()
        .header("svix-id", "msg_example")
        .header("svix-timestamp", now.to_string())
        .header("svix-signature", signature)
        .body(Body::new(body))
        .unwrap();
    assert_eq!(
        VerifyWebhookSignature::new(TEST_SECRET)
            .verify_request_at(Request::from_http(request), now)
            .await
            .err(),
        Some(StatusCode::BAD_REQUEST),
    );
}

#[tokio::test]
async fn route_path_domain_and_manual_registration() {
    for automatic in [false, true] {
        let app = app_builder()
            .with_config(move |config, _| {
                let resend = config.section_mut::<ResendConfig>();
                resend.routes = automatic;
                resend.domain = Some("hooks.example.com".into());
                resend.path = "/incoming/resend/".into();
                resend.webhook_secret = Some(TEST_SECRET.into());
            })
            .with_routing(|routes, config| {
                let config = config.section::<ResendConfig>().clone();
                routes.routes(move |router| {
                    if !config.routes {
                        router
                            .prefix("/manual")
                            .group(|router| register_webhook_routes(router, &config));
                    }
                });
            })
            .create();

        let path = if automatic {
            "/incoming/resend/webhook"
        } else {
            "/manual/incoming/resend/webhook"
        };
        app.post("/resend/webhook").await.assert_not_found();
        app.post(path)
            .header("host", "other.example.com")
            .await
            .assert_not_found();
        app.post(path)
            .header("host", "hooks.example.com")
            .await
            .assert_forbidden();
        signed(app.post(path).header("host", "hooks.example.com"), DELIVERY, true)
            .await
            .assert_ok();
        if !automatic {
            app.post("/incoming/resend/webhook")
                .header("host", "hooks.example.com")
                .await
                .assert_not_found();
        }
    }
}

#[test]
fn config_and_middleware_debug_redact_secrets() {
    let mut config = ResendConfig::default();
    for enabled in [false, true] {
        config.api_key = enabled.then(|| TEST_KEY.into());
        config.webhook_secret = enabled.then(|| TEST_SECRET.into());
        let config_debug = format!("{config:?}");
        assert!(config_debug.contains("api_key: \"[REDACTED]\""));
        assert!(config_debug.contains("webhook_secret: \"[REDACTED]\""));
        assert!(!config_debug.contains(TEST_KEY));
        assert!(!config_debug.contains(TEST_SECRET));

        let middleware_debug = format!("{:?}", VerifyWebhookSignature::from_config(&config));
        assert!(middleware_debug.contains("secret: \"[REDACTED]\""));
        assert!(!middleware_debug.contains(TEST_SECRET));
    }
}

#[tokio::test]
async fn reads_environment_and_validates_settings_at_boot() {
    for (flag, expected) in [("true", true), ("1", true), ("false", false), ("0", false)] {
        let app = app_builder()
            .with_env("RESEND_ROUTES", flag)
            .with_env("RESEND_ALLOW_UNVERIFIED_WEBHOOKS", flag)
            .with_env("RESEND_WEBHOOK_TOLERANCE", "120")
            .with_env("RESEND_MAX_WEBHOOK_BODY_BYTES", "512")
            .create();
        let config = app.config().section::<ResendConfig>();
        assert_eq!(
            (config.routes, config.allow_unverified_webhooks),
            (expected, expected),
            "{flag}"
        );
        assert_eq!(config.webhook_tolerance, 120);
        assert_eq!(config.max_webhook_body_bytes, 512);
    }
    // Laravel treats blank environment values as unset. An explicitly
    // configured empty secret is invalid and must never enable pass-through.
    let mut config = ResendConfig::default();
    config.allow_unverified_webhooks = true;
    config.webhook_secret = Some(String::new());
    assert_eq!(config.validate(), Err(ConfigError::WebhookSecret));

    for (variable, value, expected) in [
        (
            "RESEND_WEBHOOK_SECRET",
            "invalid:base64",
            ConfigError::WebhookSecret,
        ),
        (
            "RESEND_BASE_URL",
            "https://user:test-only-password@example.com",
            ConfigError::BaseUrl,
        ),
        ("RESEND_DOMAIN", "bad\tdomain", ConfigError::Domain),
        ("RESEND_PATH", "bad path", ConfigError::Path),
    ] {
        let app = app_builder()
            .with_env("RESEND_ROUTES", "0")
            .with_env(variable, value)
            .create();
        let error = app.boot().await.expect_err(variable);
        assert!(
            error.downcast_ref::<ConfigError>() == Some(&expected)
                || error
                    .chain()
                    .any(|cause| cause.downcast_ref::<ConfigError>() == Some(&expected)),
            "{variable}: {error:#}"
        );
        if !value.is_empty() {
            assert!(!format!("{error:#} {error:?}").contains(value), "{variable}");
        }
    }
}

#[tokio::test]
async fn transport_strips_resend_email_id_header_and_rejects_control_char_id() {
    let mut mock = MockResend::new("control-char-id", StatusCode::OK, json!({"id": "em_bad\r\nid"})).await;
    let endpoint = mock.url.clone();
    let app = app_builder()
        .with_config(move |config, _| {
            let resend = config.section_mut::<ResendConfig>();
            resend.api_key = Some(TEST_KEY.into());
            resend.base_url = Some(endpoint.clone());
            resend.routes = false;
        })
        .create();
    app.scope(async || {
        let message = Message::new()
            .from("sender@example.com")
            .subject("Spoof check")
            .text("Body")
            .header("X-Resend-Email-ID", "spoofed-id")
            .header("X-Allowed", "ok");
        let error = mail::mailer("resend")
            .to("recipient@example.com")
            .send(message)
            .await
            .expect_err("control chars in returned email ID must fail");
        assert!(format!("{error:#}").contains("invalid or missing email ID"));
    })
    .await;
    let recorded = mock.received("control-char-id").await;
    let headers = recorded.body["headers"].as_object().unwrap();
    assert!(!headers.contains_key("X-Resend-Email-ID"));
    assert_eq!(headers["X-Allowed"], "ok");
}

#[tokio::test]
async fn global_sdk_key_does_not_inherit_the_named_mailer_endpoint() {
    const STAGING_KEY: &str = "test-only-staging-key";
    let case = "global-and-staging-credentials";
    let mut staging = MockResend::new(case, StatusCode::OK, json!({"id": "em_staging"})).await;
    let endpoint = staging.url.clone();
    let app = app_builder()
        .with_config(move |config, _| {
            let resend = config.section_mut::<ResendConfig>();
            resend.api_key = Some(TEST_KEY.into());
            resend.base_url = None;
            config
                .mail
                .add_mailer("staging", MailerSettings::new(STAGING_KEY).endpoint(&endpoint));
        })
        .create();
    app.boot().await.unwrap();

    app.scope(async || {
        let sdk = Resend::client().await.unwrap();
        // Inspect the SDK's effective destination without contacting the production API.
        assert_eq!(sdk.base_uri().as_str(), "https://api.resend.com/");
        let sent = mail::mailer("staging")
            .to("reader@example.com")
            .send(email())
            .await
            .unwrap();
        assert_eq!(sent.id(), Some("em_staging"));
    })
    .await;
    let request = staging.received(case).await;
    assert_eq!(request.headers["authorization"], format!("Bearer {STAGING_KEY}"));
}

#[tokio::test]
async fn keyless_named_mailer_with_custom_endpoint_never_borrows_sibling_key() {
    const PRIMARY_KEY: &str = "test-only-primary-key";
    let case = "sibling-key-isolation";
    let secondary = MockResend::new(case, StatusCode::OK, json!({"id": "em_secondary"})).await;
    let secondary_endpoint = secondary.url.clone();
    let app = app_builder()
        .with_config(move |config, _| {
            let resend = config.section_mut::<ResendConfig>();
            resend.api_key = None;
            resend.base_url = None;
            config.mail.add_mailer("resend", MailerSettings::new(PRIMARY_KEY));
            config
                .mail
                .add_mailer("secondary", MailerSettings::new("").endpoint(&secondary_endpoint));
        })
        .create();
    app.boot().await.unwrap();

    app.scope(async || {
        let error = mail::mailer("secondary")
            .to("reader@example.com")
            .send(email())
            .await
            .expect_err("keyless mailer with custom endpoint must not borrow sibling key");
        assert!(
            error
                .chain()
                .any(|cause| cause.downcast_ref::<ApiKeyIsMissing>().is_some()),
            "expected ApiKeyIsMissing, got: {error:#}"
        );
    })
    .await;
}

#[tokio::test]
async fn mail_transport_rejects_error_code_on_http_success() {
    for (label, body) in [
        (
            "statusCode",
            json!({"id": "em_1", "statusCode": 422, "name": "validation_error", "message": "Rejected"}),
        ),
        (
            "code",
            json!({"id": "em_1", "code": 422, "name": "validation_error", "message": "Rejected"}),
        ),
        (
            "null-statusCode-with-code",
            json!({"id": "em_1", "statusCode": null, "code": 422, "name": "validation_error", "message": "Rejected"}),
        ),
    ] {
        let mock = MockResend::new(label, StatusCode::OK, body).await;
        let endpoint = mock.url.clone();
        let app = app_builder()
            .with_config(move |config, _| {
                let resend = config.section_mut::<ResendConfig>();
                resend.api_key = Some(TEST_KEY.into());
                resend.base_url = Some(endpoint.clone());
            })
            .create();
        app.scope(async || {
            let error = mail::mailer("resend")
                .to("reader@example.com")
                .send(email())
                .await
                .unwrap_err();
            let api = error
                .chain()
                .find_map(|cause| {
                    if let Some(laravel_rust_resend::ResendError::Api(api)) =
                        cause.downcast_ref::<laravel_rust_resend::ResendError>()
                    {
                        Some(api)
                    } else {
                        cause.downcast_ref::<laravel_rust_resend::ApiError>()
                    }
                })
                .unwrap_or_else(|| panic!("expected API error ({label}): {error:#}"));
            assert_eq!(
                (api.status_code, api.error_type.as_str(), api.message.as_str()),
                (422, "validation_error", "Rejected")
            );
        })
        .await;
    }
}

#[tokio::test]
async fn registered_webhook_rejects_form_media_before_authentication() {
    let app = app_builder()
        .with_config(|config, _| {
            config.section_mut::<ResendConfig>().webhook_secret = Some(TEST_SECRET.into());
        })
        .create();
    app.scope(async || {
        let fake = event::fake();
        for (media_type, body) in [
            ("application/x-www-form-urlencoded", "type=email.delivered"),
            ("multipart/form-data; boundary=example", "--example--\r\n"),
            (
                "Application/X-WWW-Form-Urlencoded; charset=utf-8",
                "type=email.delivered",
            ),
        ] {
            let response = app
                .post("/resend/webhook")
                .header("content-type", media_type)
                .body(body)
                .await;
            assert_eq!(
                response.status(),
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "{media_type}"
            );
        }
        fake.assert_nothing_dispatched();
    })
    .await;
}

#[tokio::test]
async fn directly_mounted_webhook_handler_requires_the_signature_gate() {
    let app = app_builder()
        .with_config(|config, _| {
            let resend = config.section_mut::<ResendConfig>();
            resend.routes = false;
            resend.allow_unverified_webhooks = true;
        })
        .with_routing(|routes, _| {
            routes.routes(|router| {
                router.post("/direct", |raw| {
                    laravel_rust_resend::handle_webhook(Request::from_http(raw))
                });
            });
        })
        .create();
    app.scope(async || {
        let fake = event::fake();
        for body in [DELIVERY, "invalid JSON"] {
            app.post("/direct")
                .header("content-type", "application/json")
                .body(body)
                .await
                .assert_forbidden();
        }
        fake.assert_nothing_dispatched();
    })
    .await;
}

#[test]
fn explicit_domain_must_be_nonempty_and_contain_no_whitespace() {
    let mut config = ResendConfig::default();
    for domain in ["", "bad domain"] {
        config.domain = Some(domain.to_owned());
        assert_eq!(config.validate(), Err(ConfigError::Domain));
    }
}

#[path = "../../../fuzz/checks/parse_webhook_payload.rs"]
mod webhook_payload_fuzz;

#[test]
fn replays_webhook_payload_fuzz_corpus() {
    let corpus =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/corpus/parse_webhook_payload");
    let mut seeds = 0;
    for entry in std::fs::read_dir(corpus).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() && !path.file_name().unwrap().to_string_lossy().starts_with('.') {
            webhook_payload_fuzz::check(&std::fs::read(&path).unwrap());
            seeds += 1;
        }
    }
    assert!(seeds > 0, "empty webhook payload corpus");
}
