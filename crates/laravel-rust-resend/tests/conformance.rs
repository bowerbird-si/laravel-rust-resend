//! Exercises the PHP-generated configuration and Laravel adapter fixtures.

mod support;

use laravel::Application;
use laravel::axum::{body::Body, extract::Request as RawRequest};
use laravel::event::{self, EventFake};
use laravel::http::{Request, Response, StatusCode};
use laravel::mail::{self, Address, Attachment, Message};
use laravel::testing::MakesHttpRequests;
use laravel_rust_resend::{
    ResendConfig, ResendError, VerifiedWebhookHeaders, VerifyWebhookSignature, events, handle_webhook,
};
use serde_json::{Value, json};

use support::{MockResend, TEST_KEY, app_builder};

fn adapter_fixtures() -> Value {
    serde_json::from_str(include_str!("../../../conformance/fixtures/laravel-adapter.json"))
        .unwrap_or_else(|error| panic!("invalid adapter fixture file: {error}"))
}

fn cases<'a>(fixtures: &'a Value, key: &str, count: usize) -> &'a [Value] {
    let list = fixtures[key]
        .as_array()
        .unwrap_or_else(|| panic!("missing {key} fixtures"));
    assert_eq!(list.len(), count, "{key} fixture count");
    list
}

#[tokio::test]
async fn config_defaults() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../conformance/fixtures/config-defaults.json")).unwrap();
    let config = ResendConfig::default();
    for case in cases(&fixture, "cases", 7) {
        let id = case["id"].as_str().unwrap();
        let actual = match id {
            "config-default-api-key" => json!(config.api_key),
            "config-default-routes" => json!(config.routes),
            "config-default-domain" => json!(config.domain),
            "config-default-path" => json!(config.path),
            "config-default-webhook-secret" => json!(config.webhook_secret),
            "config-default-webhook-tolerance" => json!(config.webhook_tolerance),
            "config-default-middleware" => {
                // With authentication deliberately bypassed, no built-in route middleware
                // requires browser credentials or changes the webhook response.
                let app = app_builder()
                    .with_config(|config, _| {
                        let settings = config.section_mut::<ResendConfig>();
                        settings.webhook_secret = None;
                        settings.allow_unverified_webhooks = true;
                    })
                    .create();
                let response = app
                    .post("/resend/webhook")
                    .json(json!({"type": "future.event"}))
                    .await;
                assert_eq!(response.status(), StatusCode::OK, "{id}");
                assert!(response.text().is_empty(), "{id}");
                json!([])
            }
            _ => panic!("{id}: unrecognized fixture"),
        };
        assert_eq!(actual, case["default"], "{id}");
    }
}

fn message(input: &Value, id: &str) -> Message {
    let required = |key| {
        input[key]
            .as_str()
            .unwrap_or_else(|| panic!("{id}: missing {key}"))
    };
    let from = required("from");
    let from = match from.split_once(" <") {
        Some((name, email)) => Address::new(email.trim_end_matches('>')).with_name(name),
        None => Address::new(from),
    };
    let mut message = Message::new().from(from).subject(required("subject"));
    for (field, values) in ["to", "cc", "bcc", "reply_to"]
        .into_iter()
        .filter_map(|field| input[field].as_array().map(|values| (field, values)))
    {
        let addresses = values
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .unwrap_or_else(|| panic!("{id}: invalid {field}"))
                    .to_owned()
            })
            .collect::<Vec<_>>();
        message = match field {
            "to" => message.to(addresses),
            "cc" => message.cc(addresses),
            "bcc" => message.bcc(addresses),
            "reply_to" => message.reply_to(addresses),
            _ => unreachable!(),
        };
    }
    if let Some(html) = input["html"].as_str() {
        let html = input["attachments"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|attachment| attachment["content_id"].as_str())
            .fold(html.to_owned(), |html, cid| {
                html.replace(&format!("cid:{cid}"), &format!("cid:{}", framework_cid(cid)))
            });
        message = message.html(html);
    }
    if let Some(text) = input["text"].as_str() {
        message = message.text(text);
    }
    if let Some(headers) = input["headers"].as_object() {
        for (name, value) in headers {
            message = message.header(
                name,
                value.as_str().unwrap_or_else(|| panic!("{id}: invalid {name}")),
            );
        }
    }
    if let Some(tags) = input["tags"].as_array() {
        for tag in tags {
            message = message.tag(
                tag["name"]
                    .as_str()
                    .unwrap_or_else(|| panic!("{id}: invalid tag name")),
                tag["value"]
                    .as_str()
                    .unwrap_or_else(|| panic!("{id}: invalid tag value")),
            );
        }
    }
    if let Some(attachments) = input["attachments"].as_array() {
        for spec in attachments {
            let field = |key| {
                spec[key]
                    .as_str()
                    .unwrap_or_else(|| panic!("{id}: invalid attachment {key}"))
            };
            let attachment = Attachment::from_bytes(field("body").to_owned(), field("filename"))
                .content_type(field("content_type"));
            message = if spec["inline"] == true {
                // Laravel 0.3 validates CIDs as tokens before the transport runs.
                message.embed(framework_cid(field("content_id")), attachment)
            } else {
                message.attach(attachment)
            };
        }
    }
    message
}

