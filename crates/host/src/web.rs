//! Browser access on the TLS port: the web client's static files, the small
//! HTTP head reader that lets one listener serve both files and WebSocket
//! upgrades, and the routing rules (Origin check, `web.enabled`).

use std::borrow::Cow;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use deck_protocol::PROTOCOL_VERSION;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

use crate::pairing::ClientKind;
use crate::pictures;

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

/// Largest request head read before the connection is answered with 431.
pub const MAX_HEAD_BYTES: usize = 8 * 1024;
const VERSION_PATH: &str = "/version.json";
const PICTURES_PREFIX: &str = "/pictures/";
const SVG: &str = "image/svg+xml";
const HTML: &str = "text/html; charset=utf-8";
const OFF_MESSAGE: &str = "Browser access is off in DrawerDeck.";

const SECURITY_HEADERS: &[(&str, &str)] = &[
    (
        "Content-Security-Policy",
        "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self' wss:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
    ),
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("Cache-Control", "no-store"),
    ("Cross-Origin-Opener-Policy", "same-origin"),
    (
        "Permissions-Policy",
        "camera=(self), microphone=(), geolocation=()",
    ),
];

/// One file of the web client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetFile {
    pub path: &'static str,
    pub mime: &'static str,
    pub bytes: &'static [u8],
}

/// What the host serves to browsers.
#[derive(Debug, Clone)]
pub struct WebConfig {
    /// When false, browsers get a plain "off" page and cannot pair or connect.
    pub enabled: bool,
    pub assets: Vec<AssetFile>,
    /// `build_id(&assets)`, worked out once when the config is made.
    build: String,
}

impl WebConfig {
    /// The web client compiled into this build.
    pub fn embedded(enabled: bool) -> Self {
        Self::with_assets(enabled, EMBEDDED_FILES.to_vec())
    }

    /// A web client of these files.
    pub fn with_assets(enabled: bool, assets: Vec<AssetFile>) -> Self {
        let build = build_id(&assets);
        Self {
            enabled,
            assets,
            build,
        }
    }

    /// The build of the files served: a page compares it with the one it has, and loads again when it differs.
    pub fn build(&self) -> &str {
        &self.build
    }
}

/// The build of a web client: 16 hex characters of a SHA-256 over its files, each file's name and bytes, in name order.
/// Another build of the files is another build here, so a page that was loaded before the update knows to load again.
pub fn build_id(assets: &[AssetFile]) -> String {
    let mut files: Vec<&AssetFile> = assets.iter().collect();
    files.sort_by(|a, b| a.path.cmp(b.path));
    let mut hasher = Sha256::new();
    for file in files {
        hasher.update((file.path.len() as u64).to_le_bytes());
        hasher.update(file.path.as_bytes());
        hasher.update((file.bytes.len() as u64).to_le_bytes());
        hasher.update(file.bytes);
    }
    hasher
        .finalize()
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl Default for WebConfig {
    fn default() -> Self {
        Self::embedded(true)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    BadRequest,
    Forbidden,
    NotFound,
    MethodNotAllowed,
    HeadersTooLarge,
    Unavailable,
}

impl Status {
    fn line(self) -> &'static str {
        match self {
            Status::Ok => "200 OK",
            Status::BadRequest => "400 Bad Request",
            Status::Forbidden => "403 Forbidden",
            Status::NotFound => "404 Not Found",
            Status::MethodNotAllowed => "405 Method Not Allowed",
            Status::HeadersTooLarge => "431 Request Header Fields Too Large",
            Status::Unavailable => "503 Service Unavailable",
        }
    }
}

/// A complete HTTP response for a static or refused request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: Status,
    pub content_type: &'static str,
    pub body: Cow<'static, [u8]>,
    /// Value of an `Allow` header, sent with 405 only.
    pub allow: Option<&'static str>,
}

impl Response {
    /// A short plain page for refusals and errors.
    pub fn page(status: Status, message: &str) -> Self {
        let body = format!(
            "<!doctype html>\n<html lang=\"en\">\n<meta charset=\"utf-8\">\n<title>DrawerDeck</title>\n<p>{message}</p>\n"
        );
        Self {
            status,
            content_type: HTML,
            body: Cow::Owned(body.into_bytes()),
            allow: None,
        }
    }
}

