//! Pure Windows media logic: session mapping, the active player rule, display
//! names, 100 ns tick conversions, artwork ids, control planning, and the
//! backend that drives a `SessionApi` and a `VolumeApi`. Nothing here names a
//! Windows type, so every rule is unit tested on Linux with fakes. The Windows
//! calls live in `windows.rs`.

#![cfg_attr(not(windows), allow(dead_code))]

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use deck_protocol::{PlaybackState, RepeatMode};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;

use super::artwork::{MAX_ARTWORK_BYTES, sniff_mime};
use super::volume::{InputPress, volume_key_plan};
use super::{
    Artwork, MediaBackend, MediaCommand, MediaError, MediaPlayerData, MediaSnapshotData,
    is_active_source,
};

/// Bound for each Windows call: the session list, a thumbnail, a control, a volume read or write.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(2);
/// Reason shown when the media manager cannot be created or used.
pub const UNAVAILABLE_REASON: &str = "Windows media sessions are not available on this PC.";
/// Largest thumbnail read from a session. A larger one is ignored.
pub const MAX_THUMBNAIL_BYTES: usize = MAX_ARTWORK_BYTES;
/// Artwork kept for `artwork` lookups.
const ARTWORK_MEMORY: usize = 8;
/// Calls queued or running on one dedicated thread before new calls are refused.
pub const MAX_PENDING_JOBS: usize = 4;

/// Windows timespans and timeline values count 100 ns ticks.
pub const TICKS_PER_MS: i64 = 10_000;
/// Ticks from 1601-01-01 (Windows universal time) to 1970-01-01 (Unix time).
pub const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

/// Known application ids, lowercase and without `.exe`, with their display names.
const KNOWN_APPS: [(&str, &str); 8] = [
    ("spotify", "Spotify"),
    ("chrome", "Chrome"),
    ("msedge", "Edge"),
    ("firefox", "Firefox"),
    ("308046b0af4a39cb", "Firefox"),
    ("brave", "Brave"),
    ("vlc", "VLC"),
    ("microsoft.zunemusic", "Media Player"),
];

/// Browsers whose ids start with their name (lowercase), with their display names.
const BROWSERS: [(&str, &str); 6] = [
    ("chrome", "Chrome"),
    ("msedge", "Edge"),
    ("brave", "Brave"),
    ("chromium", "Chromium"),
    ("vivaldi", "Vivaldi"),
    ("opera", "Opera"),
];

/// Web apps Chrome installs, by the id Chrome gives them after `_crx_` (lowercase), with their display names.
const WEB_APPS: [(&str, &str); 2] = [
    ("agimnkijcaahngcdmfeangaknmldooml", "YouTube"),
    ("cinhimbnkkaeohfgghhklpknlkffjgod", "YouTube Music"),
];

/// Windows shortens a web app's id: the letters in the middle are left out, the first and last eight stay.
const SHORT_ID_EDGE: usize = 8;

/// `GlobalSystemMediaTransportControlsSessionPlaybackStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawStatus {
    Closed,
    Opened,
    Changing,
    Stopped,
    Playing,
    Paused,
}

/// `MediaPlaybackAutoRepeatMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawRepeat {
    None,
    Track,
    List,
}

/// Which controls a session allows. Each flag is the matching `Is...Enabled`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RawControls {
    pub play: bool,
    pub pause: bool,
    pub play_pause_toggle: bool,
    pub stop: bool,
    pub next: bool,
    pub previous: bool,
    pub seek: bool,
    pub shuffle: bool,
    pub repeat: bool,
}

/// One media session as read from Windows, before any mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSession {
    /// `SourceAppUserModelId`, for example `Spotify.exe`.
    pub app_id: String,
    /// True for the session `GetCurrentSession` reports.
    pub is_current: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub status: RawStatus,
    pub controls: RawControls,
    pub shuffle: bool,
    pub repeat: RawRepeat,
    /// Timeline position in ticks, from the start of the media.
    pub position_ticks: i64,
    /// Timeline end in ticks. Zero means the duration is unknown.
    pub end_ticks: i64,
    /// Unix milliseconds of the timeline's last update. Zero when unknown.
    pub last_updated_ms: u64,
}

/// A session call that the Windows API performs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionCall {
    Play,
    Pause,
    TogglePlayPause,
    Stop,
    Next,
    Previous,
    /// Target in 100 ns ticks from the start of the media.
    SeekTo(i64),
    SetShuffle(bool),
    SetRepeat(RawRepeat),
}

/// System output volume as Core Audio reports it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VolumeLevel {
    pub volume: f64,
    pub muted: bool,
}

/// Reads and controls the media sessions. The Windows implementation runs
/// every call on a dedicated thread. Each call is bounded by the backend.
#[async_trait]
pub trait SessionApi: Send + Sync {
    /// Every session with its properties read. An error means the media
    /// manager cannot be used right now.
    async fn sessions(&self) -> Result<Vec<RawSession>, MediaError>;
    /// Thumbnail bytes for the session with this app id. `None` when there is
    /// no thumbnail or it is larger than `MAX_THUMBNAIL_BYTES`.
    async fn thumbnail(&self, app_id: &str) -> Result<Option<Vec<u8>>, MediaError>;
    /// Performs one call on the session with this app id.
    async fn control(&self, app_id: &str, call: SessionCall) -> Result<(), MediaError>;
}

/// Reads and sets the default output device's volume and mute.
#[async_trait]
pub trait VolumeApi: Send + Sync {
    async fn level(&self) -> Result<VolumeLevel, MediaError>;
    async fn set_volume(&self, volume: f64) -> Result<(), MediaError>;
    async fn set_mute(&self, muted: bool) -> Result<(), MediaError>;
}

/// Display name for an app id. A browser (`Chrome.UserData.Profile1`) or one of
/// its web apps (`Chrome._crx_...`) gets the browser's name, or the web app's
/// name when it is a known one. Known apps get their product name. Packaged
/// ids (`Package_hash!App`) use the part after `!`. Other ids drop `.exe` and
/// capitalise the first letter. Only the shown name: the id still controls the player.
pub fn display_name(app_id: &str) -> String {
    let id = app_id.trim();
    if let Some(name) = browser_name(id) {
        return name;
    }
    let app = id.rsplit('!').next().unwrap_or("").trim();
    let stem = strip_exe(app);
    let lower = stem.to_ascii_lowercase();
    if let Some((_, name)) = KNOWN_APPS.iter().find(|(known, _)| *known == lower) {
        return (*name).to_string();
    }
    match stem.chars().next() {
        Some(first) => first.to_uppercase().collect::<String>() + &stem[first.len_utf8()..],
        None => "Media player".to_string(),
    }
}

/// The name of a browser, or of one of its web apps, for an id that starts with
/// a browser's name followed by something other than `.exe`. None for any other id.
fn browser_name(app_id: &str) -> Option<String> {
    let lower = app_id.to_ascii_lowercase();
    let head_end = lower.find(['.', '_']).unwrap_or(lower.len());
    let (head, tail) = lower.split_at(head_end);
    let (_, browser) = BROWSERS.iter().find(|(known, _)| *known == head)?;
    // nothing behind the name, or only `.exe`: the program itself, named by KNOWN_APPS
    if tail.len() <= 1 || tail == ".exe" {
        return None;
    }
    let Some(at) = tail.find("_crx_") else {
        return Some((*browser).to_string());
    };
    let web_id = tail[at + "_crx_".len()..]
        .split(['.', '!'])
        .next()
        .unwrap_or("");
    let web = WEB_APPS
        .iter()
        .find(|(known, _)| same_short_id(web_id, known));
    Some(match web {
        Some((_, name)) => (*name).to_string(),
        None => (*browser).to_string(),
    })
}

