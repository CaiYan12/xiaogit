//! `/search` 与 `/images` 的 HTTP 契约测试（黑盒：真实 TCP 请求 + 本地假 GitHub 上游）。

#[allow(dead_code)]
#[path = "../src/server.rs"]
mod server;

#[allow(dead_code)]
#[path = "../src/github.rs"]
mod github;

#[allow(dead_code)]
#[path = "../src/ai.rs"]
mod ai;

#[allow(dead_code)]
#[path = "../src/version.rs"]
mod version;

#[allow(dead_code)]
#[path = "../src/http.rs"]
mod http;

use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use server::Options;

mod common;
use common::{header_value, request, start};

fn start_with(config: github::Config) -> (server::RunningServer, u16) {
    start(Options {
        api_key: None,
        test_routes: false,
        on_focus: Arc::new(|| {}),
        github: config,
        ai: Default::default(),
    })
}

#[derive(Clone, Debug)]
struct Recorded {
    url: String,
    headers: Vec<(String, String)>,
}

impl Recorded {
    fn header(&self, name: &str) -> Option<&str> {
        header_value(&self.headers, name)
    }
}

/// 本地假上游：记录收到的请求并按处理器返回响应。
struct MockUpstream {
    port: u16,
    requests: Arc<Mutex<Vec<Recorded>>>,
    server: Arc<tiny_http::Server>,
    thread: Option<thread::JoinHandle<()>>,
}

