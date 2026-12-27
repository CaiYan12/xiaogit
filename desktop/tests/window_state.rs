//! 窗口几何持久化与数据目录规则（纯逻辑：不创建真实窗口）。

#[allow(dead_code)]
#[path = "../src/window_state.rs"]
mod window_state;

use std::path::{Path, PathBuf};

use window_state::{Geometry, Rect};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xiaogit-window-state-test-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn monitor(x: i32, y: i32, width: u32, height: u32) -> Rect {
    Rect::new(x, y, width, height)
}

fn geom(x: i32, y: i32, width: u32, height: u32) -> Geometry {
    Geometry {
        x,
        y,
        width,
        height,
        maximized: false,
    }
}

#[test]
fn load_returns_none_when_file_missing() {
    let path = temp_dir("missing").join("window.json");
    assert_eq!(window_state::load(&path), None);
}

#[test]
fn save_creates_parent_directory_and_roundtrips_geometry() {
    let root = temp_dir("roundtrip");
    let path = window_state::window_state_path(&root);
    let saved = Geometry {
        x: 120,
        y: 80,
        width: 1400,
        height: 900,
        maximized: true,
    };
    window_state::save(&path, &saved);
    assert_eq!(window_state::load(&path), Some(saved));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn save_overwrites_previous_geometry() {
    let root = temp_dir("overwrite");
    let path = window_state::window_state_path(&root);
    window_state::save(&path, &geom(1, 2, 1280, 860));
    window_state::save(&path, &geom(300, 400, 1000, 700));
    assert_eq!(window_state::load(&path), Some(geom(300, 400, 1000, 700)));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn load_returns_none_for_corrupt_json() {
    let root = temp_dir("corrupt");
    std::fs::create_dir_all(&root).unwrap();
    let path = window_state::window_state_path(&root);
    std::fs::write(&path, b"not json at all").unwrap();
    assert_eq!(window_state::load(&path), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn load_tolerates_utf8_bom() {
    let root = temp_dir("bom");
    std::fs::create_dir_all(&root).unwrap();
    let path = window_state::window_state_path(&root);
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(br#"{"x":1,"y":2,"width":1280,"height":860,"maximized":false}"#);
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(window_state::load(&path), Some(geom(1, 2, 1280, 860)));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn load_returns_none_for_incomplete_json() {
    let root = temp_dir("incomplete");
    std::fs::create_dir_all(&root).unwrap();
    let path = window_state::window_state_path(&root);
    std::fs::write(&path, br#"{"x":10,"y":20}"#).unwrap();
    assert_eq!(window_state::load(&path), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn save_writes_utf8_json_with_expected_fields() {
    let root = temp_dir("fields");
    let path = window_state::window_state_path(&root);
    window_state::save(&path, &geom(10, 20, 1280, 860));
    let text = std::fs::read_to_string(&path).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["x"], 10);
    assert_eq!(value["y"], 20);
    assert_eq!(value["width"], 1280);
    assert_eq!(value["height"], 860);
    assert_eq!(value["maximized"], false);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn is_reachable_accepts_window_on_primary_monitor() {
    let monitors = [monitor(0, 0, 1920, 1080)];
    assert!(window_state::is_reachable(
        &geom(100, 100, 1280, 860),
        &monitors
    ));
}

#[test]
fn is_reachable_accepts_window_on_secondary_monitor_with_negative_coords() {
    let monitors = [monitor(0, 0, 1920, 1080), monitor(-1920, 0, 1920, 1080)];
    assert!(window_state::is_reachable(
        &geom(-1800, 50, 1280, 860),
        &monitors
    ));
}

#[test]
fn is_reachable_accepts_window_on_monitor_below_primary() {
    let monitors = [monitor(0, 0, 1920, 1080), monitor(0, 1080, 1920, 1080)];
    assert!(window_state::is_reachable(
        &geom(200, 1200, 1280, 860),
        &monitors
    ));
}

#[test]
fn is_reachable_rejects_window_off_all_monitors() {
    let monitors = [monitor(0, 0, 1920, 1080)];
    assert!(!window_state::is_reachable(
        &geom(4000, 100, 1280, 860),
        &monitors
    ));
}

#[test]
fn is_reachable_rejects_window_from_unplugged_secondary_monitor() {
    let monitors = [monitor(0, 0, 1920, 1080)];
    assert!(!window_state::is_reachable(
        &geom(-1800, 50, 1280, 860),
        &monitors
    ));
}

#[test]
fn is_reachable_rejects_tiny_sliver_overlap() {
    let monitors = [monitor(0, 0, 1920, 1080)];
    // 仅左侧 20px 落在屏幕内，标题栏无法抓取。
    assert!(!window_state::is_reachable(
        &geom(1900, 100, 1280, 860),
        &monitors
    ));
    // 仅底部 10px 落在屏幕内。
    assert!(!window_state::is_reachable(
        &geom(100, 1070, 1280, 860),
        &monitors
    ));
}

#[test]
fn is_reachable_accepts_partially_visible_window_with_grabbable_area() {
    let monitors = [monitor(0, 0, 1920, 1080)];
    assert!(window_state::is_reachable(
        &geom(1700, 100, 1280, 860),
        &monitors
    ));
}

#[test]
fn restore_clamps_size_to_minimum() {
    let monitors = [monitor(0, 0, 1920, 1080)];
    let restored = window_state::restore(geom(100, 100, 100, 50), &monitors).unwrap();
    assert_eq!(restored.width, window_state::MIN_WIDTH);
    assert_eq!(restored.height, window_state::MIN_HEIGHT);
}

#[test]
fn restore_rejects_offscreen_geometry() {
    let monitors = [monitor(0, 0, 1920, 1080)];
    assert_eq!(
        window_state::restore(geom(5000, 5000, 1280, 860), &monitors),
        None
    );
}

#[test]
fn restore_preserves_position_size_and_maximized_flag() {
    let monitors = [monitor(0, 0, 1920, 1080), monitor(-1920, 0, 1920, 1080)];
    let saved = Geometry {
        x: -1600,
        y: 120,
        width: 1400,
        height: 900,
        maximized: true,
    };
    assert_eq!(window_state::restore(saved, &monitors), Some(saved));
}

#[test]
fn centered_places_window_in_middle_of_monitor() {
    let monitor = monitor(0, 0, 1920, 1080);
    assert_eq!(window_state::centered(1280, 900, monitor), (320, 90));
}

#[test]
fn centered_uses_monitor_origin_for_secondary_monitor() {
    let monitor = monitor(-1920, 0, 1920, 1080);
    assert_eq!(window_state::centered(1280, 900, monitor), (-1600, 90));
}

#[test]
fn centered_saturates_when_window_larger_than_monitor() {
    let monitor = monitor(0, 0, 800, 600);
    assert_eq!(window_state::centered(1280, 900, monitor), (0, 0));
}

#[test]
fn app_data_dir_uses_localappdata() {
    assert_eq!(
        window_state::app_data_dir_from(Some(r"C:\Users\me\AppData\Local")),
        Path::new(r"C:\Users\me\AppData\Local").join("xiaogit-desktop")
    );
}

#[test]
fn app_data_dir_falls_back_when_localappdata_missing() {
    let dir = window_state::app_data_dir_from(None);
    assert_eq!(
        dir.file_name().and_then(|n| n.to_str()),
        Some("xiaogit-desktop")
    );
}

#[test]
fn window_state_path_and_webview_dir_live_under_data_dir() {
    let base = Path::new(r"C:\Users\me\AppData\Local\xiaogit-desktop");
    assert_eq!(
        window_state::window_state_path(base),
        base.join("window.json")
    );
    assert_eq!(window_state::webview_data_dir(base), base.join("webview"));
}
