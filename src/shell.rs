use crate::{AppResult, Config, Event, desktop::Screen, enqueue};
use std::{
    mem::size_of,
    path::Path,
    sync::atomic::{AtomicU32, Ordering},
};
use windows::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, PCWSTR, w},
};
use winreg::{RegKey, enums::*};

const TRAY: u32 = WM_APP + 22;
const OPEN: u32 = WM_APP + 23;
static TASKBAR: AtomicU32 = AtomicU32::new(u32::MAX);
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub fn startup(exe: &Path) -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|key| key.get_value::<String, _>("Spin"))
        .is_ok_and(|s| s.eq_ignore_ascii_case(&format!("\"{}\"", exe.display())))
}
pub fn toggle_startup(exe: &Path) -> std::io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
    if startup(exe) {
        key.delete_value("Spin")
    } else {
        key.set_value("Spin", &format!("\"{}\"", exe.display()))
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => enqueue(Event::Close(h)),
        WM_DISPLAYCHANGE => enqueue(Event::Displays),
        WM_SIZE | WM_MOVE => enqueue(Event::Resize(h)),
        WM_TIMER => enqueue(Event::Tick),
        WM_DPICHANGED if lp.0 != 0 => unsafe {
            if GetWindowLongW(h, GWL_STYLE) as u32 & WS_CHILD.0 == 0 {
                let r = *(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    h,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        },
        OPEN => enqueue(Event::Open),
        TRAY => match lp.0 as u32 {
            WM_LBUTTONDBLCLK => enqueue(Event::Open),
            WM_RBUTTONUP => enqueue(Event::Menu),
            _ => {}
        },
        x if x == TASKBAR.load(Ordering::Relaxed) => enqueue(Event::Explorer),
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    LRESULT(0)
}
pub fn existing() -> bool {
    unsafe {
        if let Ok(h) = FindWindowW(w!("Spin.Rust.2"), w!("Spin Tray")) {
            return PostMessageW(Some(h), OPEN, WPARAM(0), LPARAM(0)).is_ok();
        }
    }
    false
}
pub struct Shell {
    pub handle: HWND,
    instance: HINSTANCE,
    icon: HICON,
    testing: bool,
}
impl Shell {
    pub fn new(testing: bool, icon_file: &Path) -> AppResult<Self> {
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None)?.0);
            let icon = LoadImageW(
                None,
                &HSTRING::from(icon_file.as_os_str()),
                IMAGE_ICON,
                0,
                0,
                LR_LOADFROMFILE | LR_DEFAULTSIZE,
            )
            .map(|h| HICON(h.0))
            .unwrap_or(LoadIconW(None, IDI_APPLICATION)?);
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hIcon: icon,
                lpszClassName: w!("Spin.Rust.2"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(windows::core::Error::from_thread().into());
            }
            TASKBAR.store(
                RegisterWindowMessageW(w!("TaskbarCreated")),
                Ordering::Relaxed,
            );
            let title = if testing {
                w!("Spin Testing")
            } else {
                w!("Spin Tray")
            };
            let handle = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.lpszClassName,
                title,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )?;
            let shell = Self {
                handle,
                instance,
                icon,
                testing,
            };
            shell.notify(NIM_ADD);
            SetTimer(Some(handle), 1, 200, None);
            Ok(shell)
        }
    }
    pub fn notify(&self, action: NOTIFY_ICON_MESSAGE) {
        if self.testing {
            return;
        }
        unsafe {
            let mut data = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.handle,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: TRAY,
                hIcon: self.icon,
                ..Default::default()
            };
            for (dest, unit) in data.szTip.iter_mut().zip("Spin".encode_utf16()) {
                *dest = unit
            }
            let _ = Shell_NotifyIconW(action, &data);
        }
    }
    pub fn window(&self, s: &Screen, wall: bool) -> windows::core::Result<HWND> {
        let r = s.work;
        let width = ((r.right - r.left) * 88 / 100)
            .min((r.bottom - r.top) * 148 / 100)
            .min(1600);
        let height = width * 9 / 16 + 38;
        let (ex, style) = if wall {
            (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, WS_POPUP)
        } else {
            (WINDOW_EX_STYLE::default(), WS_OVERLAPPEDWINDOW)
        };
        unsafe {
            CreateWindowExW(
                ex,
                w!("Spin.Rust.2"),
                w!("Spin"),
                style | WS_CLIPCHILDREN,
                if self.testing {
                    -12000
                } else {
                    (r.left + r.right - width) / 2
                },
                (r.top + r.bottom - height) / 2,
                width,
                height,
                None,
                None,
                Some(self.instance),
                None,
            )
        }
    }
    pub fn menu(&self, config: &Config, screens: &[Screen], startup: bool) -> AppResult<String> {
        unsafe {
            let menu = CreatePopupMenu()?;
            let mut entries = vec![String::new()];
            let mut item =
                |menu: HMENU, title: &str, cmd: &str, checked: bool| -> windows::core::Result<()> {
                    let flags = if title.is_empty() {
                        MF_SEPARATOR
                    } else if checked {
                        MF_CHECKED
                    } else {
                        MF_STRING
                    };
                    AppendMenuW(menu, flags, entries.len(), &HSTRING::from(title))?;
                    entries.push(cmd.into());
                    Ok(())
                };
            item(menu, "Open Spin", "open", false)?;
            item(menu, "", "", false)?;
            for (i, name) in ["Listening Room", "After Hours", "Turntable"]
                .iter()
                .enumerate()
            {
                item(menu, name, &format!("scene:{i}"), i == config.scene)?;
            }
            let words = CreatePopupMenu()?;
            for (label, mode) in [
                ("Wall", "wall"),
                ("Vellum sleeve", "sleeve"),
                ("Subtitles", "subtitles"),
                ("Off", "off"),
            ] {
                item(
                    words,
                    label,
                    &format!("lyrics:{mode}"),
                    config.lyrics == mode,
                )?;
            }
            AppendMenuW(menu, MF_POPUP, words.0 as usize, w!("Lyrics"))?;
            item(
                menu,
                "Use Windows wallpaper",
                "background",
                !config.background,
            )?;
            item(menu, "", "", false)?;
            item(menu, "Show on desktop", "desktop", config.desktop)?;
            item(
                menu,
                "Pause when covered",
                "restCovered",
                config.rest_covered,
            )?;
            let displays = CreatePopupMenu()?;
            item(displays, "All displays", "all", config.all)?;
            for (i, s) in screens.iter().enumerate() {
                item(
                    displays,
                    &format!("Display {}   {} × {}", i + 1, s.width(), s.height()),
                    &format!("screen:{i}"),
                    config.selected(s, screens),
                )?;
            }
            AppendMenuW(menu, MF_POPUP, displays.0 as usize, w!("Displays"))?;
            item(menu, "Launch at login", "startup", startup)?;
            item(menu, "", "", false)?;
            item(menu, "Quit Spin", "quit", false)?;
            let mut pt = POINT::default();
            GetCursorPos(&mut pt)?;
            let _ = SetForegroundWindow(self.handle);
            let chosen = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                None,
                self.handle,
                None,
            )
            .0;
            let _ = PostMessageW(Some(self.handle), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            Ok(entries.get(chosen as usize).cloned().unwrap_or_default())
        }
    }
}
impl Drop for Shell {
    fn drop(&mut self) {
        self.notify(NIM_DELETE);
        unsafe {
            let _ = KillTimer(Some(self.handle), 1);
            let _ = DestroyWindow(self.handle);
        }
    }
}
pub fn spotify() -> bool {
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("spotify:"),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
        .0 as isize
            > 32
    }
}
