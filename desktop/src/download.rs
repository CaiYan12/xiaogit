//! 导出下载 UX 的纯逻辑：另存为初值、IPC 兜底文件名、注入脚本调用串。
//!
//! 页面通过 `Blob` + `<a download>` 导出脚本；外壳在 WebView2 下载回调里弹出原生
//! 「另存为」对话框，并驱动注入脚本显示导出进度条与导出提示。

use std::path::{Path, PathBuf};

/// 注入脚本（`download_ui.js`）在页面文档创建时注入。
pub const SCRIPT: &str = include_str!("download_ui.js");

/// 既没有 WebView2 建议文件名、也没有 IPC 兜底文件名时使用的默认导出文件名。
pub const DEFAULT_EXPORT_NAME: &str = "xiaogit-export.mjs";

/// 页面 `a[download]` 点击经 IPC 上报的文件名消息类型。
const IPC_MESSAGE_TYPE: &str = "export";

/// 注入脚本调用前缀（命名空间 `window.__xiaogitDesktop`）。
const SCRIPT_PREFIX: &str = "window.__xiaogitDesktop && window.__xiaogitDesktop.";

/// Windows 文件名长度上限。
const MAX_FILENAME_LEN: usize = 255;

/// 文件名是否为可安全用作默认文件名的基名（不含路径分隔符、盘符、控制字符）。
fn is_safe_filename(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    if name.chars().count() > MAX_FILENAME_LEN {
        return false;
    }
    !name.chars().any(|ch| {
        ch.is_control() || matches!(ch, '/' | '\\' | ':' | '"' | '<' | '>' | '|' | '?' | '*')
    }) && !name.ends_with([' ', '.'])
}

/// 路径字符串是否以目录分隔符结尾（表示只有目录、没有文件名）。
fn ends_with_separator(path: &Path) -> bool {
    let text = path.as_os_str().to_string_lossy();
    text.ends_with('/') || text.ends_with('\\')
}

/// WebView2 建议路径里的文件名（为空、目录、非法则视为无）。
fn suggested_filename(suggested: &Path) -> Option<&std::ffi::OsStr> {
    if suggested.as_os_str().is_empty()
        || ends_with_separator(suggested)
        || suggested.is_dir()
    {
        return None;
    }
    let name = suggested.file_name()?;
    is_safe_filename(name.to_str()?).then_some(name)
}

/// 解析「另存为」对话框的初始完整路径。
///
/// 默认目录优先取系统下载目录；文件名优先取 WebView2 给出的建议文件名，
/// 缺失时用页面 `a[download]` 经 IPC 上报的兜底文件名，再不行用默认导出文件名。
pub fn resolve_save_path(
    suggested: &Path,
    downloads_dir: Option<&Path>,
    reported_name: Option<&str>,
) -> PathBuf {
    let name = suggested_filename(suggested)
        .map(|name| name.to_os_string())
        .or_else(|| {
            reported_name
                .filter(|name| is_safe_filename(name))
                .map(Into::into)
        })
        .unwrap_or_else(|| DEFAULT_EXPORT_NAME.into());
    let dir = downloads_dir
        .filter(|dir| !dir.as_os_str().is_empty())
        .or_else(|| {
            suggested
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
        });
    match dir {
        Some(dir) => dir.join(name),
        None => PathBuf::from(name),
    }
}

/// 解析注入脚本经 IPC 上报的消息，返回安全的文件名。
pub fn parse_ipc_message(message: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(message).ok()?;
    if value.get("type")?.as_str()? != IPC_MESSAGE_TYPE {
        return None;
    }
    let name = value.get("name")?.as_str()?;
    is_safe_filename(name).then(|| name.to_string())
}

/// 注入脚本调用：显示导出进度条。
pub fn start_script() -> String {
    format!("{SCRIPT_PREFIX}downloadStart()")
}

/// 注入脚本调用：隐藏进度条并显示导出提示。
///
/// 成功时把路径编码为 JSON/JS 字符串字面量（路径可能含引号、反斜杠或中文）；
/// 失败时不传路径。
pub fn done_script(ok: bool, path: Option<&Path>) -> String {
    let path_literal = if ok {
        match path {
            Some(path) => serde_json::to_string(&path.to_string_lossy())
                .unwrap_or_else(|_| "null".to_string()),
            None => "null".to_string(),
        }
    } else {
        "null".to_string()
    };
    format!("{SCRIPT_PREFIX}downloadDone({ok}, {path_literal})")
}
