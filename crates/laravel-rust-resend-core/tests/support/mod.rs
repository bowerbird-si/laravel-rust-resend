use std::{collections::BTreeMap, time::Duration};

use laravel_rust_resend_core::{ApiKey, BaseUri, ClientConfig, ResendClient};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
    time::timeout,
};

pub const TEST_KEY: &str = "test-only-resend-credential";

pub struct Request {
    pub method: String,
    pub target: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

pub async fn listener() -> TcpListener {
    TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap_or_else(|error| panic!("mock listener: {error}"))
}

pub fn config(listener: &TcpListener) -> ClientConfig {
    let key = ApiKey::new(TEST_KEY).unwrap_or_else(|_| panic!("invalid mock credential"));
    let address = listener
        .local_addr()
        .unwrap_or_else(|error| panic!("mock address: {error}"));
    let uri =
        BaseUri::new(&format!("http://{address}")).unwrap_or_else(|error| panic!("mock base URL: {error}"));
    ClientConfig::new(key)
        .base_uri(uri)
        .connect_timeout(Duration::from_secs(2))
        .request_timeout(Duration::from_secs(3))
}

pub fn serve(
    listener: TcpListener,
    id: &str,
    status: u16,
    headers: String,
    body: &str,
) -> JoinHandle<Request> {
    let response = format!(
        "HTTP/1.1 {status} Fixture\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    serve_raw(listener, id, response)
}

pub fn serve_raw(listener: TcpListener, id: &str, response: String) -> JoinHandle<Request> {
    let id = id.to_owned();
    tokio::spawn(async move {
        timeout(Duration::from_secs(5), async {
            let (mut stream, _) = listener.accept().await.unwrap_or_else(|_| panic!("{id}: accept"));
            let mut raw = Vec::new();
            let header_end = loop {
                let read = stream
                    .read_buf(&mut raw)
                    .await
                    .unwrap_or_else(|_| panic!("{id}: read request head"));
                assert!(read > 0, "{id}: truncated request head");
                if let Some(position) = raw.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                    break position;
                }
            };
            let head = String::from_utf8_lossy(&raw[..header_end]);
            let mut lines = head.split("\r\n");
            let mut first = lines.next().unwrap_or_default().split_ascii_whitespace();
            let method = first
                .next()
                .unwrap_or_else(|| panic!("{id}: missing method"))
                .to_owned();
            let target = first
                .next()
                .unwrap_or_else(|| panic!("{id}: missing target"))
                .to_owned();
            let headers = lines
                .map(|line| {
                    let (name, value) = line
                        .split_once(':')
                        .unwrap_or_else(|| panic!("{id}: malformed request header"));
                    (name.to_ascii_lowercase(), value.trim().to_owned())
                })
                .collect::<BTreeMap<_, _>>();
            let body_start = header_end + 4;
            let body_len = headers
                .get("content-length")
                .map(|len| {
                    len.parse::<usize>()
                        .unwrap_or_else(|_| panic!("{id}: invalid Content-Length"))
                })
                .unwrap_or_default();
            while raw.len() < body_start + body_len {
                let read = stream
                    .read_buf(&mut raw)
                    .await
                    .unwrap_or_else(|_| panic!("{id}: read request body"));
                assert!(read > 0, "{id}: truncated request body");
            }
            stream
                .write_all(response.as_bytes())
                .await
                .unwrap_or_else(|_| panic!("{id}: write response"));
            Request {
                method,
                target,
                headers,
                body: raw[body_start..body_start + body_len].to_vec(),
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{id}: mock server timed out"))
    })
}

pub async fn mock(
    id: &str,
    status: u16,
    content_type: &str,
    body: &str,
) -> (ResendClient, JoinHandle<Request>) {
    let listener = listener().await;
    let client =
        ResendClient::with_config(config(&listener)).unwrap_or_else(|_| panic!("{id}: create client"));
    let request = serve(
        listener,
        id,
        status,
        format!("Content-Type: {content_type}\r\n"),
        body,
    );
    (client, request)
}