fn framework_cid(cid: &str) -> String {
    cid.replace(['@', '.'], "-")
}

#[tokio::test]
async fn transport_cases() {
    for case in cases(&adapter_fixtures(), "transport_cases", 6) {
        let id = case["id"].as_str().unwrap();
        let input = &case["input"];
        let sent_id = &case["resend_email_id_header"];
        let (status, body) = if case["error"].is_null() {
            (StatusCode::OK, json!({"id": sent_id}))
        } else {
            (StatusCode::UNPROCESSABLE_ENTITY, input["mock_error"].clone())
        };
        let mut mock = MockResend::new(id, status, body).await;
        let endpoint = mock.url.clone();
        let app = app_builder()
            .with_config(move |config, _| {
                let resend = config.section_mut::<ResendConfig>();
                resend.api_key = Some(TEST_KEY.into());
                resend.base_url = Some(endpoint.clone());
            })
            .create();

        let sent = app
            .scope(async || mail::mailer("resend").send(message(input, id)).await)
            .await;
        if let Some(expected_id) = sent_id.as_str() {
            let sent = sent.unwrap_or_else(|error| panic!("{id}: send failed: {error:#}"));
            assert_eq!(sent.id(), Some(expected_id), "{id}");
        } else {
            let error = sent.expect_err(id);
            let Some(ResendError::Api(error)) = error.downcast_ref::<ResendError>().or_else(|| {
                error
                    .chain()
                    .find_map(|cause| cause.downcast_ref::<ResendError>())
            }) else {
                panic!("{id}: expected Resend API error, got {error:#}");
            };
            assert_eq!(error.status_code, status.as_u16(), "{id}");
            assert_eq!(error.error_type, input["mock_error"]["name"], "{id}");
            assert_eq!(
                format!("Request to the Resend API failed. Reason: {}", error.message),
                case["error"],
                "{id}"
            );
        }

        let sent = mock.received(id).await;
        // The PHP fixture captures SDK parameters. The Rust client omits unset
        // scalar fields and empty optional collections on the HTTP wire.
        let mut expected = case["sent_params"]
            .as_object()
            .unwrap_or_else(|| panic!("{id}: missing parameters"))
            .clone();
        expected.retain(|_, value| !value.is_null() && !value.as_array().is_some_and(Vec::is_empty));
        if let Some(cid) = input["attachments"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|attachment| attachment["content_id"].as_str())
        {
            let expected_cid = framework_cid(cid);
            if let Some(html) = expected.get_mut("html") {
                let body = html
                    .as_str()
                    .unwrap_or_else(|| panic!("{id}: invalid fixture HTML"));
                *html = json!(body.replace(&format!("cid:{cid}"), &format!("cid:{expected_cid}")));
            }
            if let Some(attachments) = expected.get_mut("attachments").and_then(Value::as_array_mut) {
                for attachment in attachments {
                    if attachment["content_id"] == cid {
                        attachment["content_id"] = json!(expected_cid);
                    }
                }
            }
        }
        assert_eq!(sent.body, Value::Object(expected), "{id}");
        assert_eq!(
            sent.headers["authorization"],
            format!("Bearer {TEST_KEY}"),
            "{id}"
        );
        let key = sent
            .headers
            .get("idempotency-key")
            .and_then(|value| value.to_str().ok());
        match case["sent_options"]["idempotency_key"].as_str() {
            Some(expected) => assert_eq!(key, Some(expected), "{id}"),
            None => assert!(
                key.is_some_and(|key| !key.is_empty()),
                "{id}: missing Laravel retry key"
            ),
        }
    }
}

macro_rules! check_event {
    ($fake:expr, $id:expr, $expected:expr; $($event:ident),+ $(,)?) => {{
        let mut dispatched_count = 0;
        $(
            let dispatched = $fake.dispatched::<events::$event>();
            dispatched_count += dispatched.len();
            for actual in dispatched {
                assert_eq!($expected["event"], concat!("Resend\\Laravel\\Events\\", stringify!($event)), "{}", $id);
                assert_eq!($expected["payload"], actual.payload, "{}", $id);
                let headers = if $expected["headers"].is_array() { json!({}) } else { $expected["headers"].clone() };
                assert_eq!(headers, json!(actual.headers), "{}", $id);
                assert_eq!(actual.svix_id(), headers["svix-id"].as_str(), "{}", $id);
                assert_eq!(events::$event::EVENT_TYPE, actual.payload["type"], "{}", $id);
            }
        )+
        dispatched_count
    }};
}

