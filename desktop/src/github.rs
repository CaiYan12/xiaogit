//! GitHub 客户端：移植自上游 `github.mjs`（`/search`、`/images`）。
//!
//! 出网走 `ureq` + 系统 SChannel TLS（native-tls 在 Windows 上即 SChannel，
//! 根证书用系统证书库），12 秒超时，按 URL 缓存 10 分钟、上限 150 条（FIFO 淘汰最旧），
//! 请求带 `User-Agent: xiaogit-desktop/<版本>`，不带任何凭据。

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;

/// 缓存有效期（上游 10 分钟）。
pub const CACHE_TTL: Duration = Duration::from_secs(600);
/// 缓存条目上限（上游 150 条，超限淘汰最旧）。
pub const CACHE_CAPACITY: usize = 150;
/// 出网超时（上游 12 秒）。
pub const NETWORK_TIMEOUT: Duration = Duration::from_secs(12);
/// 缺省搜索词（上游 `stars:>2000`）。
pub const DEFAULT_QUERY: &str = "stars:>2000";

/// 单条搜索请求的分页大小（上游 `per_page=24`）。
const PER_PAGE: u32 = 24;
/// 页码上限（上游 `Math.min(40, ...)`）。
const MAX_PAGE: u32 = 40;
/// 搜索词最大长度，按 UTF-16 码元计（上游 `.slice(0, 160)`）。
const MAX_QUERY_UNITS: usize = 160;
/// 最多返回的配图数（上游 `.slice(0, 6)`）。
const MAX_IMAGES: usize = 6;

/// GitHub 客户端配置；默认指向真实 GitHub，测试可指向本地假上游。
#[derive(Clone, Debug)]
pub struct Config {
    /// GitHub API 根地址（无尾斜杠）。
    pub api_base: String,
    /// raw.githubusercontent.com 根地址（无尾斜杠）。
    pub raw_base: String,
    /// 缓存有效期。
    pub ttl: Duration,
    /// 缓存条目上限。
    pub capacity: usize,
    /// 出网超时。
    pub timeout: Duration,
    /// 请求 `User-Agent`。
    pub user_agent: String,
}

impl Default for Config {
    fn default() -> Self {
        let revision: u32 = env!("XIAOGIT_REVISION")
            .parse()
            .expect("build.rs sets XIAOGIT_REVISION to a number");
        Self {
            api_base: "https://api.github.com".to_string(),
            raw_base: "https://raw.githubusercontent.com".to_string(),
            ttl: CACHE_TTL,
            capacity: CACHE_CAPACITY,
            timeout: NETWORK_TIMEOUT,
            user_agent: format!(
                "xiaogit-desktop/{}",
                crate::version::display_version(env!("XIAOGIT_UPSTREAM_VERSION"), revision)
            ),
        }
    }
}

/// `/search` 与 `/images` 的失败原因；展示文案由服务层（server.rs）决定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// GitHub 返回非 2xx 状态码。
    Status(u16),
    /// 网络、解析等其它错误（消息仅用于日志/调试，不直接展示）。
    Other(String),
}

/// 解析后的缓存值。
#[derive(Clone, Debug, PartialEq)]
enum Cached {
    Json(serde_json::Value),
    Text(String),
}

/// 按 URL 的 TTL 缓存（插入顺序即淘汰顺序）。
struct Cache {
    entries: Vec<CacheEntry>,
    ttl: Duration,
    capacity: usize,
}

struct CacheEntry {
    url: String,
    expires: Instant,
    value: Cached,
}

impl Cache {
    fn new(ttl: Duration, capacity: usize) -> Self {
        Self {
            entries: Vec::new(),
            ttl,
            capacity,
        }
    }

    /// 未过期命中返回克隆值；过期返回 `None`（不刷新有效期）。
    fn get(&self, url: &str, now: Instant) -> Option<Cached> {
        self.entries
            .iter()
            .find(|entry| entry.url == url && entry.expires > now)
            .map(|entry| entry.value.clone())
    }

    /// 写入缓存：已有键原位更新；新键超过上限时淘汰最旧条目。
    fn insert(&mut self, url: &str, now: Instant, value: Cached) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.url == url) {
            entry.expires = now + self.ttl;
            entry.value = value;
            return;
        }
        if self.capacity == 0 {
            return;
        }
        if self.entries.len() >= self.capacity {
            self.entries.remove(0);
        }
        self.entries.push(CacheEntry {
            url: url.to_string(),
            expires: now + self.ttl,
            value,
        });
    }
}

