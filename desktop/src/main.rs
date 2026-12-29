#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! 小Git书桌面版外壳：单进程、原生窗口 + 系统 WebView2。
//!
//! 桌面版 01 打通「窗口 + WebView2 + 生命周期」；桌面版 02（#3）在进程内启动
//! 内置服务（只监听 127.0.0.1），窗口改为加载 `http://127.0.0.1:<port>/`。

mod ai;
mod download;
mod github;
mod http;
mod server;
mod shell;
mod version;
mod win;
mod window_state;

/// 窗口与 WebView2 底色：与上游 `body` 默认背景（white）一致，避免透过 `body` 露出灰底。
const BACKGROUND: (u8, u8, u8, u8) = (0xff, 0xff, 0xff, 0xff);
const ICON_32: &[u8] = include_bytes!("../icon-32.rgba");
/// 单实例命名互斥量（仅本机会话）。
const INSTANCE_MUTEX: &str = "Local\\xiaogit-desktop";

/// 事件循环用户事件。
enum UserEvent {
    /// 已有实例经 `POST /focus` 请求唤出窗口。
    Focus,
    /// 页面 `document.title` 变化，窗口标题跟随。
    Title(String),
    /// 用户已确认另存为：下载开始，让注入脚本显示导出进度条（`id` 区分交叠导出）。
    DownloadStarted { id: u64 },
    /// 下载结束（仅用户确认过的下载）：成功显示导出提示，失败显示「导出失败」。
    DownloadDone {
        id: u64,
        ok: bool,
        path: Option<std::path::PathBuf>,
    },
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--version") {
        print_version();
        return;
    }
    // 随包分发的第三方许可：lucide（ISC）全文嵌入二进制，可用 `--license` 查看。
    if args.iter().any(|arg| arg == "--license") {
        print_license();
        return;
    }
    // 只运行内置服务、不创建窗口（对照测试/调试用）：配合 `XIAOGIT_PORT` 覆盖端口。
    if args.iter().any(|arg| arg == "--serve") {
        serve_only();
        return;
    }
    if let Err(err) = run() {
        fatal(&format!("小Git书启动失败：{err}"));
    }
}

/// 无窗口运行内置服务（对照测试/调试用），阻塞直到进程被终止。
fn serve_only() {
    let port = server::configured_port();
    let listener = match server::bind(port) {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    };
    let running = server::serve(
        listener,
        server::Options {
            api_key: env_api_key(),
            test_routes: env_test_routes(),
            on_focus: std::sync::Arc::new(|| {}),
            github: github::Config::default(),
            ai: ai::Config::default(),
        },
    );
    println!("http://127.0.0.1:{}", running.port());
    use std::io::Write;
    let _ = std::io::stdout().flush();
    loop {
        std::thread::park();
    }
}

/// 启动时读取的 `DEEPSEEK_API_KEY`（空值视为未设置；仅内存，不落盘）。
fn env_api_key() -> Option<String> {
    std::env::var("DEEPSEEK_API_KEY")
        .ok()
        .filter(|key| !key.is_empty())
}

/// 是否启用自测慢路由（仅 `XIAOGIT_TEST_ROUTES=1` 时开启）。
fn env_test_routes() -> bool {
    std::env::var("XIAOGIT_TEST_ROUTES")
        .map(|value| value == "1")
        .unwrap_or(false)
}

fn print_license() {
    #[cfg(windows)]
    attach_parent_console();
    print!("{}", server::LUCIDE_LICENSE);
}

