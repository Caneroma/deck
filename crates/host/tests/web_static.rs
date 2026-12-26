mod common;

use common::{Harness, HostOptions, http_head, raw_exchange, start_harness};
use deck_host::web::{AssetFile, WebConfig};
use deck_protocol::{Envelope, envelope};
use prost::Message as _;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const FAKE_INDEX: &[u8] = b"<!doctype html><title>Fake DrawerDeck</title>";
const FAKE_SCRIPT: &[u8] = b"window.fake = true;";

fn fake_web(enabled: bool) -> WebConfig {
    WebConfig::with_assets(
        enabled,
        vec![
            AssetFile {
                path: "index.html",
                mime: "text/html; charset=utf-8",
                bytes: FAKE_INDEX,
            },
            AssetFile {
                path: "js/app.js",
                mime: "text/javascript; charset=utf-8",
                bytes: FAKE_SCRIPT,
            },
        ],
    )
}

async fn web_harness(enabled: bool) -> Harness {
    start_harness(HostOptions {
        web: Some(fake_web(enabled)),
        ..HostOptions::default()
    })
    .await
}

/// Split a raw response into its status line, header text and body.
fn parse(response: &[u8]) -> (String, String, Vec<u8>) {
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("response has a blank line after the head");
    let head = String::from_utf8(response[..split + 2].to_vec()).expect("ascii head");
    let status = head.lines().next().unwrap_or_default().to_string();
    let body = response[split + 4..].to_vec();
    (status, head, body)
}

#[tokio::test]
async fn root_serves_index_with_the_full_header_set() {
    let harness = web_harness(true).await;
    let response = raw_exchange(&harness, &http_head(&harness, "GET", "/", "")).await;
    let (status, head, body) = parse(&response);

    assert_eq!(status, "HTTP/1.1 200 OK");
    assert_eq!(body, FAKE_INDEX);
    assert!(head.contains("Content-Type: text/html; charset=utf-8\r\n"));
    assert!(head.contains(&format!("Content-Length: {}\r\n", FAKE_INDEX.len())));
    assert!(head.contains("Connection: close\r\n"));
    assert!(head.contains(
        "Content-Security-Policy: default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self' wss:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n"
    ));
    assert!(head.contains("X-Content-Type-Options: nosniff\r\n"));
    assert!(head.contains("Referrer-Policy: no-referrer\r\n"));
    assert!(head.contains("Cache-Control: no-store\r\n"));
    assert!(head.contains("Cross-Origin-Opener-Policy: same-origin\r\n"));
    assert!(head.contains("Permissions-Policy: camera=(self), microphone=(), geolocation=()\r\n"));
}

#[tokio::test]
async fn named_assets_use_their_mime_and_query_strings_do_not_change_them() {
    let harness = web_harness(true).await;
    let response = raw_exchange(&harness, &http_head(&harness, "GET", "/js/app.js?x=1", "")).await;
    let (status, head, body) = parse(&response);
    assert_eq!(status, "HTTP/1.1 200 OK");
    assert_eq!(body, FAKE_SCRIPT);
    assert!(head.contains("Content-Type: text/javascript; charset=utf-8\r\n"));
}

#[tokio::test]
async fn head_returns_the_get_headers_without_a_body() {
    let harness = web_harness(true).await;
    let response = raw_exchange(&harness, &http_head(&harness, "HEAD", "/", "")).await;
    let (status, head, body) = parse(&response);
    assert_eq!(status, "HTTP/1.1 200 OK");
    assert!(body.is_empty());
    assert!(head.contains(&format!("Content-Length: {}\r\n", FAKE_INDEX.len())));
    assert!(head.contains("Cache-Control: no-store\r\n"));
}

#[tokio::test]
async fn unknown_paths_get_a_short_404_page() {
    let harness = web_harness(true).await;
    let response = raw_exchange(&harness, &http_head(&harness, "GET", "/missing", "")).await;
    let (status, head, body) = parse(&response);
    assert_eq!(status, "HTTP/1.1 404 Not Found");
    assert!(head.contains("Content-Type: text/html; charset=utf-8\r\n"));
    assert!(String::from_utf8_lossy(&body).contains("Page not found."));
}

#[tokio::test]
async fn traversal_attempts_never_leave_the_asset_table() {
    let harness = web_harness(true).await;
    for path in [
        "/../index.html",
        "/js/../index.html",
        "/%2e%2e/index.html",
        "/js/%2e%2e/index.html",
        "/js//app.js",
        "/js/./app.js",
        "/js\\app.js",
    ] {
        let response = raw_exchange(&harness, &http_head(&harness, "GET", path, "")).await;
        let (status, _, body) = parse(&response);
        assert_eq!(status, "HTTP/1.1 404 Not Found", "{path}");
        assert_ne!(body, FAKE_INDEX, "{path}");
    }
}