impl MockUpstream {
    fn start<F>(handler: F) -> Self
    where
        F: Fn(&str) -> (u16, String) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind mock listener");
        let port = listener.local_addr().unwrap().port();
        let server = Arc::new(tiny_http::Server::from_listener(listener, None).unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let requests_for_thread = Arc::clone(&requests);
        let server_for_thread = Arc::clone(&server);
        let handler = Arc::new(handler);
        let thread = thread::spawn(move || {
            while let Ok(request) = server_for_thread.recv() {
                let url = request.url().to_string();
                let headers = request
                    .headers()
                    .iter()
                    .map(|header| {
                        (
                            header.field.as_str().as_str().to_string(),
                            header.value.as_str().to_string(),
                        )
                    })
                    .collect::<Vec<_>>();
                requests_for_thread.lock().unwrap().push(Recorded {
                    url: url.clone(),
                    headers,
                });
                let (status, body) = handler(&url);
                let response = tiny_http::Response::from_string(body)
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

fn config_for(upstream: &MockUpstream) -> github::Config {
    github::Config {
        api_base: upstream.base_url(),
        raw_base: upstream.base_url(),
        ..github::Config::default()
    }
}

const ITEMS_JSON: &str = r#"{"items":[{"full_name":"rust-lang/rust","stargazers_count":12345,"language":"Rust","name":"rust","description":"Empowering everyone","topics":["rust","compiler"],"default_branch":"master"},{"full_name":"foo/bar","stargazers_count":7,"language":null,"name":"bar","description":null,"topics":[],"default_branch":"main"}]}"#;

const MAPPED_BODY: &str = r#"[{"id":"rust-lang/rust","stars":12345,"lang":"Rust","title":"rust","desc":"Empowering everyone","topics":["rust","compiler"],"branch":"master","imgs":[]},{"id":"foo/bar","stars":7,"lang":null,"title":"bar","desc":"","topics":[],"branch":"main","imgs":[]}]"#;

#[test]
fn search_maps_upstream_items_and_builds_query() {
    let upstream = MockUpstream::start(|_| (200, ITEMS_JSON.to_string()));
    let (_running, port) = start_with(config_for(&upstream));

    let reply = request(port, "GET", "/search?q=rust+lang&page=2", &[]);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("Content-Type"), Some("application/json"));
    assert_eq!(reply.header("Cache-Control"), Some("no-store"));
    assert_eq!(reply.body, MAPPED_BODY);

    let requests = upstream.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].url,
        "/search/repositories?per_page=24&page=2&sort=stars&q=rust%20lang%20archived%3Afalse"
    );
}

#[test]
fn search_defaults_query_and_clamps_page_to_1_through_40() {
    let upstream = MockUpstream::start(|_| (200, r#"{"items":[]}"#.to_string()));
    let (_running, port) = start_with(config_for(&upstream));

    let cases = [
        ("/search", "stars%3A%3E2000%20archived%3Afalse", "page=1"),
        ("/search?q=a&page=0", "q=a%20archived%3Afalse", "page=1"),
        ("/search?q=b&page=-5", "q=b%20archived%3Afalse", "page=1"),
        ("/search?q=c&page=999", "q=c%20archived%3Afalse", "page=40"),
        ("/search?q=d&page=abc", "q=d%20archived%3Afalse", "page=1"),
        (
            "/search?q=%23rust",
            "q=%23rust%20archived%3Afalse",
            "page=1",
        ),
        (
            "/search?q=user%3Afoo",
            "q=user%3Afoo%20archived%3Afalse",
            "page=1",
        ),
    ];
    for (path, query_part, page_part) in cases {
        let reply = request(port, "GET", path, &[]);
        assert_eq!(reply.status, 200, "{path}");
        assert_eq!(reply.body, "[]", "{path}");
        let last = upstream.requests().last().cloned().unwrap();
        assert!(
            last.url.starts_with("/search/repositories?per_page=24&"),
            "{path}: {}",
            last.url
        );
        assert!(last.url.contains(page_part), "{path}: {}", last.url);
        assert!(last.url.contains(query_part), "{path}: {}", last.url);
    }
    assert_eq!(upstream.requests().len(), cases.len());
}

#[test]
fn search_error_maps_to_502_with_upstream_chinese_message() {
    let upstream = MockUpstream::start(|_| (503, "{}".to_string()));
    let (_running, port) = start_with(config_for(&upstream));

    let reply = request(port, "GET", "/search?q=x", &[]);
    assert_eq!(reply.status, 502);
    assert_eq!(reply.header("Content-Type"), Some("application/json"));
    assert_eq!(reply.header("Cache-Control"), Some("no-store"));
    assert_eq!(reply.body, r#"{"error":"GitHub 暂时无法返回数据（503）"}"#);
}

#[test]
fn search_network_failure_returns_generic_502() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let dead_port = listener.local_addr().unwrap().port();
    drop(listener);
    let config = github::Config {
        api_base: format!("http://127.0.0.1:{dead_port}"),
        raw_base: format!("http://127.0.0.1:{dead_port}"),
        ..github::Config::default()
    };
    let (_running, port) = start_with(config);

    let reply = request(port, "GET", "/search?q=x", &[]);
    assert_eq!(reply.status, 502);
    assert_eq!(reply.header("Content-Type"), Some("application/json"));
    assert_eq!(reply.body, r#"{"error":"网络请求失败，请稍后再试"}"#);
}

#[test]
fn search_invalid_json_returns_generic_502() {
    let upstream = MockUpstream::start(|_| (200, "not json".to_string()));
    let (_running, port) = start_with(config_for(&upstream));

    let reply = request(port, "GET", "/search?q=x", &[]);
    assert_eq!(reply.status, 502);
    assert_eq!(reply.body, r#"{"error":"网络请求失败，请稍后再试"}"#);
}

#[test]
fn search_caches_successful_responses_only() {
    let calls = Arc::new(AtomicUsize::new(0));
    let handler_calls = Arc::clone(&calls);
    let upstream = MockUpstream::start(move |_| {
        if handler_calls.fetch_add(1, Ordering::SeqCst) == 0 {
            (500, "{}".to_string())
        } else {
            (200, ITEMS_JSON.to_string())
        }
    });
    let (_running, port) = start_with(config_for(&upstream));

    // 首次失败不写入缓存。
    assert_eq!(request(port, "GET", "/search?q=x", &[]).status, 502);
    // 第二次成功并缓存。
    let ok = request(port, "GET", "/search?q=x", &[]);
    assert_eq!(ok.status, 200);
    assert_eq!(ok.body, MAPPED_BODY);
    // 同一 URL 10 分钟内不再出网。
    let cached = request(port, "GET", "/search?q=x", &[]);
    assert_eq!(cached.status, 200);
    assert_eq!(cached.body, MAPPED_BODY);
    assert_eq!(upstream.requests().len(), 2);
    // 不同查询另行出网。
    assert_eq!(request(port, "GET", "/search?q=y", &[]).status, 200);
    assert_eq!(upstream.requests().len(), 3);
}

#[test]
fn cache_ttl_expiry_refetches_upstream() {
    let upstream = MockUpstream::start(|_| (200, ITEMS_JSON.to_string()));
    let config = github::Config {
        ttl: Duration::from_millis(250),
        ..config_for(&upstream)
    };
    let (_running, port) = start_with(config);

    let first = request(port, "GET", "/search?q=x", &[]);
    assert_eq!(first.status, 200);
    let second = request(port, "GET", "/search?q=x", &[]);
    assert_eq!(second.status, 200);
    assert_eq!(second.body, first.body);
    assert_eq!(
        upstream.requests().len(),
        1,
        "hit within TTL must not refetch"
    );

    thread::sleep(Duration::from_millis(350));
    let third = request(port, "GET", "/search?q=x", &[]);
    assert_eq!(third.status, 200);
    assert_eq!(third.body, first.body);
    assert_eq!(upstream.requests().len(), 2, "expired entry must refetch");
}

#[test]
fn cache_capacity_evicts_oldest_beyond_150_entries() {
    let upstream = MockUpstream::start(|_| (200, r#"{"items":[]}"#.to_string()));
    let (_running, port) = start_with(config_for(&upstream));

    for i in 0..151 {
        let path = format!("/search?q=q{i}");
        assert_eq!(request(port, "GET", &path, &[]).status, 200, "{path}");
    }
    assert_eq!(upstream.requests().len(), 151);

    // 较新的条目仍在缓存内，不再出网。
    assert_eq!(request(port, "GET", "/search?q=q1", &[]).status, 200);
    assert_eq!(request(port, "GET", "/search?q=q150", &[]).status, 200);
    assert_eq!(upstream.requests().len(), 151);

    // 最早的条目已被淘汰：再次请求重新出网。
    assert_eq!(request(port, "GET", "/search?q=q0", &[]).status, 200);
    assert_eq!(upstream.requests().len(), 152);
}

#[test]
fn search_parse_failure_is_not_cached() {
    let calls = Arc::new(AtomicUsize::new(0));
    let handler_calls = Arc::clone(&calls);
    let upstream = MockUpstream::start(move |_| {
        if handler_calls.fetch_add(1, Ordering::SeqCst) == 0 {
            (200, "not json".to_string())
        } else {
            (200, ITEMS_JSON.to_string())
        }
    });
    let (_running, port) = start_with(config_for(&upstream));

    assert_eq!(request(port, "GET", "/search?q=x", &[]).status, 502);
    let ok = request(port, "GET", "/search?q=x", &[]);
    assert_eq!(ok.status, 200);
    assert_eq!(ok.body, MAPPED_BODY);
    assert_eq!(upstream.requests().len(), 2);
}

#[test]
fn outbound_requests_send_user_agent_and_no_credentials() {
    let upstream = MockUpstream::start(|_| (200, ITEMS_JSON.to_string()));
    let (_running, port) = start_with(config_for(&upstream));

    assert_eq!(request(port, "GET", "/search?q=x", &[]).status, 200);
    let recorded = upstream.requests().remove(0);

    let version_json: serde_json::Value =
        serde_json::from_str(include_str!("../version.json")).unwrap();
    assert_eq!(version_json["revision"], 0);
    let expected = format!(
        "xiaogit-desktop/{}",
        version_json["upstream"].as_str().unwrap()
    );
    assert_eq!(recorded.header("User-Agent"), Some(expected.as_str()));
    assert_eq!(recorded.header("Accept"), Some("*/*"));
    assert_eq!(recorded.header("Authorization"), None);
    assert_eq!(recorded.header("Cookie"), None);
}

#[test]
fn images_extracts_filters_and_caches_readme() {
    let md = "# demo\n\
              ![badge](https://img.shields.io/badge/build-passing.svg)\n\
              ![screenshot](https://github.com/owner/repo/blob/main/docs/shot.png)\n\
              <img src=\"https://user-images.githubusercontent.com/123/pic.png\" />\n\
              ![dup](https://github.com/owner/repo/raw/main/docs/shot.png)\n\
              ![icon](https://github.com/owner/repo/raw/main/icon.png)\n\
              ![outside](https://evil.example/x.png)\n";
    let upstream = MockUpstream::start(move |url| {
        if url == "/owner/repo/main/README.md" {
            (200, md.to_string())
        } else {
            (404, String::new())
        }
    });
    let (_running, port) = start_with(config_for(&upstream));

    let reply = request(port, "GET", "/images?id=owner%2Frepo&b=main", &[]);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("Content-Type"), Some("application/json"));
    assert_eq!(reply.header("Cache-Control"), Some("no-store"));
    assert_eq!(
        reply.body,
        r#"["https://github.com/owner/repo/raw/main/docs/shot.png","https://user-images.githubusercontent.com/123/pic.png"]"#
    );

    // 同一仓库（不同编码）命中缓存，不重复出网。
    let again = request(port, "GET", "/images?id=owner/repo&b=main", &[]);
    assert_eq!(again.status, 200);
    assert_eq!(again.body, reply.body);
    let requests = upstream.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].url, "/owner/repo/main/README.md");
}

#[test]
fn images_falls_back_to_lowercase_readme() {
    let upstream = MockUpstream::start(|url| match url {
        "/o/r/main/README.md" => (404, String::new()),
        "/o/r/main/readme.md" => (
            200,
            "![x](https://github.com/o/r/raw/main/x.png)".to_string(),
        ),
        _ => (404, String::new()),
    });
    let (_running, port) = start_with(config_for(&upstream));

    let reply = request(port, "GET", "/images?id=o/r&b=main", &[]);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, r#"["https://github.com/o/r/raw/main/x.png"]"#);
    let urls: Vec<String> = upstream.requests().into_iter().map(|r| r.url).collect();
    assert_eq!(urls, vec!["/o/r/main/README.md", "/o/r/main/readme.md"]);
}

#[test]
fn images_invalid_params_return_empty_array_without_outbound() {
    let upstream = MockUpstream::start(|_| (200, String::new()));
    let (_running, port) = start_with(config_for(&upstream));

    for path in [
        "/images",
        "/images?id=owner",
        "/images?id=owner/repo",
        "/images?id=owner/repo&b=feat%2Fx",
        "/images?id=a%2Fb%2Fc&b=main",
        "/images?id=%E4%B8%AD%2F%E6%96%87&b=main",
        "/images?id=owner/repo&b=a%20b",
        "/images?id=owner%2Frepo&b=",
    ] {
        let reply = request(port, "GET", path, &[]);
        assert_eq!(reply.status, 200, "{path}");
        assert_eq!(
            reply.header("Content-Type"),
            Some("application/json"),
            "{path}"
        );
        assert_eq!(reply.body, "[]", "{path}");
    }
    assert!(upstream.requests().is_empty());
}

#[test]
#[ignore = "hits api.github.com over the network (manual TLS/parity smoke)"]
fn live_github_search_and_images() {
    let client = github::Github::new(github::Config::default());
    let search = client.search("q=stars:>2000&page=1").expect("live /search");
    let parsed: serde_json::Value = serde_json::from_str(&search).unwrap();
    assert!(parsed.as_array().is_some_and(|items| !items.is_empty()));
    println!("SEARCH={search}");
    for (id, branch) in [
        ("microsoft/vscode", "main"),
        ("anomalyco/opencode", "dev"),
        ("openclaw/openclaw", "main"),
        ("facebook/react", "main"),
    ] {
        let images = client
            .images(&format!("id={id}&b={branch}"))
            .expect("live /images");
        println!("IMAGES={id}@{branch}={images}");
    }
}

#[test]
fn images_missing_readme_returns_github_502() {
    let upstream = MockUpstream::start(|_| (404, String::new()));
    let (_running, port) = start_with(config_for(&upstream));

    let reply = request(port, "GET", "/images?id=o/r&b=main", &[]);
    assert_eq!(reply.status, 502);
    assert_eq!(reply.header("Content-Type"), Some("application/json"));
    assert_eq!(reply.header("Cache-Control"), Some("no-store"));
    assert_eq!(reply.body, r#"{"error":"GitHub 暂时无法返回数据（404）"}"#);
    let urls: Vec<String> = upstream.requests().into_iter().map(|r| r.url).collect();
    assert_eq!(urls, vec!["/o/r/main/README.md", "/o/r/main/readme.md"]);
}
