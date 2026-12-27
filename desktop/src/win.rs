//! 原生 Windows 调用：ShellExecuteW 打开外链、IsZoomed 查询最大化状态、
//! 系统下载目录、原生「另存为」对话框。
//!
//! 桌面版 06（#7）：外链交系统默认浏览器；窗口几何记录时以 OS 实际状态判断最大化。
//! 桌面版 07（#8）：导出文件的另存为对话框与默认下载目录。

/// 用系统默认浏览器打开 http(s) 外链。
#[cfg(windows)]
pub fn open_external(url: &str) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let operation: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let file: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(not(windows))]
pub fn open_external(_url: &str) {}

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

/// 原生窗口句柄（Windows 的 HWND；非 Windows 仅作占位）。
pub type Hwnd = *mut core::ffi::c_void;

/// 窗口句柄（作为原生对话框的 owner）；非 Windows 返回 `None`。
#[cfg(windows)]
pub fn window_hwnd(window: &tao::window::Window) -> Option<Hwnd> {
    use tao::rwh_06::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as Hwnd),
        _ => None,
    }
}

#[cfg(not(windows))]
pub fn window_hwnd(_window: &tao::window::Window) -> Option<Hwnd> {
    None
}

/// 系统「下载」目录（Known Folder `FOLDERID_Downloads`）。
#[cfg(windows)]
pub fn downloads_dir() -> Option<std::path::PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath};

    let mut raw = std::ptr::null_mut();
    let hr =
        unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, 0, std::ptr::null_mut(), &mut raw) };
    if hr < 0 || raw.is_null() {
        return None;
    }
    let text = unsafe {
        let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(raw, len));
        CoTaskMemFree(raw as *const core::ffi::c_void);
        text
    };
    (!text.is_empty()).then(|| std::path::PathBuf::from(text))
}

#[cfg(not(windows))]
pub fn downloads_dir() -> Option<std::path::PathBuf> {
    None
}

/// 弹出原生「另存为」对话框，初值为 `initial` 的完整路径；取消或出错返回 `None`。
#[cfg(windows)]
pub fn save_file_dialog(owner: Hwnd, initial: &std::path::Path) -> Option<std::path::PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetSaveFileNameW, OFN_EXPLORER, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    const BUFFER_LEN: usize = 1024;
    let initial = std::path::absolute(initial).unwrap_or_else(|_| initial.to_path_buf());
    let mut buffer = vec![0u16; BUFFER_LEN];
    let initial_wide: Vec<u16> = initial
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .collect();
    // 初值超长时退回只给文件名，避免对话框拿到截断路径。
    let (seed, seed_dir): (Vec<u16>, Option<Vec<u16>>) = if initial_wide.len() + 1 < BUFFER_LEN {
        let parent = initial
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(|parent| {
                parent
                    .as_os_str()
                    .to_string_lossy()
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect::<Vec<u16>>()
            });
        (initial_wide, parent)
    } else {
        let name = initial
            .file_name()
            .map(|name| name.to_string_lossy().encode_utf16().collect())
            .unwrap_or_default();
        (name, None)
    };
    buffer[..seed.len()].copy_from_slice(&seed);

    let filter: Vec<u16> = "脚本文件 (*.mjs)\0*.mjs\0所有文件 (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "导出脚本"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let def_ext: Vec<u16> = "mjs".encode_utf16().chain(std::iter::once(0)).collect();

    let mut dialog: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    dialog.hwndOwner = owner;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = buffer.as_mut_ptr();
    dialog.nMaxFile = buffer.len() as u32;
    dialog.lpstrInitialDir = seed_dir
        .as_ref()
        .map_or(std::ptr::null(), |dir| dir.as_ptr());
    dialog.lpstrTitle = title.as_ptr();
    dialog.lpstrDefExt = def_ext.as_ptr();
    dialog.Flags =
        OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;

    let accepted = unsafe { GetSaveFileNameW(&mut dialog) };
    if accepted == 0 {
        // 0 = 用户取消（或对话框出错）；两种都按取消处理：拒绝下载、不留 UI。
        return None;
    }
    let len = buffer
        .iter()
        .position(|&ch| ch == 0)
        .unwrap_or(buffer.len());
    if len == 0 {
        return None;
    }
    let chosen = std::path::PathBuf::from(String::from_utf16_lossy(&buffer[..len]));
    Some(std::path::absolute(&chosen).unwrap_or(chosen))
}

#[cfg(not(windows))]
pub fn save_file_dialog(_owner: Hwnd, _initial: &std::path::Path) -> Option<std::path::PathBuf> {
    None
}
