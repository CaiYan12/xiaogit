//! 外壳策略：导航/外链分类、剪贴板与下载权限、devtools 开关（纯逻辑，可测试）。
//!
//! 桌面版 06（#7）：窗内只允许本应用 origin；其它 http(s) 链接交系统默认浏览器；
//! 非 http(s) 协议一律拒绝。

use url::Url;
use wry::{PermissionKind, PermissionResponse};

/// 导航处理结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavAction {
    /// 允许在窗内导航（本应用 origin）。
    Allow,
    /// 交系统默认浏览器打开，并拒绝窗内导航。
    OpenExternal,
    /// 拒绝（非 http(s) 协议或无法解析）。
    Deny,
}

/// 解析为 http(s) URL；其它协议或无法解析返回 `None`。
fn parse_web_url(url: &str) -> Option<Url> {
    Url::parse(url)
        .ok()
        .filter(|parsed| matches!(parsed.scheme(), "http" | "https"))
}

/// 是否为可交系统浏览器打开的 http(s) 地址。
pub fn is_web_url(url: &str) -> bool {
    parse_web_url(url).is_some()
}

/// 判断窗内导航目标：本应用 origin 放行；其它 http(s) 交系统浏览器；其余拒绝。
pub fn classify_navigation(url: &str, app_origin: &str) -> NavAction {
    let Some(parsed) = parse_web_url(url) else {
        return NavAction::Deny;
    };
    if let Ok(expected) = Url::parse(app_origin) {
        if parsed.origin() == expected.origin() {
            return NavAction::Allow;
        }
    }
    NavAction::OpenExternal
}

/// 新窗口请求（`target=_blank` / `window.open`）：http(s) 交系统浏览器，其余拒绝。
pub fn new_window_action(url: &str) -> NavAction {
    if is_web_url(url) {
        NavAction::OpenExternal
    } else {
        NavAction::Deny
    }
}

/// 单实例判定结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceOutcome {
    /// 没有其它实例：继续启动。
    Start,
    /// 已有实例且已成功请求其置前：本进程退出。
    Focused,
    /// 已有实例但无法置前：提示后本进程退出（绝不启动第二个实例）。
    Unreachable,
}

/// 互斥量显示已有实例时一律不启动：只尝试置前并退出。
pub fn existing_instance_outcome(
    already_running: bool,
    wake: impl FnOnce() -> bool,
) -> InstanceOutcome {
    if !already_running {
        InstanceOutcome::Start
    } else if wake() {
        InstanceOutcome::Focused
    } else {
        InstanceOutcome::Unreachable
    }
}

/// devtools 开关：debug 构建默认启用；release 仅在 `XIAOGIT_DEVTOOLS=1` 时启用。
pub fn devtools_enabled(is_debug: bool, env_value: Option<&str>) -> bool {
    is_debug || env_value == Some("1")
}

/// 权限回调：放行剪贴板读取与同一页面内的多次自动下载（连续导出脚本时 WebView2 会请求
/// 该权限，默认行为会静默拦截第二次下载）；其余走默认流程。
pub fn permission_response(kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::ClipboardRead | PermissionKind::AutomaticDownloads => {
            PermissionResponse::Allow
        }
        _ => PermissionResponse::Default,
    }
}
