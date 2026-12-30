#![windows_subsystem = "windows"]
mod config;
mod desktop;
mod lyrics;
mod media;
mod shell;
mod view;

use config::Config;
use desktop::Screen;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::VecDeque,
    env, fs,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};
use view::View;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use windows::{
    Win32::{
        Foundation::*,
        System::Com::*,
        UI::{HiDpi::*, Shell::NIM_ADD, WindowsAndMessaging::*},
    },
    core::{HSTRING, w},
};
type AppResult<T> = Result<T, Box<dyn std::error::Error>>;

// Callbacks only enqueue events. Creating a WebView pumps native messages and
// must not re-enter a mutable App while a previous event is being processed.
enum Event {
    Web(HWND, String),
    Resize(HWND),
    Close(HWND),
    Displays,
    Explorer,
    Tick,
    Open,
    Menu,
}
thread_local! {static EVENTS:RefCell<VecDeque<Event>>=const{RefCell::new(VecDeque::new())};}
fn enqueue(e: Event) {
    EVENTS.with_borrow_mut(|q| q.push_back(e))
}
fn pop() -> Option<Event> {
    EVENTS.with_borrow_mut(|q| q.pop_front())
}

struct App {
    views: Vec<View>,
    environment: ICoreWebView2Environment,
    shell: shell::Shell,
    config: Config,
    screens: Vec<Screen>,
    exe: PathBuf,
    room: PathBuf,
    data: PathBuf,
    rx: Receiver<Value>,
    control: Sender<String>,
    lookup: Sender<Option<lyrics::Query>>,
    song: Value,
    clock: Value,
    words: Value,
    pending: bool,
    started: Instant,
    ticks: u32,
    quit: bool,
    test: bool,
    verify: bool,
}
impl App {
    fn new(test: bool, verify: bool) -> AppResult<Self> {
        let exe = env::current_exe()?;
        let root = exe.parent().ok_or("Application folder unavailable")?;
        let room = root.join("room");
        if !room.join("index.html").exists() {
            return Err("Keep the room folder beside Spin.exe.".into());
        }
        let mut data =
            PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("Missing LocalAppData")?).join("Spin");
        if test {
            data.push("RustTest")
        }
        fs::create_dir_all(&data)?;
        let config = if test {
            Config::default()
        } else {
            Config::read(&data.join("options.json"))
        };
        let shell = shell::Shell::new(test, &root.join("spin.ico"))?;
        let environment = view::environment(&data.join("Web"))?;
        let screens = desktop::list();
        if screens.is_empty() {
            return Err("No displays found".into());
        }
        let (tx, rx) = mpsc::channel();
        let control = media::start(config.any, tx.clone());
        let lookup = lyrics::start(tx);
        let mut app = Self {
            views: vec![],
            environment,
            shell,
            config,
            screens,
            exe,
            room,
            data,
            rx,
            control,
            lookup,
            song: Value::Null,
            clock: Value::Null,
            words: Value::Null,
            pending: false,
            started: Instant::now(),
            ticks: 0,
            quit: false,
            test,
            verify,
        };
        if test || verify {
            let _ = fs::write(app.data.join("rust-verify.log"), "");
        }
        if app.config.desktop {
            app.rebuild()?
        } else {
            app.open()?
        }
        Ok(app)
    }
    fn create(&mut self, target: Option<Screen>) -> AppResult<()> {
        let s = target.as_ref().unwrap_or(&self.screens[0]);
        let hwnd = self.shell.window(s, target.is_some())?;
        if target.is_some() {
            if let Err(e) = desktop::attach(hwnd, s) {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return Err(e.into());
            }
        } else {
            unsafe {
                let _ = ShowWindow(
                    hwnd,
                    if self.test {
                        SW_SHOWNOACTIVATE
                    } else {
                        SW_SHOW
                    },
                );
            }
        }
        let v = View::new(&self.environment, hwnd, target, &self.room)?;
        self.views.push(v);
        Ok(())
    }
    fn open(&mut self) -> AppResult<()> {
        if let Some(v) = self.views.iter().find(|v| v.screen.is_none()) {
            unsafe {
                let _ = ShowWindow(
                    v.hwnd,
                    if IsIconic(v.hwnd).as_bool() {
                        SW_RESTORE
                    } else {
                        SW_SHOW
                    },
                );
                let _ = SetForegroundWindow(v.hwnd);
            }
        } else {
            self.create(None)?
        }
        Ok(())
    }
    fn rebuild(&mut self) -> AppResult<()> {
        let screens = desktop::list();
        if screens.is_empty() {
            return Ok(());
        }
        self.screens = screens;
        self.views.retain(|v| v.screen.is_none());
        if self.config.desktop {
            for screen in self.screens.clone() {
                if !self.config.selected(&screen, &self.screens) {
                    continue;
                }
                if let Err(e) = self.create(Some(screen)) {
                    self.views.retain(|v| v.screen.is_none());
                    self.config.desktop = false;
                    self.open()?;
                    warn(&format!(
                        "Desktop attachment failed. Spin is running in a window.\n{e}"
                    ));
                    break;
                }
            }
        }
        Ok(())
    }
    fn settings(&mut self, i: usize) {
        let v = &mut self.views[i];
        if !v.ready {
            return;
        }
        let monitors = self
            .screens
            .iter()
            .enumerate()
            .map(|(i, s)| {
                json!({
                    "label":format!("Display {} · {} × {}",i+1,s.width(),s.height()),
                    "active":self.config.selected(s,&self.screens)
                })
            })
            .collect::<Vec<_>>();
        v.post(
            &json!({"type":"options","config":self.config,"startup":shell::startup(&self.exe),
            "wall":v.screen.is_some(),"monitors":monitors})
            .to_string(),
        );
        if self.config.background {
            v.paper_for = None
        } else if let Some(s) = v.screen.clone().or_else(|| desktop::current(v.hwnd)) {
            if v.paper_for.as_ref() != Some(&s.id) {
                v.post(&json!({"type":"paper","art":desktop::paper(&s)}).to_string());
                v.paper_for = Some(s.id);
            }
        }
    }
    fn broadcast(&self, value: &Value) {
        let data = value.to_string();
        for v in &self.views {
            v.post(&data)
        }
    }
    fn update(&mut self, value: Value) {
        match value["type"].as_str() {
            Some("song") => {
                if self.song["id"] != value["id"] {
                    self.words = Value::Null;
                    self.pending = false;
                    self.clock = Value::Null;
                    let _ = self.lookup.send(None);
                }
                self.broadcast(&value);
                self.song = value;
            }
            Some("clock") => {
                let changed = value["playing"] != self.clock["playing"];
                let data = value.to_string();
                for v in &self.views {
                    if changed || !v.resting {
                        v.post(&data)
                    }
                }
                self.clock = value;
            }
            Some("words") => {
                if value["id"] == self.song["id"]
                    && self.config.automatic
                    && self.config.lyrics != "off"
                {
                    self.pending = false;
                    self.broadcast(&value);
                    self.words = value;
                }
            }
            _ => self.broadcast(&value),
        }
    }
    fn request_words(&mut self, i: usize, token: &str) {
        if !self.config.automatic || self.config.lyrics == "off" || self.pending {
            return;
        }
        let Some(id) = self.song["id"].as_str() else {
            return;
        };
        if token != id && token != format!("{id}:retry") {
            return;
        }
        if token == id && !self.words.is_null() {
            self.views[i].post(&self.words.to_string());
            return;
        }
        let text = |f: &str| self.song[f].as_str().unwrap_or_default().to_owned();
        let q = lyrics::Query {
            id: id.to_string(),
            title: text("title"),
            artist: text("artist"),
            album: text("album"),
            duration: self.clock["duration"].as_f64().unwrap_or_default().round() as u32,
        };
        self.pending = self.lookup.send(Some(q)).is_ok();
    }
    fn action(&mut self, cmd: &str) -> AppResult<()> {
        match cmd {
            "open" => return self.open(),
            "quit" => {
                self.quit = true;
                return Ok(());
            }
            "startup" => {
                if shell::toggle_startup(&self.exe).is_err() {
                    self.broadcast(
                        &json!({"type":"notice","text":"Windows blocked the startup change."}),
                    );
                }
            }
            _ if !self.config.apply(cmd, &self.screens) => return Ok(()),
            _ => {}
        }
        if !self.config.automatic || self.config.lyrics == "off" {
            self.pending = false;
            self.words = Value::Null;
            let _ = self.lookup.send(None);
        }
        if cmd == "any" {
            let _ = self.control.send(format!("any:{}", self.config.any));
        }
        if cmd == "desktop" || cmd == "all" || cmd.starts_with("screen:") {
            self.rebuild()?;
            if !self.config.desktop && cmd == "desktop" {
                self.open()?
            }
        }
        if self.config.save(&self.data.join("options.json")).is_err() {
            self.broadcast(&json!({"type":"notice","text":"Could not save settings."}));
        }
        for i in 0..self.views.len() {
            self.settings(i)
        }
        Ok(())
    }
    fn web(&mut self, h: HWND, cmd: &str) -> AppResult<()> {
        let Some(i) = self.views.iter().position(|v| v.hwnd == h) else {
            return Ok(());
        };
        if cmd == "ready" {
            self.views[i].ready = true;
            self.settings(i);
            for value in [&self.song, &self.clock] {
                if !value.is_null() {
                    self.views[i].post(&value.to_string())
                }
            }
        } else if let Some(token) = cmd.strip_prefix("lookup:") {
            self.request_words(i, token)
        } else if let Some(report) = cmd.strip_prefix("check:") {
            if self.test || self.verify {
                use std::io::Write;
                let mut log = fs::OpenOptions::new()
                    .append(true)
                    .open(self.data.join("rust-verify.log"))?;
                writeln!(log, "{report}")?;
            }
        } else if self.views[i].screen.is_none() && !self.test {
            match cmd {
                "fullscreen" => self.views[i].fullscreen(),
                "hide" => unsafe {
                    let _ = ShowWindow(h, SW_HIDE);
                },
                "openSpotify" => {
                    if !shell::spotify() {
                        self.broadcast(&json!({"type":"notice","text":"Open Spotify or Apple Music and play a song."}))
                    }
                }
                "next" | "prev" | "toggle" => {
                    let _ = self.control.send(cmd.into());
                }
                _ if cmd.starts_with("seek:") => {
                    let _ = self.control.send(cmd.into());
                }
                _ => self.action(cmd)?,
            }
        }
        Ok(())
    }

    fn tick(&mut self) -> AppResult<()> {
        self.ticks = self.ticks.wrapping_add(1);
        while let Ok(event) = self.rx.try_recv() {
            self.update(event)
        }
        if self.ticks % 5 == 0 {
            if self.config.desktop
                && self
                    .views
                    .iter()
                    .any(|v| v.screen.is_some() && !unsafe { IsWindow(Some(v.hwnd)) }.as_bool())
            {
                self.rebuild()?;
            }
            for v in &mut self.views {
                if !v.ready {
                    continue;
                }
                let rest = if let Some(s) = &v.screen {
                    self.config.rest_covered && desktop::covered(s)
                } else {
                    unsafe { !IsWindowVisible(v.hwnd).as_bool() || IsIconic(v.hwnd).as_bool() }
                };
                if v.resting != rest {
                    v.resting = rest;
                    v.post(&json!({"type":"rest","value":rest}).to_string());
                    if !rest && !self.clock.is_null() {
                        v.post(&self.clock.to_string())
                    }
                }
                if (self.verify || self.test)
                    && self.started.elapsed() < Duration::from_secs(45)
                    && self.ticks % 10 == 0
                {
                    v.script(r#"send('check:'+JSON.stringify({
                      scene:config.scene,wall,resting,playing:clock.playing,position:Math.round(position()),
                      spin:Math.round($('.label img').getAnimations()[0]?.currentTime),
                      song:!!track.title,cover:!!track.art && $('#art').naturalWidth>0 && $('#art').src===$('.label img').src,
                      lyrics:lines.length,visible:$('#line').textContent.length>1,
                      history:!!$('#stack img'),controls:!!$('#toggle'),ready:!!$('nav .active'),
                      lrc:parseLrc('[00:01.25]cue')[0].at===1.25
                    }))"#);
                }
            }
        }
        if self.test && self.started.elapsed() > Duration::from_secs(9) {
            self.quit = true
        }
        Ok(())
    }
    fn event(&mut self, e: Event) -> AppResult<()> {
        match e {
            Event::Tick => self.tick()?,
            Event::Resize(h) => {
                if let Some(i) = self.views.iter().position(|v| v.hwnd == h) {
                    self.views[i].resize();
                    if !self.config.background
                        && self.views[i].screen.is_none()
                        && desktop::current(h)
                            .is_some_and(|s| Some(s.id) != self.views[i].paper_for)
                    {
                        self.settings(i)
                    }
                }
            }
            Event::Web(h, cmd) => self.web(h, &cmd)?,
            Event::Close(h) => {
                if h == self.shell.handle {
                    self.quit = true
                } else if self.views.iter().any(|v| v.hwnd == h && v.screen.is_none()) {
                    unsafe {
                        let _ = ShowWindow(h, SW_HIDE);
                    }
                }
            }
            Event::Open => self.open()?,
            Event::Menu => {
                let cmd =
                    self.shell
                        .menu(&self.config, &self.screens, shell::startup(&self.exe))?;
                self.action(&cmd)?;
            }
            Event::Displays => {
                if desktop::list() != self.screens {
                    self.rebuild()?;
                    for i in 0..self.views.len() {
                        self.settings(i)
                    }
                }
            }
            Event::Explorer => {
                self.shell.notify(NIM_ADD);
                self.rebuild()?
            }
        }
        Ok(())
    }
}
fn warn(text: &str) {
    unsafe {
        let _ = MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("Spin"),
            MB_OK | MB_ICONWARNING,
        );
    }
}
fn run(test: bool) -> AppResult<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    if !test && shell::existing() {
        return Ok(());
    }
    let mut app = App::new(test, env::args().any(|a| a == "--verify"))?;
    let mut msg = MSG::default();
    while !app.quit {
        unsafe {
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        while let Some(event) = pop() {
            app.event(event)?;
            if app.quit {
                break;
            }
        }
    }
    drop(app);
    unsafe { CoUninitialize() }
    Ok(())
}
fn main() {
    let test = env::args().any(|a| a == "--test");
    if let Err(e) = run(test) {
        if test {
            let _ = fs::write("rust-test-error.txt", e.to_string());
        } else {
            warn(&format!("Spin couldn't start or update its window.\n{e}"))
        }
        std::process::exit(1);
    }
}
