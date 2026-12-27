//! 出网客户端的公共构造：`github` 与 `ai` 共用 TLS/Agent 配置与默认 `User-Agent`。
//!
//! 两边的差异只在超时（GitHub 12s / DeepSeek 35s）与地址，由各自 `Config` 传入。

use std::time::Duration;

/// 默认 `User-Agent`：`xiaogit-desktop/<显示版本>`（两条出网路由共用）。
#[allow(dead_code)]
pub fn default_user_agent() -> String {
    let revision: u32 = env!("XIAOGIT_REVISION")
        .parse()
        .expect("build.rs sets XIAOGIT_REVISION to a number");
    format!(
        "xiaogit-desktop/{}",
        crate::version::display_version(env!("XIAOGIT_UPSTREAM_VERSION"), revision)
    )
}

/// 构造共享的 `ureq::Agent`：系统 SChannel TLS + 平台根证书、非 2xx 不视为错误、
/// 全局超时由调用方指定、`Accept: */*`。
#[allow(dead_code)]
pub fn agent(timeout: Duration, user_agent: String) -> ureq::Agent {
    // Windows 上 native-tls 即系统 SChannel；根证书使用系统证书库（非 Mozilla 内置根）。
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .user_agent(user_agent)
        .accept("*/*")
        .build()
        .into()
}
