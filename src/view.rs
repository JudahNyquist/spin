use crate::{
    AppResult, Event,
    desktop::{self, Screen},
    enqueue,
};
use std::{path::Path, sync::mpsc};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
    core::{HSTRING, Interface, PWSTR, w},
};

const PAGE: &str = "https://spin.local/index.html";

pub fn environment(profile: &Path) -> AppResult<ICoreWebView2Environment> {
    let (send, recv) = mpsc::channel();
    let path = HSTRING::from(profile.as_os_str());
    let options = CoreWebView2EnvironmentOptions::default();
    // WebView2 cannot infer desktop visibility underneath Explorer's icon layer.
    unsafe {
        options.set_additional_browser_arguments("--disable-features=CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows --disable-renderer-backgrounding --disable-background-timer-throttling".into())
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(None, &path, &options, &handler)
                .map_err(webview2_com::Error::from)
        }),
        Box::new(move |result, env| {
            let _ = send.send(result.and_then(|_| env.ok_or_else(|| E_POINTER.into())));
            Ok(())
        }),
    )?;
    Ok(recv.recv()??)
}

pub struct View {
    pub hwnd: HWND,
    pub screen: Option<Screen>,
    controller: ICoreWebView2Controller,
    core: ICoreWebView2,
    pub ready: bool,
    pub resting: bool,
    pub paper_for: Option<String>,
    fullscreen: Option<(RECT, bool)>,
}
impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            let _ = self.controller.Close();
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
impl View {
    pub fn new(
        env: &ICoreWebView2Environment,
        hwnd: HWND,
        screen: Option<Screen>,
        folder: &Path,
    ) -> AppResult<Self> {
        let (send, recv) = mpsc::channel();
        let env = env.clone();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                env.CreateCoreWebView2Controller(hwnd, &handler)
                    .map_err(webview2_com::Error::from)
            }),
            Box::new(move |result, c| {
                let _ = send.send(result.and_then(|_| c.ok_or_else(|| E_POINTER.into())));
                Ok(())
            }),
        )?;
        let controller = recv.recv()??;
        unsafe {
            let core = controller.CoreWebView2()?;
            let settings = core.Settings()?;
            settings.SetAreDefaultContextMenusEnabled(false)?;
            settings.SetAreDevToolsEnabled(false)?;
            settings.SetIsZoomControlEnabled(false)?;
            core.cast::<ICoreWebView2_3>()?
                .SetVirtualHostNameToFolderMapping(
                    w!("spin.local"),
                    &HSTRING::from(folder.as_os_str()),
                    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY,
                )?;
            let mut token = 0;
            core.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(|_, event| {
                    if let Some(args) = event {
                        let mut url = PWSTR::null();
                        args.Uri(&mut url)?;
                        if CoTaskMemPWSTR::from(url).to_string() != PAGE {
                            args.SetCancel(true)?
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            core.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|_, event| {
                    if let Some(args) = event {
                        args.SetHandled(true)?
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            core.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, event| {
                    if let Some(args) = event {
                        let mut addr = PWSTR::null();
                        args.Source(&mut addr)?;
                        if CoTaskMemPWSTR::from(addr).to_string() == PAGE {
                            let mut message = PWSTR::null();
                            args.TryGetWebMessageAsString(&mut message)?;
                            enqueue(Event::Web(hwnd, CoTaskMemPWSTR::from(message).to_string()));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let view = Self {
                hwnd,
                screen,
                controller,
                core,
                ready: false,
                resting: false,
                paper_for: None,
                fullscreen: None,
            };
            view.resize();
            view.controller.SetIsVisible(true)?;
            view.core.Navigate(&HSTRING::from(PAGE))?;
            Ok(view)
        }
    }
    pub fn resize(&self) {
        unsafe {
            let mut r = RECT::default();
            if GetClientRect(self.hwnd, &mut r).is_ok() && r.right > 0 && r.bottom > 0 {
                let _ = self.controller.SetBounds(r);
                let _ = self.controller.NotifyParentWindowPositionChanged();
            }
        }
    }
    pub fn post(&self, data: &str) {
        if self.ready {
            unsafe {
                let _ = self.core.PostWebMessageAsJson(&HSTRING::from(data));
            }
        }
    }
    pub fn fullscreen(&mut self) {
        unsafe {
            let h = self.hwnd;
            let Some(screen) = desktop::current(h) else {
                return;
            };
            let (r, zoom, style) = if let Some((r, zoom)) = self.fullscreen.take() {
                (r, zoom, WS_OVERLAPPEDWINDOW)
            } else {
                let zoom = IsZoomed(h).as_bool();
                if zoom {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let mut r = RECT::default();
                if GetWindowRect(h, &mut r).is_err() {
                    return;
                }
                self.fullscreen = Some((r, zoom));
                (screen.bounds, false, WS_POPUP)
            };
            SetWindowLongW(
                h,
                GWL_STYLE,
                (style | WS_VISIBLE | WS_CLIPCHILDREN).0 as i32,
            );
            let _ = SetWindowPos(
                h,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_FRAMECHANGED | SWP_NOZORDER,
            );
            if zoom {
                let _ = ShowWindow(h, SW_MAXIMIZE);
            }
        }
    }
    pub fn script(&self, js: &str) {
        unsafe {
            let _ = self.core.ExecuteScript(
                &HSTRING::from(js),
                &ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))),
            );
        }
    }
}
