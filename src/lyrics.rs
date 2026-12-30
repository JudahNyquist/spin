use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::mpsc::{self, Sender},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Foundation::Uri,
    Web::Http::HttpClient,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    track_name: String,
    artist_name: String,
    duration: f64,
    synced_lyrics: Option<String>,
    #[serde(default)]
    instrumental: bool,
}
#[derive(Clone)]
pub struct Query {
    pub id: String,
    pub title: String,
    pub album: String,
    pub artist: String,
    pub duration: u32,
}
fn clean(s: &str) -> &str {
    let lower = s.to_ascii_lowercase();
    let len = [" (feat.", " [feat.", " (ft.", " (with "]
        .iter()
        .filter_map(|p| lower.find(p))
        .min()
        .unwrap_or(s.len());
    s[..len].trim()
}
fn key(s: &str) -> String {
    clean(s)
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn pick(records: Vec<Record>, q: &Query, primary: &str) -> Option<Record> {
    let diff = |x: &Record| (x.duration - q.duration as f64).abs();
    records
        .into_iter()
        .filter(|x| {
            key(&x.track_name) == key(&q.title)
                && key(&x.artist_name).contains(&key(primary))
                && (q.duration == 0 || diff(x) <= 5.)
        })
        .min_by_key(|x| {
            (
                x.synced_lyrics.as_deref().unwrap_or("").is_empty(),
                (diff(x) * 100.) as u64,
            )
        })
}
type Failure = Box<dyn std::error::Error>;
struct Client {
    http: HttpClient,
    until: Instant,
}
impl Client {
    fn get(&mut self, path: String) -> Result<Option<String>, Failure> {
        if self.until > Instant::now() {
            return Err("throttled".into());
        }
        let uri = Uri::CreateUri(&format!("https://lrclib.net/api/{path}").into())?;
        let op = self.http.GetAsync(&uri)?;
        let start = Instant::now();
        while op.Status()?.0 == 0 {
            if start.elapsed() > Duration::from_secs(10) {
                let _ = op.Cancel();
                return Err("timeout".into());
            }
            thread::sleep(Duration::from_millis(50));
        }
        let response = op.join()?;
        match response.StatusCode()?.0 {
            404 => Ok(None),
            429 => {
                let seconds = response
                    .Headers()?
                    .Lookup(&"Retry-After".into())
                    .ok()
                    .and_then(|s| s.to_string().parse::<u32>().ok())
                    .unwrap_or(60);
                self.until = Instant::now() + Duration::from_secs(seconds as u64 + 3);
                Err("rate limit".into())
            }
            200 => {
                let body = response.Content()?.ReadAsStringAsync()?.join()?.to_string();
                if body.len() > 4_000_000 {
                    return Err("response too large".into());
                }
                Ok(Some(body))
            }
            _ => Err("request failed".into()),
        }
    }
    fn find(&mut self, q: &Query) -> Result<Option<Record>, Failure> {
        let esc = |s: &str| Uri::EscapeComponent(&s.into()).map(|v| v.to_string());
        let mut record: Option<Record> = None;
        if q.duration > 0 && !q.album.is_empty() {
            if let Some(body) = self.get(format!(
                "get-cached?track_name={}&artist_name={}&album_name={}&duration={}",
                esc(&q.title)?,
                esc(&q.artist)?,
                esc(&q.album)?,
                q.duration
            ))? {
                record = Some(serde_json::from_str(&body)?);
            }
            if record
                .as_ref()
                .and_then(|x| x.synced_lyrics.as_deref())
                .is_some_and(|s| !s.is_empty())
            {
                return Ok(record);
            }
            thread::sleep(Duration::from_millis(350));
        }
        let primary = [", ", "; ", " & ", " feat. ", " ft. "]
            .iter()
            .fold(q.artist.as_str(), |s, sep| s.split(sep).next().unwrap_or(s));
        if let Some(body) = self.get(format!(
            "search?track_name={}&artist_name={}",
            esc(clean(&q.title))?,
            esc(primary)?
        ))? {
            record = pick(serde_json::from_str(&body)?, q, primary).or(record);
        }
        Ok(record)
    }
}
pub fn start(tx: Sender<Value>) -> Sender<Option<Query>> {
    let (send, rx) = mpsc::channel::<Option<Query>>();
    thread::spawn(move || {
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            return;
        }
        let Ok(http) = HttpClient::new() else { return };
        let _ = http.DefaultRequestHeaders().and_then(|h| {
            h.TryAppendWithoutValidation(
                &"User-Agent".into(),
                &"Spin/2.0 (Windows; https://spin.local/index.html)".into(),
            )
        });
        let mut client = Client {
            http,
            until: Instant::now(),
        };
        while let Ok(mut request) = rx.recv() {
            // Coalesce rapid skips, and cancel queued work when lyrics are disabled.
            while let Ok(new) = rx.recv_timeout(Duration::from_millis(400)) {
                request = new
            }
            let Some(q) = request else { continue };
            let (text, status) = match client.find(&q) {
                Ok(Some(record)) if record.instrumental => (None, "Instrumental track"),
                Ok(record) => (
                    record.and_then(|r| r.synced_lyrics),
                    "No timed lyrics found for this recording.",
                ),
                Err(_) if client.until > Instant::now() => {
                    (None, "LRCLIB is busy. Try again later.")
                }
                Err(_) => (
                    None,
                    "Could not reach LRCLIB. Check your connection and retry.",
                ),
            };
            if tx
                .send(json!({"type":"words","id":q.id,"text":text,"status":status}))
                .is_err()
            {
                break;
            }
        }
    });
    send
}

#[test]
fn matches_recording() {
    let q = Query {
        id: "1".into(),
        title: "Song (feat. Guest)".into(),
        album: "".into(),
        artist: "Test".into(),
        duration: 160,
    };
    let record = |duration| Record {
        duration,
        artist_name: "Test".into(),
        track_name: "Song".into(),
        synced_lyrics: None,
        instrumental: false,
    };
    assert!(pick(vec![record(200.)], &q, "Test").is_none());
    assert!(pick(vec![record(160.)], &q, "Test").is_some());
}
