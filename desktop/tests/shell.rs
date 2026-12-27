//! 外壳策略：外链/导航分类、剪贴板权限、devtools 开关（纯逻辑）。

#[allow(dead_code)]
#[path = "../src/shell.rs"]
mod shell;

use shell::NavAction;

const ORIGIN: &str = "http://127.0.0.1:17518";

#[test]
fn allows_app_origin_root() {
    assert_eq!(
        shell::classify_navigation("http://127.0.0.1:17518/", ORIGIN),
        NavAction::Allow
    );
}

#[test]
fn allows_app_origin_path_query_and_fragment() {
    for url in [
        "http://127.0.0.1:17518/app.js",
        "http://127.0.0.1:17518/?q=git",
        "http://127.0.0.1:17518/#section",
        "http://127.0.0.1:17518",
    ] {
        assert_eq!(
            shell::classify_navigation(url, ORIGIN),
            NavAction::Allow,
            "{url}"
        );
    }
}

#[test]
fn opens_https_links_externally() {
    assert_eq!(
        shell::classify_navigation("https://github.com/CaiYan12/xiaogit", ORIGIN),
        NavAction::OpenExternal
    );
    assert_eq!(
        shell::classify_navigation("https://youtu.be/NmBfgOanCyk", ORIGIN),
        NavAction::OpenExternal
    );
}

#[test]
fn opens_http_and_other_port_externally() {
    assert_eq!(
        shell::classify_navigation("http://example.com/", ORIGIN),
        NavAction::OpenExternal
    );
    assert_eq!(
        shell::classify_navigation("http://127.0.0.1:5178/", ORIGIN),
        NavAction::OpenExternal
    );
}

#[test]
fn opens_lookalike_hosts_externally() {
    assert_eq!(
        shell::classify_navigation("http://127.0.0.1.evil.com:17518/", ORIGIN),
        NavAction::OpenExternal
    );
    // 用户信息伪装：实际主机是 evil.com。
    assert_eq!(
        shell::classify_navigation("http://127.0.0.1:17518@evil.com/", ORIGIN),
        NavAction::OpenExternal
    );
}

#[test]
fn denies_non_http_schemes() {
    for url in [
        "javascript:alert(1)",
        "file:///C:/Windows/win.ini",
        "mailto:someone@example.com",
        "data:text/html,<h1>x</h1>",
        "about:blank",
        "ms-settings:privacy",
        "chrome://settings",
    ] {
        assert_eq!(
            shell::classify_navigation(url, ORIGIN),
            NavAction::Deny,
            "{url}"
        );
    }
}

#[test]
fn denies_unparseable_urls() {
    assert_eq!(
        shell::classify_navigation("not a url", ORIGIN),
        NavAction::Deny
    );
    assert_eq!(
        shell::classify_navigation("http://127.0.0.1:17518.evil.com/", ORIGIN),
        NavAction::Deny
    );
    assert_eq!(shell::classify_navigation("", ORIGIN), NavAction::Deny);
}

#[test]
fn is_web_url_accepts_only_http_and_https() {
    assert!(shell::is_web_url("https://github.com/"));
    assert!(shell::is_web_url("http://example.com/"));
    assert!(shell::is_web_url("http://127.0.0.1:17518/"));
    assert!(!shell::is_web_url("javascript:alert(1)"));
    assert!(!shell::is_web_url("file:///C:/x"));
    assert!(!shell::is_web_url("mailto:a@b.c"));
    assert!(!shell::is_web_url("not a url"));
}

#[test]
fn devtools_enabled_in_debug_builds_regardless_of_env() {
    assert!(shell::devtools_enabled(true, None));
    assert!(shell::devtools_enabled(true, Some("0")));
}

#[test]
fn devtools_enabled_in_release_only_with_env_one() {
    assert!(shell::devtools_enabled(false, Some("1")));
    assert!(!shell::devtools_enabled(false, None));
    assert!(!shell::devtools_enabled(false, Some("0")));
    assert!(!shell::devtools_enabled(false, Some("")));
    assert!(!shell::devtools_enabled(false, Some("true")));
}

#[test]
fn permission_handler_allows_clipboard_read_and_repeated_downloads() {
    use wry::{PermissionKind, PermissionResponse};
    assert_eq!(
        shell::permission_response(PermissionKind::ClipboardRead),
        PermissionResponse::Allow
    );
    // 连续导出多个脚本时 WebView2 需要该权限，否则第二次下载被静默拦截。
    assert_eq!(
        shell::permission_response(PermissionKind::AutomaticDownloads),
        PermissionResponse::Allow
    );
    assert_eq!(
        shell::permission_response(PermissionKind::Camera),
        PermissionResponse::Default
    );
    assert_eq!(
        shell::permission_response(PermissionKind::Geolocation),
        PermissionResponse::Default
    );
}

#[test]
fn no_existing_instance_starts_without_waking() {
    assert_eq!(
        shell::existing_instance_outcome(false, || panic!("must not wake")),
        shell::InstanceOutcome::Start
    );
}

#[test]
fn existing_instance_wakes_and_exits() {
    assert_eq!(
        shell::existing_instance_outcome(true, || true),
        shell::InstanceOutcome::Focused
    );
}

#[test]
fn existing_instance_without_wake_still_exits() {
    assert_eq!(
        shell::existing_instance_outcome(true, || false),
        shell::InstanceOutcome::Unreachable
    );
}
