use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{env, io, ptr};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        FindWindowW, HWND_TOPMOST, IsIconic, MB_ICONERROR, MessageBoxW, SW_HIDE, SW_RESTORE,
        SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos,
        ShowWindow, ShowWindowAsync,
    },
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE},
};

pub const WINDOW_TITLE: &str = "日程簿 · Dayplan";
pub const HOTKEY: &str = "Ctrl + Alt + Space";
const STARTUP_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_NAME: &str = "Dayplan";

pub(super) fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn handle(window: &Window) -> Option<HWND> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    Some(handle.hwnd.get() as HWND)
}

pub fn activate_existing(foreground: bool) -> bool {
    let title = wide(WINDOW_TITLE);
    // FindWindowW borrows a NUL-terminated UTF-16 title during the call.
    let hwnd = unsafe { FindWindowW(ptr::null(), title.as_ptr()) };
    if hwnd.is_null() {
        return false;
    }
    if foreground {
        show_handle(hwnd);
    }
    true
}

fn show_handle(hwnd: HWND) {
    // The handle comes from a live GPUI window or FindWindowW.
    unsafe {
        let show = if IsIconic(hwnd) != 0 {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        ShowWindow(hwnd, show);
        SetForegroundWindow(hwnd);
    }
}

pub fn show(window: &Window) {
    if let Some(hwnd) = handle(window) {
        show_handle(hwnd);
    }
}

pub fn hide(window: &Window) {
    if let Some(hwnd) = handle(window) {
        unsafe { ShowWindowAsync(hwnd, SW_HIDE) };
    }
}

pub fn pin(window: &Window) {
    if let Some(hwnd) = handle(window) {
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
    }
}

pub fn show_error(message: &str) {
    let title = wide(WINDOW_TITLE);
    let message = wide(message);
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_ICONERROR,
        )
    };
}

pub fn startup_enabled() -> io::Result<bool> {
    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    match current_user
        .open_subkey_with_flags(STARTUP_KEY, KEY_QUERY_VALUE)
        .and_then(|key| key.get_value::<String, _>(STARTUP_NAME))
    {
        Ok(value) => Ok(value == startup_command()?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn startup_command() -> io::Result<String> {
    let executable = env::current_exe()?;
    Ok(format!("\"{}\" --background", executable.display()))
}

pub fn set_startup(enabled: bool) -> io::Result<()> {
    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    if enabled {
        let command = startup_command()?;
        let (key, _) = current_user.create_subkey(STARTUP_KEY)?;
        key.set_value(STARTUP_NAME, &command)
    } else {
        match current_user
            .open_subkey_with_flags(STARTUP_KEY, KEY_SET_VALUE)
            .and_then(|key| key.delete_value(STARTUP_NAME))
        {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}
