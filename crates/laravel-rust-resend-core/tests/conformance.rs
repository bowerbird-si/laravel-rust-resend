//! Wire conformance against the pinned PHP fixtures.
mod support;

use laravel_rust_resend_core::*;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const REQUESTS: &str = include_str!("../../../conformance/fixtures/client-requests.json");
const ERRORS: &str = include_str!("../../../conformance/fixtures/client-errors.json");
const WEBHOOKS: &str = include_str!("../../../conformance/fixtures/webhook-signature.json");

fn string<'a>(value: &'a Value, id: &str) -> &'a str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("{id}: expected fixture string"))
}

fn number(value: &Value, id: &str) -> u64 {
    value
        .as_u64()
        .unwrap_or_else(|| panic!("{id}: expected fixture number"))
}

fn typed<T: DeserializeOwned>(value: &Value, id: &str) -> T {
    let empty = json!({});
    serde_json::from_value(if value.is_null() { empty } else { value.clone() })
        .unwrap_or_else(|error| panic!("{id}: invalid fixture arguments: {error}"))
}

#[test]
fn base_uri() {
    let fixtures: Value = serde_json::from_str(REQUESTS).unwrap();
    let cases = fixtures["base_uri_cases"].as_array().unwrap();
    assert_eq!(cases.len(), 4, "base-uri: fixture count");
    for case in cases {
        let id = string(&case["id"], "base-uri");
        let actual =
            BaseUri::new(string(&case["input"], id)).unwrap_or_else(|_| panic!("{id}: invalid base URI"));
        assert_eq!(actual.as_str(), case["normalized"], "{id}: normalized URL");
    }
}

