//! What is playing, read from Windows (Global System Media Transport Controls).
//!
//! No Spotify API and no login: every player that shows up in the Windows media
//! flyout (Spotify, browsers, foobar2000, ...) works. A background thread polls
//! twice a second and reacts to commands at once.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use image::RgbImage;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};

const POLL: Duration = Duration::from_millis(500);
/// Players often send the old cover first; keep re-reading it this long after a track change.
const COVER_SETTLE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// A matching player session exists.
    pub session: bool,
    /// App id of that session, e.g. "Spotify.exe".
    pub app: String,
    pub track: Track,
    pub playing: bool,
    /// Seconds into the track at `at`.
    pub position: f64,
    pub at: Option<Instant>,
    /// Track length in seconds, 0 when unknown (live streams).
    pub duration: f64,
    pub cover: Option<Arc<RgbImage>>,
    pub cover_id: u64,
    pub error: Option<String>,
}

impl Snapshot {
    /// Position now, moving forward on its own while playing.
    pub fn position_now(&self) -> f64 {
        let mut p = self.position;
        if self.playing {
            if let Some(at) = self.at {
                p += at.elapsed().as_secs_f64();
            }
        }
        if self.duration > 0.0 { p.clamp(0.0, self.duration) } else { p.max(0.0) }
    }

    fn same_as(&self, o: &Snapshot) -> bool {
        self.session == o.session
            && self.app == o.app
            && self.track == o.track
            && self.playing == o.playing
            && (self.position - o.position).abs() < 0.05
            && (self.duration - o.duration).abs() < 0.05
            && self.cover_id == o.cover_id
            && self.error == o.error
    }
}

pub enum Command {
    Next,
    Previous,
    TogglePlay,
    Source(String),
}

pub struct Media {
    shared: Arc<Mutex<(u64, Snapshot)>>,
    tx: mpsc::Sender<Command>,
}

impl Media {
    pub fn start(source: String) -> Media {
        let shared = Arc::new(Mutex::new((0u64, Snapshot::default())));
        let (tx, rx) = mpsc::channel();
        let out = shared.clone();
        thread::Builder::new()
            .name("media".into())
            .spawn(move || poll_loop(source, rx, out))
            .expect("start media thread");
        Media { shared, tx }
    }

    /// (version, snapshot); the version changes whenever the snapshot does.
    pub fn snapshot(&self) -> (u64, Snapshot) {
        let g = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        (g.0, g.1.clone())
    }

    pub fn send(&self, c: Command) {
        let _ = self.tx.send(c);
    }
}

struct Reader {
    manager: Option<Manager>,
    source: String,
    key: Option<(String, Track)>,
    cover: Option<Arc<RgbImage>>,
    cover_id: u64,
    settle_until: Instant,
}

impl Reader {
    fn new(source: String) -> Reader {
        Reader {
            manager: None,
            source,
            key: None,
            cover: None,
            cover_id: 0,
            settle_until: Instant::now(),
        }
    }

    fn manager(&mut self) -> windows::core::Result<Manager> {
        if let Some(m) = &self.manager {
            return Ok(m.clone());
        }
        let m = Manager::RequestAsync()?.join()?;
        self.manager = Some(m.clone());
        Ok(m)
    }

    fn session(&mut self) -> windows::core::Result<Option<Session>> {
        let m = self.manager()?;
        Ok(pick_session(&m, &self.source))
    }

    fn command(&mut self, c: Command) {
        if let Command::Source(s) = c {
            self.source = s;
            self.key = None;
            return;
        }
        let r = (|| -> windows::core::Result<()> {
            if let Some(s) = self.session()? {
                match c {
                    Command::Next => s.TrySkipNextAsync()?.join()?,
                    Command::Previous => s.TrySkipPreviousAsync()?.join()?,
                    Command::TogglePlay => s.TryTogglePlayPauseAsync()?.join()?,
                    Command::Source(_) => unreachable!(),
                };
            }
            Ok(())
        })();
        if r.is_err() {
            self.manager = None;
        }
        thread::sleep(Duration::from_millis(250));
    }

    fn read(&mut self) -> Snapshot {
        match self.try_read() {
            Ok(s) => s,
            Err(e) => {
                self.manager = None;
                Snapshot { error: Some(e.message().to_string()), ..Default::default() }
            }
        }
    }

    fn try_read(&mut self) -> windows::core::Result<Snapshot> {
        let Some(s) = self.session()? else {
            self.key = None;
            self.cover = None;
            self.cover_id = 0;
            return Ok(Snapshot::default());
        };
        let app = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
        let props = s.TryGetMediaPropertiesAsync()?.join()?;
        let track = Track {
            title: props.Title().map(|h| h.to_string()).unwrap_or_default(),
            artist: props.Artist().map(|h| h.to_string()).unwrap_or_default(),
            album: props.AlbumTitle().map(|h| h.to_string()).unwrap_or_default(),
        };
        let now = Instant::now();
        let key = (app.clone(), track.clone());
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            self.cover = None;
            self.cover_id = 0;
            self.settle_until = now + COVER_SETTLE;
        }
        if self.cover.is_none() || now < self.settle_until {
            if let Ok(r) = props.Thumbnail() {
                if let Ok(bytes) = read_stream(&r) {
                    let id = hash(&bytes);
                    if !bytes.is_empty() && id != self.cover_id {
                        if let Ok(img) = image::load_from_memory(&bytes) {
                            self.cover = Some(Arc::new(img.to_rgb8()));
                            self.cover_id = id;
                        }
                    }
                }
            }
        }

