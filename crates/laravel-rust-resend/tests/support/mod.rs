use std::time::Duration;

use laravel::Application;
use laravel::axum::{
    Json, Router,
    extract::Request,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use laravel::foundation::ApplicationBuilder;
use laravel_rust_resend::ResendServiceProvider;
use serde_json::Value;
use tokio::{net::TcpListener, sync::mpsc, task::JoinHandle, time::timeout};

pub const TEST_KEY: &str = "test-only-resend-adapter";

pub fn app_builder() -> ApplicationBuilder {
    Application::configure()
        .with_env("APP_ENV", "testing")
        .with_env("RESEND_API_KEY", "")
        .with_providers(|providers| {
            providers.add(ResendServiceProvider::new());
        })
}

pub struct RecordedRequest {
    pub headers: HeaderMap,
    pub body: Value,
}

pub struct MockResend {
    pub url: String,
    requests: mpsc::UnboundedReceiver<RecordedRequest>,
    server: JoinHandle<()>,
}

impl MockResend {
    pub async fn new(case: &str, status: StatusCode, response: Value) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|error| panic!("{case}: bind mock: {error}"));
        let url = format!(
            "http://{}",
            listener
                .local_addr()
                .unwrap_or_else(|error| panic!("{case}: mock address: {error}"))
        );
        let (send, requests) = mpsc::unbounded_channel();
        let case = case.to_owned();
        let server_case = case.clone();
        let router = Router::new().route(
            "/emails",
            post(move |request: Request| async move {
                let (parts, body) = request.into_parts();
                let body = laravel::axum::body::to_bytes(body, 1024 * 1024)
                    .await
                    .unwrap_or_else(|error| panic!("{case}: read mail request: {error}"));
                let body = serde_json::from_slice(&body)
                    .unwrap_or_else(|error| panic!("{case}: parse mail request: {error}"));
                send.send(RecordedRequest {
                    headers: parts.headers,
                    body,
                })
                .unwrap_or_else(|_| panic!("{case}: record mail request"));
                (status, Json(response))
            }),
        );
        let server = tokio::spawn(async move {
            laravel::axum::serve(listener, router)
                .await
                .unwrap_or_else(|error| panic!("{server_case}: serve mock: {error}"));
        });
        Self {
            url,
            requests,
            server,
        }
    }

    pub async fn received(&mut self, case: &str) -> RecordedRequest {
        timeout(Duration::from_secs(5), self.requests.recv())
            .await
            .unwrap_or_else(|_| panic!("{case}: timed out waiting for mail request"))
            .unwrap_or_else(|| panic!("{case}: mock server stopped"))
    }
}

impl Drop for MockResend {
    fn drop(&mut self) {
        self.server.abort();
    }
}
