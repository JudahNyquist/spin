use base64::{Engine, engine::general_purpose::STANDARD};
use std::{mem::size_of, path::PathBuf};
use webview2_com::CoTaskMemPWSTR;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::Com::*,
        UI::{
            Shell::{DesktopWallpaper, IDesktopWallpaper},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, Result, w},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub id: String,
    pub bounds: RECT,
    pub work: RECT,
    pub primary: bool,
}
impl Screen {
    pub fn width(&self) -> i32 {
        self.bounds.right - self.bounds.left
    }
    pub fn height(&self) -> i32 {
        self.bounds.bottom - self.bounds.top
    }
}
fn info(m: HMONITOR) -> Option<Screen> {
    let mut data = MONITORINFOEXW::default();
    data.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(m, &mut data.monitorInfo) }.as_bool() {
        return None;
    }
    Some(Screen {
        id: String::from_utf16_lossy(&data.szDevice)
            .trim_end_matches('\0')
            .into(),
        bounds: data.monitorInfo.rcMonitor,
        work: data.monitorInfo.rcWork,
        primary: data.monitorInfo.dwFlags & 1 != 0,
    })
}
pub fn list() -> Vec<Screen> {
    unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, p: LPARAM) -> BOOL {
        if let Some(s) = info(m) {
            // EnumDisplayMonitors is synchronous and the vector outlives this callback.
            unsafe { (*(p.0 as *mut Vec<Screen>)).push(s) }
        }
        true.into()
    }
    let mut result: Vec<Screen> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut result as *mut _ as isize),
        );
    }
    result.sort_by_key(|s| !s.primary);
    result
}
pub fn current(hwnd: HWND) -> Option<Screen> {
    info(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })
}

// Explorer has a raised icon layer on recent Windows 11 builds, while classic
// desktops host a separate WorkerW behind the window containing the icons.
pub fn attach(h: HWND, s: &Screen) -> Result<()> {
    unsafe {
        let prog = FindWindowW(w!("Progman"), None)?;
        let _ = SendMessageTimeoutW(
            prog,
            0x052c,
            WPARAM(13),
            LPARAM(1),
            SMTO_ABORTIFHUNG,
            1000,
            None,
        );
        let icons = FindWindowExW(Some(prog), None, w!("SHELLDLL_DefView"), None).ok();
        let raised = icons.is_some() && GetWindowLongW(prog, GWL_EXSTYLE) & 0x200000 != 0;
        let parent = if raised {
            prog
        } else {
            let mut owner = prog;
            if icons.is_none() {
                let mut after = None;
                loop {
                    owner = FindWindowExW(None, after, w!("WorkerW"), None)?;
                    if FindWindowExW(Some(owner), None, w!("SHELLDLL_DefView"), None).is_ok() {
                        break;
                    }
                    after = Some(owner);
                }
            }
            FindWindowExW(None, Some(owner), w!("WorkerW"), None)?
        };
        SetWindowLongW(h, GWL_STYLE, (WS_CHILD | WS_CLIPCHILDREN).0 as i32);
        if raised {
            SetWindowLongW(
                h,
                GWL_EXSTYLE,
                GetWindowLongW(h, GWL_EXSTYLE) | WS_EX_LAYERED.0 as i32,
            );
            SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA)?;
        }
        let _ = SetParent(h, Some(parent));
        if GetParent(h)? != parent {
            return Err(E_FAIL.into());
        }
        let mut pt = POINT {
            x: s.bounds.left,
            y: s.bounds.top,
        };
        ScreenToClient(parent, &mut pt).ok()?;
        SetWindowPos(
            h,
            if raised { icons } else { Some(HWND_TOP) },
            pt.x,
            pt.y,
            s.width(),
            s.height(),
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )?;
    }
    Ok(())
}

pub fn covered(screen: &Screen) -> bool {
    unsafe {
        let h = GetForegroundWindow();
        let mut r = RECT::default();
        if !IsWindowVisible(h).as_bool()
            || IsIconic(h).as_bool()
            || GetWindowRect(h, &mut r).is_err()
            || GetWindowLongW(h, GWL_EXSTYLE) & 0x800a0 != 0
        {
            return false;
        }
        let mut name = [0; 256];
        let len = GetClassNameW(h, &mut name) as usize;
        let class = String::from_utf16_lossy(&name[..len]);
        if class == "Progman" || class == "WorkerW" || class.starts_with("Shell_") {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        let w = screen.work;
        cloaked == 0
            && r.left <= w.left
            && r.top <= w.top
            && r.right >= w.right
            && r.bottom >= w.bottom
    }
}
fn paper_path(s: &Screen) -> Result<PathBuf> {
    unsafe {
        let service: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        for i in 0..service.GetMonitorDevicePathCount()? {
            let path = service.GetMonitorDevicePathAt(i)?;
            let _guard = CoTaskMemPWSTR::from(path);
            if service.GetMonitorRECT(path)? == s.bounds {
                let p = CoTaskMemPWSTR::from(service.GetWallpaper(path)?).to_string();
                if !p.is_empty() && !p.starts_with(r"\\") {
                    return Ok(PathBuf::from(p));
                }
            }
        }
        Err(E_FAIL.into())
    }
}
pub fn paper(s: &Screen) -> String {
    let fallback = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    let Ok(bytes) = paper_path(s)
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .map(Ok)
        .unwrap_or_else(|| std::fs::read(fallback))
    else {
        return String::new();
    };
    let kind = match bytes.as_slice() {
        [137, 80, 78, 71, ..] => "png",
        [66, 77, ..] => "bmp",
        [82, 73, 70, 70, ..] => "webp",
        _ => "jpeg",
    };
    format!("data:image/{kind};base64,{}", STANDARD.encode(bytes))
}