fn print_version() {
    #[cfg(windows)]
    attach_parent_console();
    let revision = env!("XIAOGIT_REVISION")
        .parse()
        .expect("build.rs sets XIAOGIT_REVISION to a number");
    println!(
        "{}",
        version::display_version(env!("XIAOGIT_UPSTREAM_VERSION"), revision)
    );
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    use tao::{
        dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoopBuilder},
        window::{Icon, WindowBuilder},
    };
    use wry::{WebContext, WebViewBuilder};

    let port = server::configured_port();
    let api_key = env_api_key();
    let test_routes = env_test_routes();
    // release 版仅 XIAOGIT_DEVTOOLS=1 时启用 devtools；debug 构建默认启用。
    let devtools = shell::devtools_enabled(
        cfg!(debug_assertions),
        std::env::var("XIAOGIT_DEVTOOLS").ok().as_deref(),
    );

    // 命名互斥量标记本应用实例；已有实例时请求它还原/聚焦/置前并退出。
    let instance = InstanceMutex::acquire(INSTANCE_MUTEX);
    let already_running = instance.as_ref().is_some_and(|mutex| mutex.already_running);
    match shell::existing_instance_outcome(already_running, || wake_existing(port)) {
        shell::InstanceOutcome::Start => {}
        shell::InstanceOutcome::Focused => return Ok(()),
        shell::InstanceOutcome::Unreachable => {
            fatal("小Git书已在运行，但无法将窗口置前；请在任务栏切换到已有窗口。");
        }
    }

    let listener = server::bind(port)?;

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let title_proxy = event_loop.create_proxy();

    let running = server::serve(
        listener,
        server::Options {
            api_key,
            test_routes,
            on_focus: std::sync::Arc::new(move || {
                let _ = proxy.send_event(UserEvent::Focus);
            }),
            github: github::Config::default(),
            ai: ai::Config::default(),
        },
    );
    let app_origin = format!("http://127.0.0.1:{}", running.port());
    let url = format!("{app_origin}/");

    // 数据目录：窗口几何与 WebView2 用户数据（localStorage / IndexedDB）都放在
    // %LOCALAPPDATA%\xiaogit-desktop 下，与 Chrome/Edge 隔离。
    let data_dir = window_state::app_data_dir();
    let state_path = window_state::window_state_path(&data_dir);
    let webview_dir = window_state::webview_data_dir(&data_dir);
    let _ = std::fs::create_dir_all(&webview_dir);

    let monitors: Vec<window_state::Rect> = event_loop
        .available_monitors()
        .map(|monitor| monitor_rect(&monitor))
        .collect();
    let restored =
        window_state::load(&state_path).and_then(|saved| window_state::restore(saved, &monitors));

    let icon = Icon::from_rgba(ICON_32.to_vec(), 32, 32)?;
    let mut window_builder = WindowBuilder::new()
        .with_title("小Git书")
        .with_inner_size(LogicalSize::new(
            window_state::DEFAULT_WIDTH as f64,
            window_state::DEFAULT_HEIGHT as f64,
        ))
        .with_min_inner_size(LogicalSize::new(
            window_state::MIN_WIDTH as f64,
            window_state::MIN_HEIGHT as f64,
        ))
        .with_background_color(BACKGROUND)
        .with_window_icon(Some(icon))
        .with_visible(false);
    if let Some(saved) = restored {
        window_builder = window_builder
            .with_inner_size(PhysicalSize::new(saved.width, saved.height))
            .with_position(PhysicalPosition::new(saved.x, saved.y))
            .with_maximized(saved.maximized);
    }
    let window = window_builder.build(&event_loop)?;

    // 正常（非最大化）几何：恢复自 window.json，首次启动则居中到主显示器。
    let mut normal_geometry = match restored {
        Some(saved) => window_state::Geometry {
            maximized: false,
            ..saved
        },
        None => {
            let inner = window.inner_size();
            let outer = window.outer_size();
            let (x, y) = event_loop
                .primary_monitor()
                .or_else(|| event_loop.available_monitors().next())
                .map(|monitor| {
                    window_state::centered(outer.width, outer.height, monitor_rect(&monitor))
                })
                .unwrap_or((0, 0));
            window.set_outer_position(PhysicalPosition::new(x, y));
            window_state::Geometry {
                x,
                y,
                width: inner.width,
                height: inner.height,
                maximized: false,
            }
        }
    };

    let nav_origin = app_origin.clone();
    let mut web_context = WebContext::new(Some(webview_dir));

    // 导出下载 UX：另存为对话框 + 注入脚本进度条/提示。
    // 注入脚本经 IPC 上报 a[download] 文件名，作为 WebView2 未给建议文件名时的兜底。
    let owner_hwnd: win::Hwnd = win::window_hwnd(&window).unwrap_or(std::ptr::null_mut());
    let downloads_dir = win::downloads_dir();
    let reported_name: std::sync::Arc<std::sync::Mutex<Option<String>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    // 只有用户确认另存为的下载才显示进度条/完成提示；取消后的失败回调要忽略。
    // 按下载 URI 逐次关联开始与完成回调，交叠导出互不吞掉对方的完成事件。
    let pending_downloads =
        std::sync::Arc::new(std::sync::Mutex::new(download::PendingDownloads::new()));
    let start_proxy = event_loop.create_proxy();
    let done_proxy = event_loop.create_proxy();

    let ipc_names = std::sync::Arc::clone(&reported_name);
    let started_names = std::sync::Arc::clone(&reported_name);
    let started_pending = std::sync::Arc::clone(&pending_downloads);
    let completed_pending = std::sync::Arc::clone(&pending_downloads);
    let webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url(&url)
        .with_background_color(BACKGROUND)
        .with_devtools(devtools)
        .with_clipboard(true)
        .with_permission_handler(shell::permission_response)
        .with_initialization_script(download::SCRIPT)
        .with_ipc_handler(move |request| {
            if let Some(name) = download::parse_ipc_message(request.body()) {
                if let Ok(mut slot) = ipc_names.lock() {
                    *slot = Some(name);
                }
            }
        })
        .with_download_started_handler(move |uri, path| {
            let reported = started_names.lock().ok().and_then(|mut slot| slot.take());
            let initial = download::resolve_save_path(
                path.as_path(),
                downloads_dir.as_deref(),
                reported.as_deref(),
            );
            // 取消：拒绝下载，不显示进度条，也不产生文件。
            let Some(chosen) = win::save_file_dialog(owner_hwnd, &initial) else {
                return false;
            };
            let Ok(mut pending) = started_pending.lock() else {
                return false;
            };
            *path = chosen;
            let id = pending.started(&uri);
            drop(pending);
            let _ = start_proxy.send_event(UserEvent::DownloadStarted { id });
            true
        })
        .with_download_completed_handler(move |uri, path, ok| {
            let id = completed_pending
                .lock()
                .ok()
                .and_then(|mut pending| pending.completed(&uri));
            // 对话框取消等未确认的下载没有登记编号，忽略。
            let Some(id) = id else { return };
            let _ = done_proxy.send_event(UserEvent::DownloadDone { id, ok, path });
        })
        .with_document_title_changed_handler(move |title| {
            let _ = title_proxy.send_event(UserEvent::Title(title));
        })
        .with_navigation_handler(move |target| {
            match shell::classify_navigation(&target, &nav_origin) {
                shell::NavAction::Allow => true,
                shell::NavAction::OpenExternal => {
                    win::open_external(&target);
                    false
                }
                shell::NavAction::Deny => false,
            }
        })
        .with_new_window_req_handler(move |target, _features| {
            if shell::new_window_action(&target) == shell::NavAction::OpenExternal {
                win::open_external(&target);
            }
            wry::NewWindowResponse::Deny
        })
        .build(&window)?;

    window.set_visible(true);

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                let geometry = window_state::Geometry {
                    maximized: window.is_maximized() || win::is_zoomed(&window),
                    ..normal_geometry
                };
                window_state::save(&state_path, &geometry);
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent {
                event: WindowEvent::Moved(position),
                ..
            } => {
                if !win::is_zoomed(&window) && !window.is_minimized() {
                    normal_geometry.x = position.x;
                    normal_geometry.y = position.y;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } => {
                if !win::is_zoomed(&window) && !window.is_minimized() {
                    normal_geometry.width = size.width;
                    normal_geometry.height = size.height;
                }
            }
            Event::UserEvent(UserEvent::Focus) => {
                window.set_minimized(false);
                window.set_visible(true);
                window.set_focus();
            }
            Event::UserEvent(UserEvent::Title(title)) => {
                if !title.is_empty() {
                    window.set_title(&title);
                }
            }
            Event::UserEvent(UserEvent::DownloadStarted { id }) => {
                let _ = webview.evaluate_script(&download::start_script(id));
            }
            Event::UserEvent(UserEvent::DownloadDone { id, ok, path }) => {
                let _ = webview.evaluate_script(&download::done_script(id, ok, path.as_deref()));
            }
            _ => {}
        }
        // 保持 WebView、WebContext、内置服务与互斥量存活直到事件循环结束。
        let _ = (&webview, &web_context, &running, &instance);
    });
}