fn check_dispatched(fake: &EventFake, id: &str, expected: &[Value]) {
    let event = expected.first().cloned().unwrap_or(Value::Null);
    let count = check_event!(fake, id, event;
        ContactCreated,
        ContactDeleted,
        ContactTopicsUpdated,
        ContactUpdated,
        DomainCreated,
        DomainDeleted,
        DomainUpdated,
        EmailBounced,
        EmailClicked,
        EmailComplained,
        EmailDelivered,
        EmailDeliveryDelayed,
        EmailFailed,
        EmailOpened,
        EmailReceived,
        EmailScheduled,
        EmailSent,
        EmailSuppressed,
        InboxCreated,
        InboxDeleted,
        InboxDraftCreated,
        InboxDraftDeleted,
        InboxDraftSent,
        InboxDraftUpdated,
        InboxEmailReceived,
        InboxEmailSent,
        InboxThreadAssigned,
        InboxThreadCreated,
        InboxThreadFolderUpdated,
        InboxThreadLabelsUpdated,
        InboxThreadUnassigned,
        InboxUpdated,
        SuppressionAdded,
        SuppressionRemoved,
        TopicCreated,
        TopicDeleted,
        TopicUpdated,
    );
    assert_eq!(count, expected.len(), "{id}");
}

#[tokio::test]
async fn controller_cases() {
    let mut config = ResendConfig::default();
    config.allow_unverified_webhooks = true;
    let middleware = VerifyWebhookSignature::from_config(&config);
    let app = Application::configure()
        .with_env("APP_ENV", "testing")
        .with_routing(move |routes, _| {
            routes.routes(move |router| {
                router
                    .post("/fixture", |raw| handle_webhook(Request::from_http(raw)))
                    .middleware(middleware.clone());
            });
        })
        .create();
    app.boot().await.unwrap();

    let fixtures = adapter_fixtures();
    for case in cases(&fixtures, "controller_cases", 41) {
        let id = case["id"].as_str().unwrap();
        app.scope(async || {
            let fake = event::fake();
            let expected = case["dispatched"]
                .as_array()
                .unwrap_or_else(|| panic!("{id}: missing dispatched events"));
            let payload = case["request_body"].as_str().map_or_else(
                || {
                    expected
                        .first()
                        .unwrap_or_else(|| panic!("{id}: missing request body"))["payload"]
                        .to_string()
                },
                str::to_owned,
            );
            let mut request = app
                .post("/fixture")
                .header("content-type", "application/json")
                .body(payload);
            if let Some(headers) = expected.first().and_then(|event| event["headers"].as_object()) {
                for (name, value) in headers {
                    request = request.header(
                        name,
                        value.as_str().unwrap_or_else(|| panic!("{id}: invalid {name}")),
                    );
                }
            }

            let response = request.await;
            assert_eq!(
                response.status().as_u16() as u64,
                case["status"],
                "{id}: {}",
                response.text()
            );
            assert_eq!(response.text(), case["body"], "{id}");
            check_dispatched(&fake, id, expected);
        })
        .await;
    }
}

#[tokio::test]
async fn middleware_cases() {
    let fixtures = adapter_fixtures();
    let now = fixtures["now"].as_i64().unwrap();
    assert_eq!(now, 1_750_000_000);
    for case in cases(&fixtures, "middleware_cases", 3) {
        let id = case["id"].as_str().unwrap();
        let value = |key| {
            case[key]
                .as_str()
                .unwrap_or_else(|| panic!("{id}: invalid {key}"))
        };
        let payload = value("payload");
        assert_eq!(now, case["now"], "{id}");
        let middleware = VerifyWebhookSignature::new(value("secret")).with_tolerance(
            case["tolerance"]
                .as_u64()
                .unwrap_or_else(|| panic!("{id}: invalid tolerance")),
        );
        let mut request = RawRequest::builder().method("POST").uri("/resend/webhook");
        for (name, value) in case["headers"]
            .as_object()
            .unwrap_or_else(|| panic!("{id}: missing headers"))
        {
            request = request.header(
                name,
                value.as_str().unwrap_or_else(|| panic!("{id}: invalid {name}")),
            );
        }
        let request = Request::from_http(
            request
                .body(Body::from(payload.to_owned()))
                .unwrap_or_else(|error| panic!("{id}: {error}")),
        );
        let response = match middleware.verify_request_at(request, now).await {
            Ok(request) => {
                let headers = request
                    .extension::<VerifiedWebhookHeaders>()
                    .unwrap_or_else(|| panic!("{id}: missing verified headers"));
                assert_eq!(json!(headers.as_map()), case["headers"], "{id}");
                let restored = laravel::axum::body::to_bytes(request.into_http().into_body(), payload.len())
                    .await
                    .unwrap_or_else(|error| panic!("{id}: {error}"));
                assert_eq!(restored.as_ref(), payload.as_bytes(), "{id}");
                Response::new("OK")
            }
            Err(status) => Response::new(status),
        };
        let response = response.into_http();
        assert_eq!(response.status().as_u16() as u64, case["status"], "{id}");
        let body = laravel::axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap_or_else(|error| panic!("{id}: {error}"));
        assert_eq!(
            body.as_ref(),
            case["body"].as_str().unwrap_or_default().as_bytes(),
            "{id}"
        );
    }
}