/// True when `id` is `known` as Windows shortens it: the same first and last eight letters.
fn same_short_id(id: &str, known: &str) -> bool {
    let (id, known) = (id.as_bytes(), known.as_bytes());
    id.len() >= 2 * SHORT_ID_EDGE
        && known.len() >= 2 * SHORT_ID_EDGE
        && id[..SHORT_ID_EDGE] == known[..SHORT_ID_EDGE]
        && id[id.len() - SHORT_ID_EDGE..] == known[known.len() - SHORT_ID_EDGE..]
}

fn strip_exe(app: &str) -> &str {
    match app.get(app.len().saturating_sub(4)..) {
        Some(tail) if tail.eq_ignore_ascii_case(".exe") => &app[..app.len() - 4],
        _ => app,
    }
}

/// Windows ticks to milliseconds. Negative values read as zero.
pub fn ticks_to_ms(ticks: i64) -> u64 {
    u64::try_from(ticks / TICKS_PER_MS).unwrap_or(0)
}

/// Milliseconds to Windows ticks, saturating at the largest tick value.
pub fn ms_to_ticks(ms: u64) -> i64 {
    i64::try_from(ms)
        .ok()
        .and_then(|ms| ms.checked_mul(TICKS_PER_MS))
        .unwrap_or(i64::MAX)
}

/// Windows universal time (ticks since 1601) to Unix milliseconds. Zero and
/// times before 1970 read as zero, which means unknown.
pub fn universal_ticks_to_unix_ms(ticks: i64) -> u64 {
    ticks_to_ms(ticks.saturating_sub(UNIX_EPOCH_TICKS))
}

/// Playback position in ms at `now_ms`. A playing session moves on from its
/// last timeline update. Other states stay where the timeline left them.
pub fn session_position_ms(session: &RawSession, now_ms: u64) -> u64 {
    let base = ticks_to_ms(session.position_ticks);
    if session.status == RawStatus::Playing
        && session.last_updated_ms > 0
        && now_ms > session.last_updated_ms
    {
        base.saturating_add(now_ms - session.last_updated_ms)
    } else {
        base
    }
}

/// Duration in ms, or zero when the end time is zero (unknown).
pub fn session_duration_ms(session: &RawSession) -> u64 {
    ticks_to_ms(session.end_ticks)
}

fn clamp_to_duration(position_ms: u64, duration_ms: u64) -> u64 {
    if duration_ms > 0 {
        position_ms.min(duration_ms)
    } else {
        position_ms
    }
}

pub fn playback_state(status: RawStatus) -> PlaybackState {
    match status {
        RawStatus::Playing => PlaybackState::Playing,
        RawStatus::Paused => PlaybackState::Paused,
        RawStatus::Closed | RawStatus::Opened | RawStatus::Changing | RawStatus::Stopped => {
            PlaybackState::Stopped
        }
    }
}

pub fn repeat_mode(repeat: RawRepeat) -> RepeatMode {
    match repeat {
        RawRepeat::None => RepeatMode::Off,
        RawRepeat::Track => RepeatMode::Track,
        RawRepeat::List => RepeatMode::All,
    }
}

fn raw_repeat(mode: RepeatMode) -> Result<RawRepeat, MediaError> {
    match mode {
        RepeatMode::Off => Ok(RawRepeat::None),
        RepeatMode::Track => Ok(RawRepeat::Track),
        RepeatMode::All => Ok(RawRepeat::List),
        RepeatMode::Unspecified => Err(MediaError::InvalidArgument),
    }
}

/// The active session. The selection wins while it exists. Otherwise the
/// first playing session (the current one preferred), then the current
/// session, then the first session.
pub fn choose_active(sessions: &[RawSession], selected: Option<&str>) -> Option<usize> {
    if let Some(index) = selected.and_then(|id| sessions.iter().position(|s| s.app_id == id)) {
        return Some(index);
    }
    let playing = |s: &RawSession| s.status == RawStatus::Playing;
    sessions
        .iter()
        .position(|s| playing(s) && s.is_current)
        .or_else(|| sessions.iter().position(playing))
        .or_else(|| sessions.iter().position(|s| s.is_current))
        .or((!sessions.is_empty()).then_some(0))
}

/// Keeps only the sessions that are active (see `is_active_source`), in order.
pub fn drop_idle_sessions(sessions: Vec<RawSession>) -> Vec<RawSession> {
    sessions
        .into_iter()
        .filter(|session| {
            is_active_source(
                playback_state(session.status),
                &session.title,
                &session.artist,
            )
        })
        .collect()
}

/// Artwork id for a thumbnail: the first 16 hex characters of the SHA-256 of
/// its bytes followed by its title. A new image or a new title gives a new id.
pub fn thumbnail_artwork_id(bytes: &[u8], title: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.update([0u8]);
    hasher.update(title.as_bytes());
    hex::encode(&hasher.finalize()[..8])
}

/// Inputs for one snapshot. The caller has read the sessions and the volume.
pub struct SnapshotInput<'a> {
    pub sessions: &'a [RawSession],
    pub active: Option<usize>,
    /// Empty when the active session has no usable thumbnail.
    pub artwork_id: String,
    pub volume: Option<f64>,
    pub muted: Option<bool>,
    pub now_ms: u64,
}

pub fn build_snapshot(input: SnapshotInput<'_>) -> MediaSnapshotData {
    let sessions = input.sessions;
    let players = sessions
        .iter()
        .map(|session| MediaPlayerData {
            id: session.app_id.clone(),
            name: display_name(&session.app_id),
            state: playback_state(session.status),
        })
        .collect();
    let mut data = MediaSnapshotData {
        players,
        volume: input.volume,
        muted: input.muted,
        position_updated_at_ms: input.now_ms,
        ..MediaSnapshotData::unavailable("")
    };
    data.available = true;
    data.unavailable_reason.clear();

    let Some(session) = input.active.and_then(|index| sessions.get(index)) else {
        return data;
    };
    let controls = session.controls;
    let duration_ms = session_duration_ms(session);
    data.active_player_id = session.app_id.clone();
    data.title = session.title.clone();
    data.artist = session.artist.clone();
    data.album = session.album.clone();
    data.artwork_id = input.artwork_id;
    data.state = playback_state(session.status);
    data.duration_ms = duration_ms;
    data.position_ms = clamp_to_duration(session_position_ms(session, input.now_ms), duration_ms);
    data.can_control = controls.play
        || controls.pause
        || controls.play_pause_toggle
        || controls.stop
        || controls.next
        || controls.previous;
    data.can_seek = controls.seek;
    data.can_next = controls.next;
    data.can_previous = controls.previous;
    data.can_shuffle = controls.shuffle;
    data.can_repeat = controls.repeat;
    data.shuffle = session.shuffle;
    data.repeat = repeat_mode(session.repeat);
    data
}