/// 出网响应类型：API 响应按 JSON 解析，raw README 按文本读取。
#[derive(Clone, Copy)]
enum Kind {
    Json,
    Text,
}

/// 带缓存的 GitHub 客户端；`Agent` 可跨线程共享，缓存用互斥锁保护，因此可被各请求线程共用。
pub struct Github {
    api_base: String,
    raw_base: String,
    agent: ureq::Agent,
    cache: Mutex<Cache>,
}

impl Github {
    pub fn new(config: Config) -> Self {
        // Windows 上 native-tls 即系统 SChannel；根证书使用系统证书库（非 Mozilla 内置根）。
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let agent_config = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .timeout_global(Some(config.timeout))
            .user_agent(config.user_agent)
            .accept("*/*")
            .build();
        let agent: ureq::Agent = agent_config.into();
        Self {
            api_base: config.api_base.trim_end_matches('/').to_string(),
            raw_base: config.raw_base.trim_end_matches('/').to_string(),
            agent,
            cache: Mutex::new(Cache::new(config.ttl, config.capacity)),
        }
    }

    /// `/search`：返回映射后的仓库数组 JSON 文本。
    pub fn search(&self, query: &str) -> Result<String, Error> {
        let url = search_url(&self.api_base, query);
        let body = self.get_json(&url)?;
        let items = body
            .get("items")
            .and_then(|items| items.as_array())
            .ok_or_else(|| Error::Other("GitHub search response missing items".to_string()))?;
        let repos: Vec<SearchRepo> = items.iter().map(map_repo).collect();
        to_json(&repos)
    }

    /// `/images`：返回 README 配图地址数组 JSON 文本。
    pub fn images(&self, query: &str) -> Result<String, Error> {
        let id = query_param(query, "id").unwrap_or_default();
        let branch = query_param(query, "b").unwrap_or_default();
        if !valid_repo_id(&id) || !valid_branch(&branch) {
            return Ok("[]".to_string());
        }
        let base = format!("{}/{}/{}/", self.raw_base, id, branch);
        let md = match self.get_text(&format!("{base}README.md")) {
            Ok(md) => md,
            Err(_) => self.get_text(&format!("{base}readme.md"))?,
        };
        to_json(&extract_images(&md, &base))
    }

    fn get_json(&self, url: &str) -> Result<serde_json::Value, Error> {
        match self.get(url, Kind::Json)? {
            Cached::Json(value) => Ok(value),
            Cached::Text(_) => Err(Error::Other("cache kind mismatch".to_string())),
        }
    }

    fn get_text(&self, url: &str) -> Result<String, Error> {
        match self.get(url, Kind::Text)? {
            Cached::Text(text) => Ok(text),
            Cached::Json(_) => Err(Error::Other("cache kind mismatch".to_string())),
        }
    }

    fn get(&self, url: &str, kind: Kind) -> Result<Cached, Error> {
        let now = Instant::now();
        if let Some(value) = self.cache.lock().expect("github cache lock").get(url, now) {
            return Ok(value);
        }
        let value = self.fetch(url, kind)?;
        self.cache
            .lock()
            .expect("github cache lock")
            .insert(url, Instant::now(), value.clone());
        Ok(value)
    }

    fn fetch(&self, url: &str, kind: Kind) -> Result<Cached, Error> {
        let mut response = self
            .agent
            .get(url)
            .call()
            .map_err(|err| Error::Other(err.to_string()))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(Error::Status(status));
        }
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|err| Error::Other(err.to_string()))?;
        match kind {
            Kind::Json => serde_json::from_str(&text)
                .map(Cached::Json)
                .map_err(|err| Error::Other(err.to_string())),
            Kind::Text => Ok(Cached::Text(text)),
        }
    }
}

fn to_json<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|err| Error::Other(err.to_string()))
}

/// `/search` 返回的仓库摘要；字段顺序与上游 `github.mjs` 一致。
#[derive(Serialize)]
struct SearchRepo {
    id: String,
    stars: u64,
    lang: Option<String>,
    title: String,
    desc: String,
    topics: Vec<String>,
    branch: String,
    imgs: Vec<String>,
}

