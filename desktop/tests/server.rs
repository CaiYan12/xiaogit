//! 内置服务的 HTTP 契约测试（黑盒：真实 TCP 请求，仅通过公开的 HTTP 行为断言）。

#[path = "../src/server.rs"]
mod server;

#[allow(dead_code)]
#[path = "../src/lucide.rs"]
mod lucide;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use server::{serve, Options};

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(field, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

fn request(port: u16, method: &str, path: &str, headers: &[(&str, &str)]) -> Reply {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to built-in service");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut raw = format!("{method} {path} HTTP/1.1\r\n");
    if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("Host")) {
        raw.push_str(&format!("Host: 127.0.0.1:{port}\r\n"));
    }
    for (name, value) in headers {
        raw.push_str(&format!("{name}: {value}\r\n"));
    }
    if method == "POST" && !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("Content-Length")) {
        raw.push_str("Content-Length: 0\r\n");
    }
    raw.push_str("Connection: close\r\n\r\n");
    stream.write_all(raw.as_bytes()).unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let text = String::from_utf8_lossy(&response).into_owned();
    let (head, body) = text
        .split_once("\r\n\r\n")
        .expect("response has head and body");
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .expect("status line");
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
        .collect();
    Reply {
        status,
        headers,
        body: body.to_string(),
    }
}

fn start(options: Options) -> (server::RunningServer, u16) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind test listener");
    let running = serve(listener, options);
    let port = running.port();
    (running, port)
}

fn options(ready: bool) -> Options {
    Options {
        ready,
        test_routes: true,
        on_focus: Arc::new(|| {}),
    }
}

#[test]
fn status_reports_ready_from_startup_key() {
    let (_running, port) = start(options(true));
    let reply = request(port, "GET", "/status", &[]);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("Content-Type"), Some("application/json"));
    assert_eq!(reply.header("Cache-Control"), Some("no-store"));
    assert_eq!(reply.body, r#"{"ready":true}"#);
}

#[test]
fn status_reports_not_ready_when_key_missing() {
    let (_running, port) = start(options(false));
    let reply = request(port, "GET", "/status", &[]);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, r#"{"ready":false}"#);
}

#[test]
fn status_ignores_query_string() {
    let (_running, port) = start(options(false));
    let reply = request(port, "GET", "/status?t=1", &[]);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, r#"{"ready":false}"#);
}

