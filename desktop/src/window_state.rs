//! 窗口几何持久化与数据目录规则。
//!
//! 桌面版 06（#7）：窗口位置/大小/最大化状态保存到
//! `%LOCALAPPDATA%\xiaogit-desktop\window.json`，启动时校验窗口仍在可见屏幕内；
//! WebView2 用户数据目录固定在 `%LOCALAPPDATA%\xiaogit-desktop\webview`。
//! 本模块只含纯逻辑（不创建窗口），便于集成测试。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 应用数据目录名（位于 `%LOCALAPPDATA%` 下）。
pub const DATA_DIR_NAME: &str = "xiaogit-desktop";
/// 窗口几何文件名。
pub const WINDOW_FILE: &str = "window.json";
/// WebView2 用户数据子目录名（localStorage / IndexedDB 按应用 origin 存于此）。
pub const WEBVIEW_DIR: &str = "webview";
/// 窗口内尺寸下限（物理像素；tao 创建窗口时还会按 `with_min_inner_size` 的逻辑尺寸与 DPI 再钳制）。
pub const MIN_WIDTH: u32 = 960;
pub const MIN_HEIGHT: u32 = 600;
/// 默认窗口内尺寸（首次启动，逻辑像素）。
pub const DEFAULT_WIDTH: u32 = 1280;
pub const DEFAULT_HEIGHT: u32 = 860;
/// 恢复时要求的最小可见重叠（宽/高，物理像素），保证标题栏可抓取。
const MIN_VISIBLE_WIDTH: i64 = 100;
const MIN_VISIBLE_HEIGHT: i64 = 50;

/// 窗口几何（物理像素）：外框左上角位置 + 客户区内尺寸 + 是否最大化。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

/// 显示器矩形（物理像素，虚拟屏幕坐标）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    pub fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// 由 `LOCALAPPDATA` 值推导应用数据目录；缺失时回退到系统临时目录。
pub fn app_data_dir_from(local_app_data: Option<&str>) -> PathBuf {
    let base = match local_app_data
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => PathBuf::from(value),
        None => std::env::temp_dir(),
    };
    base.join(DATA_DIR_NAME)
}

/// 当前用户的应用数据目录：`%LOCALAPPDATA%\xiaogit-desktop`。
pub fn app_data_dir() -> PathBuf {
    let value = std::env::var("LOCALAPPDATA").ok();
    app_data_dir_from(value.as_deref())
}

/// 窗口几何文件路径：`<data_dir>\window.json`。
pub fn window_state_path(data_dir: &Path) -> PathBuf {
    data_dir.join(WINDOW_FILE)
}

/// WebView2 用户数据目录：`<data_dir>\webview`。
pub fn webview_data_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(WEBVIEW_DIR)
}

/// 读取窗口几何；文件缺失、损坏或缺字段时返回 `None`（容忍 UTF-8 BOM）。
pub fn load(path: &Path) -> Option<Geometry> {
    let raw = std::fs::read_to_string(path).ok()?;
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    serde_json::from_str::<Geometry>(raw).ok()
}

/// 保存窗口几何（自动创建父目录）；失败时忽略，不阻塞关闭流程。
pub fn save(path: &Path, geometry: &Geometry) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(raw) = serde_json::to_string(geometry) {
        let _ = std::fs::write(path, raw);
    }
}

/// 窗口与任一显示器是否有足够重叠（至少 100×50 物理像素，保证可抓取）。
pub fn is_reachable(geometry: &Geometry, monitors: &[Rect]) -> bool {
    let left = geometry.x as i64;
    let top = geometry.y as i64;
    let right = left + geometry.width as i64;
    let bottom = top + geometry.height as i64;
    monitors.iter().any(|monitor| {
        let m_left = monitor.x as i64;
        let m_top = monitor.y as i64;
        let m_right = m_left + monitor.width as i64;
        let m_bottom = m_top + monitor.height as i64;
        let overlap_w = right.min(m_right) - left.max(m_left);
        let overlap_h = bottom.min(m_bottom) - top.max(m_top);
        overlap_w >= MIN_VISIBLE_WIDTH && overlap_h >= MIN_VISIBLE_HEIGHT
    })
}

/// 恢复已保存的几何：尺寸钳制到最小值，且必须仍在某个可见显示器内。
pub fn restore(saved: Geometry, monitors: &[Rect]) -> Option<Geometry> {
    let geometry = Geometry {
        width: saved.width.max(MIN_WIDTH),
        height: saved.height.max(MIN_HEIGHT),
        ..saved
    };
    is_reachable(&geometry, monitors).then_some(geometry)
}

/// 首次启动：在显示器内居中放置指定外框尺寸的窗口，返回外框左上角坐标。
pub fn centered(outer_width: u32, outer_height: u32, monitor: Rect) -> (i32, i32) {
    let x = monitor.x + (monitor.width.saturating_sub(outer_width) / 2) as i32;
    let y = monitor.y + (monitor.height.saturating_sub(outer_height) / 2) as i32;
    (x, y)
}
