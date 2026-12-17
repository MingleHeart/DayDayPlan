use async_channel::{Receiver, Sender};
use std::{cell::Cell, ffi::c_void, io, mem::size_of, ptr, sync::mpsc, thread};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{
            MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_SPACE,
        },
        Shell::{
            NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETFOCUS,
            NIM_SETVERSION, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
        },
        WindowsAndMessaging::{
            AppendMenuW, CREATESTRUCTW, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
            DestroyMenu, DestroyWindow, DispatchMessageW, EndMenu, GWLP_USERDATA, GetCursorPos,
            GetMessageW, GetWindowLongPtrW, IDI_APPLICATION, LoadIconW, MF_SEPARATOR, MF_STRING,
            MSG, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
            SetForegroundWindow, SetWindowLongPtrW, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
            TrackPopupMenu, TranslateMessage, UnregisterClassW, WM_APP, WM_CLOSE, WM_CONTEXTMENU,
            WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_NCCREATE, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
            WS_EX_TOOLWINDOW, WS_POPUP,
        },
    },
};

use crate::windows::{HOTKEY, WINDOW_TITLE, wide};

const TRAY_CALLBACK: u32 = WM_APP + 1;
const ICON_ID: u32 = 1;
const HOTKEY_ID: i32 = 1;
const OPEN_MAIN: usize = 1;
const OPEN_QUICK: usize = 2;
const EXIT_APP: usize = 3;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    ShowMain,
    ShowQuick,
    Quit,
}

pub struct Status {
    pub tray_available: bool,
    pub hotkey_error: Option<io::Error>,
}

pub struct NativeShell {
    window: isize,
    thread: Option<thread::JoinHandle<()>>,
}

struct ShellWindow {
    events: Sender<Event>,
    taskbar_created: u32,
    version_4: Cell<bool>,
}

impl NativeShell {
    pub fn start() -> io::Result<(Self, Receiver<Event>, Status)> {
        let (send, receive) = async_channel::unbounded();
        let (ready, registration) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("Dayplan notification area".into())
            .spawn(move || run_message_loop(send, ready))?;
        let (window, status) = registration.recv().map_err(io::Error::other)??;
        Ok((
            Self {
                window,
                thread: Some(thread),
            },
            receive,
            status,
        ))
    }
}

impl Drop for NativeShell {
    fn drop(&mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        // Destruction must run on the window's owning thread.
        let posted = unsafe { PostMessageW(self.window as HWND, WM_CLOSE, 0, 0) };
        if posted != 0 || thread.is_finished() {
            let _ = thread.join();
        }
    }
}

fn run_message_loop(events: Sender<Event>, ready: mpsc::SyncSender<io::Result<(isize, Status)>>) {
    let class_name = wide("Dayplan.NotificationArea");
    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: class_name.as_ptr(),
        ..Default::default()
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        let _ = ready.send(Err(io::Error::last_os_error()));
        return;
    }

    // The callback borrows this allocation until the window has been destroyed.
    let state = Box::new(ShellWindow {
        events,
        taskbar_created: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
        version_4: Cell::new(false),
    });
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            class_name.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            (&*state as *const ShellWindow).cast::<c_void>(),
        )
    };
    if hwnd.is_null() {
        let _ = ready.send(Err(io::Error::last_os_error()));
        unsafe { UnregisterClassW(class_name.as_ptr(), instance) };
        return;
    }

    let hotkey_error = if unsafe {
        RegisterHotKey(
            hwnd,
            HOTKEY_ID,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            u32::from(VK_SPACE),
        )
    } == 0
    {
        Some(io::Error::last_os_error())
    } else {
        None
    };
    let tray_available = state.add_icon(hwnd);
    let status = Status {
        tray_available,
        hotkey_error,
    };
    if ready.send(Ok((hwnd as isize, status))).is_ok() {
        let mut message = MSG::default();
        while unsafe { GetMessageW(&mut message, ptr::null_mut(), 0, 0) } > 0 {
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    // Covers message-loop errors and a caller dropped during initialization.
    if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(hwnd) } != 0 {
        unsafe { DestroyWindow(hwnd) };
    }
    unsafe { UnregisterClassW(class_name.as_ptr(), instance) };
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

impl ShellWindow {
    fn add_icon(&self, hwnd: HWND) -> bool {
        let mut icon = icon_data(hwnd);
        // LoadIconW returns a shared handle to the same resource GPUI uses.
        icon.hIcon =
            unsafe { LoadIconW(GetModuleHandleW(ptr::null()), ptr::without_provenance(1)) };
        if icon.hIcon.is_null() {
            icon.hIcon = unsafe { LoadIconW(ptr::null_mut(), IDI_APPLICATION) };
        }
        icon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        icon.uCallbackMessage = TRAY_CALLBACK;
        for (destination, unit) in icon.szTip.iter_mut().zip(WINDOW_TITLE.encode_utf16()) {
            *destination = unit;
        }
        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &icon) } != 0;
        if added {
            icon.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            self.version_4
                .set(unsafe { Shell_NotifyIconW(NIM_SETVERSION, &icon) } != 0);
        }
        added
    }

    fn notify(&self, hwnd: HWND, event: u32, position: WPARAM) {
        match event {
            WM_LBUTTONUP | NIN_SELECT | NIN_KEYSELECT => {
                let _ = self.events.try_send(Event::ShowMain);
            }
            WM_CONTEXTMENU | WM_RBUTTONUP => {
                let mut point = POINT {
                    x: position as i16 as i32,
                    y: (position >> 16) as i16 as i32,
                };
                if !self.version_4.get() || (point.x == -1 && point.y == -1) {
                    unsafe { GetCursorPos(&mut point) };
                }
                let event = popup_menu(hwnd, point);
                if let Some(event) = event {
                    let _ = self.events.try_send(event);
                } else {
                    unsafe { Shell_NotifyIconW(NIM_SETFOCUS, &icon_data(hwnd)) };
                }
            }
            _ => {}
        }
    }
}

