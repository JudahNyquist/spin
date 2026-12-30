use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    sync::mpsc::{self, Sender},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::DataReader,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    core::Result,
};

fn source(app: &str) -> &'static str {
    let id = app.to_lowercase();
    if id.contains("spotify") {
        "Spotify"
    } else if ["applemusic", "apple.music", "itunes"]
        .iter()
        .any(|s| id.contains(s))
    {
        "Apple Music"
    } else {
        "Windows media"
    }
}

fn choose(manager: &Manager, any: bool) -> Result<Option<Session>> {
    let current = manager
        .GetCurrentSession()
        .and_then(|s| s.SourceAppUserModelId())
        .unwrap_or_default();
    let mut best = None;
    let mut rank = 0;
    for s in manager.GetSessions()? {
        let Ok(id) = s.SourceAppUserModelId() else {
            continue;
        };
        if !any && source(&id.to_string()) == "Windows media" {
            continue;
        }
        let playing =
            s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).ok() == Some(Status::Playing);
        let score = 1 + 2 * u8::from(playing) + u8::from(id == current);
        if score > rank {
            best = Some(s);
            rank = score;
        }
    }
    Ok(best)
}

fn thumbnail(props: &Properties) -> Result<Option<String>> {
    let stream = props.Thumbnail()?.OpenReadAsync()?.join()?;
    let len = stream.Size()?;
    if !(1..=16_000_000).contains(&len) {
        return Ok(None);
    }
    let reader = DataReader::CreateDataReader(&stream)?;
    let size = reader.LoadAsync(len as u32)?.join()?;
    let mut bytes = vec![0; size as usize];
    reader.ReadBytes(&mut bytes)?;
    let _ = reader.Close();
    let _ = stream.Close();
    let kind = match bytes.as_slice() {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xff, 0xd8, ..] => "jpeg",
        [b'R', b'I', b'F', b'F', ..] => "webp",
        [b'B', b'M', ..] => "bmp",
        [b'G', b'I', b'F', ..] => "gif",
        _ => return Ok(None),
    };
    Ok(Some(format!(
        "data:image/{kind};base64,{}",
        STANDARD.encode(bytes)
    )))
}

#[derive(Default)]
struct Player {
    session: Option<Session>,
    key: String,
    id: String,
    next_art: Option<Instant>,
    art: Option<String>,
    sample: (i64, i64),
    anchor: f64,
    since: Option<Instant>,
    advancing: bool,
}
impl Player {
    fn control(&self, command: &str) -> Result<bool> {
        let Some(s) = &self.session else {
            return Ok(false);
        };
        match command {
            "toggle" => s.TryTogglePlayPauseAsync()?.join(),
            "next" => s.TrySkipNextAsync()?.join(),
            "prev" => s.TrySkipPreviousAsync()?.join(),
            _ => {
                let Some(sec) = command
                    .strip_prefix("seek:")
                    .and_then(|x| x.parse::<u32>().ok())
                else {
                    return Ok(false);
                };
                let ticks = sec as i64 * 10_000_000;
                if ticks > s.GetTimelineProperties()?.EndTime()?.Duration {
                    return Ok(false);
                }
                s.TryChangePlaybackPositionAsync(ticks)?.join()
            }
        }
    }
    fn refresh(&mut self, manager: &Manager, any: bool, tx: &Sender<Value>) -> Result<bool> {
        self.session = choose(manager, any)?;
        let Some(s) = &self.session else {
            return Ok(false);
        };
        let props = s.TryGetMediaPropertiesAsync()?.join()?;
        let title = props.Title()?.to_string();
        if title.trim().is_empty() {
            return Ok(false);
        }
        let artist = props.Artist()?.to_string();
        let album = props.AlbumTitle()?.to_string();
        let app = s.SourceAppUserModelId()?.to_string();
        let key = format!("{app}\n{artist}\n{album}\n{title}");
        let changed = self.key != key;
        if changed {
            self.key = key;
            self.id = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .to_string();
            self.art = None;
        }
        if changed || self.next_art.is_none_or(|t| t <= Instant::now()) {
            let new = thumbnail(&props).ok().flatten();
            let updated = new.is_some() && new != self.art;
            self.next_art = Some(
                Instant::now()
                    + Duration::from_secs(if new.is_none() {
                        4
                    } else if changed {
                        2
                    } else {
                        45
                    }),
            );
            if updated {
                self.art = new
            }
            if changed || updated {
                let _=tx.send(json!({"type":"song","id":self.id,"title":title,"artist":artist,"album":album,"source":source(&app),"art":self.art}));
            }
        }
        let playback = s.GetPlaybackInfo()?;
        let playing = playback.PlaybackStatus()? == Status::Playing;
        let timeline = s.GetTimelineProperties()?;
        let stamp = timeline.LastUpdatedTime()?.UniversalTime;
        let raw = timeline.Position()?.Duration.max(0);
        let duration = timeline.EndTime()?.Duration.max(0) as f64 / 1e7;
        // Windows can report the same position between media events. Advance
        // from a monotonic anchor, preserving the elapsed portion on pause.
        if changed || self.sample != (stamp, raw) {
            self.sample = (stamp, raw);
            self.anchor = raw as f64 / 1e7;
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs_f64();
            let lag = now - (stamp as f64 / 1e7 - 11644473600.);
            if playing && lag > 0. && lag < duration - self.anchor {
                self.anchor += lag
            }
            self.since = Some(Instant::now());
        } else if playing != self.advancing {
            if self.advancing {
                self.anchor += self.elapsed()
            }
            self.since = Some(Instant::now());
        }
        self.advancing = playing;
        let position = self.anchor + if playing { self.elapsed() } else { 0. };
        let seek = playback.Controls()?.IsPlaybackPositionEnabled()?;
        let _=tx.send(json!({"type":"clock","position":position,"playing":playing,"duration":duration,"seek":seek}));
        Ok(true)
    }
    fn elapsed(&self) -> f64 {
        self.since.map(|i| i.elapsed().as_secs_f64()).unwrap_or(0.)
    }
}

pub fn start(mut any: bool, tx: Sender<Value>) -> Sender<String> {
    let (cmd, rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            return;
        }
        let mut manager = None;
        let mut player = Player::default();
        let mut idle = None;
        loop {
            let result = (|| {
                if manager.is_none() {
                    manager = Some(Manager::RequestAsync()?.join()?)
                }
                player.refresh(manager.as_ref().unwrap(), any, &tx)
            })();
            if matches!(result, Ok(true)) {
                idle = None
            } else {
                let error = if result.is_err() {
                    manager = None;
                    "Windows media unavailable"
                } else {
                    ""
                };
                if idle != Some(error) {
                    player = Player::default();
                    if tx
                        .send(json!({"type":"song","title":"","error":error}))
                        .is_err()
                    {
                        break;
                    }
                    idle = Some(error);
                }
            }
            match rx.recv_timeout(Duration::from_millis(800)) {
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(_) => {}
                Ok(cmd) if cmd.starts_with("any:") => any = cmd == "any:true",
                Ok(cmd) => {
                    if !player.control(&cmd).unwrap_or(false) {
                        let _=tx.send(json!({"type":"notice","text":"The player did not accept that control."}));
                    }
                }
            }
        }
    });
    cmd
}
#[test]
fn supported_apps() {
    assert_eq!(source("SpotifyAB.SpotifyMusic"), "Spotify");
    assert_eq!(source("AppleInc.AppleMusic"), "Apple Music");
    assert_eq!(source("browser.exe"), "Windows media");
}