#[tokio::test]
async fn other_methods_get_405_with_allow() {
    let harness = web_harness(true).await;
    let response = raw_exchange(
        &harness,
        &http_head(&harness, "POST", "/", "Content-Length: 0\r\n"),
    )
    .await;
    let (status, head, _) = parse(&response);
    assert_eq!(status, "HTTP/1.1 405 Method Not Allowed");
    assert!(head.contains("Allow: GET, HEAD\r\n"));
}

#[tokio::test]
async fn version_json_has_name_version_protocol_web_flag_and_build_only() {
    let harness = web_harness(true).await;
    let response = raw_exchange(&harness, &http_head(&harness, "GET", "/version.json", "")).await;
    let (status, head, body) = parse(&response);
    assert_eq!(status, "HTTP/1.1 200 OK");
    assert!(head.contains("Content-Type: application/json; charset=utf-8\r\n"));
    let expected = format!(
        "{{\"name\":\"DrawerDeck\",\"version\":\"{}\",\"protocol\":1,\"web\":true,\"build\":\"{}\"}}",
        env!("CARGO_PKG_VERSION"),
        deck_host::web::build_id(&fake_web(true).assets)
    );
    assert_eq!(body, expected.as_bytes());
}

#[tokio::test]
async fn oversized_heads_are_refused_with_431() {
    let harness = web_harness(true).await;
    let padding = "a".repeat(9 * 1024);
    let request = http_head(&harness, "GET", "/", &format!("X-Pad: {padding}\r\n"));
    let response = raw_exchange(&harness, &request).await;
    let (status, _, _) = parse(&response);
    assert_eq!(status, "HTTP/1.1 431 Request Header Fields Too Large");
}

#[tokio::test]
async fn browser_upgrade_with_matching_origin_still_speaks_the_protocol() {
    let harness = web_harness(true).await;
    let port = harness.addr.port();
    let mut request = format!("wss://deck.test:{port}/")
        .into_client_request()
        .expect("client request");
    request.headers_mut().insert(
        "Origin",
        format!("https://deck.test:{port}")
            .parse()
            .expect("origin header"),
    );
    let cert_der = harness.identity.cert_der().expect("cert");
    let tls = common::raw_tls(harness.addr, cert_der).await;
    let (mut ws, _) = tokio_tungstenite::client_async(request, tls)
        .await
        .expect("browser upgrade accepted");

    let hello = futures_util::StreamExt::next(&mut ws)
        .await
        .expect("a frame")
        .expect("no websocket error");
    let bytes = match hello {
        tokio_tungstenite::tungstenite::Message::Binary(bytes) => bytes,
        other => panic!("expected a binary ServerHello, got {other:?}"),
    };
    let envelope = Envelope::decode(bytes.as_ref()).expect("envelope");
    assert!(matches!(
        envelope.body,
        Some(envelope::Body::ServerHello(_))
    ));
}

#[tokio::test]
async fn upgrade_with_foreign_origin_is_refused_with_403() {
    let harness = web_harness(true).await;
    let extra = "Upgrade: websocket\r\nConnection: Upgrade\r\nOrigin: https://evil.example\r\n";
    let response = raw_exchange(&harness, &http_head(&harness, "GET", "/", extra)).await;
    let (status, _, body) = parse(&response);
    assert_eq!(status, "HTTP/1.1 403 Forbidden");
    assert!(!body.is_empty());
}

#[tokio::test]
async fn disabled_web_refuses_static_and_browser_upgrades_but_not_native_clients() {
    let harness = web_harness(false).await;

    let response = raw_exchange(&harness, &http_head(&harness, "GET", "/", "")).await;
    let (status, _, body) = parse(&response);
    assert_eq!(status, "HTTP/1.1 503 Service Unavailable");
    assert!(String::from_utf8_lossy(&body).contains("Browser access is off in DrawerDeck"));

    let port = harness.addr.port();
    let extra = format!(
        "Upgrade: websocket\r\nConnection: Upgrade\r\nOrigin: https://deck.test:{port}\r\n"
    );
    let response = raw_exchange(&harness, &http_head(&harness, "GET", "/", &extra)).await;
    let (status, _, _) = parse(&response);
    assert_eq!(status, "HTTP/1.1 503 Service Unavailable");

    // A native client (no Origin) still gets a ServerHello.
    let client = harness.connect().await;
    assert_eq!(client.hello.protocol_version, 1);
}