/// Maps one player control to the session call it needs. Checks the flags the
/// session reports. Volume, mute and selection never reach this function.
pub fn plan_session_call(
    command: &MediaCommand,
    session: &RawSession,
    now_ms: u64,
) -> Result<SessionCall, MediaError> {
    let controls = session.controls;
    let allowed = |flag: bool| {
        if flag {
            Ok(())
        } else {
            Err(MediaError::Unsupported)
        }
    };
    let duration_ms = session_duration_ms(session);
    match command {
        MediaCommand::Play => {
            allowed(controls.play)?;
            Ok(SessionCall::Play)
        }
        MediaCommand::Pause => {
            allowed(controls.pause)?;
            Ok(SessionCall::Pause)
        }
        MediaCommand::PlayPause => {
            if controls.play_pause_toggle {
                return Ok(SessionCall::TogglePlayPause);
            }
            if session.status == RawStatus::Playing {
                allowed(controls.pause)?;
                Ok(SessionCall::Pause)
            } else {
                allowed(controls.play)?;
                Ok(SessionCall::Play)
            }
        }
        MediaCommand::Stop => {
            allowed(controls.stop)?;
            Ok(SessionCall::Stop)
        }
        MediaCommand::Next => {
            allowed(controls.next)?;
            Ok(SessionCall::Next)
        }
        MediaCommand::Previous => {
            allowed(controls.previous)?;
            Ok(SessionCall::Previous)
        }
        MediaCommand::SeekBy { offset_ms } => {
            allowed(controls.seek)?;
            let current = i64::try_from(session_position_ms(session, now_ms)).unwrap_or(i64::MAX);
            let target = u64::try_from(current.saturating_add(*offset_ms).max(0)).unwrap_or(0);
            Ok(SessionCall::SeekTo(ms_to_ticks(clamp_to_duration(
                target,
                duration_ms,
            ))))
        }
        MediaCommand::SeekTo { position_ms } => {
            allowed(controls.seek)?;
            Ok(SessionCall::SeekTo(ms_to_ticks(clamp_to_duration(
                *position_ms,
                duration_ms,
            ))))
        }
        MediaCommand::SetShuffle(on) => {
            allowed(controls.shuffle)?;
            Ok(SessionCall::SetShuffle(*on))
        }
        MediaCommand::SetRepeat(mode) => {
            allowed(controls.repeat)?;
            Ok(SessionCall::SetRepeat(raw_repeat(*mode)?))
        }
        MediaCommand::SetVolume(_) | MediaCommand::SetMute(_) | MediaCommand::SelectPlayer(_) => {
            Err(MediaError::Unsupported)
        }
    }
}

/// A job for the thread that owns some Windows objects.
type Job<T> = Box<dyn FnOnce(&mut T) + Send>;

/// One dedicated thread that owns the state built on it. Windows objects that
/// must stay on one apartment live here. Callers reach them through `run`, so
/// no async runtime thread touches them.
pub struct OwnedThread<T> {
    jobs: std::sync::mpsc::Sender<Job<T>>,
    pending: Arc<AtomicUsize>,
}

impl<T: 'static> OwnedThread<T> {
    /// Starts the thread. `init` runs on it first, so apartments are set up there.
    pub fn spawn(
        name: &str,
        init: impl FnOnce() -> T + Send + 'static,
    ) -> Result<Self, MediaError> {
        let (jobs, inbox) = std::sync::mpsc::channel::<Job<T>>();
        std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || {
                let mut state = init();
                while let Ok(job) = inbox.recv() {
                    job(&mut state);
                }
            })
            .map_err(|_| MediaError::Unavailable("media thread cannot start".into()))?;
        Ok(Self {
            jobs,
            pending: Arc::new(AtomicUsize::new(0)),
        })
    }

    /// Runs `work` on the thread and waits for its result. Refuses when
    /// `MAX_PENDING_JOBS` calls are already queued or running. A caller that
    /// stops waiting does not cancel the job.
    pub async fn run<R: Send + 'static>(
        &self,
        work: impl FnOnce(&mut T) -> R + Send + 'static,
    ) -> Result<R, MediaError> {
        if self.pending.fetch_add(1, Ordering::SeqCst) >= MAX_PENDING_JOBS {
            self.pending.fetch_sub(1, Ordering::SeqCst);
            return Err(MediaError::Unavailable("media thread is busy".into()));
        }
        let (reply, answer) = oneshot::channel();
        let pending = Arc::clone(&self.pending);
        let job: Job<T> = Box::new(move |state| {
            let result = work(state);
            pending.fetch_sub(1, Ordering::SeqCst);
            let _ = reply.send(result);
        });
        if self.jobs.send(job).is_err() {
            self.pending.fetch_sub(1, Ordering::SeqCst);
            return Err(MediaError::Unavailable("media thread stopped".into()));
        }
        answer
            .await
            .map_err(|_| MediaError::Unavailable("media thread stopped".into()))
    }
}

#[derive(Default)]
struct Memory {
    selected: Option<String>,
    /// App id and title of the last thumbnail read, with the artwork id it
    /// produced (empty when there was none). The thumbnail is read again only
    /// when one of these changes.
    thumbnail_key: Option<(String, String, String)>,
    artwork: Vec<Artwork>,
    /// Estimated level after media key presses. `None` until a key was used.
    key_level: Option<f64>,
    /// Mute state last set with the mute key. Keys are toggles.
    key_muted: Option<bool>,
}

/// Media backend for Windows. Sessions come from `SessionApi` and volume from
/// `VolumeApi`. When volume fails, the media keys are pressed through `keys`.
pub struct WindowsMediaBackend {
    sessions: Arc<dyn SessionApi>,
    volume: Arc<dyn VolumeApi>,
    keys: Arc<dyn InputPress>,
    memory: Mutex<Memory>,
}

impl WindowsMediaBackend {
    pub fn new(
        sessions: Arc<dyn SessionApi>,
        volume: Arc<dyn VolumeApi>,
        keys: Arc<dyn InputPress>,
    ) -> Self {
        Self {
            sessions,
            volume,
            keys,
            memory: Mutex::new(Memory::default()),
        }
    }

    /// Sessions with an empty app id dropped, since they cannot be selected,
    /// and idle sessions dropped, since they are not sources.
    async fn usable_sessions(&self) -> Result<Vec<RawSession>, MediaError> {
        let sessions = bounded(self.sessions.sessions()).await?;
        let named: Vec<RawSession> = sessions
            .into_iter()
            .filter(|session| !session.app_id.trim().is_empty())
            .collect();
        Ok(drop_idle_sessions(named))
    }

    /// Artwork id for the active session. Reads the thumbnail only when the
    /// session's app id or title differs from the last read.
    async fn artwork_for(&self, session: &RawSession) -> String {
        {
            let memory = lock(&self.memory);
            if let Some((app, title, id)) = &memory.thumbnail_key
                && *app == session.app_id
                && *title == session.title
            {
                return id.clone();
            }
        }
        let bytes = bounded(self.sessions.thumbnail(&session.app_id))
            .await
            .ok()
            .flatten();
        let artwork = bytes.and_then(|bytes| {
            if bytes.is_empty() || bytes.len() > MAX_THUMBNAIL_BYTES {
                return None;
            }
            let mime = sniff_mime(&bytes)?;
            Some(Artwork {
                artwork_id: thumbnail_artwork_id(&bytes, &session.title),
                mime_type: mime.to_string(),
                data: bytes,
            })
        });
        let id = artwork
            .as_ref()
            .map(|artwork| artwork.artwork_id.clone())
            .unwrap_or_default();
        let mut memory = lock(&self.memory);
        memory.thumbnail_key = Some((session.app_id.clone(), session.title.clone(), id.clone()));
        if let Some(artwork) = artwork {
            remember_artwork(&mut memory.artwork, artwork);
        }
        id
    }