        let playing = s.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;
        let tl = s.GetTimelineProperties()?;
        let start = tl.StartTime()?.Duration as f64 / 1e7;
        let end = tl.EndTime()?.Duration as f64 / 1e7;
        let pos = tl.Position()?.Duration as f64 / 1e7 - start;
        let updated = tl.LastUpdatedTime()?.UniversalTime;
        let age = (filetime_now() - updated) as f64 / 1e7;
        let at = if (0.0..86_400.0).contains(&age) {
            now.checked_sub(Duration::from_secs_f64(age)).unwrap_or(now)
        } else {
            now
        };
        Ok(Snapshot {
            session: true,
            app,
            track,
            playing,
            position: pos.max(0.0),
            at: Some(at),
            duration: (end - start).max(0.0),
            cover: self.cover.clone(),
            cover_id: self.cover_id,
            error: None,
        })
    }
}

fn poll_loop(source: String, rx: mpsc::Receiver<Command>, out: Arc<Mutex<(u64, Snapshot)>>) {
    let mut r = Reader::new(source);
    let mut last = Snapshot { error: Some("starting".into()), ..Default::default() };
    loop {
        match rx.recv_timeout(POLL) {
            Ok(c) => {
                r.command(c);
                while let Ok(c) = rx.try_recv() {
                    r.command(c);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let snap = r.read();
        if !snap.same_as(&last) {
            let mut g = out.lock().unwrap_or_else(|e| e.into_inner());
            g.0 += 1;
            g.1 = snap.clone();
            last = snap;
        }
    }
}

/// "auto": Spotify if it has a session, else the session Windows calls current.
/// Anything else: the first session whose app id contains that text.
fn pick_session(m: &Manager, source: &str) -> Option<Session> {
    let sessions = m.GetSessions().ok()?;
    let all: Vec<Session> = (0..sessions.Size().unwrap_or(0))
        .filter_map(|i| sessions.GetAt(i).ok())
        .collect();
    let find = |needle: &str| {
        all.iter()
            .find(|s| app_id(s).to_lowercase().contains(needle))
            .cloned()
    };
    match source.trim().to_lowercase().as_str() {
        "" | "auto" => find("spotify").or_else(|| m.GetCurrentSession().ok()),
        s => find(s),
    }
}

fn app_id(s: &Session) -> String {
    s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default()
}

fn read_stream(r: &IRandomAccessStreamReference) -> windows::core::Result<Vec<u8>> {
    let stream = r.OpenReadAsync()?.join()?;
    let size = stream.Size()? as u32;
    if size == 0 {
        return Ok(Vec::new());
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let n = reader.LoadAsync(size)?.join()?;
    let mut buf = vec![0u8; n as usize];
    reader.ReadBytes(&mut buf)?;
    Ok(buf)
}

fn hash(b: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

/// Now in Windows FILETIME units (100 ns since 1601), like `LastUpdatedTime`.
fn filetime_now() -> i64 {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (d.as_nanos() / 100) as i64 + 116_444_736_000_000_000
}

/// One-off reading for `nowplay check`.
pub struct Probe {
    pub ok: bool,
    pub error: Option<String>,
    pub sessions: Vec<String>,
    pub selected: Option<String>,
    pub snapshot: Snapshot,
}

pub fn probe(source: &str) -> Probe {
    let mut r = Reader::new(source.to_string());
    let m = match r.manager() {
        Ok(m) => m,
        Err(e) => {
            return Probe {
                ok: false,
                error: Some(format!("Windows media controls unavailable: {}", e.message())),
                sessions: vec![],
                selected: None,
                snapshot: Snapshot::default(),
            }
        }
    };
    let sessions = m
        .GetSessions()
        .map(|v| (0..v.Size().unwrap_or(0)).filter_map(|i| v.GetAt(i).ok()).map(|s| app_id(&s)).collect())
        .unwrap_or_default();
    let snap = r.read();
    Probe {
        ok: snap.error.is_none(),
        error: snap.error.clone(),
        sessions,
        selected: snap.session.then(|| snap.app.clone()),
        snapshot: snap,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_moves_only_when_playing() {
        let at = Instant::now() - Duration::from_secs(10);
        let mut s = Snapshot { position: 5.0, at: Some(at), duration: 100.0, playing: true, ..Default::default() };
        assert!((s.position_now() - 15.0).abs() < 0.5);
        s.playing = false;
        assert_eq!(s.position_now(), 5.0);
    }

    #[test]
    fn position_stops_at_end() {
        let at = Instant::now() - Duration::from_secs(60);
        let s = Snapshot { position: 50.0, at: Some(at), duration: 80.0, playing: true, ..Default::default() };
        assert_eq!(s.position_now(), 80.0);
    }

    #[test]
    fn filetime_is_after_2024() {
        // 2024-01-01 in FILETIME
        assert!(filetime_now() > 133_485_408_000_000_000);
    }
}
