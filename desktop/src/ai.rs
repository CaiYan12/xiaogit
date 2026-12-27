//! AI 代理：移植自上游 `server.mjs` 的 `/ai` 路由。
//!
//! 出网走 `ureq` + 系统 SChannel TLS（native-tls 在 Windows 上即 SChannel，
//! 根证书用系统证书库），35 秒超时。密钥只用于当次上游请求：不落盘、不写日志，
//! 也不出现在响应正文或错误信息里。

use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

/// DeepSeek 对话补全接口根地址（无尾斜杠）。
pub const DEFAULT_BASE_URL: &str = "https://api.deepseek.com";
/// 转发超时（上游 `AbortSignal.timeout(35000)`）。
pub const TIMEOUT: Duration = Duration::from_secs(35);
/// 模型（上游固定 `deepseek-flash`）。
pub const MODEL: &str = "deepseek-flash";
/// 最大输出 token（上游固定 600）。
pub const MAX_TOKENS: u32 = 600;

/// AI 代理配置；默认指向真实 DeepSeek，测试可指向本地假上游。
#[derive(Clone, Debug)]
pub struct Config {
    /// DeepSeek API 根地址（无尾斜杠）。
    pub base_url: String,
    /// 转发超时。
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
            base_url: DEFAULT_BASE_URL.to_string(),
            timeout: TIMEOUT,
            user_agent: format!(
                "xiaogit-desktop/{}",
                crate::version::display_version(env!("XIAOGIT_UPSTREAM_VERSION"), revision)
            ),
        }
    }
}

/// 上游调用的失败原因；展示文案由服务层（server.rs）决定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// DeepSeek 返回非 2xx 状态码。
    Status(u16),
    /// 网络、超时、解析等其它错误（消息仅用于调试，不含密钥）。
    Other(String),
}

/// 无状态 AI 客户端；`Agent` 可跨线程共享，因此可被各请求线程共用。
pub struct Ai {
    base_url: String,
    agent: ureq::Agent,
}

impl Ai {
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
        Self {
            base_url: config.base_url.trim_end_matches('/').to_string(),
            agent: agent_config.into(),
        }
    }

    /// 转发 `messages` 到 DeepSeek 对话补全接口，返回上游 `/ai` 的响应 JSON 文本：
    /// `{text, model, tokens, reasoning}`。
    pub fn complete(&self, messages: Option<Value>, key: &str) -> Result<String, Error> {
        let payload = ChatRequest {
            model: MODEL,
            thinking: Thinking { kind: "disabled" },
            messages,
            max_tokens: MAX_TOKENS,
        };
        let body = serde_json::to_string(&payload)
            .map_err(|err| Error::Other(err.to_string()))?;
        let url = format!("{}/chat/completions", self.base_url);
        let mut response = self
            .agent
            .post(&url)
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {key}"))
            .send(body)
            .map_err(|err| Error::Other(err.to_string()))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(Error::Status(status));
        }
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|err| Error::Other(err.to_string()))?;
        let parsed: Value =
            serde_json::from_str(&text).map_err(|err| Error::Other(err.to_string()))?;
        let message = parsed
            .pointer("/choices/0/message")
            .and_then(Value::as_object)
            .ok_or_else(|| Error::Other("missing choices[0].message".to_string()))?;
        let tokens = parsed
            .pointer("/usage/total_tokens")
            .cloned()
            .ok_or_else(|| Error::Other("missing usage.total_tokens".to_string()))?;
        let result = AiResponse {
            text: message.get("content").cloned(),
            model: parsed.get("model").cloned(),
            tokens,
            reasoning: message.get("reasoning_content").is_some_and(truthy),
        };
        serde_json::to_string(&result).map_err(|err| Error::Other(err.to_string()))
    }
}

/// 转发给 DeepSeek 的请求体；字段顺序与上游对象字面量一致。
#[derive(Serialize)]
struct ChatRequest {
    model: &'static str,
    thinking: Thinking,
    #[serde(skip_serializing_if = "Option::is_none")]
    messages: Option<Value>,
    max_tokens: u32,
}

#[derive(Serialize)]
struct Thinking {
    #[serde(rename = "type")]
    kind: &'static str,
}

/// `/ai` 响应体；字段顺序与上游一致（缺失的 `text`/`model` 按 `JSON.stringify` 语义省略）。
#[derive(Serialize)]
struct AiResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<Value>,
    tokens: Value,
    reasoning: bool,
}

/// JavaScript 真值判断（上游 `!!reasoning_content`）。
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}