    async fn session_control(&self, command: &MediaCommand) -> Result<(), MediaError> {
        let sessions = self.usable_sessions().await?;
        let selected = lock(&self.memory).selected.clone();
        let index = choose_active(&sessions, selected.as_deref()).ok_or(MediaError::NotFound)?;
        let session = &sessions[index];
        let call = plan_session_call(command, session, now_ms())?;
        bounded(self.sessions.control(&session.app_id, call)).await
    }

    async fn select_player(&self, app_id: &str) -> Result<(), MediaError> {
        let sessions = self.usable_sessions().await?;
        if !sessions.iter().any(|session| session.app_id == app_id) {
            return Err(MediaError::NotFound);
        }
        lock(&self.memory).selected = Some(app_id.to_string());
        Ok(())
    }

    async fn set_volume(&self, volume: f64) -> Result<(), MediaError> {
        let volume = volume.clamp(0.0, 1.0);
        if bounded(self.volume.set_volume(volume)).await.is_ok() {
            return Ok(());
        }
        let level = lock(&self.memory).key_level;
        let (keys, estimate) = volume_key_plan(level, volume);
        let result = self.press(keys).await;
        lock(&self.memory).key_level = result.is_ok().then_some(estimate);
        result
    }

    async fn set_mute(&self, muted: bool) -> Result<(), MediaError> {
        if bounded(self.volume.set_mute(muted)).await.is_ok() {
            lock(&self.memory).key_muted = None;
            return Ok(());
        }
        if lock(&self.memory).key_muted == Some(muted) {
            return Ok(());
        }
        let result = self.press(vec!["mute"]).await;
        lock(&self.memory).key_muted = result.is_ok().then_some(muted);
        result
    }

    /// Presses media keys in order on a blocking thread, bounded by `CALL_TIMEOUT`.
    async fn press(&self, keys: Vec<&'static str>) -> Result<(), MediaError> {
        if keys.is_empty() {
            return Ok(());
        }
        let presser = Arc::clone(&self.keys);
        let batch =
            tokio::task::spawn_blocking(move || keys.iter().try_for_each(|key| presser.press(key)));
        match tokio::time::timeout(CALL_TIMEOUT, batch).await {
            Ok(Ok(Ok(()))) => Ok(()),
            _ => Err(volume_unavailable()),
        }
    }

    async fn volume_level(&self) -> (Option<f64>, Option<bool>) {
        match bounded(self.volume.level()).await {
            Ok(level) => (
                Some(level.volume)
                    .filter(|volume| volume.is_finite())
                    .map(|volume| volume.clamp(0.0, 1.0)),
                Some(level.muted),
            ),
            Err(_) => (None, None),
        }
    }
}

#[async_trait]
impl MediaBackend for WindowsMediaBackend {
    async fn snapshot(&self) -> MediaSnapshotData {
        let sessions = match self.usable_sessions().await {
            Ok(sessions) => sessions,
            Err(_) => return MediaSnapshotData::unavailable(UNAVAILABLE_REASON),
        };
        let active = {
            let mut memory = lock(&self.memory);
            let selection_gone = memory
                .selected
                .as_ref()
                .is_some_and(|id| !sessions.iter().any(|session| session.app_id == *id));
            if selection_gone {
                memory.selected = None;
            }
            choose_active(&sessions, memory.selected.as_deref())
        };
        let artwork_id = match active {
            Some(index) => self.artwork_for(&sessions[index]).await,
            None => String::new(),
        };
        let (volume, muted) = self.volume_level().await;
        build_snapshot(SnapshotInput {
            sessions: &sessions,
            active,
            artwork_id,
            volume,
            muted,
            now_ms: now_ms(),
        })
    }

    async fn control(&self, command: MediaCommand) -> Result<(), MediaError> {
        match command {
            MediaCommand::SetVolume(volume) => self.set_volume(volume).await,
            MediaCommand::SetMute(muted) => self.set_mute(muted).await,
            MediaCommand::SelectPlayer(app_id) => self.select_player(&app_id).await,
            other => self.session_control(&other).await,
        }
    }

    async fn artwork(&self, artwork_id: &str) -> Result<Artwork, MediaError> {
        let found = lock(&self.memory)
            .artwork
            .iter()
            .find(|artwork| artwork.artwork_id == artwork_id)
            .cloned();
        found.ok_or(MediaError::NotFound)
    }
}

/// Bounds one Windows call. A timeout is an unavailable result.
async fn bounded<T>(future: impl Future<Output = Result<T, MediaError>>) -> Result<T, MediaError> {
    tokio::time::timeout(CALL_TIMEOUT, future)
        .await
        .unwrap_or_else(|_| Err(MediaError::Unavailable("media call did not answer".into())))
}

fn volume_unavailable() -> MediaError {
    MediaError::Unavailable("system volume is not available".into())
}