async fn call(
    client: &ResendClient,
    service: &str,
    method: &str,
    args: &Value,
    id: &str,
) -> Result<Value, ResendError> {
    match (service, method) {
        ("emails", "send") => {
            client
                .emails()
                .send(&typed(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("emails", "get") => client.emails().get(string(&args[0], id)).await,
        ("emails", "list") => client.emails().list(&typed(&args[0], id)).await,
        ("emails", "update") => {
            client
                .emails()
                .update(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("emails", "cancel") => client.emails().cancel(string(&args[0], id)).await,
        ("emails", "share") => client.emails().share(string(&args[0], id), &args[1]).await,
        ("emails", "metrics") => client.emails().metrics(&typed(&args[0], id)).await,
        ("emails.attachments", "get") => {
            client
                .emails()
                .attachments()
                .get(string(&args[0], id), string(&args[1], id))
                .await
        }
        ("emails.attachments", "list") => {
            client
                .emails()
                .attachments()
                .list(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("emails.receiving", "get") => client.emails().receiving().get(string(&args[0], id)).await,
        ("emails.receiving", "list") => client.emails().receiving().list(&typed(&args[0], id)).await,
        ("emails.receiving.attachments", "get") => {
            client
                .emails()
                .receiving()
                .attachments()
                .get(string(&args[0], id), string(&args[1], id))
                .await
        }
        ("emails.receiving.attachments", "list") => {
            client
                .emails()
                .receiving()
                .attachments()
                .list(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("batch", "send") => {
            client
                .batch()
                .send(
                    &typed::<Vec<SendEmailRequest>>(&args[0], id),
                    &typed(&args[1], id),
                )
                .await
        }
        ("batch", "create") => {
            client
                .batch()
                .create(
                    &typed::<Vec<SendEmailRequest>>(&args[0], id),
                    &typed(&args[1], id),
                )
                .await
        }
        ("domains", "create") => client.domains().create(&typed(&args[0], id)).await,
        ("domains", "get") => client.domains().get(string(&args[0], id)).await,
        ("domains", "list") => client.domains().list(&typed(&args[0], id)).await,
        ("domains", "update") => {
            client
                .domains()
                .update(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("domains", "remove") => client.domains().remove(string(&args[0], id)).await,
        ("domains", "verify") => {
            client
                .domains()
                .verify(
                    string(&args[0], id),
                    &args.get(1).cloned().unwrap_or_else(|| json!({})),
                )
                .await
        }
        ("domains.claims", "create") => client.domains().claims().create(&args[0]).await,
        ("domains.claims", "get") => client.domains().claims().get(string(&args[0], id)).await,
        ("domains.claims", "verify") => client.domains().claims().verify(string(&args[0], id)).await,
        ("domains.forge", "enable") => {
            client
                .domains()
                .forge()
                .enable(string(&args[0], id), &args[1])
                .await
        }
        ("apiKeys", "create") => client
            .api_keys()
            .create(&typed(&args[0], id))
            .await
            .map(SensitiveResponse::into_value),
        ("apiKeys", "list") => client.api_keys().list(&typed(&args[0], id)).await,
        ("apiKeys", "update") => {
            client
                .api_keys()
                .update(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("apiKeys", "remove") => client.api_keys().remove(string(&args[0], id)).await,
        ("audiences", "create") => client.audiences().create(&typed(&args[0], id)).await,
        ("audiences", "get") => client.audiences().get(string(&args[0], id)).await,
        ("audiences", "list") => client.audiences().list(&typed(&args[0], id)).await,
        ("audiences", "remove") => client.audiences().remove(string(&args[0], id)).await,
        ("contacts", "create") => client.contacts().create(&typed(&args[0], id)).await,
        ("contacts", "get") => client.contacts().get(string(&args[0], id)).await,
        ("contacts", "list") => client.contacts().list(&typed(&args[0], id)).await,
        ("contacts", "update") => {
            client
                .contacts()
                .update(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("contacts", "remove") => client.contacts().remove(string(&args[0], id)).await,
        ("contacts.imports", "create") => client.contacts().imports().create(&typed(&args[0], id)).await,
        ("contacts.imports", "get") => client.contacts().imports().get(string(&args[0], id)).await,
        ("contacts.imports", "list") => client.contacts().imports().list(&typed(&args[0], id)).await,
        ("contacts.segments", "add") => {
            client
                .contacts()
                .segments()
                .add(string(&args[0], id), string(&args[1], id))
                .await
        }
        ("contacts.segments", "list") => {
            client
                .contacts()
                .segments()
                .list(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("contacts.segments", "remove") => {
            client
                .contacts()
                .segments()
                .remove(string(&args[0], id), string(&args[1], id))
                .await
        }
        ("contacts.topics", "list") => {
            client
                .contacts()
                .topics()
                .list(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("contacts.topics", "update") => {
            client
                .contacts()
                .topics()
                .update(string(&args[0], id), &args[1])
                .await
        }
        ("contactProperties", "create") => client.contact_properties().create(&args[0]).await,
        ("contactProperties", "get") => client.contact_properties().get(string(&args[0], id)).await,
        ("contactProperties", "list") => client.contact_properties().list(&typed(&args[0], id)).await,
        ("contactProperties", "update") => {
            client
                .contact_properties()
                .update(string(&args[0], id), &args[1])
                .await
        }
        ("contactProperties", "remove") => client.contact_properties().remove(string(&args[0], id)).await,
        ("segments", "create") => client.segments().create(&typed(&args[0], id)).await,
        ("segments", "get") => client.segments().get(string(&args[0], id)).await,
        ("segments", "list") => client.segments().list(&typed(&args[0], id)).await,
        ("segments", "update") => {
            client
                .segments()
                .update(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("segments", "remove") => client.segments().remove(string(&args[0], id)).await,
        ("topics", "create") => {
            client
                .topics()
                .create(&typed(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("topics", "get") => client.topics().get(string(&args[0], id)).await,
        ("topics", "list") => client.topics().list(&typed(&args[0], id)).await,
        ("topics", "update") => {
            client
                .topics()
                .update(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("topics", "remove") => client.topics().remove(string(&args[0], id)).await,
        ("broadcasts", "create") => client.broadcasts().create(&typed(&args[0], id)).await,
        ("broadcasts", "get") => client.broadcasts().get(string(&args[0], id)).await,
        ("broadcasts", "list") => client.broadcasts().list(&typed(&args[0], id)).await,
        ("broadcasts", "recipients") => {
            client
                .broadcasts()
                .recipients(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("broadcasts", "update") => {
            client
                .broadcasts()
                .update(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("broadcasts", "send") => {
            client
                .broadcasts()
                .send(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("broadcasts", "cancel") => client.broadcasts().cancel(string(&args[0], id)).await,
        ("broadcasts", "duplicate") => client.broadcasts().duplicate(string(&args[0], id)).await,
        ("broadcasts", "remove") => client.broadcasts().remove(string(&args[0], id)).await,
        ("broadcasts.clickedLinks", "list") => {
            client
                .broadcasts()
                .clicked_links()
                .list(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("templates", "create") => client.templates().create(&args[0], &typed(&args[1], id)).await,
        ("templates", "get") => client.templates().get(string(&args[0], id)).await,
        ("templates", "list") => client.templates().list(&typed(&args[0], id)).await,
        ("templates", "update") => client.templates().update(string(&args[0], id), &args[1]).await,
        ("templates", "remove") => client.templates().remove(string(&args[0], id)).await,
        ("templates", "publish") => client.templates().publish(string(&args[0], id)).await,
        ("templates", "duplicate") => client.templates().duplicate(string(&args[0], id)).await,
        ("webhooks", "create") => client
            .webhooks()
            .create(&typed(&args[0], id))
            .await
            .map(SensitiveResponse::into_value),
        ("webhooks", "get") => client
            .webhooks()
            .get(string(&args[0], id))
            .await
            .map(SensitiveResponse::into_value),
        ("webhooks", "list") => client.webhooks().list(&typed(&args[0], id)).await,
        ("webhooks", "update") => {
            client
                .webhooks()
                .update(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("webhooks", "remove") => client.webhooks().remove(string(&args[0], id)).await,
        ("webhooks", "rotateSigningSecret") => client
            .webhooks()
            .rotate_signing_secret(string(&args[0], id))
            .await
            .map(SensitiveResponse::into_value),
        ("webhooks.events", "list") => {
            client
                .webhooks()
                .events()
                .list(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("webhooks.events", "get") => {
            client
                .webhooks()
                .events()
                .get(string(&args[0], id), string(&args[1], id))
                .await
        }
        ("webhooks.events", "replay") => {
            client
                .webhooks()
                .events()
                .replay(string(&args[0], id), string(&args[1], id))
                .await
        }
        ("webhooks.events.attempts", "list") => {
            client
                .webhooks()
                .events()
                .attempts()
                .list(string(&args[0], id), string(&args[1], id), &typed(&args[2], id))
                .await
        }
        ("automations", "create") => client.automations().create(&args[0]).await,
        ("automations", "get") => client.automations().get(string(&args[0], id)).await,
        ("automations", "list") => client.automations().list(&typed(&args[0], id)).await,
        ("automations", "update") => client.automations().update(string(&args[0], id), &args[1]).await,
        ("automations", "remove") => client.automations().remove(string(&args[0], id)).await,
        ("automations", "duplicate") => client.automations().duplicate(string(&args[0], id)).await,
        ("automations", "stop") => client.automations().stop(string(&args[0], id)).await,
        ("automations.runs", "get") => {
            client
                .automations()
                .runs()
                .get(string(&args[0], id), string(&args[1], id))
                .await
        }
        ("automations.runs", "list") => {
            client
                .automations()
                .runs()
                .list(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("events", "create") => client.events().create(&args[0]).await,
        ("events", "get") => client.events().get(string(&args[0], id)).await,
        ("events", "list") => client.events().list(&typed(&args[0], id)).await,
        ("events", "update") => client.events().update(string(&args[0], id), &args[1]).await,
        ("events", "remove") => client.events().remove(string(&args[0], id)).await,
        ("events", "send") => client.events().send(&args[0], &typed(&args[1], id)).await,
        ("inboxes", "create") => client.inboxes().create(&args[0]).await,
        ("inboxes", "get") => client.inboxes().get(string(&args[0], id)).await,
        ("inboxes", "list") => client.inboxes().list(&typed(&args[0], id)).await,
        ("inboxes", "update") => client.inboxes().update(string(&args[0], id), &args[1]).await,
        ("inboxes", "remove") => client.inboxes().remove(string(&args[0], id)).await,
        ("inboxes.agent", "get") => client.inboxes().agent().get(string(&args[0], id)).await,
        ("inboxes.agent", "update") => {
            client
                .inboxes()
                .agent()
                .update(string(&args[0], id), &args[1])
                .await
        }
        ("inboxes.drafts", "list") => {
            client
                .inboxes()
                .drafts()
                .list(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("inboxes.drafts", "create") => {
            client
                .inboxes()
                .drafts()
                .create(string(&args[0], id), &args[1], &typed(&args[2], id))
                .await
        }
        ("inboxes.drafts", "get") => {
            client
                .inboxes()
                .drafts()
                .get(string(&args[0], id), string(&args[1], id))
                .await
        }
        ("inboxes.drafts", "update") => {
            client
                .inboxes()
                .drafts()
                .update(string(&args[0], id), string(&args[1], id), &args[2])
                .await
        }
        ("inboxes.drafts", "remove") => {
            client
                .inboxes()
                .drafts()
                .remove(string(&args[0], id), string(&args[1], id))
                .await
        }
        ("inboxes.drafts", "send") => {
            client
                .inboxes()
                .drafts()
                .send(
                    string(&args[0], id),
                    string(&args[1], id),
                    &args[2],
                    &typed(&args[3], id),
                )
                .await
        }
        ("inboxes.labels", "list") => client.inboxes().labels().list(string(&args[0], id)).await,
        ("inboxes.labels", "create") => {
            client
                .inboxes()
                .labels()
                .create(string(&args[0], id), &args[1])
                .await
        }
        ("inboxes.labels", "update") => {
            client
                .inboxes()
                .labels()
                .update(string(&args[0], id), string(&args[1], id), &args[2])
                .await
        }
        ("inboxes.labels", "remove") => {
            client
                .inboxes()
                .labels()
                .remove(string(&args[0], id), string(&args[1], id))
                .await
        }
        ("inboxes.threads", "list") => {
            client
                .inboxes()
                .threads()
                .list(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("inboxes.threads", "search") => {
            client
                .inboxes()
                .threads()
                .search(string(&args[0], id), &typed(&args[1], id))
                .await
        }
        ("inboxes.threads", "get") => {
            client
                .inboxes()
                .threads()
                .get(string(&args[0], id), string(&args[1], id))
                .await
        }
        ("inboxes.threads", "update") => {
            client
                .inboxes()
                .threads()
                .update(string(&args[0], id), string(&args[1], id), &args[2])
                .await
        }
        ("inboxes.threads", "remove") => {
            client
                .inboxes()
                .threads()
                .remove(string(&args[0], id), string(&args[1], id))
                .await
        }
        ("inboxes.threads.emails", "list") => {
            client
                .inboxes()
                .threads()
                .emails()
                .list(string(&args[0], id), string(&args[1], id), &typed(&args[2], id))
                .await
        }
        ("inboxes.threads.emails", "get") => {
            client
                .inboxes()
                .threads()
                .emails()
                .get(string(&args[0], id), string(&args[1], id), string(&args[2], id))
                .await
        }
        ("inboxes.threads.emails", "reply") => {
            client
                .inboxes()
                .threads()
                .emails()
                .reply(
                    string(&args[0], id),
                    string(&args[1], id),
                    string(&args[2], id),
                    &args[3],
                    &typed(&args[4], id),
                )
                .await
        }
        ("inboxes.threads.emails", "forward") => {
            client
                .inboxes()
                .threads()
                .emails()
                .forward(
                    string(&args[0], id),
                    string(&args[1], id),
                    string(&args[2], id),
                    &args[3],
                    &typed(&args[4], id),
                )
                .await
        }
        ("inboxes.threads.labels", "add") => {
            client
                .inboxes()
                .threads()
                .labels()
                .add(string(&args[0], id), string(&args[1], id), &args[2])
                .await
        }
        ("inboxes.threads.labels", "set") => {
            client
                .inboxes()
                .threads()
                .labels()
                .set(string(&args[0], id), string(&args[1], id), &args[2])
                .await
        }
        ("inboxes.threads.labels", "remove") => {
            client
                .inboxes()
                .threads()
                .labels()
                .remove(string(&args[0], id), string(&args[1], id), string(&args[2], id))
                .await
        }
        ("logs", "get") => client.logs().get(string(&args[0], id)).await,
        ("logs", "list") => client.logs().list(&typed(&args[0], id)).await,
        ("suppressions", "get") => client.suppressions().get(string(&args[0], id)).await,
        ("suppressions", "add") => client.suppressions().add(&args[0]).await,
        ("suppressions", "list") => client.suppressions().list(&typed(&args[0], id)).await,
        ("suppressions", "remove") => client.suppressions().remove(string(&args[0], id)).await,
        ("suppressions.batch", "add") => client.suppressions().batch().add(&args[0]).await,
        ("suppressions.batch", "remove") => client.suppressions().batch().remove(&args[0]).await,
        ("usage", "get") => client.usage().get().await,
        _ => panic!("{id}: untested fixture operation {service}.{method}"),
    }
}

fn multipart(body: &[u8], boundary: &str, id: &str) -> Value {
    let body = std::str::from_utf8(body).unwrap_or_else(|_| panic!("{id}: multipart text"));
    let separator = format!("--{boundary}");
    let parts: Vec<_> = body
        .split(&separator)
        .filter_map(|part| part.strip_prefix("\r\n"))
        .map(|part| {
            let (head, content) = part
                .split_once("\r\n\r\n")
                .unwrap_or_else(|| panic!("{id}: multipart part"));
            let content = content
                .strip_suffix("\r\n")
                .unwrap_or_else(|| panic!("{id}: multipart framing"));
            let disposition = head
                .lines()
                .find(|line| line.to_ascii_lowercase().starts_with("content-disposition:"))
                .unwrap_or_else(|| panic!("{id}: multipart disposition"));
            let param = |name| {
                disposition.split(';').find_map(|part| {
                    part.trim()
                        .split_once('=')
                        .filter(|(key, _)| *key == name)
                        .map(|(_, value)| value.trim_matches('"'))
                })
            };
            let mut result = json!({"name": param("name"), "contents": content});
            if let Some(filename) = param("filename") {
                result["filename"] = json!(filename);
            }
            result
        })
        .collect();
    json!(parts)
}

fn assert_request(mut actual: support::Request, expected: &Value, id: &str) {
    let (path, query) = actual.target.split_once('?').unwrap_or((&actual.target, ""));
    assert_eq!(actual.method, expected["method"], "{id}: method");
    assert_eq!(path, expected["path"], "{id}: path");
    assert_eq!(query, expected["query"], "{id}: query");
    assert!(
        actual
            .headers
            .get("authorization")
            .is_some_and(|value| { value.strip_prefix("Bearer ") == Some(support::TEST_KEY) }),
        "{id}: authorization"
    );
    actual
        .headers
        .insert("authorization".to_owned(), "Bearer <REDACTED>".to_owned());
    assert_eq!(
        actual.headers.get("user-agent").map(String::as_str),
        Some(concat!("laravel-rust-resend/", env!("CARGO_PKG_VERSION"))),
        "{id}: User-Agent"
    );
    actual
        .headers
        .insert("user-agent".to_owned(), "resend-php/1.20.0".to_owned());
    // HTTP framing and content negotiation are supplied by the Rust transport.
    for name in ["host", "content-length", "accept"] {
        actual.headers.remove(name);
    }
    if expected.get("multipart_parts").is_some() {
        let boundary = actual.headers["content-type"]
            .strip_prefix("multipart/form-data; boundary=")
            .unwrap_or_else(|| panic!("{id}: missing multipart boundary"));
        assert_eq!(
            multipart(&actual.body, boundary, id),
            expected["multipart_parts"],
            "{id}: multipart"
        );
        actual.headers.insert(
            "content-type".to_owned(),
            "multipart/form-data; boundary=<BOUNDARY>".to_owned(),
        );
    } else if actual.body.is_empty() {
        assert!(expected["body"].is_null(), "{id}: missing JSON body");
    } else {
        let parsed: Value =
            serde_json::from_slice(&actual.body).unwrap_or_else(|_| panic!("{id}: invalid JSON body"));
        if expected["body"].as_array().is_some_and(Vec::is_empty) {
            // PHP's recorder decodes empty JSON objects as empty associative arrays.
            assert_eq!(parsed, json!({}), "{id}: empty JSON request object");
        } else {
            assert_eq!(parsed, expected["body"], "{id}: JSON body");
        }
    }
    assert_eq!(json!(actual.headers), expected["headers"], "{id}: headers");
}

async fn request_cases(services: &[&str], count: usize) {
    let fixtures: Value =
        serde_json::from_str(REQUESTS).unwrap_or_else(|error| panic!("client-requests: {error}"));
    let cases = fixtures["cases"]
        .as_array()
        .unwrap_or_else(|| panic!("client-requests: missing cases"));
    assert_eq!(cases.len(), 146, "client-requests: fixture count");
    let mut matched = 0;
    for case in cases {
        let id = string(&case["id"], "client-requests");
        let service = string(&case["service"], id);
        if !services.contains(&service) {
            continue;
        }
        matched += 1;
        let method = string(&case["method"], id);
        if let Some(error) = case.get("error") {
            let local = support::listener().await;
            let client = ResendClient::with_config(support::config(&local))
                .unwrap_or_else(|_| panic!("{id}: create client"));
            let actual = call(&client, service, method, &case["args"], id).await;
            assert!(
                matches!(actual, Err(ResendError::InvalidInput(ref message)) if *message == error["message"]),
                "{id}: expected input error, got {actual:?}"
            );
        } else {
            let response = json!({"id":"fixture", "future_field": true});
            let (client, server) = support::mock(id, 200, "application/json", &response.to_string()).await;
            let result = call(&client, service, method, &case["args"], id)
                .await
                .unwrap_or_else(|error| panic!("{id}: request failed: {error:?}"));
            assert_eq!(result, response, "{id}: response fields");
            let request = server.await.unwrap_or_else(|error| panic!("{id}: {error}"));
            assert_request(request, &case["request"], id);
        }
    }
    assert_eq!(matched, count, "{services:?}: covered case count");
}

#[tokio::test]
async fn api_errors() {
    let fixtures: Value = serde_json::from_str(ERRORS).unwrap();
    let cases = fixtures["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 9, "client-errors: fixture count");
    for case in cases {
        let id = string(&case["id"], "client-errors");
        let input = &case["input"];
        let expected = &case["exception"];
        let error = if case["kind"] == "empty_id" {
            let local = support::listener().await;
            let client = ResendClient::with_config(support::config(&local))
                .unwrap_or_else(|_| panic!("{id}: create client"));
            client.emails().get(string(&input["id_arg"], id)).await
        } else {
            let status = u16::try_from(number(&input["status"], id))
                .unwrap_or_else(|_| panic!("{id}: invalid HTTP status"));
            let (client, server) = support::mock(
                id,
                status,
                string(&input["content_type"], id),
                string(&input["body"], id),
            )
            .await;
            let error = client.emails().get("em_fixture").await;
            server.await.unwrap_or_else(|error| panic!("{id}: {error}"));
            error
        }
        .expect_err(id);
        match error {
            ResendError::Api(error) => {
                assert_eq!(
                    expected["class"], "Resend\\Exceptions\\ErrorException",
                    "{id}: error class"
                );
                assert_eq!(
                    json!(error.status_code),
                    expected["error_code"],
                    "{id}: error code"
                );
                assert_eq!(error.error_type, expected["error_type"], "{id}: error type");
                assert_eq!(error.message, expected["error_message"], "{id}: API message");
            }
            ResendError::UnserializableResponse {
                message,
                content_type,
                status_code,
                ..
            } => {
                assert_eq!(
                    expected["class"], "Resend\\Exceptions\\UnserializableResponse",
                    "{id}: error class"
                );
                if id == "error-non-json-response" {
                    assert_eq!(
                        message,
                        format!("Unexpected Content-Type '{}'", string(&input["content_type"], id)),
                        "{id}: unexpected content-type message must omit raw response body"
                    );
                } else {
                    assert_eq!(message, expected["message"], "{id}: error message");
                }
                assert_eq!(content_type, input["content_type"], "{id}: content type");
                assert_eq!(json!(status_code), input["status"], "{id}: status code");
            }
            ResendError::InvalidInput(message) => {
                assert_eq!(expected["class"], "InvalidArgumentException", "{id}: error class");
                assert_eq!(message, expected["message"], "{id}: invalid input message");
            }
            error => panic!("{id}: unexpected {error:?}"),
        }
    }
}

#[tokio::test]
async fn webhook_signatures() {
    let local = support::listener().await;
    let client = ResendClient::with_config(support::config(&local)).unwrap();
    let fixtures: Value = serde_json::from_str(WEBHOOKS).unwrap();
    let cases = fixtures["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 18, "webhook-signature: fixture count");
    for case in cases {
        let id = string(&case["id"], "webhook-signature");
        let pairs = case["headers"]
            .as_object()
            .unwrap_or_else(|| panic!("{id}: headers"));
        let headers = WebhookHeaders::from_pairs(pairs.iter().map(|(key, value)| (key, string(value, id))));
        let result = headers.map_err(ResendError::from).and_then(|headers| {
            client.webhooks().verify_at(
                string(&case["payload"], id).as_bytes(),
                &headers,
                string(&case["secret"], id),
                number(&case["tolerance"], id),
                case["now"].as_i64().unwrap_or_else(|| panic!("{id}: timestamp")),
            )
        });
        assert_eq!(
            json!(result.is_ok()),
            case["verified"],
            "{id}: verification result"
        );
        assert_eq!(
            json!(result.err().map(|error| error.to_string())),
            case["error"],
            "{id}: verification error"
        );
    }
}

#[tokio::test]
async fn emails_requests() {
    request_cases(&["emails"], 9).await;
}

#[tokio::test]
async fn email_attachments_requests() {
    request_cases(&["emails.attachments"], 2).await;
}

#[tokio::test]
async fn email_receiving_requests() {
    request_cases(&["emails.receiving", "emails.receiving.attachments"], 4).await;
}

#[tokio::test]
async fn batch_requests() {
    request_cases(&["batch"], 2).await;
}

#[tokio::test]
async fn domains_requests() {
    request_cases(&["domains"], 7).await;
}

#[tokio::test]
async fn domains_claims_requests() {
    request_cases(&["domains.claims", "domains.forge"], 4).await;
}

#[tokio::test]
async fn api_keys_requests() {
    request_cases(&["apiKeys"], 4).await;
}

#[tokio::test]
async fn audiences_requests() {
    request_cases(&["audiences"], 4).await;
}

#[tokio::test]
async fn contacts_requests() {
    request_cases(&["contacts"], 7).await;
}

#[tokio::test]
async fn contacts_imports_requests() {
    request_cases(&["contacts.imports"], 3).await;
}

#[tokio::test]
async fn contacts_segments_requests() {
    request_cases(&["contacts.segments", "contacts.topics"], 5).await;
}

#[tokio::test]
async fn contact_properties_requests() {
    request_cases(&["contactProperties"], 5).await;
}

#[tokio::test]
async fn segments_requests() {
    request_cases(&["segments"], 5).await;
}

#[tokio::test]
async fn topics_requests() {
    request_cases(&["topics"], 5).await;
}

#[tokio::test]
async fn broadcasts_requests() {
    request_cases(&["broadcasts", "broadcasts.clickedLinks"], 10).await;
}

#[tokio::test]
async fn templates_requests() {
    request_cases(&["templates"], 7).await;
}

#[tokio::test]
async fn webhooks_requests() {
    request_cases(&["webhooks"], 6).await;
}

#[tokio::test]
async fn webhooks_events_requests() {
    request_cases(&["webhooks.events", "webhooks.events.attempts"], 4).await;
}

#[tokio::test]
async fn automations_requests() {
    request_cases(&["automations", "automations.runs"], 9).await;
}

#[tokio::test]
async fn events_requests() {
    request_cases(&["events"], 6).await;
}

#[tokio::test]
async fn inboxes_requests() {
    request_cases(&["inboxes"], 5).await;
}

#[tokio::test]
async fn inboxes_agent_requests() {
    request_cases(&["inboxes.agent"], 2).await;
}

#[tokio::test]
async fn inboxes_drafts_requests() {
    request_cases(&["inboxes.drafts"], 6).await;
}

#[tokio::test]
async fn inboxes_labels_requests() {
    request_cases(&["inboxes.labels"], 4).await;
}

#[tokio::test]
async fn inboxes_threads_requests() {
    request_cases(
        &[
            "inboxes.threads",
            "inboxes.threads.emails",
            "inboxes.threads.labels",
        ],
        12,
    )
    .await;
}

#[tokio::test]
async fn logs_requests() {
    request_cases(&["logs"], 2).await;
}

#[tokio::test]
async fn suppressions_requests() {
    request_cases(&["suppressions", "suppressions.batch"], 6).await;
}

#[tokio::test]
async fn usage_requests() {
    request_cases(&["usage"], 1).await;
}

#[tokio::test]
async fn a_template_can_supply_sender_and_subject() {
    let (client, server) = support::mock("template-defaults", 200, "application/json", "{}").await;
    let email = SendEmailRequest::from_template("reader@example.com", "tpl_fixture");
    client
        .emails()
        .send(&email, &SendEmailOptions::default())
        .await
        .unwrap();
    let sent: Value = serde_json::from_slice(&server.await.unwrap().body).unwrap();
    assert_eq!(
        sent,
        json!({"to": "reader@example.com", "template": {"id": "tpl_fixture"}})
    );
}

#[tokio::test]
async fn contact_topic_get_uses_the_topic_collection() {
    let (client, server) = support::mock("contact-topic-get", 200, "application/json", "{}").await;
    client.contacts().topics().get("ct_fixture").await.unwrap();
    let request = server.await.unwrap();
    assert_eq!(request.target, "/contacts/ct_fixture/topics");
    assert_eq!(request.method, "GET");
}