/// A parsed request head. Header names are matched case-insensitively.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestHead {
    pub method: String,
    pub target: String,
    headers: Vec<(String, String)>,
}

/// Why a request head could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadError {
    Malformed,
    TooLarge,
    Closed,
}

impl HeadError {
    /// The answer to send before closing, if the peer can still read one.
    pub fn response(self) -> Option<Response> {
        match self {
            HeadError::Malformed => Some(Response::page(Status::BadRequest, "Bad request.")),
            HeadError::TooLarge => Some(Response::page(
                Status::HeadersTooLarge,
                "The request headers are too large.",
            )),
            HeadError::Closed => None,
        }
    }
}

impl RequestHead {
    /// Parse the head text, which excludes the blank line that ends it.
    pub fn parse(text: &str) -> Result<Self, HeadError> {
        let mut lines = text.split("\r\n");
        let request_line = lines.next().ok_or(HeadError::Malformed)?;
        let mut parts = request_line.split(' ');
        let (Some(method), Some(target), Some(version), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(HeadError::Malformed);
        };
        if method.is_empty() || target.is_empty() || !version.starts_with("HTTP/1.") {
            return Err(HeadError::Malformed);
        }

        let mut headers = Vec::new();
        for line in lines {
            let (name, value) = line.split_once(':').ok_or(HeadError::Malformed)?;
            if name.is_empty() || name.contains(char::is_whitespace) {
                return Err(HeadError::Malformed);
            }
            headers.push((name.to_string(), value.trim().to_string()));
        }
        for singular in ["host", "origin"] {
            let count = headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case(singular))
                .count();
            if count > 1 {
                return Err(HeadError::Malformed);
            }
        }

        Ok(Self {
            method: method.to_string(),
            target: target.to_string(),
            headers,
        })
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// True when an `Upgrade` header lists `websocket`.
    pub fn is_websocket_upgrade(&self) -> bool {
        self.header("upgrade").is_some_and(|value| {
            value
                .split(',')
                .any(|token| token.trim().eq_ignore_ascii_case("websocket"))
        })
    }
}

/// A request head read from the TLS stream, with every byte read so far. The
/// buffered bytes are replayed to the WebSocket handshake on upgrade.
#[derive(Debug)]
pub struct ReadRequest {
    pub head: RequestHead,
    pub buffered: Vec<u8>,
}

/// Read one request head, never more than `MAX_HEAD_BYTES`.
pub async fn read_request<S>(stream: &mut S) -> Result<ReadRequest, HeadError>
where
    S: AsyncRead + Unpin,
{
    let mut buffered: Vec<u8> = Vec::with_capacity(1024);
    loop {
        if let Some(end) = find_head_end(&buffered) {
            let text = std::str::from_utf8(&buffered[..end]).map_err(|_| HeadError::Malformed)?;
            let head = RequestHead::parse(text)?;
            return Ok(ReadRequest { head, buffered });
        }
        if buffered.len() >= MAX_HEAD_BYTES {
            return Err(HeadError::TooLarge);
        }
        let room = (MAX_HEAD_BYTES - buffered.len()).min(1024);
        let mut chunk = [0u8; 1024];
        let read = stream
            .read(&mut chunk[..room])
            .await
            .map_err(|_| HeadError::Closed)?;
        if read == 0 {
            return Err(HeadError::Closed);
        }
        buffered.extend_from_slice(&chunk[..read]);
    }
}

/// Index of the `\r\n\r\n` that ends the head.
fn find_head_end(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|window| window == b"\r\n\r\n")
}

/// Replays `prefix` before reading from `inner`. Writes go straight to `inner`.
pub struct PrefixedStream<S> {
    prefix: Vec<u8>,
    offset: usize,
    inner: S,
}

