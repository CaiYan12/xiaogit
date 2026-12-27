//! 内置服务：在独立线程中运行 `tiny_http`，只监听回环地址 `127.0.0.1`。
//!
//! 桌面版 02（#3）实现服务骨架、通用同源校验、`/status`、`/focus`；
//! 桌面版 03（#4）在编译期嵌入上游前端并按上游路由提供静态资源；
//! GitHub 与 AI 路由由后续票接入。

use std::fmt;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::github;

/// 桌面版固定应用 origin 端口（ADR-0003）；`XIAOGIT_PORT` 仅用于测试/调试覆盖。
pub const DEFAULT_PORT: u16 = 17518;
/// 端口覆盖环境变量。
pub const PORT_ENV: &str = "XIAOGIT_PORT";

/// 编译期嵌入的上游前端资源（`public/` 一字节不改；修改后重新构建即更新）。
const INDEX_HTML: &[u8] = include_bytes!("../../public/index.html");
const APP_JS: &[u8] = include_bytes!("../../public/app.js");
const STYLE_CSS: &[u8] = include_bytes!("../../public/style.css");
const DATA_JSON: &[u8] = include_bytes!("../../public/data.json");
/// lucide 脚本由 `build.rs` 选定（node_modules 优先，缺失时 vendor 回退）并复制到 `OUT_DIR`。
const ICONS_JS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icons.js"));
/// 随包分发的 lucide ISC 许可全文（嵌入二进制）。
pub const LUCIDE_LICENSE: &str = include_str!(concat!(env!("OUT_DIR"), "/lucide.LICENSE"));

/// 静态资源路由表；`Content-Type` 与上游 `server.mjs` 一致（含 `; charset=utf-8`）。
fn static_asset(path: &str) -> Option<(&'static [u8], &'static str)> {
    match path {
        "/" => Some((INDEX_HTML, "text/html; charset=utf-8")),
        "/app.js" => Some((APP_JS, "text/javascript; charset=utf-8")),
        "/style.css" => Some((STYLE_CSS, "text/css; charset=utf-8")),
        "/data.json" => Some((DATA_JSON, "application/json; charset=utf-8")),
        "/icons.js" => Some((ICONS_JS, "text/javascript; charset=utf-8")),
        _ => None,
    }
}

/// 端口配置：有效（1..=65535）的 `XIAOGIT_PORT` 优先，否则使用固定端口。
pub fn parse_port(value: Option<&str>) -> u16 {
    value
        .and_then(|raw| raw.trim().parse::<u16>().ok())
        .filter(|port| *port != 0)
        .unwrap_or(DEFAULT_PORT)
}

/// 读取 `XIAOGIT_PORT` 覆盖值（测试/调试用）。
pub fn configured_port() -> u16 {
    parse_port(std::env::var(PORT_ENV).ok().as_deref())
}

/// 内置服务选项。
pub struct Options {
    /// 启动时 `DEEPSEEK_API_KEY` 是否非空。
    pub ready: bool,
    /// 是否启用自测慢路由 `/__slow`（仅 `XIAOGIT_TEST_ROUTES=1` 时开启）。
    pub test_routes: bool,
    /// 收到 `POST /focus` 时在服务线程上调用。
    pub on_focus: Arc<dyn Fn() + Send + Sync>,
    /// GitHub 客户端配置（默认指向真实 GitHub，测试可指向本地假上游）。
    pub github: github::Config,
}

struct Context {
    /// 本服务期望的 `Host` 头：`127.0.0.1:<实际端口>`。
    host: String,
    ready: bool,
    test_routes: bool,
    on_focus: Arc<dyn Fn() + Send + Sync>,
    github: github::Github,
}

/// 运行中的内置服务；析构时停止接收循环并释放监听端口。
pub struct RunningServer {
    server: Arc<Server>,
    port: u16,
    thread: Option<JoinHandle<()>>,
}

impl RunningServer {
    /// 实际绑定的端口（端口传 0 时由系统分配）。
    pub fn port(&self) -> u16 {
        self.port
    }

