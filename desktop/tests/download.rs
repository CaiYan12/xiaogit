//! 导出下载 UX 的纯逻辑：另存为初值、IPC 兜底文件名、注入脚本调用串。

#[allow(dead_code)]
#[path = "../src/download.rs"]
mod download;

use std::path::{Path, PathBuf};

const DOWNLOADS: &str = r"C:\Users\me\Downloads";

#[test]
fn suggested_path_with_filename_lands_in_downloads_dir() {
    let suggested = Path::new(r"C:\Users\me\Downloads\xiaogit-recommend.mjs");
    let resolved = download::resolve_save_path(suggested, Some(Path::new(DOWNLOADS)), None);
    assert_eq!(resolved, PathBuf::from(r"C:\Users\me\Downloads\xiaogit-recommend.mjs"));
}

#[test]
fn suggested_path_keeps_filename_but_uses_downloads_dir_as_default_directory() {
    // WebView2 给的目录可能不同（如用户改过默认下载位置）；默认目录仍取系统下载目录。
    let suggested = Path::new(r"D:\somewhere\else\xiaogit-board.mjs");
    let resolved = download::resolve_save_path(suggested, Some(Path::new(DOWNLOADS)), None);
    assert_eq!(resolved, PathBuf::from(r"C:\Users\me\Downloads\xiaogit-board.mjs"));
}

#[test]
fn empty_suggested_path_falls_back_to_reported_download_name() {
    let resolved = download::resolve_save_path(
        Path::new(""),
        Some(Path::new(DOWNLOADS)),
        Some("xiaogit-channel.mjs"),
    );
    assert_eq!(resolved, PathBuf::from(r"C:\Users\me\Downloads\xiaogit-channel.mjs"));
}

#[test]
fn directory_only_suggested_path_falls_back_to_reported_download_name() {
    let resolved = download::resolve_save_path(
        Path::new(r"C:\Users\me\Downloads\"),
        Some(Path::new(DOWNLOADS)),
        Some("xiaogit-board.mjs"),
    );
    assert_eq!(resolved, PathBuf::from(r"C:\Users\me\Downloads\xiaogit-board.mjs"));
}

#[test]
fn existing_directory_suggested_path_falls_back_to_reported_download_name() {
    let dir = std::env::temp_dir();
    let resolved = download::resolve_save_path(&dir, Some(Path::new(DOWNLOADS)), Some("xiaogit-board.mjs"));
    assert_eq!(resolved, PathBuf::from(DOWNLOADS).join("xiaogit-board.mjs"));
}

#[test]
fn unsafe_reported_name_is_ignored_and_default_export_name_used() {
    for bad in ["..\\evil.mjs", "a/b.mjs", "C:\\x\\y.mjs", "", "..", "."] {
        let resolved = download::resolve_save_path(
            Path::new(""),
            Some(Path::new(DOWNLOADS)),
            Some(bad),
        );
        assert_eq!(
            resolved,
            PathBuf::from(DOWNLOADS).join(download::DEFAULT_EXPORT_NAME),
            "bad name {bad:?}"
        );
    }
}

#[test]
fn without_downloads_dir_falls_back_to_suggested_parent_then_filename_only() {
    let suggested = Path::new(r"D:\data\xiaogit-recommend.mjs");
    assert_eq!(
        download::resolve_save_path(suggested, None, None),
        PathBuf::from(r"D:\data\xiaogit-recommend.mjs")
    );
    assert_eq!(
        download::resolve_save_path(Path::new("xiaogit-recommend.mjs"), None, None),
        PathBuf::from("xiaogit-recommend.mjs")
    );
}

#[test]
fn suggested_path_whose_filename_is_unsafe_is_not_trusted() {
    // 理论上 WebView2 不会给出，但别把异常路径原样带进对话框初值。
    let suggested = Path::new("..");
    let resolved = download::resolve_save_path(suggested, Some(Path::new(DOWNLOADS)), None);
    assert_eq!(
        resolved,
        PathBuf::from(DOWNLOADS).join(download::DEFAULT_EXPORT_NAME)
    );
}

#[test]
fn parse_ipc_accepts_export_message_with_safe_name() {
    let msg = r#"{"type":"export","name":"xiaogit-recommend.mjs"}"#;
    assert_eq!(
        download::parse_ipc_message(msg),
        Some("xiaogit-recommend.mjs".to_string())
    );
}

#[test]
fn parse_ipc_rejects_other_messages_and_unsafe_names() {
    for msg in [
        "",
        "not json",
        r#"{"type":"other","name":"xiaogit-board.mjs"}"#,
        r#"{"type":"export"}"#,
        r#"{"type":"export","name":"../evil.mjs"}"#,
        r#"{"type":"export","name":"a\\b.mjs"}"#,
        r#"{"type":"export","name":"a/b.mjs"}"#,
        r#"{"type":"export","name":""}"#,
        r#"{"type":"export","name":123}"#,
    ] {
        assert_eq!(download::parse_ipc_message(msg), None, "message {msg:?}");
    }
}

#[test]
fn start_script_calls_namespaced_hook() {
    let js = download::start_script();
    assert!(js.contains("window.__xiaogitDesktop"));
    assert!(js.contains("downloadStart()"));
    assert!(!js.contains("#toast"));
}

#[test]
fn done_script_encodes_success_path_as_js_string() {
    let path = Path::new(r#"C:\Users\me\Downloads\"quote" 中文\xiaogit-recommend.mjs"#);
    let js = download::done_script(true, Some(path));
    assert!(js.contains("window.__xiaogitDesktop"));
    assert!(js.contains("downloadDone(true,"));
    // 路径必须是合法 JS 字符串字面量：用 JSON 解析回来应与原路径一致。
    let literal = js
        .split("downloadDone(true, ")
        .nth(1)
        .and_then(|rest| rest.strip_suffix(')'))
        .expect("done_script embeds path literal");
    let decoded: String = serde_json::from_str(literal).expect("valid JS/JSON string literal");
    assert_eq!(decoded, path.to_string_lossy());
}

#[test]
fn done_script_encodes_failure_without_path() {
    let js = download::done_script(false, Some(Path::new(r"C:\x\y.mjs")));
    assert!(js.contains("downloadDone(false, null)"), "{js}");
}