fn remember_artwork(entries: &mut Vec<Artwork>, artwork: Artwork) {
    entries.retain(|known| known.artwork_id != artwork.artwork_id);
    entries.push(artwork);
    while entries.len() > ARTWORK_MEMORY {
        entries.remove(0);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::media::volume::test_support::RecordingKeys;

    const NOW: u64 = 1_000_000;

    fn all_controls() -> RawControls {
        RawControls {
            play: true,
            pause: true,
            play_pause_toggle: false,
            stop: true,
            next: true,
            previous: true,
            seek: true,
            shuffle: true,
            repeat: true,
        }
    }

    fn session(app_id: &str, status: RawStatus) -> RawSession {
        RawSession {
            app_id: app_id.into(),
            is_current: false,
            title: format!("{app_id} title"),
            artist: "Artist".into(),
            album: "Album".into(),
            status,
            controls: all_controls(),
            shuffle: false,
            repeat: RawRepeat::None,
            position_ticks: ms_to_ticks(10_000),
            end_ticks: ms_to_ticks(200_000),
            last_updated_ms: 0,
        }
    }

    #[test]
    fn known_apps_get_product_names() {
        assert_eq!(display_name("Spotify.exe"), "Spotify");
        assert_eq!(display_name("chrome.exe"), "Chrome");
        assert_eq!(display_name("msedge.exe"), "Edge");
        assert_eq!(display_name("firefox.exe"), "Firefox");
        assert_eq!(display_name("brave.exe"), "Brave");
        assert_eq!(display_name("VLC.EXE"), "VLC");
        assert_eq!(
            display_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "Media Player"
        );
    }

    #[test]
    fn web_apps_of_a_browser_get_their_names() {
        // the full id Chrome reports for YouTube
        assert_eq!(
            display_name("Chrome._crx_agimnkijcaahngcdmfeangaknmldooml"),
            "YouTube"
        );
        // Chrome leaves out letters in the middle of the id: the first and last eight are enough
        assert_eq!(
            display_name("Chrome._crx_cinhimbnkkghhklpknlkffjgod"),
            "YouTube Music"
        );
        // the packaged form of the same id ends in `!App`, and the browser rule comes first
        assert_eq!(
            display_name("Chrome._crx_agimnkijcaahngcdmfeangaknmldooml!App"),
            "YouTube"
        );
        // any other web app of Chrome or of Edge gets the browser's name
        assert_eq!(
            display_name("Chrome._crx_abcdefghijklmnopqrstuvwxyz012345"),
            "Chrome"
        );
        assert_eq!(
            display_name("Chrome._crx_abcdefghijklmnopqrstuvwxyz012345!App"),
            "Chrome"
        );
        assert_eq!(
            display_name("msedge._crx_abcdefghijklmnopqrstuvwxyz012345"),
            "Edge"
        );
    }

    #[test]
    fn browser_profiles_and_firefox_get_the_browser_name() {
        assert_eq!(display_name("Chrome.UserData.Profile1"), "Chrome");
        assert_eq!(display_name("308046B0AF4A39CB"), "Firefox");
        assert_eq!(display_name("Chromium.UserData.Default"), "Chromium");
        assert_eq!(display_name("vivaldi.exe"), "Vivaldi");
        assert_eq!(display_name("opera.exe"), "Opera");
    }

    #[test]
    fn programs_named_like_a_browser_are_not_browsers() {
        assert_eq!(display_name("Chromecast.exe"), "Chromecast");
        assert_eq!(display_name("OperaGX.exe"), "OperaGX");
    }

    #[test]
    fn other_apps_drop_exe_and_capitalise() {
        assert_eq!(display_name("notepad.exe"), "Notepad");
        assert_eq!(display_name("tidal"), "Tidal");
        assert_eq!(display_name("Netflix_8wekyb3d8bbwe!Netflix"), "Netflix");
        assert_eq!(display_name("   "), "Media player");
        assert_eq!(display_name(""), "Media player");
    }

    #[test]
    fn tick_conversions_are_exact_and_saturating() {
        assert_eq!(ticks_to_ms(10_000), 1);
        assert_eq!(ticks_to_ms(9_999), 0);
        assert_eq!(ticks_to_ms(-5), 0);
        assert_eq!(ms_to_ticks(1), 10_000);
        assert_eq!(ms_to_ticks(u64::MAX), i64::MAX);
        assert_eq!(ticks_to_ms(ms_to_ticks(123_456)), 123_456);
    }

    #[test]
    fn universal_time_becomes_unix_milliseconds() {
        assert_eq!(universal_ticks_to_unix_ms(UNIX_EPOCH_TICKS), 0);
        assert_eq!(
            universal_ticks_to_unix_ms(UNIX_EPOCH_TICKS + 1_000 * TICKS_PER_MS),
            1_000
        );
        assert_eq!(universal_ticks_to_unix_ms(0), 0);
    }

    #[test]
    fn position_moves_only_while_playing() {
        let mut playing = session("a.exe", RawStatus::Playing);
        playing.last_updated_ms = NOW - 2_000;
        assert_eq!(session_position_ms(&playing, NOW), 12_000);

        let mut paused = session("a.exe", RawStatus::Paused);
        paused.last_updated_ms = NOW - 2_000;
        assert_eq!(session_position_ms(&paused, NOW), 10_000);

        let mut unknown_update = session("a.exe", RawStatus::Playing);
        unknown_update.last_updated_ms = 0;
        assert_eq!(session_position_ms(&unknown_update, NOW), 10_000);
    }

    #[test]
    fn zero_end_time_is_unknown_duration_and_position_is_clamped() {
        let mut open_ended = session("a.exe", RawStatus::Paused);
        open_ended.end_ticks = 0;
        assert_eq!(session_duration_ms(&open_ended), 0);

        let mut short = session("a.exe", RawStatus::Playing);
        short.end_ticks = ms_to_ticks(5_000);
        short.last_updated_ms = NOW - 60_000;
        let data = build_snapshot(SnapshotInput {
            sessions: &[short],
            active: Some(0),
            artwork_id: String::new(),
            volume: None,
            muted: None,
            now_ms: NOW,
        });
        assert_eq!(data.duration_ms, 5_000);
        assert_eq!(data.position_ms, 5_000);
    }

    #[test]
    fn active_rule_prefers_selection_then_playing_then_current_then_first() {
        let mut paused_current = session("paused.exe", RawStatus::Paused);
        paused_current.is_current = true;
        let playing_other = session("playing.exe", RawStatus::Playing);
        let mut playing_current = session("current.exe", RawStatus::Playing);
        playing_current.is_current = true;
        let sessions = vec![paused_current.clone(), playing_other.clone()];

        // Selection wins over everything while it exists.
        assert_eq!(choose_active(&sessions, Some("paused.exe")), Some(0));
        // A missing selection falls through to the rule.
        assert_eq!(choose_active(&sessions, Some("gone.exe")), Some(1));
        // The playing session beats the paused current one.
        assert_eq!(choose_active(&sessions, None), Some(1));
        // Among playing sessions, the current one wins.
        let both = vec![playing_other.clone(), playing_current];
        assert_eq!(choose_active(&both, None), Some(1));
        // With nothing playing, the current session wins.
        let idle = vec![session("first.exe", RawStatus::Stopped), paused_current];
        assert_eq!(choose_active(&idle, None), Some(1));
        // With nothing playing and no current session, the first one wins.
        let none_current = vec![
            session("first.exe", RawStatus::Stopped),
            session("second.exe", RawStatus::Paused),
        ];
        assert_eq!(choose_active(&none_current, None), Some(0));
        assert_eq!(choose_active(&[], None), None);
    }

    #[test]
    fn snapshot_maps_session_fields_and_capabilities() {
        let mut current = session("Spotify.exe", RawStatus::Playing);
        current.is_current = true;
        current.shuffle = true;
        current.repeat = RawRepeat::List;
        current.controls = RawControls {
            play: false,
            pause: true,
            play_pause_toggle: false,
            stop: false,
            next: true,
            previous: false,
            seek: false,
            shuffle: true,
            repeat: false,
        };
        let sessions = vec![current];
        let data = build_snapshot(SnapshotInput {
            sessions: &sessions,
            active: Some(0),
            artwork_id: "0123456789abcdef".into(),
            volume: Some(0.4),
            muted: Some(true),
            now_ms: NOW,
        });
        assert!(data.available);
        assert!(data.unavailable_reason.is_empty());
        assert_eq!(data.players.len(), 1);
        assert_eq!(data.players[0].name, "Spotify");
        assert_eq!(data.players[0].state, PlaybackState::Playing);
        assert_eq!(data.active_player_id, "Spotify.exe");
        assert_eq!(data.title, "Spotify.exe title");
        assert_eq!(data.artist, "Artist");
        assert_eq!(data.album, "Album");
        assert_eq!(data.artwork_id, "0123456789abcdef");
        assert_eq!(data.state, PlaybackState::Playing);
        assert!(data.can_control);
        assert!(!data.can_seek);
        assert!(data.can_next);
        assert!(!data.can_previous);
        assert!(data.can_shuffle);
        assert!(!data.can_repeat);
        assert!(data.shuffle);
        assert_eq!(data.repeat, RepeatMode::All);
        assert_eq!(data.volume, Some(0.4));
        assert_eq!(data.muted, Some(true));
        assert_eq!(data.position_updated_at_ms, NOW);
    }

    #[test]
    fn no_sessions_is_available_with_no_players() {
        let data = build_snapshot(SnapshotInput {
            sessions: &[],
            active: None,
            artwork_id: String::new(),
            volume: None,
            muted: None,
            now_ms: NOW,
        });
        assert!(data.available);
        assert!(data.players.is_empty());
        assert!(data.active_player_id.is_empty());
        assert!(!data.can_control);
    }

    #[test]
    fn idle_sessions_are_dropped_and_the_rest_keep_their_order() {
        let mut idle = session("Browser.exe", RawStatus::Stopped);
        idle.title.clear();
        idle.artist.clear();
        let mut stopped_with_title = session("Radio.exe", RawStatus::Stopped);
        stopped_with_title.artist.clear();
        let mut paused_without_title = session("Quiet.exe", RawStatus::Paused);
        paused_without_title.title.clear();
        let kept = drop_idle_sessions(vec![
            idle,
            session("Spotify.exe", RawStatus::Playing),
            stopped_with_title,
            paused_without_title,
            {
                let mut paused = session("Video.exe", RawStatus::Paused);
                paused.artist.clear();
                paused
            },
        ]);
        let ids: Vec<&str> = kept.iter().map(|s| s.app_id.as_str()).collect();
        assert_eq!(ids, vec!["Spotify.exe", "Video.exe"]);
    }

    #[test]
    fn thumbnail_id_depends_on_bytes_and_title() {
        let id = thumbnail_artwork_id(b"\x89PNG-one", "Song");
        assert_eq!(id.len(), 16);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(id, thumbnail_artwork_id(b"\x89PNG-one", "Song"));
        assert_ne!(id, thumbnail_artwork_id(b"\x89PNG-two", "Song"));
        assert_ne!(id, thumbnail_artwork_id(b"\x89PNG-one", "Other"));
    }

    #[test]
    fn controls_respect_the_flags_the_session_reports() {
        let mut limited = session("a.exe", RawStatus::Paused);
        limited.controls = RawControls {
            pause: false,
            ..all_controls()
        };
        assert_eq!(
            plan_session_call(&MediaCommand::Pause, &limited, NOW),
            Err(MediaError::Unsupported)
        );
        assert_eq!(
            plan_session_call(&MediaCommand::Play, &limited, NOW),
            Ok(SessionCall::Play)
        );
        assert_eq!(
            plan_session_call(&MediaCommand::Next, &limited, NOW),
            Ok(SessionCall::Next)
        );
        assert_eq!(
            plan_session_call(&MediaCommand::SetVolume(0.5), &limited, NOW),
            Err(MediaError::Unsupported)
        );
    }

    #[test]
    fn play_pause_uses_the_toggle_or_the_status() {
        let mut toggling = session("a.exe", RawStatus::Playing);
        toggling.controls.play_pause_toggle = true;
        assert_eq!(
            plan_session_call(&MediaCommand::PlayPause, &toggling, NOW),
            Ok(SessionCall::TogglePlayPause)
        );

        let mut plain = session("a.exe", RawStatus::Playing);
        plain.controls.play_pause_toggle = false;
        assert_eq!(
            plan_session_call(&MediaCommand::PlayPause, &plain, NOW),
            Ok(SessionCall::Pause)
        );
        let paused = session("a.exe", RawStatus::Paused);
        assert_eq!(
            plan_session_call(&MediaCommand::PlayPause, &paused, NOW),
            Ok(SessionCall::Play)
        );
    }

    #[test]
    fn seeking_clamps_to_the_track() {
        let session = session("a.exe", RawStatus::Paused);
        // Position 10 s, duration 200 s.
        assert_eq!(
            plan_session_call(&MediaCommand::SeekBy { offset_ms: 15_000 }, &session, NOW),
            Ok(SessionCall::SeekTo(ms_to_ticks(25_000)))
        );
        assert_eq!(
            plan_session_call(&MediaCommand::SeekBy { offset_ms: -60_000 }, &session, NOW),
            Ok(SessionCall::SeekTo(0))
        );
        assert_eq!(
            plan_session_call(&MediaCommand::SeekBy { offset_ms: 900_000 }, &session, NOW),
            Ok(SessionCall::SeekTo(ms_to_ticks(200_000)))
        );
        assert_eq!(
            plan_session_call(
                &MediaCommand::SeekTo {
                    position_ms: 50_000
                },
                &session,
                NOW
            ),
            Ok(SessionCall::SeekTo(ms_to_ticks(50_000)))
        );
    }

    #[test]
    fn repeat_modes_map_both_ways_and_unspecified_is_refused() {
        let session = session("a.exe", RawStatus::Paused);
        assert_eq!(
            plan_session_call(&MediaCommand::SetRepeat(RepeatMode::Track), &session, NOW),
            Ok(SessionCall::SetRepeat(RawRepeat::Track))
        );
        assert_eq!(
            plan_session_call(&MediaCommand::SetRepeat(RepeatMode::Off), &session, NOW),
            Ok(SessionCall::SetRepeat(RawRepeat::None))
        );
        assert_eq!(repeat_mode(RawRepeat::List), RepeatMode::All);
        assert_eq!(
            plan_session_call(
                &MediaCommand::SetRepeat(RepeatMode::Unspecified),
                &session,
                NOW
            ),
            Err(MediaError::InvalidArgument)
        );
    }

    #[test]
    fn status_maps_to_playback_state() {
        assert_eq!(playback_state(RawStatus::Playing), PlaybackState::Playing);
        assert_eq!(playback_state(RawStatus::Paused), PlaybackState::Paused);
        assert_eq!(playback_state(RawStatus::Changing), PlaybackState::Stopped);
        assert_eq!(playback_state(RawStatus::Closed), PlaybackState::Stopped);
    }

    /// In-memory session source. Thumbnail reads are counted.
    #[derive(Default)]
    struct FakeSessions {
        state: Mutex<FakeSessionState>,
    }

    #[derive(Default)]
    struct FakeSessionState {
        sessions: Vec<RawSession>,
        thumbnails: HashMap<String, Vec<u8>>,
        fail_list: bool,
        hang_list: bool,
        reject_controls: bool,
        thumbnail_reads: usize,
        controls: Vec<(String, SessionCall)>,
    }

    impl FakeSessions {
        fn set(&self, sessions: Vec<RawSession>) {
            lock(&self.state).sessions = sessions;
        }

        fn update(&self, f: impl FnOnce(&mut FakeSessionState)) {
            f(&mut lock(&self.state));
        }

        fn thumbnail_reads(&self) -> usize {
            lock(&self.state).thumbnail_reads
        }

        fn controls(&self) -> Vec<(String, SessionCall)> {
            lock(&self.state).controls.clone()
        }
    }

    #[async_trait]
    impl SessionApi for FakeSessions {
        async fn sessions(&self) -> Result<Vec<RawSession>, MediaError> {
            let (hang, fail, sessions) = {
                let state = lock(&self.state);
                (state.hang_list, state.fail_list, state.sessions.clone())
            };
            if hang {
                tokio::time::sleep(Duration::from_secs(3600)).await;
            }
            if fail {
                return Err(MediaError::Unavailable("no manager".into()));
            }
            Ok(sessions)
        }

        async fn thumbnail(&self, app_id: &str) -> Result<Option<Vec<u8>>, MediaError> {
            let mut state = lock(&self.state);
            state.thumbnail_reads += 1;
            Ok(state.thumbnails.get(app_id).cloned())
        }

        async fn control(&self, app_id: &str, call: SessionCall) -> Result<(), MediaError> {
            let mut state = lock(&self.state);
            state.controls.push((app_id.to_string(), call));
            if state.reject_controls {
                return Err(MediaError::Unavailable("player refused".into()));
            }
            Ok(())
        }
    }

    /// Volume source with switchable failures. Calls are recorded.
    #[derive(Default)]
    struct FakeVolume {
        state: Mutex<FakeVolumeState>,
    }

    struct FakeVolumeState {
        level: VolumeLevel,
        fail: bool,
        sets: Vec<f64>,
        mutes: Vec<bool>,
    }

    impl Default for FakeVolumeState {
        fn default() -> Self {
            Self {
                level: VolumeLevel {
                    volume: 0.4,
                    muted: false,
                },
                fail: false,
                sets: Vec::new(),
                mutes: Vec::new(),
            }
        }
    }

    #[async_trait]
    impl VolumeApi for FakeVolume {
        async fn level(&self) -> Result<VolumeLevel, MediaError> {
            let state = lock(&self.state);
            if state.fail {
                return Err(volume_unavailable());
            }
            Ok(state.level)
        }

        async fn set_volume(&self, volume: f64) -> Result<(), MediaError> {
            let mut state = lock(&self.state);
            state.sets.push(volume);
            if state.fail {
                return Err(volume_unavailable());
            }
            Ok(())
        }

        async fn set_mute(&self, muted: bool) -> Result<(), MediaError> {
            let mut state = lock(&self.state);
            state.mutes.push(muted);
            if state.fail {
                return Err(volume_unavailable());
            }
            Ok(())
        }
    }

    struct Rig {
        backend: WindowsMediaBackend,
        sessions: Arc<FakeSessions>,
        volume: Arc<FakeVolume>,
        keys: Arc<RecordingKeys>,
    }

    fn rig() -> Rig {
        let sessions = Arc::new(FakeSessions::default());
        let volume = Arc::new(FakeVolume::default());
        let keys = Arc::new(RecordingKeys::default());
        let backend = WindowsMediaBackend::new(
            Arc::clone(&sessions) as Arc<dyn SessionApi>,
            Arc::clone(&volume) as Arc<dyn VolumeApi>,
            Arc::clone(&keys) as Arc<dyn InputPress>,
        );
        Rig {
            backend,
            sessions,
            volume,
            keys,
        }
    }

    #[tokio::test]
    async fn unreadable_manager_reports_the_windows_reason() {
        let rig = rig();
        rig.sessions.update(|state| state.fail_list = true);
        let snapshot = rig.backend.snapshot().await;
        assert!(!snapshot.available);
        assert_eq!(snapshot.unavailable_reason, UNAVAILABLE_REASON);
        assert!(!snapshot.can_control);
    }

    #[tokio::test(start_paused = true)]
    async fn a_hung_session_read_is_bounded() {
        let rig = rig();
        rig.sessions.update(|state| state.hang_list = true);
        let snapshot = rig.backend.snapshot().await;
        assert!(!snapshot.available);
        assert_eq!(snapshot.unavailable_reason, UNAVAILABLE_REASON);
    }

    #[tokio::test]
    async fn snapshot_shows_the_active_session_and_volume() {
        let rig = rig();
        rig.sessions.set(vec![
            session("firefox.exe", RawStatus::Stopped),
            session("Spotify.exe", RawStatus::Playing),
        ]);
        let snapshot = rig.backend.snapshot().await;
        assert!(snapshot.available);
        assert_eq!(snapshot.active_player_id, "Spotify.exe");
        assert_eq!(
            snapshot.players.len(),
            1,
            "a stopped session is not a source"
        );
        assert_eq!(snapshot.volume, Some(0.4));
        assert_eq!(snapshot.muted, Some(false));
    }

    #[tokio::test]
    async fn an_idle_session_is_not_listed_or_made_active() {
        let rig = rig();
        let mut idle = session("firefox.exe", RawStatus::Stopped);
        idle.title.clear();
        idle.artist.clear();
        rig.sessions
            .set(vec![idle, session("Spotify.exe", RawStatus::Playing)]);
        let snapshot = rig.backend.snapshot().await;
        assert!(snapshot.available);
        assert_eq!(snapshot.players.len(), 1);
        assert_eq!(snapshot.active_player_id, "Spotify.exe");
    }

    #[tokio::test]
    async fn only_idle_sessions_leave_an_available_empty_snapshot() {
        let rig = rig();
        let mut idle = session("firefox.exe", RawStatus::Stopped);
        idle.title.clear();
        idle.artist.clear();
        rig.sessions.set(vec![idle]);
        let snapshot = rig.backend.snapshot().await;
        assert!(snapshot.available);
        assert!(snapshot.players.is_empty());
        assert!(snapshot.active_player_id.is_empty());
        assert!(!snapshot.can_control);
    }

    #[tokio::test]
    async fn empty_app_ids_are_not_listed() {
        let rig = rig();
        rig.sessions.set(vec![session("  ", RawStatus::Playing)]);
        let snapshot = rig.backend.snapshot().await;
        assert!(snapshot.available);
        assert!(snapshot.players.is_empty());
    }

    #[tokio::test]
    async fn thumbnail_is_read_once_per_title_and_served_by_id() {
        let rig = rig();
        let png = b"\x89PNG\r\n\x1a\nimage-bytes".to_vec();
        rig.sessions.update(|state| {
            state.sessions = vec![session("Spotify.exe", RawStatus::Playing)];
            state.thumbnails.insert("Spotify.exe".into(), png.clone());
        });
        let first = rig.backend.snapshot().await;
        let second = rig.backend.snapshot().await;
        assert_eq!(first.artwork_id.len(), 16);
        assert_eq!(first.artwork_id, second.artwork_id);
        assert_eq!(rig.sessions.thumbnail_reads(), 1);

        let artwork = rig.backend.artwork(&first.artwork_id).await.unwrap();
        assert_eq!(artwork.mime_type, "image/png");
        assert_eq!(artwork.data, png);
        assert_eq!(
            rig.backend.artwork("ffffffffffffffff").await,
            Err(MediaError::NotFound)
        );
    }

    #[tokio::test]
    async fn oversized_or_unknown_thumbnails_are_dropped() {
        let rig = rig();
        let mut huge = b"\x89PNG\r\n\x1a\n".to_vec();
        huge.resize(MAX_THUMBNAIL_BYTES + 1, 0);
        rig.sessions.update(|state| {
            state.sessions = vec![session("Spotify.exe", RawStatus::Playing)];
            state.thumbnails.insert("Spotify.exe".into(), huge);
        });
        let snapshot = rig.backend.snapshot().await;
        assert!(snapshot.artwork_id.is_empty());

        rig.sessions.update(|state| {
            state
                .thumbnails
                .insert("Spotify.exe".into(), b"not an image".to_vec());
        });
        // A new title forces a new read, which finds an unsupported image.
        rig.sessions.update(|state| {
            state.sessions[0].title = "New title".into();
        });
        let snapshot = rig.backend.snapshot().await;
        assert!(snapshot.artwork_id.is_empty());
    }

    #[tokio::test]
    async fn controls_go_to_the_active_session_as_planned() {
        let rig = rig();
        rig.sessions
            .set(vec![session("Spotify.exe", RawStatus::Playing)]);
        rig.backend
            .control(MediaCommand::Next)
            .await
            .expect("next succeeds");
        rig.backend
            .control(MediaCommand::SeekBy { offset_ms: 5_000 })
            .await
            .expect("seek succeeds");
        assert_eq!(
            rig.sessions.controls(),
            vec![
                ("Spotify.exe".to_string(), SessionCall::Next),
                (
                    "Spotify.exe".to_string(),
                    SessionCall::SeekTo(ms_to_ticks(15_000))
                ),
            ]
        );
    }

    #[tokio::test]
    async fn a_refused_control_is_reported() {
        let rig = rig();
        rig.sessions
            .set(vec![session("Spotify.exe", RawStatus::Playing)]);
        rig.sessions.update(|state| state.reject_controls = true);
        assert!(matches!(
            rig.backend.control(MediaCommand::Pause).await,
            Err(MediaError::Unavailable(_))
        ));
    }

    #[tokio::test]
    async fn control_without_a_session_is_not_found() {
        let rig = rig();
        assert_eq!(
            rig.backend.control(MediaCommand::Play).await,
            Err(MediaError::NotFound)
        );
    }

    #[tokio::test]
    async fn select_player_pins_the_session_until_it_leaves() {
        let rig = rig();
        rig.sessions.set(vec![
            session("Spotify.exe", RawStatus::Playing),
            session("vlc.exe", RawStatus::Paused),
        ]);
        assert_eq!(
            rig.backend
                .control(MediaCommand::SelectPlayer("nope.exe".into()))
                .await,
            Err(MediaError::NotFound)
        );
        rig.backend
            .control(MediaCommand::SelectPlayer("vlc.exe".into()))
            .await
            .expect("select succeeds");
        let snapshot = rig.backend.snapshot().await;
        assert_eq!(snapshot.active_player_id, "vlc.exe");

        rig.sessions
            .set(vec![session("Spotify.exe", RawStatus::Playing)]);
        let snapshot = rig.backend.snapshot().await;
        assert_eq!(snapshot.active_player_id, "Spotify.exe");
    }

    #[tokio::test]
    async fn failed_volume_hides_the_level_and_keys_take_over() {
        let rig = rig();
        rig.volume.state.lock().unwrap().fail = true;
        let snapshot = rig.backend.snapshot().await;
        assert_eq!(snapshot.volume, None);
        assert_eq!(snapshot.muted, None);

        rig.backend
            .control(MediaCommand::SetVolume(0.5))
            .await
            .expect("keys succeed");
        let pressed = lock(&rig.keys.pressed).clone();
        // With no known level, twenty volume_down presses come first, then ten volume_up.
        assert_eq!(pressed.iter().filter(|k| *k == "volume_down").count(), 20);
        assert_eq!(pressed.iter().filter(|k| *k == "volume_up").count(), 10);
    }

    #[tokio::test]
    async fn working_volume_does_not_press_keys() {
        let rig = rig();
        rig.backend
            .control(MediaCommand::SetVolume(0.7))
            .await
            .expect("core audio succeeds");
        rig.backend
            .control(MediaCommand::SetMute(true))
            .await
            .expect("core audio succeeds");
        assert_eq!(lock(&rig.volume.state).sets, vec![0.7]);
        assert_eq!(lock(&rig.volume.state).mutes, vec![true]);
        assert!(lock(&rig.keys.pressed).is_empty());
    }

    #[tokio::test]
    async fn mute_key_fallback_does_not_repeat_the_same_state() {
        let rig = rig();
        rig.volume.state.lock().unwrap().fail = true;
        rig.backend
            .control(MediaCommand::SetMute(true))
            .await
            .expect("mute key succeeds");
        rig.backend
            .control(MediaCommand::SetMute(true))
            .await
            .expect("second request is a no-op");
        rig.backend
            .control(MediaCommand::SetMute(false))
            .await
            .expect("unmute presses the key");
        assert_eq!(*lock(&rig.keys.pressed), vec!["mute", "mute"]);
    }

    #[tokio::test]
    async fn volume_values_are_clamped_before_use() {
        let rig = rig();
        rig.backend
            .control(MediaCommand::SetVolume(1.7))
            .await
            .expect("core audio succeeds");
        assert_eq!(lock(&rig.volume.state).sets, vec![1.0]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_hung_control_stops_after_the_bound() {
        struct Hangs;
        #[async_trait]
        impl SessionApi for Hangs {
            async fn sessions(&self) -> Result<Vec<RawSession>, MediaError> {
                Ok(vec![session("Spotify.exe", RawStatus::Playing)])
            }
            async fn thumbnail(&self, _: &str) -> Result<Option<Vec<u8>>, MediaError> {
                Ok(None)
            }
            async fn control(&self, _: &str, _: SessionCall) -> Result<(), MediaError> {
                tokio::time::sleep(Duration::from_secs(3600)).await;
                Ok(())
            }
        }
        let backend = WindowsMediaBackend::new(
            Arc::new(Hangs),
            Arc::new(FakeVolume::default()),
            Arc::new(RecordingKeys::default()),
        );
        assert!(matches!(
            backend.control(MediaCommand::Play).await,
            Err(MediaError::Unavailable(_))
        ));
    }

    #[test]
    fn owned_thread_runs_jobs_in_order_on_its_own_thread() {
        let thread = OwnedThread::spawn("deck-test-owner", Vec::<u32>::new).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(async {
            thread
                .run(|state| {
                    state.push(1);
                })
                .await
                .unwrap();
            let seen = thread
                .run(|state| {
                    state.push(2);
                    (
                        state.clone(),
                        std::thread::current().name().map(str::to_string),
                    )
                })
                .await
                .unwrap();
            assert_eq!(seen.0, vec![1, 2]);
            assert_eq!(seen.1.as_deref(), Some("deck-test-owner"));
        });
    }

    #[tokio::test]
    async fn owned_thread_refuses_work_when_its_queue_is_full() {
        let thread = OwnedThread::spawn("deck-test-full", || ()).unwrap();
        thread.pending.store(MAX_PENDING_JOBS, Ordering::SeqCst);
        assert!(matches!(
            thread.run(|_| ()).await,
            Err(MediaError::Unavailable(_))
        ));
        // A refused call leaves the count where it was.
        assert_eq!(thread.pending.load(Ordering::SeqCst), MAX_PENDING_JOBS);
        thread.pending.store(0, Ordering::SeqCst);
        assert_eq!(thread.run(|_| 7).await, Ok(7));
    }

    #[tokio::test]
    async fn owned_thread_keeps_a_hung_job_from_blocking_the_caller() {
        let thread = OwnedThread::spawn("deck-test-hang", || ()).unwrap();
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let hung = thread.run(move |_| {
            let _ = gate.recv();
        });
        assert!(
            tokio::time::timeout(Duration::from_millis(50), hung)
                .await
                .is_err()
        );
        release.send(()).unwrap();
        assert_eq!(thread.run(|_| 3).await, Ok(3));
    }
}