fn map_repo(item: &serde_json::Value) -> SearchRepo {
    let text = |key: &str| {
        item.get(key)
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string()
    };
    SearchRepo {
        id: text("full_name"),
        stars: item
            .get("stargazers_count")
            .and_then(|value| value.as_u64())
            .unwrap_or(0),
        lang: item
            .get("language")
            .and_then(|value| value.as_str())
            .map(str::to_string),
        title: text("name"),
        desc: text("description"),
        topics: item
            .get("topics")
            .and_then(|value| value.as_array())
            .map(|topics| {
                topics
                    .iter()
                    .filter_map(|topic| topic.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        branch: text("default_branch"),
        imgs: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_query_trims_truncates_and_defaults() {
        assert_eq!(normalize_query(Some("  rust ")), "rust");
        assert_eq!(normalize_query(None), DEFAULT_QUERY);
        assert_eq!(normalize_query(Some("   ")), DEFAULT_QUERY);
        let long = "a".repeat(200);
        assert_eq!(normalize_query(Some(&long)).chars().count(), 160);
        let cjk = "中".repeat(200);
        let normalized = normalize_query(Some(&cjk));
        assert_eq!(normalized.chars().count(), 160);
        assert!(normalized.chars().all(|c| c == '中'));
        // JS slice(0, 160) 按 UTF-16 码元截断：emoji 占 2 个码元，最多保留 80 个。
        let emoji = normalize_query(Some(&"😀".repeat(100)));
        assert_eq!(emoji.chars().count(), 80);
        assert!(emoji.chars().all(|c| c == '😀'));
    }

    #[test]
    fn page_is_clamped_to_1_through_40() {
        assert_eq!(parse_page(None), 1);
        assert_eq!(parse_page(Some("")), 1);
        assert_eq!(parse_page(Some("abc")), 1);
        assert_eq!(parse_page(Some("0")), 1);
        assert_eq!(parse_page(Some("-5")), 1);
        assert_eq!(parse_page(Some("1")), 1);
        assert_eq!(parse_page(Some(" 2 ")), 2);
        assert_eq!(parse_page(Some("40")), 40);
        assert_eq!(parse_page(Some("999")), 40);
        assert_eq!(parse_page(Some("2.9")), 2);
        assert_eq!(parse_page(Some("1e2")), 40);
        assert_eq!(parse_page(Some("1e400")), 40);
        assert_eq!(parse_page(Some("-1e400")), 1);
        assert_eq!(parse_page(Some("inf")), 1);
        assert_eq!(parse_page(Some("NaN")), 1);
    }

    #[test]
    fn encode_uri_component_matches_js() {
        assert_eq!(
            encode_uri_component("rust lang:>2000 archived:false"),
            "rust%20lang%3A%3E2000%20archived%3Afalse"
        );
        assert_eq!(encode_uri_component("中"), "%E4%B8%AD");
        assert_eq!(encode_uri_component("AZaz09-_.!~*'()"), "AZaz09-_.!~*'()");
        assert_eq!(encode_uri_component("#rust"), "%23rust");
    }

    #[test]
    fn query_param_decodes_plus_percent_and_first_wins() {
        assert_eq!(query_param("q=a+b%20c&page=2", "q").as_deref(), Some("a b c"));
        assert_eq!(query_param("q=%E4%B8%AD", "q").as_deref(), Some("中"));
        assert_eq!(query_param("q=1&q=2", "q").as_deref(), Some("1"));
        assert_eq!(query_param("q", "q").as_deref(), Some(""));
        assert_eq!(query_param("page=2", "q"), None);
        assert_eq!(query_param("", "q"), None);
        assert_eq!(query_param("q=a%2Bb", "q").as_deref(), Some("a+b"));
    }

    #[test]
    fn search_url_encodes_query_and_page() {
        assert_eq!(
            search_url("https://api.github.com", "q=rust+lang&page=2"),
            "https://api.github.com/search/repositories?per_page=24&page=2&sort=stars&q=rust%20lang%20archived%3Afalse"
        );
        assert_eq!(
            search_url("https://api.github.com", ""),
            "https://api.github.com/search/repositories?per_page=24&page=1&sort=stars&q=stars%3A%3E2000%20archived%3Afalse"
        );
        assert_eq!(
            search_url("https://api.github.com", "q=%23rust"),
            "https://api.github.com/search/repositories?per_page=24&page=1&sort=stars&q=%23rust%20archived%3Afalse"
        );
        assert_eq!(
            search_url("https://api.github.com", "q=user%3Afoo&page=0"),
            "https://api.github.com/search/repositories?per_page=24&page=1&sort=stars&q=user%3Afoo%20archived%3Afalse"
        );
        assert_eq!(
            search_url("https://api.github.com", "q=x&page=999"),
            "https://api.github.com/search/repositories?per_page=24&page=40&sort=stars&q=x%20archived%3Afalse"
        );
    }

    #[test]
    fn valid_repo_id_and_branch_are_ascii_only() {
        assert!(valid_repo_id("owner/repo"));
        assert!(valid_repo_id("a.b/c-d_e"));
        assert!(!valid_repo_id("owner"));
        assert!(!valid_repo_id("a/b/c"));
        assert!(!valid_repo_id("a b/c"));
        assert!(!valid_repo_id("中/文"));
        assert!(!valid_repo_id("a/"));
        assert!(!valid_repo_id("/b"));
        assert!(valid_branch("main"));
        assert!(valid_branch("v1.2-rc_3"));
        assert!(!valid_branch(""));
        assert!(!valid_branch("feat/x"));
        assert!(!valid_branch("a b"));
        assert!(!valid_branch("中文"));
    }

    const BASE: &str = "https://raw.githubusercontent.com/owner/repo/main/";

    #[test]
    fn extract_images_matches_markdown_and_html() {
        let md = "![shot](https://github.com/owner/repo/blob/main/docs/shot.png)\n\
                  <img src=\"https://user-images.githubusercontent.com/123/pic.png\">\n\
                  <img alt=\"x\" src='https://github.com/o/r/raw/main/b.png'>\n\
                  ![angle](<https://github.com/o/r/raw/main/angle.png>)\n";
        assert_eq!(
            extract_images(md, BASE),
            vec![
                "https://github.com/owner/repo/raw/main/docs/shot.png",
                "https://user-images.githubusercontent.com/123/pic.png",
                "https://github.com/o/r/raw/main/b.png",
                "https://github.com/o/r/raw/main/angle.png",
            ]
        );
    }

    #[test]
    fn extract_images_filters_badges_hosts_and_insecure() {
        let md = "![bad](https://img.shields.io/badge/build-passing.svg)\n\
                  ![logo](https://example.com/logo.png)\n\
                  ![icon](https://github.com/o/r/raw/main/icon.png)\n\
                  ![svg](https://github.com/o/r/raw/main/diagram.svg)\n\
                  ![avatar](https://github.com/o/r/raw/main/avatar.png)\n\
                  ![sponsor](https://github.com/o/r/raw/main/sponsor.png)\n\
                  ![actions](https://github.com/o/r/raw/main/actions.png)\n\
                  ![travis](https://github.com/o/r/raw/main/travis.png)\n\
                  ![evil](https://evil.com/x.png)\n\
                  ![evil2](https://github.com.evil.com/x.png)\n\
                  ![http](http://github.com/o/r/raw/main/a.png)\n\
                  ![case](https://github.com/o/r/raw/main/LOGO.PNG)\n\
                  ![keep](https://github.com/o/r/raw/main/keep.png)\n";
        assert_eq!(
            extract_images(md, BASE),
            vec!["https://github.com/o/r/raw/main/keep.png"]
        );
    }

    #[test]
    fn extract_images_resolves_relative_and_protocol_relative() {
        let md = "![rel](img/pic.png)\n\
                  ![proto](//raw.githubusercontent.com/a/b.png)\n\
                  ![root](/rooted.png)\n";
        assert_eq!(
            extract_images(md, BASE),
            vec![
                "https://raw.githubusercontent.com/owner/repo/main/img/pic.png",
                "https://raw.githubusercontent.com/a/b.png",
                "https://raw.githubusercontent.com/owner/repo/main/rooted.png",
            ]
        );
    }

    #[test]
    fn extract_images_dedupes_and_limits_to_six() {
        let mut md = String::from(
            "![a](https://github.com/o/r/blob/main/x.png)\n\
             ![b](https://github.com/o/r/raw/main/x.png)\n",
        );
        for i in 0..8 {
            md.push_str(&format!("![p{i}](https://github.com/o/r/raw/main/p{i}.png)\n"));
        }
        assert_eq!(
            extract_images(&md, BASE),
            vec![
                "https://github.com/o/r/raw/main/x.png",
                "https://github.com/o/r/raw/main/p0.png",
                "https://github.com/o/r/raw/main/p1.png",
                "https://github.com/o/r/raw/main/p2.png",
                "https://github.com/o/r/raw/main/p3.png",
                "https://github.com/o/r/raw/main/p4.png",
            ]
        );
    }

    #[test]
    fn cache_expires_after_ttl_without_sliding() {
        let t0 = Instant::now();
        let mut cache = Cache::new(Duration::from_secs(600), 150);
        cache.insert("u1", t0, Cached::Text("a".to_string()));
        let at = |secs| t0 + Duration::from_secs(secs);
        assert_eq!(cache.get("u1", at(0)), Some(Cached::Text("a".to_string())));
        assert_eq!(cache.get("u1", at(599)), Some(Cached::Text("a".to_string())));
        assert_eq!(cache.get("u1", at(600)), None);
        assert_eq!(cache.get("u1", at(601)), None);
    }

    #[test]
    fn cache_evicts_oldest_when_full() {
        let t0 = Instant::now();
        let mut cache = Cache::new(Duration::from_secs(600), 3);
        for url in ["u1", "u2", "u3"] {
            cache.insert(url, t0, Cached::Text(url.to_string()));
        }
        // 命中不改变淘汰顺序（FIFO，不是 LRU）。
        assert!(cache.get("u1", t0).is_some());
        cache.insert("u4", t0, Cached::Text("u4".to_string()));
        assert_eq!(cache.entries.len(), 3);
        assert!(cache.get("u1", t0).is_none());
        assert!(cache.get("u2", t0).is_some());
        assert!(cache.get("u3", t0).is_some());
        assert!(cache.get("u4", t0).is_some());
        // 已有键原位更新，不新增条目。
        cache.insert("u2", t0, Cached::Text("new".to_string()));
        assert_eq!(cache.entries.len(), 3);
        assert_eq!(cache.get("u2", t0), Some(Cached::Text("new".to_string())));
    }

    #[test]
    fn cache_default_capacity_is_150() {
        assert_eq!(CACHE_CAPACITY, 150);
        assert_eq!(CACHE_TTL, Duration::from_secs(600));
        assert_eq!(NETWORK_TIMEOUT, Duration::from_secs(12));
        let t0 = Instant::now();
        let mut cache = Cache::new(CACHE_TTL, CACHE_CAPACITY);
        for i in 0..151 {
            cache.insert(&format!("u{i}"), t0, Cached::Text(i.to_string()));
        }
        assert_eq!(cache.entries.len(), 150);
        assert!(cache.get("u0", t0).is_none());
        assert!(cache.get("u1", t0).is_some());
        assert!(cache.get("u150", t0).is_some());
    }
}

/// 搜索词归一化：去首尾空白、按 UTF-16 码元截 160（对齐 JS `.slice(0, 160)`），空串回退缺省词。
fn normalize_query(raw: Option<&str>) -> String {
    let trimmed = raw.unwrap_or("").trim();
    let mut units = 0;
    let mut truncated = String::new();
    for ch in trimmed.chars() {
        let width = ch.len_utf16();
        if units + width > MAX_QUERY_UNITS {
            break;
        }
        units += width;
        truncated.push(ch);
    }
    if truncated.is_empty() {
        DEFAULT_QUERY.to_string()
    } else {
        truncated
    }
}

/// 页码解析并钳制到 1..=40：非法/0 视为 1，负数钳到 1，超大（含 1e400）钳到 40，小数截断。
fn parse_page(raw: Option<&str>) -> u32 {
    let page = raw
        .map(str::trim)
        // 只接受十进制数字写法，避免 Rust 把 "inf"/"NaN" 当数字（JS `Number` 视为 NaN）。
        .filter(|value| {
            !value.is_empty()
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || matches!(byte, b'+' | b'-' | b'.' | b'e' | b'E'))
        })
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| !value.is_nan() && *value != 0.0)
        .unwrap_or(1.0);
    page.clamp(1.0, MAX_PAGE as f64).trunc() as u32
}

/// 等价于 JS `encodeURIComponent`：保留 `A-Za-z0-9-_.!~*'()`，其余按 UTF-8 字节 `%XX`。
fn encode_uri_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &byte in input.as_bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if keep {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// 解析查询串（等价 `URLSearchParams.get`）：`+` 作空格、`%XX` 按 UTF-8 解码，重复键取首个。
fn query_param(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(raw_key) == name {
            return Some(percent_decode(raw_value));
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = hex_value(bytes[i + 1]);
                let lo = hex_value(bytes[i + 2]);
                if let (Some(hi), Some(lo)) = (hi, lo) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// 拼出 GitHub 搜索 API 地址，与上游 `github.mjs` 逐参数一致。
fn search_url(api_base: &str, query: &str) -> String {
    let q = normalize_query(query_param(query, "q").as_deref());
    let page = parse_page(query_param(query, "page").as_deref());
    format!(
        "{}/search/repositories?per_page={}&page={}&sort=stars&q={}",
        api_base,
        PER_PAGE,
        page,
        encode_uri_component(&format!("{q} archived:false"))
    )
}

/// 仓库标识校验：`^[\w.-]+/[\w.-]+$`（JS `\w` 仅 ASCII）。
fn valid_repo_id(id: &str) -> bool {
    let mut parts = id.split('/');
    let owner = parts.next().unwrap_or("");
    let repo = parts.next().unwrap_or("");
    parts.next().is_none()
        && !owner.is_empty()
        && !repo.is_empty()
        && is_js_word_dot_dash(owner)
        && is_js_word_dot_dash(repo)
}

/// 分支名校验：`^[-\w.]+$`（JS `\w` 仅 ASCII）。
fn valid_branch(branch: &str) -> bool {
    !branch.is_empty() && is_js_word_dot_dash(branch)
}

fn is_js_word_dot_dash(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}

/// 从 README 文本提取配图地址（对应上游正则 + 过滤 + URL 解析 + `/blob/`→`/raw/` + 去重取 6）。
fn extract_images(md: &str, base: &str) -> Vec<String> {
    static IMAGE_RE: OnceLock<regex::Regex> = OnceLock::new();
    static FILTER_RE: OnceLock<regex::Regex> = OnceLock::new();
    let image_re = IMAGE_RE.get_or_init(|| {
        regex::Regex::new(r#"(?i)!\[[^\]]*\]\(<?([^ )>]+)|<img[^>]*?\bsrc=["']([^"']+)"#)
            .expect("valid image regex")
    });
    let filter_re = FILTER_RE.get_or_init(|| {
        regex::Regex::new(r"(?i)badge|shields|logo|icon|\.svg|actions|sponsor|travis|avatar")
            .expect("valid filter regex")
    });
    let Ok(base_url) = url::Url::parse(base) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for captures in image_re.captures_iter(md) {
        let Some(raw) = captures.get(1).or_else(|| captures.get(2)) else {
            continue;
        };
        let candidate = raw.as_str();
        if filter_re.is_match(candidate) {
            continue;
        }
        // 去掉一个前导斜杠（但不破坏 `//host/...` 协议相对地址）。
        let stripped = match candidate.strip_prefix('/') {
            Some(rest) if !rest.starts_with('/') => rest,
            _ => candidate,
        };
        let Ok(joined) = base_url.join(stripped) else {
            continue;
        };
        if joined.scheme() != "https" || !is_github_host(joined.host_str().unwrap_or("")) {
            continue;
        }
        // 上游 `u.href.replace("/blob/", "/raw/")` 只替换首个匹配。
        let href = joined.as_str().replacen("/blob/", "/raw/", 1);
        if !out.contains(&href) {
            out.push(href);
            if out.len() >= MAX_IMAGES {
                break;
            }
        }
    }
    out
}

/// 主机名匹配 `(^|\.)(github\.com|githubusercontent\.com)$`。
fn is_github_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    ["github.com", "githubusercontent.com"]
        .iter()
        .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
}