impl<S> PrefixedStream<S> {
    pub fn new(prefix: Vec<u8>, inner: S) -> Self {
        Self {
            prefix,
            offset: 0,
            inner,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for PrefixedStream<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = &mut *self;
        if this.offset < this.prefix.len() {
            let remaining = &this.prefix[this.offset..];
            let count = remaining.len().min(buf.remaining());
            buf.put_slice(&remaining[..count]);
            this.offset += count;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut this.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for PrefixedStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// What to do with a request: run the WebSocket protocol (with the client kind
/// the Origin header implies), or send a response and close.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    WebSocket(ClientKind),
    Respond(Response),
}

pub fn route(head: &RequestHead, web: &WebConfig) -> Route {
    if head.method == "GET" && head.is_websocket_upgrade() {
        return route_websocket(head, web);
    }
    Route::Respond(static_response(head, web))
}

/// Native clients send no Origin. A browser always sends one, and it must be
/// this host's own `https://<host>` or the upgrade is refused.
fn route_websocket(head: &RequestHead, web: &WebConfig) -> Route {
    let Some(origin) = head.header("origin") else {
        return Route::WebSocket(ClientKind::Native);
    };
    let same_origin = head
        .header("host")
        .is_some_and(|host| origin == format!("https://{host}"));
    if !same_origin {
        return Route::Respond(Response::page(Status::Forbidden, "Forbidden."));
    }
    if !web.enabled {
        return Route::Respond(Response::page(Status::Unavailable, OFF_MESSAGE));
    }
    Route::WebSocket(ClientKind::Browser)
}

/// The response for a request that is not a WebSocket upgrade. Depends only on
/// the method and the path, never on the query string.
pub fn static_response(head: &RequestHead, web: &WebConfig) -> Response {
    if head.method != "GET" && head.method != "HEAD" {
        return Response {
            allow: Some("GET, HEAD"),
            ..Response::page(Status::MethodNotAllowed, "Method not allowed.")
        };
    }
    if !web.enabled {
        return Response::page(Status::Unavailable, OFF_MESSAGE);
    }
    if !head.target.starts_with('/') {
        return Response::page(Status::BadRequest, "Bad request.");
    }
    let path = head.target.split(['?', '#']).next().unwrap_or("");
    if path == VERSION_PATH {
        return version_response(web.build());
    }
    if let Some(file) = path.strip_prefix(PICTURES_PREFIX) {
        return match pictures::svg_for(file) {
            Some(svg) => Response {
                status: Status::Ok,
                content_type: SVG,
                body: Cow::Owned(svg.into_bytes()),
                allow: None,
            },
            None => not_found(),
        };
    }
    let Some(key) = asset_key(path) else {
        return not_found();
    };
    match web.assets.iter().find(|file| file.path == key) {
        Some(file) => Response {
            status: Status::Ok,
            content_type: file.mime,
            body: Cow::Borrowed(file.bytes),
            allow: None,
        },
        None => not_found(),
    }
}

fn not_found() -> Response {
    Response::page(Status::NotFound, "Page not found.")
}

/// Map a request path to an asset key. `/` is the index page. Empty, `.` and
/// `..` segments, backslashes, control characters and percent signs are
/// refused outright; nothing is decoded.
fn asset_key(path: &str) -> Option<&str> {
    let relative = path.strip_prefix('/')?;
    if relative.is_empty() {
        return Some("index.html");
    }
    let unsafe_segment = relative.split('/').any(|segment| {
        segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment
                .bytes()
                .any(|byte| byte == b'\\' || byte == b'%' || byte < 0x20 || byte == 0x7f)
    });
    (!unsafe_segment).then_some(relative)
}

fn version_response(build: &str) -> Response {
    let body = format!(
        "{{\"name\":\"DrawerDeck\",\"version\":\"{}\",\"protocol\":{PROTOCOL_VERSION},\"web\":true,\"build\":\"{build}\"}}",
        env!("CARGO_PKG_VERSION")
    );
    Response {
        status: Status::Ok,
        content_type: "application/json; charset=utf-8",
        body: Cow::Owned(body.into_bytes()),
        allow: None,
    }
}

/// The full wire bytes of a response. HEAD keeps the headers, including the
/// length of the body it would have sent, and drops the body.
pub fn serialize(response: &Response, head_only: bool) -> Vec<u8> {
    let mut out = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status.line(),
        response.content_type,
        response.body.len()
    );
    if let Some(allow) = response.allow {
        out.push_str(&format!("Allow: {allow}\r\n"));
    }
    for (name, value) in SECURITY_HEADERS {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    if !head_only {
        bytes.extend_from_slice(&response.body);
    }
    bytes
}

/// Send a response and close the write side.
pub async fn write_response<S>(
    stream: &mut S,
    response: &Response,
    head_only: bool,
) -> io::Result<()>
where
    S: AsyncWrite + Unpin,
{
    stream.write_all(&serialize(response, head_only)).await?;
    stream.flush().await?;
    stream.shutdown().await
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE_INDEX: &[u8] = b"<!doctype html><p>index</p>";
    const FAKE_SCRIPT: &[u8] = b"console.log('x');";

    fn fake_web(enabled: bool) -> WebConfig {
        WebConfig::with_assets(
            enabled,
            vec![
                AssetFile {
                    path: "index.html",
                    mime: HTML,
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

    fn head(text: &str) -> RequestHead {
        RequestHead::parse(text).expect("head parses")
    }

    fn status_of(route: Route) -> Status {
        match route {
            Route::Respond(response) => response.status,
            other => panic!("expected a response, got {other:?}"),
        }
    }

    #[test]
    fn parses_method_target_and_case_insensitive_headers() {
        let parsed =
            head("GET /js/app.js?v=1 HTTP/1.1\r\nHost: 192.168.1.5:47653\r\nuser-agent: x");
        assert_eq!(parsed.method, "GET");
        assert_eq!(parsed.target, "/js/app.js?v=1");
        assert_eq!(parsed.header("HOST"), Some("192.168.1.5:47653"));
        assert_eq!(parsed.header("User-Agent"), Some("x"));
        assert_eq!(parsed.header("missing"), None);
    }

    #[test]
    fn rejects_malformed_heads() {
        for text in [
            "GET /",
            "GET / HTTP/1.1 extra",
            "GET / SPDY/3",
            "GET / HTTP/1.1\r\nNoColonHere",
            "GET / HTTP/1.1\r\nBad Name: x",
            "GET / HTTP/1.1\r\nHost: a\r\nHost: b",
            "GET / HTTP/1.1\r\nOrigin: a\r\norigin: b",
        ] {
            assert_eq!(
                RequestHead::parse(text),
                Err(HeadError::Malformed),
                "{text:?}"
            );
        }
    }

    #[test]
    fn detects_websocket_upgrade_tokens() {
        assert!(head("GET / HTTP/1.1\r\nUpgrade: WebSocket").is_websocket_upgrade());
        assert!(head("GET / HTTP/1.1\r\nUpgrade: h2c, websocket").is_websocket_upgrade());
        assert!(!head("GET / HTTP/1.1\r\nUpgrade: h2c").is_websocket_upgrade());
        assert!(!head("GET / HTTP/1.1").is_websocket_upgrade());
    }

    #[test]
    fn serves_index_for_root_and_named_assets() {
        let web = fake_web(true);
        for (target, body, mime) in [
            ("/", FAKE_INDEX, HTML),
            ("/index.html?cache=0", FAKE_INDEX, HTML),
            ("/js/app.js", FAKE_SCRIPT, "text/javascript; charset=utf-8"),
        ] {
            let Route::Respond(response) = route(&head(&format!("GET {target} HTTP/1.1")), &web)
            else {
                panic!("static request must not upgrade: {target}");
            };
            assert_eq!(response.status, Status::Ok, "{target}");
            assert_eq!(response.body.as_ref(), body, "{target}");
            assert_eq!(response.content_type, mime, "{target}");
        }
    }

    #[test]
    fn a_picture_is_served_as_a_small_svg_file_with_the_same_headers() {
        let web = fake_web(true);
        let Route::Respond(response) = route(&head("GET /pictures/star.svg HTTP/1.1"), &web) else {
            panic!("a picture request must not upgrade");
        };
        assert_eq!(response.status, Status::Ok);
        assert_eq!(response.content_type, "image/svg+xml");
        assert!(String::from_utf8_lossy(&response.body).starts_with("<svg "));
        let wire = String::from_utf8_lossy(&serialize(&response, false)).into_owned();
        assert!(wire.contains("Cache-Control: no-store\r\n"), "{wire}");
        assert!(
            wire.contains("X-Content-Type-Options: nosniff\r\n"),
            "{wire}"
        );
    }

    #[test]
    fn a_picture_the_library_does_not_have_is_not_found() {
        let web = fake_web(true);
        for target in [
            "/pictures/no-such-picture.svg",
            "/pictures/star.png",
            "/pictures/../index.html",
            "/pictures/%2e%2e/index.html",
            "/pictures/",
        ] {
            let Route::Respond(response) = route(&head(&format!("GET {target} HTTP/1.1")), &web)
            else {
                panic!("static request must not upgrade: {target}");
            };
            assert_eq!(response.status, Status::NotFound, "{target}");
        }
    }

    #[test]
    fn pictures_are_off_with_browser_access_off() {
        let web = fake_web(false);
        assert_eq!(
            status_of(route(&head("GET /pictures/star.svg HTTP/1.1"), &web)),
            Status::Unavailable
        );
    }

    #[test]
    fn unknown_and_unsafe_paths_are_not_found() {
        let web = fake_web(true);
        for target in [
            "/missing",
            "/js/",
            "/js/../index.html",
            "/./index.html",
            "/js//app.js",
            "/%2e%2e/index.html",
            "/js%2fapp.js",
            "/js\\app.js",
            "/index.html/",
            "/js/app.js%00",
        ] {
            let response = static_response(&head(&format!("GET {target} HTTP/1.1")), &web);
            assert_eq!(response.status, Status::NotFound, "{target}");
        }
    }

    #[test]
    fn head_and_get_share_status_and_other_methods_get_405() {
        let web = fake_web(true);
        assert_eq!(status_of(route(&head("HEAD / HTTP/1.1"), &web)), Status::Ok);
        let response = static_response(&head("POST / HTTP/1.1"), &web);
        assert_eq!(response.status, Status::MethodNotAllowed);
        assert_eq!(response.allow, Some("GET, HEAD"));
        assert_eq!(
            status_of(route(&head("DELETE /js/app.js HTTP/1.1"), &web)),
            Status::MethodNotAllowed
        );
    }

    #[test]
    fn version_json_reports_name_version_protocol_web_flag_and_build() {
        let web = fake_web(true);
        let response = static_response(&head("GET /version.json HTTP/1.1"), &web);
        assert_eq!(response.status, Status::Ok);
        let expected = format!(
            "{{\"name\":\"DrawerDeck\",\"version\":\"{}\",\"protocol\":1,\"web\":true,\"build\":\"{}\"}}",
            env!("CARGO_PKG_VERSION"),
            build_id(&web.assets)
        );
        assert_eq!(response.body.as_ref(), expected.as_bytes());
    }

    #[test]
    fn build_is_sixteen_hex_characters_of_the_files_names_and_bytes_in_name_order() {
        let web = fake_web(true);
        let build = web.build();
        assert_eq!(build.len(), 16, "{build}");
        assert!(
            build
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "{build}"
        );
        assert_eq!(build, build_id(&web.assets));

        let mut reversed = web.assets.clone();
        reversed.reverse();
        assert_eq!(
            build_id(&reversed),
            build,
            "the order the files are listed in does not count"
        );

        let mut changed = web.assets.clone();
        changed[1].bytes = b"console.log('y');";
        assert_ne!(build_id(&changed), build, "a changed byte is another build");

        let mut renamed = web.assets.clone();
        renamed[1].path = "js/other.js";
        assert_ne!(build_id(&renamed), build, "a renamed file is another build");
    }

    #[test]
    fn the_embedded_client_has_a_build_of_its_own() {
        let build = WebConfig::embedded(true).build().to_string();
        assert_eq!(build.len(), 16);
        assert_eq!(build, build_id(EMBEDDED_FILES));
    }

    #[test]
    fn disabled_web_answers_static_requests_with_the_off_page() {
        let web = fake_web(false);
        let response = static_response(&head("GET / HTTP/1.1"), &web);
        assert_eq!(response.status, Status::Unavailable);
        let text = String::from_utf8_lossy(&response.body);
        assert!(text.contains("Browser access is off in DrawerDeck"));
        assert_eq!(
            static_response(&head("GET /version.json HTTP/1.1"), &web).status,
            Status::Unavailable
        );
    }

    #[test]
    fn native_upgrade_without_origin_is_a_native_websocket() {
        let text = "GET / HTTP/1.1\r\nHost: 10.0.0.2:47653\r\nUpgrade: websocket";
        assert_eq!(
            route(&head(text), &fake_web(true)),
            Route::WebSocket(ClientKind::Native)
        );
        assert_eq!(
            route(&head(text), &fake_web(false)),
            Route::WebSocket(ClientKind::Native),
            "other kinds of client are not affected by web.enabled"
        );
    }

    #[test]
    fn browser_upgrade_needs_matching_origin_and_web_enabled() {
        let good = "GET / HTTP/1.1\r\nHost: 10.0.0.2:47653\r\nUpgrade: websocket\r\nOrigin: https://10.0.0.2:47653";
        assert_eq!(
            route(&head(good), &fake_web(true)),
            Route::WebSocket(ClientKind::Browser)
        );

        let wrong_origin = "GET / HTTP/1.1\r\nHost: 10.0.0.2:47653\r\nUpgrade: websocket\r\nOrigin: https://evil.example";
        assert_eq!(
            status_of(route(&head(wrong_origin), &fake_web(true))),
            Status::Forbidden
        );

        let http_origin = "GET / HTTP/1.1\r\nHost: 10.0.0.2:47653\r\nUpgrade: websocket\r\nOrigin: http://10.0.0.2:47653";
        assert_eq!(
            status_of(route(&head(http_origin), &fake_web(true))),
            Status::Forbidden
        );

        let no_host = "GET / HTTP/1.1\r\nUpgrade: websocket\r\nOrigin: https://10.0.0.2:47653";
        assert_eq!(
            status_of(route(&head(no_host), &fake_web(true))),
            Status::Forbidden
        );

        assert_eq!(
            status_of(route(&head(good), &fake_web(false))),
            Status::Unavailable
        );
    }

    #[test]
    fn non_get_upgrade_is_not_a_websocket() {
        let text = "POST / HTTP/1.1\r\nHost: a\r\nUpgrade: websocket";
        assert_eq!(
            status_of(route(&head(text), &fake_web(true))),
            Status::MethodNotAllowed
        );
    }

    #[test]
    fn serialized_response_has_security_headers_and_body_only_for_get() {
        let response = static_response(&head("GET / HTTP/1.1"), &fake_web(true));
        let full = String::from_utf8(serialize(&response, false)).expect("ascii head");
        assert!(full.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(full.contains("Content-Length: 27\r\n"));
        assert!(full.contains("Cache-Control: no-store\r\n"));
        assert!(full.contains("X-Content-Type-Options: nosniff\r\n"));
        assert!(full.contains("Referrer-Policy: no-referrer\r\n"));
        assert!(full.contains("Cross-Origin-Opener-Policy: same-origin\r\n"));
        assert!(
            full.contains("Permissions-Policy: camera=(self), microphone=(), geolocation=()\r\n")
        );
        assert!(full.contains("frame-ancestors 'none'"));
        assert!(full.ends_with("<p>index</p>"));

        let head_only = String::from_utf8(serialize(&response, true)).expect("ascii head");
        assert!(head_only.contains("Content-Length: 27\r\n"));
        assert!(head_only.ends_with("\r\n\r\n"));
    }

    #[test]
    fn allow_header_only_on_405() {
        let response = static_response(&head("PUT / HTTP/1.1"), &fake_web(true));
        let text = String::from_utf8(serialize(&response, false)).expect("ascii head");
        assert!(text.starts_with("HTTP/1.1 405 Method Not Allowed\r\n"));
        assert!(text.contains("Allow: GET, HEAD\r\n"));
    }

    #[tokio::test]
    async fn read_request_stops_at_the_blank_line_and_keeps_buffered_bytes() {
        let bytes = b"GET /a HTTP/1.1\r\nHost: h\r\n\r\nEXTRA".to_vec();
        let mut reader: &[u8] = &bytes;
        let read = read_request(&mut reader).await.expect("head reads");
        assert_eq!(read.head.target, "/a");
        assert!(read.buffered.ends_with(b"EXTRA"));
    }

    #[tokio::test]
    async fn read_request_refuses_oversized_and_truncated_heads() {
        let mut huge = b"GET / HTTP/1.1\r\nX-Pad: ".to_vec();
        huge.resize(MAX_HEAD_BYTES + 10, b'a');
        let mut reader: &[u8] = &huge;
        assert_eq!(
            read_request(&mut reader).await.err(),
            Some(HeadError::TooLarge)
        );

        let mut truncated: &[u8] = b"GET / HTTP/1.1\r\nHost: h";
        assert_eq!(
            read_request(&mut truncated).await.err(),
            Some(HeadError::Closed)
        );
    }

    #[tokio::test]
    async fn prefixed_stream_replays_prefix_then_inner() {
        let inner: &[u8] = b"world";
        let mut stream = PrefixedStream::new(b"hello ".to_vec(), inner);
        let mut out = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut stream, &mut out)
            .await
            .expect("read");
        assert_eq!(out, b"hello world");
    }
}