    /// 停止服务并等待接收线程退出。
    pub fn shutdown(&mut self) {
        self.server.unblock();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// 在已绑定的监听套接字上启动服务：接收线程只负责分发，每个请求独立线程处理，
/// 因此慢请求不会阻塞其它请求，也不会占用 UI 线程。
pub fn serve(listener: TcpListener, options: Options) -> RunningServer {
    let port = listener
        .local_addr()
        .expect("listener has a local address")
        .port();
    let server = Arc::new(
        Server::from_listener(listener, None).expect("tiny_http accepts a bound TcpListener"),
    );
    let context = Arc::new(Context {
        host: format!("127.0.0.1:{port}"),
        ready: options.ready,
        test_routes: options.test_routes,
        on_focus: options.on_focus,
        github: github::Github::new(options.github),
    });
    let accept_server = Arc::clone(&server);
    let thread = thread::spawn(move || loop {
        match accept_server.recv() {
            Ok(request) => {
                let context = Arc::clone(&context);
                thread::spawn(move || handle(request, &context));
            }
            Err(_) => break,
        }
    });
    RunningServer {
        server,
        port,
        thread: Some(thread),
    }
}

fn handle(request: Request, context: &Context) {
    // 通用同源校验：Host 必须精确等于 127.0.0.1:<port>，且 Sec-Fetch-Site 不得为 cross-site。
    let mut host_headers = request
        .headers()
        .iter()
        .filter(|header| header.field.equiv("Host"));
    let host_ok = matches!(host_headers.next(), Some(header) if header.value.as_str() == context.host)
        && host_headers.next().is_none();
    let cross_site = request.headers().iter().any(|header| {
        header.field.equiv("Sec-Fetch-Site")
            && header.value.as_str().eq_ignore_ascii_case("cross-site")
    });
    if !host_ok || cross_site {
        return respond_json(request, 403, "{}");
    }

    let url = request.url();
    let (path, query) = match url.split_once('?') {
        Some((path, query)) => (path, query),
        None => (url, ""),
    };

    // 静态资源：路径匹配与上游一致（忽略查询串），不设 Cache-Control。
    if let Some((body, content_type)) = static_asset(path) {
        // 始终带 Content-Length（tiny_http 默认超过 32KB 改用 chunked，与上游不符）。
        let response = Response::from_data(body.to_vec())
            .with_chunked_threshold(usize::MAX)
            .with_header(header("Content-Type", content_type));
        let _ = request.respond(response);
        return;
    }

    match path {
        "/status" => {
            let body = format!(r#"{{"ready":{}}}"#, context.ready);
            respond_json(request, 200, &body);
        }
        "/focus" => {
            if request.method() != &Method::Post {
                return respond_json(request, 404, "{}");
            }
            let origin = request
                .headers()
                .iter()
                .find(|header| header.field.equiv("Origin"))
                .map(|header| header.value.as_str());
            let expected_origin = format!("http://{}", context.host);
            if let Some(origin) = origin {
                if origin != expected_origin {
                    return respond_json(request, 403, "{}");
                }
            }
            (context.on_focus)();
            respond_json(request, 200, "{}");
        }
        "/search" => {
            let result = context.github.search(query);
            respond_github(request, result);
        }
        "/images" => {
            let result = context.github.images(query);
            respond_github(request, result);
        }
        "/__slow" if context.test_routes => {
            thread::sleep(Duration::from_millis(slow_delay_ms(query)));
            respond_json(request, 200, "{}");
        }
        _ => respond_json(request, 404, "{}"),
    }
}

/// 自测慢路由的休眠上限与默认值（毫秒）。
const SLOW_DEFAULT_MS: u64 = 2_000;
const SLOW_MAX_MS: u64 = 5_000;

fn slow_delay_ms(query: &str) -> u64 {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == "ms")
        .and_then(|(_, value)| value.parse::<u64>().ok())
        .map(|ms| ms.min(SLOW_MAX_MS))
        .unwrap_or(SLOW_DEFAULT_MS)
}

fn json_response(status: u16, body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(body.as_bytes().to_vec())
        .with_status_code(StatusCode(status))
        .with_header(header("Content-Type", "application/json"))
        .with_header(header("Cache-Control", "no-store"))
}

fn respond_json(request: Request, status: u16, body: &str) {
    let _ = request.respond(json_response(status, body));
}

/// 非 GitHub 状态错误的统一中文提示（上游 server.mjs 兜底文案）。
const GENERIC_ERROR: &str = "网络请求失败，请稍后再试";

/// GitHub 路由响应：成功 200 返回 JSON 正文；失败统一 502，GitHub 状态错误保留上游中文提示。
fn respond_github(request: Request, result: Result<String, github::Error>) {
    let (status, body) = match result {
        Ok(body) => (200, body),
        Err(github::Error::Status(status)) => (
            502,
            serde_json::json!({ "error": format!("GitHub 暂时无法返回数据（{status}）") }).to_string(),
        ),
        Err(github::Error::Other(_)) => {
            (502, serde_json::json!({ "error": GENERIC_ERROR }).to_string())
        }
    };
    respond_json(request, status, &body);
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid HTTP header")
}

/// 通过 `POST /focus` 唤醒已运行的实例；收到 200 时返回 `true`。
pub fn request_focus(port: u16) -> bool {
    // 新启动的实例通常带有前台权限：先允许任意进程置前，让已运行实例的
    // `SetForegroundWindow` 不被 Windows 前台锁定拦截。
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
        AllowSetForegroundWindow(ASFW_ANY);
    }
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let timeout = Duration::from_millis(1500);
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, timeout) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let request = format!(
        "POST /focus HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    if reader.read_line(&mut status_line).is_err() {
        return false;
    }
    status_line.starts_with("HTTP/1.1 200") || status_line.starts_with("HTTP/1.0 200")
}

/// 绑定错误：监听端口不可用。
#[derive(Debug)]
pub struct BindError {
    pub port: u16,
    pub kind: std::io::ErrorKind,
    pub reason: String,
}

impl fmt::Display for BindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.kind == std::io::ErrorKind::AddrInUse {
            write!(
                f,
                "无法监听 127.0.0.1:{}（端口已被其他程序占用）。请关闭占用该端口的程序后重试。",
                self.port
            )
        } else {
            write!(f, "无法监听 127.0.0.1:{}：{}", self.port, self.reason)
        }
    }
}

impl std::error::Error for BindError {}

/// 绑定回环监听套接字；失败时保留错误原因，绝不改换端口。
pub fn bind(port: u16) -> Result<TcpListener, BindError> {
    TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).map_err(|err| BindError {
        port,
        kind: err.kind(),
        reason: err.to_string(),
    })
}
