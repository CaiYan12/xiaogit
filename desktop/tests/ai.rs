//! `/ai` 代理的 HTTP 契约测试（黑盒：真实 TCP 请求 + 本地假 DeepSeek 上游）。

#[allow(dead_code)]
#[path = "../src/server.rs"]
mod server;

#[allow(dead_code)]
#[path = "../src/ai.rs"]
mod ai;

#[allow(dead_code)]
#[path = "../src/github.rs"]
mod github;

#[allow(dead_code)]
#[path = "../src/version.rs"]
mod version;

#[allow(dead_code)]
#[path = "../src/http.rs"]
mod http;

use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use server::Options;

mod common;
use common::{header_value, request, request_body, Reply};

fn start_ai(api_key: Option<&str>, config: ai::Config) -> (server::RunningServer, u16) {
    common::start(Options {
        api_key: api_key.map(str::to_string),
        test_routes: false,
        on_focus: Arc::new(|| {}),
        github: Default::default(),
        ai: config,
    })
}

#[derive(Clone, Debug)]
struct Recorded {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Recorded {
    fn header(&self, name: &str) -> Option<&str> {
        header_value(&self.headers, name)
    }
}

/// 本地假 DeepSeek 上游：记录请求（含请求体）并按处理器返回响应。
struct MockUpstream {
    port: u16,
    requests: Arc<Mutex<Vec<Recorded>>>,
    server: Arc<tiny_http::Server>,
    thread: Option<thread::JoinHandle<()>>,
}

impl MockUpstream {
    fn start<F>(handler: F) -> Self
    where
        F: Fn(&Recorded) -> (u16, String) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind mock listener");
        let port = listener.local_addr().unwrap().port();
        let server = Arc::new(tiny_http::Server::from_listener(listener, None).unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let requests_for_thread = Arc::clone(&requests);
        let server_for_thread = Arc::clone(&server);
        let handler = Arc::new(handler);
        let thread = thread::spawn(move || {
            while let Ok(mut request) = server_for_thread.recv() {
                let mut body = String::new();
                let _ = request.as_reader().read_to_string(&mut body);
                let recorded = Recorded {
                    method: request.method().as_str().to_string(),
                    url: request.url().to_string(),
                    headers: request
                        .headers()
                        .iter()
                        .map(|header| {
                            (
                                header.field.as_str().as_str().to_string(),
                                header.value.as_str().to_string(),
                            )
                        })
                        .collect(),
                    body,
                };
                requests_for_thread.lock().unwrap().push(recorded.clone());
                let (status, response_body) = handler(&recorded);
                let response = tiny_http::Response::from_string(response_body)
                    .with_status_code(tiny_http::StatusCode(status))
                    .with_header(
                        tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap(),
                    );
                let _ = request.respond(response);
            }
        });
        Self {
            port,
            requests,
            server,
            thread: Some(thread),
        }
    }

    fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn requests(&self) -> Vec<Recorded> {
        self.requests.lock().unwrap().clone()
    }
}

impl Drop for MockUpstream {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn config_for(upstream: &MockUpstream) -> ai::Config {
    ai::Config {
        base_url: upstream.base_url(),
        ..ai::Config::default()
    }
}

const MESSAGES: &str = r#"[{"role":"user","content":"你好"}]"#;

const OK_BODY: &str = r#"{"id":"x","model":"deepseek-flash","choices":[{"index":0,"message":{"role":"assistant","content":"你好，世界","reasoning_content":"先想一想"}}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}}"#;

fn post_ai(port: u16, body: &str) -> Reply {
    let origin = format!("http://127.0.0.1:{port}");
    request_body(
        port,
        "POST",
        "/ai",
        &[("Origin", &origin), ("Content-Type", "application/json")],
        body.as_bytes(),
    )
}

fn assert_json_headers(reply: &Reply) {
    assert_eq!(reply.header("Content-Type"), Some("application/json"));
    assert_eq!(reply.header("Cache-Control"), Some("no-store"));
}

#[test]
fn ai_rejects_non_post_foreign_origin_and_non_json_content_type() {
    let upstream = MockUpstream::start(|_| (200, OK_BODY.to_string()));
    let (_running, port) = start_ai(None, config_for(&upstream));
    let origin = format!("http://127.0.0.1:{port}");
    let body = format!(r#"{{"messages":{MESSAGES},"key":"k"}}"#);

    // GET /ai
    let reply = request(port, "GET", "/ai", &[]);
    assert_eq!(reply.status, 403);
    assert_json_headers(&reply);
    assert_eq!(reply.body, "{}");

    // 跨站 Origin
    let reply = request_body(
        port,
        "POST",
        "/ai",
        &[
            ("Origin", "http://evil.example"),
            ("Content-Type", "application/json"),
        ],
        body.as_bytes(),
    );
    assert_eq!(reply.status, 403);
    assert_eq!(reply.body, "{}");

    // 缺少 Origin
    let reply = request_body(
        port,
        "POST",
        "/ai",
        &[("Content-Type", "application/json")],
        body.as_bytes(),
    );
    assert_eq!(reply.status, 403);
    assert_eq!(reply.body, "{}");

    // 缺少 Content-Type / 非 application/json / 带参数
    for headers in [
        vec![("Origin", origin.as_str())],
        vec![("Origin", origin.as_str()), ("Content-Type", "text/plain")],
        vec![
            ("Origin", origin.as_str()),
            ("Content-Type", "application/json; charset=utf-8"),
        ],
    ] {
        let reply = request_body(port, "POST", "/ai", &headers, body.as_bytes());
        assert_eq!(reply.status, 403, "headers {headers:?}");
        assert_json_headers(&reply);
        assert_eq!(reply.body, "{}");
    }

    assert!(upstream.requests().is_empty());
}

#[test]
fn ai_rejected_post_with_body_returns_clean_403_without_connection_reset() {
    let upstream = MockUpstream::start(|_| (200, OK_BODY.to_string()));
    let (_running, port) = start_ai(None, config_for(&upstream));

    // 提前返回 403 前丢弃未读请求体：客户端应能完整读到 403 响应，而不是连接被重置。
    for attempt in 0..20 {
        let reply = request_body(
            port,
            "POST",
            "/ai",
            &[
                ("Origin", "http://evil.example"),
                ("Content-Type", "application/json"),
            ],
            br#"{"messages":[{"role":"user","content":"hi"}]}"#,
        );
        assert_eq!(reply.status, 403, "attempt {attempt}");
        assert_json_headers(&reply);
        assert_eq!(reply.body, "{}", "attempt {attempt}");
    }
    assert!(upstream.requests().is_empty());
}

#[test]
fn ai_rejects_body_over_35000_bytes_with_413() {
    let upstream = MockUpstream::start(|_| (200, OK_BODY.to_string()));
    let (_running, port) = start_ai(None, config_for(&upstream));

    let reply = post_ai(port, &"a".repeat(35001));
    assert_eq!(reply.status, 413);
    assert_json_headers(&reply);
    assert_eq!(reply.body, "{}");

    // 按字节计：11667 个汉字 = 35001 字节（UTF-16 仅 11667 单元），仍为 413。
    let multibyte = "中".repeat(11667);
    assert_eq!(multibyte.len(), 35001);
    let reply = post_ai(port, &multibyte);
    assert_eq!(reply.status, 413);

    // 恰好 35000 字节的合法 JSON 不被 413 拦截（无密钥 → 401）。
    let base = r#"{"messages":[],"pad":""#;
    let tail = r#""}"#;
    let pad_len = 35000 - base.len() - tail.len();
    let body = format!("{base}{}{tail}", "a".repeat(pad_len));
    assert_eq!(body.len(), 35000);
    let reply = post_ai(port, &body);
    assert_eq!(reply.status, 401);

    assert!(upstream.requests().is_empty());
}

#[test]
fn ai_requires_key_when_body_and_env_missing() {
    let upstream = MockUpstream::start(|_| (200, OK_BODY.to_string()));
    let (_running, port) = start_ai(None, config_for(&upstream));

    for body in [
        format!(r#"{{"messages":{MESSAGES}}}"#),
        format!(r#"{{"messages":{MESSAGES},"key":""}}"#),
    ] {
        let reply = post_ai(port, &body);
        assert_eq!(reply.status, 401, "body {body}");
        assert_json_headers(&reply);
        assert_eq!(reply.body, r#"{"error":"请先在设置中填写 API Key"}"#);
    }
    assert!(upstream.requests().is_empty());
}

#[test]
fn ai_forwards_messages_with_body_key_and_maps_success() {
    let upstream = MockUpstream::start(|_| (200, OK_BODY.to_string()));
    // 未设环境变量：请求体 key 必须可用。
    let (_running, port) = start_ai(None, config_for(&upstream));

    let body = format!(r#"{{"messages":{MESSAGES},"key":"body-key"}}"#);
    let reply = post_ai(port, &body);
    assert_eq!(reply.status, 200);
    assert_json_headers(&reply);
    assert_eq!(
        reply.body,
        r#"{"text":"你好，世界","model":"deepseek-flash","tokens":15,"reasoning":true}"#
    );
    assert!(!reply.body.contains("body-key"));

    let requests = upstream.requests();
    assert_eq!(requests.len(), 1);
    let sent = &requests[0];
    assert_eq!(sent.method, "POST");
    assert_eq!(sent.url, "/chat/completions");
    assert_eq!(sent.header("Content-Type"), Some("application/json"));
    assert_eq!(sent.header("Authorization"), Some("Bearer body-key"));
    assert!(sent
        .header("User-Agent")
        .is_some_and(|ua| ua.starts_with("xiaogit-desktop/")));
    let payload: serde_json::Value = serde_json::from_str(&sent.body).expect("forwarded JSON");
    assert_eq!(
        payload,
        serde_json::json!({
            "model": "deepseek-flash",
            "thinking": { "type": "disabled" },
            "messages": [{ "role": "user", "content": "你好" }],
            "max_tokens": 600,
        })
    );
    // 请求体里的 key 不得转发给上游。
    assert!(payload.get("key").is_none());
}

#[test]
fn ai_uses_env_key_and_status_reports_ready() {
    let upstream = MockUpstream::start(|_| (200, OK_BODY.to_string()));
    let (_running, port) = start_ai(Some("env-key"), config_for(&upstream));

    let status = request(port, "GET", "/status", &[]);
    assert_eq!(status.status, 200);
    assert_eq!(status.body, r#"{"ready":true}"#);

    // 请求体 key 优先于环境变量。
    let body = format!(r#"{{"messages":{MESSAGES},"key":"body-key"}}"#);
    assert_eq!(post_ai(port, &body).status, 200);
    assert_eq!(
        upstream.requests()[0].header("Authorization"),
        Some("Bearer body-key")
    );

    // 请求体无 key 时回退到环境变量。
    let body = format!(r#"{{"messages":{MESSAGES}}}"#);
    assert_eq!(post_ai(port, &body).status, 200);
    assert_eq!(
        upstream.requests()[1].header("Authorization"),
        Some("Bearer env-key")
    );

    // 请求体 key 为空串时同样回退到环境变量。
    let body = format!(r#"{{"messages":{MESSAGES},"key":""}}"#);
    assert_eq!(post_ai(port, &body).status, 200);
    assert_eq!(
        upstream.requests()[2].header("Authorization"),
        Some("Bearer env-key")
    );
}

#[test]
fn ai_maps_reasoning_flag_and_optional_fields() {
    let upstream = MockUpstream::start(|_| {
        (
            200,
            r#"{"model":"deepseek-flash","choices":[{"message":{"content":"ok","reasoning_content":""}}],"usage":{"total_tokens":3}}"#
                .to_string(),
        )
    });
    let (_running, port) = start_ai(Some("k"), config_for(&upstream));
    let body = format!(r#"{{"messages":{MESSAGES}}}"#);
    let reply = post_ai(port, &body);
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.body,
        r#"{"text":"ok","model":"deepseek-flash","tokens":3,"reasoning":false}"#
    );

    let upstream = MockUpstream::start(|_| {
        (
            200,
            r#"{"model":"deepseek-flash","choices":[{"message":{"content":null}}],"usage":{"total_tokens":0}}"#
                .to_string(),
        )
    });
    let (_running, port) = start_ai(Some("k"), config_for(&upstream));
    let reply = post_ai(port, &body);
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.body,
        r#"{"text":null,"model":"deepseek-flash","tokens":0,"reasoning":false}"#
    );
}

#[test]
fn ai_propagates_upstream_error_status_and_message() {
    for status in [400u16, 401, 402, 429, 500, 503] {
        let upstream =
            MockUpstream::start(move |_| (status, r#"{"error":"secret detail"}"#.to_string()));
        let (_running, port) = start_ai(Some("env-key"), config_for(&upstream));
        let body = format!(r#"{{"messages":{MESSAGES},"key":"body-key"}}"#);
        let reply = post_ai(port, &body);
        assert_eq!(reply.status, status);
        assert_json_headers(&reply);
        assert_eq!(
            reply.body,
            format!(r#"{{"error":"DeepSeek 请求失败（{status}），请检查密钥、余额或网络"}}"#)
        );
        assert!(!reply.body.contains("body-key"));
        assert!(!reply.body.contains("env-key"));
    }
}

#[test]
fn ai_network_failure_returns_generic_502() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let dead_port = listener.local_addr().unwrap().port();
    drop(listener);
    let config = ai::Config {
        base_url: format!("http://127.0.0.1:{dead_port}"),
        ..ai::Config::default()
    };
    let (_running, port) = start_ai(Some("env-key"), config);
    let body = format!(r#"{{"messages":{MESSAGES}}}"#);
    let reply = post_ai(port, &body);
    assert_eq!(reply.status, 502);
    assert_json_headers(&reply);
    assert_eq!(reply.body, r#"{"error":"网络请求失败，请稍后再试"}"#);
}

#[test]
fn ai_invalid_request_or_upstream_json_returns_generic_502() {
    let upstream = MockUpstream::start(|_| (200, "not json".to_string()));
    let (_running, port) = start_ai(Some("env-key"), config_for(&upstream));

    // 请求体不是 JSON → 502，且不出网。
    let reply = post_ai(port, "not json");
    assert_eq!(reply.status, 502);
    assert_json_headers(&reply);
    assert_eq!(reply.body, r#"{"error":"网络请求失败，请稍后再试"}"#);
    assert!(upstream.requests().is_empty());

    // 上游 200 但正文不是 JSON → 502。
    let body = format!(r#"{{"messages":{MESSAGES}}}"#);
    let reply = post_ai(port, &body);
    assert_eq!(reply.status, 502);
    assert_eq!(reply.body, r#"{"error":"网络请求失败，请稍后再试"}"#);

    // 上游 JSON 缺少 choices[0].message → 502。
    let upstream = MockUpstream::start(|_| (200, r#"{"choices":[]}"#.to_string()));
    let (_running, port) = start_ai(Some("env-key"), config_for(&upstream));
    let reply = post_ai(port, &body);
    assert_eq!(reply.status, 502);
    assert_eq!(reply.body, r#"{"error":"网络请求失败，请稍后再试"}"#);
}

#[test]
fn ai_times_out_after_configured_timeout() {
    let upstream = MockUpstream::start(|_| {
        thread::sleep(Duration::from_millis(700));
        (200, OK_BODY.to_string())
    });
    let config = ai::Config {
        timeout: Duration::from_millis(150),
        ..config_for(&upstream)
    };
    let (_running, port) = start_ai(Some("env-key"), config);
    let body = format!(r#"{{"messages":{MESSAGES}}}"#);
    let started = Instant::now();
    let reply = post_ai(port, &body);
    let elapsed = started.elapsed();
    assert_eq!(reply.status, 502);
    assert_json_headers(&reply);
    assert_eq!(reply.body, r#"{"error":"网络请求失败，请稍后再试"}"#);
    assert!(
        elapsed < Duration::from_millis(650),
        "request should abort around the 150ms timeout, took {elapsed:?}"
    );
}

#[test]
#[ignore = "hits api.deepseek.com over the network (manual TLS smoke; needs DEEPSEEK_API_KEY)"]
fn live_deepseek_chat_completion() {
    let key = std::env::var("DEEPSEEK_API_KEY").expect("set DEEPSEEK_API_KEY for live smoke");
    let client = ai::Ai::new(ai::Config::default());
    let messages = serde_json::json!([{ "role": "user", "content": "只回复 OK" }]);
    let result = client.complete(Some(messages), &key).expect("live /ai");
    println!("AI={result}");
    let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();
    assert!(parsed["text"].is_string());
    assert_eq!(parsed["model"], "deepseek-flash");
}
