#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! 小Git书桌面版外壳：单进程、原生窗口 + 系统 WebView2。
//!
//! 桌面版 01 打通「窗口 + WebView2 + 生命周期」；桌面版 02（#3）在进程内启动
//! 内置服务（只监听 127.0.0.1），窗口改为加载 `http://127.0.0.1:<port>/`。

mod ai;
mod github;
mod server;
mod version;

/// 窗口底色，防止 WebView2 加载期间白闪。
const BACKGROUND: (u8, u8, u8, u8) = (0xf5, 0xf5, 0xf7, 0xff);
const ICON_32: &[u8] = include_bytes!("../icon-32.rgba");
/// 单实例命名互斥量（仅本机会话）。
const INSTANCE_MUTEX: &str = "Local\\xiaogit-desktop";

/// 事件循环用户事件。
enum UserEvent {
    /// 已有实例经 `POST /focus` 请求唤出窗口。
    Focus,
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
    if let Err(err) = run() {
        fatal(&format!("小Git书启动失败：{err}"));
    }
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
    println!("{}", version::display_version(env!("XIAOGIT_UPSTREAM_VERSION"), revision));
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    use tao::{
        dpi::{LogicalSize, PhysicalPosition},
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoopBuilder},
        window::{Icon, WindowBuilder},
    };
    use wry::WebViewBuilder;

    let port = server::configured_port();
    // 密钥只读启动时的环境变量（仅内存，不落盘）；空值视为未设置。
    let api_key = std::env::var("DEEPSEEK_API_KEY")
        .ok()
        .filter(|key| !key.is_empty());
    let test_routes = std::env::var("XIAOGIT_TEST_ROUTES")
        .map(|value| value == "1")
        .unwrap_or(false);

    // 命名互斥量标记本应用实例；端口绑定失败时用它判断占用者是否为本应用。
    let instance = InstanceMutex::acquire(INSTANCE_MUTEX);

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let listener = match server::bind(port) {
        Ok(listener) => listener,
        Err(err) => {
            // 端口被占用：已有本应用实例则经 POST /focus 唤醒它并退出；否则报错退出，绝不换端口。
            if instance.as_ref().is_some_and(|mutex| mutex.already_running)
                && server::request_focus(port)
            {
                return Ok(());
            }
            return Err(Box::new(err));
        }
    };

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
    let url = format!("http://127.0.0.1:{}/", running.port());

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
        .with_url(&url)
        .with_background_color(BACKGROUND)
        .build(&window)?;

    window.set_visible(true);

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Focus) => {
                window.set_minimized(false);
                window.set_visible(true);
                window.set_focus();
            }
            _ => {}
        }
        // 保持 WebView、内置服务与互斥量存活直到事件循环结束。
        let _ = (&webview, &running, &instance);
    });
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