#[test]
fn root_serves_embedded_index_html() {
    let (_running, port) = start(options(false));
    let reply = request(port, "GET", "/", &[]);
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.header("Content-Type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(reply.header("Cache-Control"), None);
    let expected = include_bytes!("../../public/index.html");
    assert_eq!(reply.body.as_bytes(), expected);
    assert!(reply.body.contains("<title>小Git书 · 发现开源好物</title>"));
    assert!(reply.body.contains(r#"href="/style.css""#));
    assert!(reply.body.contains(r#"src="/icons.js""#));
    assert!(reply.body.contains(r#"src="/app.js""#));
}

#[test]
fn static_routes_serve_embedded_upstream_files() {
    let (_running, port) = start(options(false));
    let cases: [(&str, &str, &[u8]); 3] = [
        ("/app.js", "text/javascript; charset=utf-8", include_bytes!("../../public/app.js")),
        ("/style.css", "text/css; charset=utf-8", include_bytes!("../../public/style.css")),
        ("/data.json", "application/json; charset=utf-8", include_bytes!("../../public/data.json")),
    ];
    for (path, content_type, expected) in cases {
        let reply = request(port, "GET", path, &[]);
        assert_eq!(reply.status, 200, "{path}");
        assert_eq!(reply.header("Content-Type"), Some(content_type), "{path}");
        assert_eq!(reply.header("Cache-Control"), None, "{path}");
        assert_eq!(
            reply.header("Content-Length"),
            Some(expected.len().to_string().as_str()),
            "{path} should send Content-Length, not chunked encoding"
        );
        assert_eq!(
            reply.body.as_bytes(),
            expected,
            "{path} body differs from upstream file"
        );
    }
}

#[test]
fn icons_route_serves_lucide_javascript() {
    let (_running, port) = start(options(false));
    let reply = request(port, "GET", "/icons.js", &[]);
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.header("Content-Type"),
        Some("text/javascript; charset=utf-8")
    );
    assert_eq!(reply.header("Cache-Control"), None);
    assert!(reply.body.contains("lucide"), "icons.js must contain lucide");
    assert!(reply.body.contains("createIcons"), "icons.js must expose createIcons");
    // 与 build.rs 选中的同一来源逐字节一致（node_modules 优先，缺失时 vendor）。
    let source = lucide::js(Path::new(env!("CARGO_MANIFEST_DIR")));
    let expected = std::fs::read(&source).expect("read selected lucide source");
    assert_eq!(
        reply.body.as_bytes(),
        expected.as_slice(),
        "icons.js must be an unmodified copy of {}",
        source.display()
    );
}

#[test]
fn embedded_license_is_bundled() {
    assert!(server::LUCIDE_LICENSE.contains("ISC License"));
    assert!(server::LUCIDE_LICENSE.contains("Lucide Icons"));
}

#[test]
fn embedded_data_has_24_featured_projects() {
    let (_running, port) = start(options(false));
    let reply = request(port, "GET", "/data.json", &[]);
    assert_eq!(reply.status, 200);
    let projects: Vec<serde_json::Value> = serde_json::from_str(&reply.body).expect("valid JSON array");
    assert_eq!(projects.len(), 24);
    for project in &projects {
        assert!(project["id"].as_str().is_some_and(|id| id.contains('/')));
        assert!(project["cat"].as_str().is_some());
    }
}

#[test]
fn static_routes_ignore_query_string() {
    let (_running, port) = start(options(false));
    for path in ["/?v=1", "/style.css?v=2", "/data.json?t=3", "/icons.js?x=1", "/app.js?y=2"] {
        let reply = request(port, "GET", path, &[]);
        assert_eq!(reply.status, 200, "{path}");
    }
}

#[test]
fn static_routes_enforce_host_check() {
    let (_running, port) = start(options(false));
    let reply = request(port, "GET", "/", &[("Host", "evil.example")]);
    assert_eq!(reply.status, 403);
    assert_eq!(reply.body, "{}");
}

#[test]
fn unknown_path_returns_404_empty_json() {
    let (_running, port) = start(options(false));
    let reply = request(port, "GET", "/no-such-route", &[]);
    assert_eq!(reply.status, 404);
    assert_eq!(reply.header("Content-Type"), Some("application/json"));
    assert_eq!(reply.header("Cache-Control"), Some("no-store"));
    assert_eq!(reply.body, "{}");
}

#[test]
fn mismatched_host_returns_403_json() {
    let (_running, port) = start(options(false));
    for host in [
        format!("localhost:{port}"),
        "127.0.0.1:5178".to_string(),
        "evil.example".to_string(),
        format!("127.0.0.1:{}", port + 1),
    ] {
        let reply = request(port, "GET", "/status", &[("Host", &host)]);
        assert_eq!(reply.status, 403, "host {host}");
        assert_eq!(reply.header("Content-Type"), Some("application/json"));
        assert_eq!(reply.header("Cache-Control"), Some("no-store"));
        assert_eq!(reply.body, "{}");
    }
}

#[test]
fn duplicate_host_header_returns_403() {
    let (_running, port) = start(options(false));
    let host = format!("127.0.0.1:{port}");
    let reply = request(
        port,
        "GET",
        "/status",
        &[("Host", &host), ("Host", "evil.example")],
    );
    assert_eq!(reply.status, 403);
    assert_eq!(reply.body, "{}");
}

#[test]
fn cross_site_fetch_returns_403_json() {
    let (_running, port) = start(options(false));
    let reply = request(
        port,
        "GET",
        "/status",
        &[("Sec-Fetch-Site", "cross-site")],
    );
    assert_eq!(reply.status, 403);
    assert_eq!(reply.header("Content-Type"), Some("application/json"));
    assert_eq!(reply.header("Cache-Control"), Some("no-store"));
    assert_eq!(reply.body, "{}");
}

#[test]
fn same_origin_fetch_is_allowed() {
    let (_running, port) = start(options(false));
    let reply = request(
        port,
        "GET",
        "/status",
        &[("Sec-Fetch-Site", "same-origin")],
    );
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, r#"{"ready":false}"#);
}

fn focus_counter() -> (Arc<AtomicUsize>, Options) {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let options = Options {
        ready: false,
        test_routes: false,
        on_focus: Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }),
    };
    (calls, options)
}

#[test]
fn focus_post_invokes_handler_and_returns_json() {
    let (calls, options) = focus_counter();
    let (_running, port) = start(options);

    let reply = request(port, "POST", "/focus", &[]);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("Content-Type"), Some("application/json"));
    assert_eq!(reply.header("Cache-Control"), Some("no-store"));
    assert_eq!(reply.body, "{}");
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let origin = format!("http://127.0.0.1:{port}");
    let reply = request(port, "POST", "/focus", &[("Origin", &origin)]);
    assert_eq!(reply.status, 200);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn focus_rejects_foreign_origin() {
    let (calls, options) = focus_counter();
    let (_running, port) = start(options);
    let reply = request(
        port,
        "POST",
        "/focus",
        &[("Origin", "http://evil.example")],
    );
    assert_eq!(reply.status, 403);
    assert_eq!(reply.header("Content-Type"), Some("application/json"));
    assert_eq!(reply.body, "{}");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn focus_requires_post() {
    let (calls, options) = focus_counter();
    let (_running, port) = start(options);
    let reply = request(port, "GET", "/focus", &[]);
    assert_eq!(reply.status, 404);
    assert_eq!(reply.body, "{}");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn request_focus_wakes_running_instance() {
    let (calls, options) = focus_counter();
    let (_running, port) = start(options);
    assert!(server::request_focus(port));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn request_focus_fails_when_nothing_listens() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    assert!(!server::request_focus(port));
}

#[test]
fn slow_request_does_not_block_other_requests() {
    let (_running, port) = start(options(false));
    let slow = thread::spawn(move || request(port, "GET", "/__slow?ms=1200", &[]));
    thread::sleep(Duration::from_millis(150));

    let started = Instant::now();
    let status = request(port, "GET", "/status", &[]);
    let elapsed = started.elapsed();
    assert_eq!(status.status, 200);
    assert!(
        elapsed < Duration::from_millis(600),
        "/status took {elapsed:?} while a slow request was pending"
    );

    let slow_reply = slow.join().unwrap();
    assert_eq!(slow_reply.status, 200);
    assert_eq!(slow_reply.header("Content-Type"), Some("application/json"));
    assert_eq!(slow_reply.body, "{}");
}

#[test]
fn slow_route_hidden_when_test_routes_disabled() {
    let (calls, mut options) = focus_counter();
    options.test_routes = false;
    let (_running, port) = start(options);
    let reply = request(port, "GET", "/__slow?ms=0", &[]);
    assert_eq!(reply.status, 404);
    assert_eq!(reply.body, "{}");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn bind_reports_occupied_port_without_changing_port() {
    let occupied = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = occupied.local_addr().unwrap().port();
    let err = server::bind(port).expect_err("port is occupied by another program");
    assert_eq!(err.port, port);
    assert_eq!(err.kind, std::io::ErrorKind::AddrInUse);
    let message = err.to_string();
    assert!(message.contains(&format!("127.0.0.1:{port}")), "message: {message}");
    assert!(message.contains("占用"), "message: {message}");
    drop(occupied);
}

#[test]
fn port_override_honors_env_and_falls_back() {
    std::env::set_var(server::PORT_ENV, "18080");
    assert_eq!(server::configured_port(), 18080);
    std::env::set_var(server::PORT_ENV, "0");
    assert_eq!(server::configured_port(), server::DEFAULT_PORT);
    std::env::set_var(server::PORT_ENV, "not-a-port");
    assert_eq!(server::configured_port(), server::DEFAULT_PORT);
    std::env::remove_var(server::PORT_ENV);
    assert_eq!(server::configured_port(), server::DEFAULT_PORT);
    assert_eq!(server::parse_port(Some(" 18555 ")), 18555);
}
