//! 原生 Windows 调用：ShellExecuteW 打开外链、IsZoomed 查询最大化状态。
//!
//! 桌面版 06（#7）：外链交系统默认浏览器；窗口几何记录时以 OS 实际状态判断最大化。

/// 用系统默认浏览器打开 http(s) 外链；失败返回 `false`。
#[cfg(windows)]
pub fn open_external(url: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let operation: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let file: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

#[cfg(not(windows))]
pub fn open_external(_url: &str) -> bool {
    false
}

/// 窗口当前是否处于最大化（直接查询 OS 状态，避免 tao 标志更新时序问题）。
#[cfg(windows)]
pub fn is_zoomed(window: &tao::window::Window) -> bool {
    use tao::rwh_06::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::IsZoomed;
    let Ok(handle) = window.window_handle() else {
        return false;
    };
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => unsafe {
            IsZoomed(win32.hwnd.get() as windows_sys::Win32::Foundation::HWND) != 0
        },
        _ => false,
    }
}

#[cfg(not(windows))]
pub fn is_zoomed(_window: &tao::window::Window) -> bool {
    false
}
