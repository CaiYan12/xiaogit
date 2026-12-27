#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! 小Git书桌面版外壳：单进程、原生窗口 + 系统 WebView2。
//!
//! 本票（桌面版 01）只打通「窗口 + WebView2 + 生命周期」竖切：显示占位页，
//! 关窗即退出。内置服务与前端嵌入由后续票接入。

mod version;

/// 窗口底色，防止 WebView2 加载期间白闪。
const BACKGROUND: (u8, u8, u8, u8) = (0xf5, 0xf5, 0xf7, 0xff);
const PLACEHOLDER_HTML: &str = r#"<!doctype html>
<html lang="zh-CN">
<head><meta charset="utf-8"><title>小Git书</title></head>
<body style="margin:0;background:#f5f5f7;font-family:'Segoe UI',system-ui,sans-serif">
<h1 style="margin:24px">小Git书</h1>
</body>
</html>"#;
const ICON_32: &[u8] = include_bytes!("../icon-32.rgba");

fn main() {
    if std::env::args().skip(1).any(|arg| arg == "--version") {
        print_version();
        return;
    }
    if let Err(err) = run() {
        fatal(&format!("小Git书启动失败：{err}"));
    }
}

fn print_version() {
    #[cfg(windows)]
    attach_parent_console();
    let revision = env!("XIAOGIT_REVISION")
        .parse()
        .expect("build.rs sets XIAOGIT_REVISION to a number");
    println!("{}", version::display_version(env!("XIAOGIT_UPSTREAM_VERSION"), revision));
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    use tao::{
        dpi::{LogicalSize, PhysicalPosition},
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoop},
        window::{Icon, WindowBuilder},
    };
    use wry::WebViewBuilder;

    let event_loop = EventLoop::new();
    let icon = Icon::from_rgba(ICON_32.to_vec(), 32, 32)?;
    let window = WindowBuilder::new()
        .with_title("小Git书")
        .with_inner_size(LogicalSize::new(1280.0, 860.0))
        .with_min_inner_size(LogicalSize::new(960.0, 600.0))
        .with_background_color(BACKGROUND)
        .with_window_icon(Some(icon))
        .with_visible(false)
        .build(&event_loop)?;

    // 首次启动居中到主显示器（按窗口外框尺寸计算）。
    if let Some(monitor) = event_loop
        .primary_monitor()
        .or_else(|| event_loop.available_monitors().next())
    {
        let screen = monitor.size();
        let outer = window.outer_size();
        let x = monitor.position().x + (screen.width.saturating_sub(outer.width) / 2) as i32;
        let y = monitor.position().y + (screen.height.saturating_sub(outer.height) / 2) as i32;
        window.set_outer_position(PhysicalPosition::new(x, y));
    }

    let webview = WebViewBuilder::new()
        .with_html(PLACEHOLDER_HTML)
        .with_background_color(BACKGROUND)
        .build(&window)?;

    window.set_visible(true);

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
        // 保持 WebView 存活直到事件循环结束。
        let _ = &webview;
    });
}

#[cfg(windows)]
fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    // GUI 子系统进程没有控制台；从终端运行 `--version` 时附着到父进程控制台，
    // 让 stdout 输出可见（被重定向到管道时不受影响）。
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(windows)]
fn fatal(message: &str) -> ! {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let text: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let caption: Vec<u16> = "小Git书".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
    std::process::exit(1);
}

#[cfg(not(windows))]
fn fatal(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}