/// 显示器 → 物理像素矩形（虚拟屏幕坐标）。
fn monitor_rect(monitor: &tao::monitor::MonitorHandle) -> window_state::Rect {
    let position = monitor.position();
    let size = monitor.size();
    window_state::Rect::new(position.x, position.y, size.width, size.height)
}

/// 请求已运行实例还原/聚焦/置前；首次实例可能还在启动，短暂重试等待其监听就绪。
fn wake_existing(port: u16) -> bool {
    const ATTEMPTS: u32 = 20;
    for attempt in 0..ATTEMPTS {
        if server::request_focus(port) {
            return true;
        }
        if attempt + 1 < ATTEMPTS {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    false
}

/// 单实例命名互斥量句柄；进程退出时由系统释放。
struct InstanceMutex {
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
    /// 创建时该互斥量已存在，即已有本应用实例在运行。
    already_running: bool,
}

impl InstanceMutex {
    #[cfg(windows)]
    fn acquire(name: &str) -> Option<Self> {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows_sys::Win32::System::Threading::CreateMutexW;
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        let already_running = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        Some(Self {
            handle,
            already_running,
        })
    }

    #[cfg(not(windows))]
    fn acquire(_name: &str) -> Option<Self> {
        Some(Self {
            already_running: false,
        })
    }
}

#[cfg(windows)]
impl Drop for InstanceMutex {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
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