fn popup_menu(hwnd: HWND, point: POINT) -> Option<Event> {
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return None;
    }
    unsafe {
        AppendMenuW(menu, MF_STRING, OPEN_MAIN, wide("打开日程簿").as_ptr());
        AppendMenuW(
            menu,
            MF_STRING,
            OPEN_QUICK,
            wide(&format!("快捷计划\t{HOTKEY}")).as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(menu, MF_STRING, EXIT_APP, wide("退出日程簿").as_ptr());
        // The foreground owner and trailing WM_NULL let click-away dismiss the menu.
        SetForegroundWindow(hwnd);
    }
    let command = unsafe {
        TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            ptr::null(),
        )
    } as usize;
    unsafe {
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
    }
    match command {
        OPEN_MAIN => Some(Event::ShowMain),
        OPEN_QUICK => Some(Event::ShowQuick),
        EXIT_APP => Some(Event::Quit),
        _ => None,
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        // Win32 supplies a live CREATESTRUCTW for this message.
        let create = unsafe { &*(lparam as *const CREATESTRUCTW) };
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize) };
    }
    let state = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const ShellWindow;
    // This pointer stays valid throughout the message loop and window destruction.
    if let Some(state) = unsafe { state.as_ref() } {
        match message {
            TRAY_CALLBACK => {
                state.notify(hwnd, lparam as u16 as u32, wparam);
                return 0;
            }
            WM_HOTKEY if wparam == HOTKEY_ID as usize => {
                let _ = state.events.try_send(Event::ShowQuick);
                return 0;
            }
            WM_CLOSE => {
                unsafe {
                    EndMenu();
                    DestroyWindow(hwnd);
                }
                return 0;
            }
            WM_DESTROY => {
                unsafe {
                    UnregisterHotKey(hwnd, HOTKEY_ID);
                    Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
                    PostQuitMessage(0);
                }
                return 0;
            }
            restarted if restarted != 0 && restarted == state.taskbar_created => {
                state.add_icon(hwnd);
                return 0;
            }
            _ => {}
        }
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::Shell::NIM_MODIFY;

    #[test]
    #[ignore = "requires an interactive Windows shell"]
    fn notification_area_registration_dispatch_and_cleanup() {
        let (shell, events, status) = NativeShell::start().expect("tray message loop");
        assert!(status.tray_available, "notification icon was rejected");
        let window = shell.window as HWND;
        let icon = icon_data(window);
        assert_ne!(unsafe { Shell_NotifyIconW(NIM_MODIFY, &icon) }, 0);

        unsafe { PostMessageW(window, TRAY_CALLBACK, 0, NIN_SELECT as LPARAM) };
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Ok(event) = events.try_recv() {
                assert_eq!(event, Event::ShowMain);
                break;
            }
            assert!(Instant::now() < deadline, "tray action was not dispatched");
            thread::sleep(Duration::from_millis(10));
        }

        drop(shell);
        assert_eq!(unsafe { Shell_NotifyIconW(NIM_MODIFY, &icon) }, 0);
    }
}
