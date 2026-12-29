//! Windows 原生 SMTC + Core Audio 完整媒体控制模块。
//!
//! 全部调用公开 WinRT / COM 接口（`GlobalSystemMediaTransportControlsSessionManager` 与
//! `IAudioEndpointVolume`），支持多音源切换、封面提取、进度跳转、随机/循环与系统音量控制。

use std::path::PathBuf;
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Foundation::TimeSpan;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Storage::Streams::{DataReader, IRandomAccessStreamWithContentType};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmtcSessionItem {
    pub id: String,
    pub label: String,
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmtcSnapshot {
    pub sessions: Vec<SmtcSessionItem>,
    pub active_session_id: Option<String>,
    pub has_active_session: bool,
    /// 当前是否展示的是本地记忆的上次播放记录（无实时 SMTC 会话）
    pub is_cached: bool,
    /// 上次播放或用户手动选定的播放源 ID / 名称 / 可执行快捷方式路径
    pub source_id: Option<String>,
    pub source_label: String,
    pub source_app_path: Option<String>,
    /// 启动/切源状态："" 正常，"starting" 等待 SMTC 上线，"no_smtc" 等待超时未检测到 SMTC
    pub launch_status: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_data_url: Option<String>,
    pub is_playing: bool,
    pub position_sec: u32,
    pub duration_sec: u32,
    pub shuffle: bool,
    pub repeat_mode: String,
    pub volume: u8,
    pub muted: bool,
}

impl Default for SmtcSnapshot {
    fn default() -> Self {
        Self {
            sessions: Vec::new(),
            active_session_id: None,
            has_active_session: false,
            is_cached: false,
            source_id: None,
            source_label: String::new(),
            source_app_path: None,
            launch_status: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            cover_data_url: None,
            is_playing: false,
            position_sec: 0,
            duration_sec: 0,
            shuffle: false,
            repeat_mode: "none".to_string(),
            volume: 50,
            muted: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct LastTrackRecord {
    source_id: Option<String>,
    source_label: String,
    app_path: Option<String>,
    title: String,
    artist: String,
    album: String,
    cover_data_url: Option<String>,
    position_sec: u32,
    duration_sec: u32,
}

impl LastTrackRecord {
    fn has_display_data(&self) -> bool {
        !self.title.is_empty() || self.app_path.is_some() || !self.source_label.is_empty()
    }
}

struct PendingPlay {
    target_source_id: Option<String>,
    target_label: Option<String>,
    deadline: Instant,
    first_seen_at: Option<Instant>,
    last_attempt: Option<Instant>,
    attempts: u8,
    /// 启动前已存在的会话 ID（用于区分新拉起的会话）
    initial_session_ids: Vec<String>,
}

enum SmtcCmd {
    Refresh,
    Action { command: String },
    SelectSession { session_id: String },
    SelectAppSource {
        label: String,
        app_path: String,
        source_id: Option<String>,
    },
    SetResolvedAppPath {
        source_id: String,
        app_path: String,
    },
    ArmPendingPlay {
        target_source_id: Option<String>,
        target_label: Option<String>,
    },
    Seek { position_sec: u32 },
    ToggleShuffle,
    CycleRepeat,
    SetVolume { volume: u8 },
    ToggleMute,
}

struct CoverCache {
    key: String,
    data_url: Option<String>,
}

static STATE: OnceLock<Mutex<SmtcSnapshot>> = OnceLock::new();
static CMD_TX: OnceLock<mpsc::Sender<SmtcCmd>> = OnceLock::new();
static COVER_CACHE: OnceLock<Mutex<CoverCache>> = OnceLock::new();

fn state_lock() -> &'static Mutex<SmtcSnapshot> {
    STATE.get_or_init(|| Mutex::new(SmtcSnapshot::default()))
}

fn cover_cache_lock() -> &'static Mutex<CoverCache> {
    COVER_CACHE.get_or_init(|| {
        Mutex::new(CoverCache {
            key: String::new(),
            data_url: None,
        })
    })
}

fn source_bucket_key(source_id: Option<&str>, label: &str) -> String {
    let combined = format!(
        "{} {}",
        source_id.unwrap_or(""),
        label
    )
    .to_ascii_lowercase();
    if combined.contains("qqmusic") || combined.contains("qq音乐") || combined.contains("qq 音乐") {
        return "qqmusic".to_string();
    }
    if combined.contains("cloudmusic") || combined.contains("netease") || combined.contains("网易云") {
        return "cloudmusic".to_string();
    }
    if combined.contains("spotify") {
        return "spotify".to_string();
    }
    if combined.contains("kugou") || combined.contains("酷狗") {
        return "kugou".to_string();
    }
    if combined.contains("kuwo") || combined.contains("酷我") {
        return "kuwo".to_string();
    }
    if combined.contains("soda") || combined.contains("汽水") {
        return "soda".to_string();
    }
    if combined.contains("apple") && combined.contains("music") {
        return "applemusic".to_string();
    }
    if combined.contains("potplayer") {
        return "potplayer".to_string();
    }
    if combined.contains("foobar") {
        return "foobar2000".to_string();
    }
    if combined.contains("aimp") {
        return "aimp".to_string();
    }
    if combined.contains("vlc") {
        return "vlc".to_string();
    }
    if combined.contains("musicbee") {
        return "musicbee".to_string();
    }
    if combined.contains("wmplayer") || combined.contains("zune") || combined.contains("媒体播放器") {
        return "wmplayer".to_string();
    }
    if let Some(id) = source_id {
        let tail = id
            .rsplit(['\\', '/', '!'])
            .next()
            .unwrap_or(id)
            .trim_end_matches(".exe")
            .trim_end_matches(".EXE")
            .trim()
            .to_ascii_lowercase();
        if !tail.is_empty() {
            return tail;
        }
    }
    label.trim().to_ascii_lowercase()
}

fn upsert_history(history: &mut Vec<LastTrackRecord>, rec: &LastTrackRecord) {
    let key = source_bucket_key(rec.source_id.as_deref(), &rec.source_label);
    if key.is_empty() {
        return;
    }
    if let Some(existing) = history
        .iter_mut()
        .find(|h| source_bucket_key(h.source_id.as_deref(), &h.source_label) == key)
    {
        if !rec.title.is_empty() || rec.duration_sec > 0 {
            existing.title = rec.title.clone();
            existing.artist = rec.artist.clone();
            existing.album = rec.album.clone();
            if rec.cover_data_url.is_some() {
                existing.cover_data_url = rec.cover_data_url.clone();
            } else if source_bucket_key(existing.source_id.as_deref(), &existing.source_label) == key
                && existing.title != rec.title
            {
                existing.cover_data_url = None;
            }
            existing.position_sec = rec.position_sec;
            existing.duration_sec = rec.duration_sec;
        }
        if rec.source_id.is_some() {
            existing.source_id = rec.source_id.clone();
        }
        if !rec.source_label.is_empty() {
            existing.source_label = rec.source_label.clone();
        }
        if rec.app_path.is_some() {
            existing.app_path = rec.app_path.clone();
        }
    } else if rec.has_display_data() {
        history.push(rec.clone());
        if history.len() > 12 {
            history.remove(0);
        }
    }
}

fn find_history(history: &[LastTrackRecord], source_id: Option<&str>, label: &str) -> Option<LastTrackRecord> {
    let key = source_bucket_key(source_id, label);
    if key.is_empty() {
        return None;
    }
    history
        .iter()
        .find(|h| source_bucket_key(h.source_id.as_deref(), &h.source_label) == key)
        .cloned()
}

struct WorkerContext {
    preferred_id: Option<String>,
    last_record: LastTrackRecord,
    source_history: Vec<LastTrackRecord>,
    last_saved_at: Option<Instant>,
    last_saved_pos: u32,
    last_saved_key: String,
    was_playing: bool,
    pending_play: Option<PendingPlay>,
    launch_status: String,
    /// 超时后仍锁定显示未上报 SMTC 的目标音源，防止静默回弹到其他暂停中的会话
    locked_missing_label: Option<String>,
}

static HISTORY_CACHE: OnceLock<Mutex<Vec<LastTrackRecord>>> = OnceLock::new();

fn history_cache_lock() -> &'static Mutex<Vec<LastTrackRecord>> {
    HISTORY_CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn start_worker() {
    if CMD_TX.get().is_some() {
        return;
    }
    let (loaded, mut history) = load_persisted_state();
    if loaded.has_display_data() {
        upsert_history(&mut history, &loaded);
        if let Ok(mut guard) = state_lock().lock() {
            apply_record_to_snapshot(&mut guard, &loaded, true);
        }
    }
    if let Ok(mut hguard) = history_cache_lock().lock() {
        *hguard = history.clone();
    }
    let (tx, rx) = mpsc::channel::<SmtcCmd>();
    let _ = CMD_TX.set(tx);
    std::thread::spawn(move || {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let manager = request_manager().ok();
        if manager.is_none() {
            crate::log("[smtc] GlobalSystemMediaTransportControlsSessionManager unavailable");
        } else {
            crate::log("[smtc] worker started");
        }

        let mut wctx = WorkerContext {
            preferred_id: None,
            last_saved_pos: loaded.position_sec,
            last_saved_key: record_track_key(&loaded),
            last_record: loaded,
            source_history: history,
            last_saved_at: None,
            was_playing: false,
            pending_play: None,
            launch_status: String::new(),
            locked_missing_label: None,
        };
        loop {
            if let Some(m) = manager.as_ref() {
                tick_pending_play(m, &mut wctx);
            }
            let snap = collect_snapshot(manager.as_ref(), &mut wctx);
            if let Ok(mut guard) = state_lock().lock() {
                *guard = snap;
            }

            let wait = if wctx.pending_play.is_some() {
                Duration::from_millis(400)
            } else if crate::is_panel_visible() {
                Duration::from_millis(800)
            } else {
                Duration::from_secs(8)
            };

            match rx.recv_timeout(wait) {
                Ok(first_cmd) => {
                    let mut cmds = vec![first_cmd];
                    while let Ok(more) = rx.try_recv() {
                        cmds.push(more);
                    }
                    let mut had_action = false;
                    for cmd in cmds {
                        if !matches!(cmd, SmtcCmd::Refresh) {
                            had_action = true;
                        }
                        handle_cmd(manager.as_ref(), &mut wctx, cmd);
                    }
                    if had_action {
                        // 执行后给系统/播放器一点反应时间，再立刻刷新一次快照
                        std::thread::sleep(Duration::from_millis(80));
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });
}

pub fn request_refresh() {
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(SmtcCmd::Refresh);
    }
}

pub fn send_command(command: &str) {
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(SmtcCmd::Action {
            command: command.to_string(),
        });
    }
}

pub fn select_session(session_id: &str) {
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(SmtcCmd::SelectSession {
            session_id: session_id.to_string(),
        });
    }
}

pub fn has_matching_active_session(source_id: Option<&str>, label: &str) -> bool {
    let want_key = source_bucket_key(source_id, label);
    let snap = snapshot();
    snap.sessions.iter().any(|s| {
        if let Some(tid) = source_id {
            if s.id.eq_ignore_ascii_case(tid) {
                return true;
            }
        }
        !want_key.is_empty() && source_bucket_key(Some(&s.id), &s.label) == want_key
    })
}

pub fn select_app_source(label: &str, app_path: &str, source_id: Option<&str>) {
    let clean_path = if app_path.trim().is_empty() {
        None
    } else {
        Some(app_path.trim().to_string())
    };
    let clean_sid = source_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    // 同步从按音源历史缓存中取出目标播放源上次的曲目/封面/进度，UI 立即切换无等待
    let cached_target = history_cache_lock()
        .lock()
        .ok()
        .and_then(|hist| find_history(&hist, clean_sid.as_deref(), label));

    if let Ok(mut guard) = state_lock().lock() {
        guard.source_label = label.to_string();
        guard.source_app_path = clean_path.clone();
        guard.source_id = clean_sid.clone().or_else(|| cached_target.as_ref().and_then(|r| r.source_id.clone()));
        guard.has_active_session = false;
        guard.is_playing = false;
        if let Some(rec) = cached_target {
            guard.title = rec.title;
            guard.artist = rec.artist;
            guard.album = rec.album;
            guard.cover_data_url = rec.cover_data_url;
            guard.position_sec = rec.position_sec;
            guard.duration_sec = rec.duration_sec;
            guard.is_cached = true;
        } else {
            guard.title.clear();
            guard.artist.clear();
            guard.album.clear();
            guard.cover_data_url = None;
            guard.position_sec = 0;
            guard.duration_sec = 0;
            guard.is_cached = clean_path.is_some() || !label.is_empty();
        }
    }
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(SmtcCmd::SelectAppSource {
            label: label.to_string(),
            app_path: app_path.to_string(),
            source_id: clean_sid,
        });
    }
}

pub fn set_resolved_app_path(source_id: &str, app_path: &str) {
    let trimmed = app_path.trim();
    if trimmed.is_empty() {
        return;
    }
    if let Ok(mut guard) = state_lock().lock() {
        let same_source = guard
            .source_id
            .as_deref()
            .is_some_and(|sid| sid.eq_ignore_ascii_case(source_id));
        if same_source {
            guard.source_app_path = Some(trimmed.to_string());
        }
    }
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(SmtcCmd::SetResolvedAppPath {
            source_id: source_id.to_string(),
            app_path: trimmed.to_string(),
        });
    }
}

pub fn arm_pending_play(target_source_id: Option<&str>, target_label: Option<&str>) {
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(SmtcCmd::ArmPendingPlay {
            target_source_id: target_source_id.map(|s| s.to_string()),
            target_label: target_label.map(|s| s.to_string()),
        });
    }
}

pub fn seek(position_sec: u32) {
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(SmtcCmd::Seek { position_sec });
    }
}

pub fn toggle_shuffle() {
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(SmtcCmd::ToggleShuffle);
    }
}

pub fn cycle_repeat() {
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(SmtcCmd::CycleRepeat);
    }
}

pub fn set_volume(volume: u8) {
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(SmtcCmd::SetVolume {
            volume: volume.min(100),
        });
    }
}

pub fn toggle_mute() {
    if let Some(tx) = CMD_TX.get() {
        let _ = tx.send(SmtcCmd::ToggleMute);
    }
}

pub fn snapshot() -> SmtcSnapshot {
    state_lock()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

fn pause_sessions(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    keep_id: Option<&str>,
) {
    let Ok(list) = manager.GetSessions() else {
        return;
    };
    let count = list.Size().unwrap_or(0);
    for i in 0..count {
        let Ok(s) = list.GetAt(i) else {
            continue;
        };
        let Ok(id_h) = s.SourceAppUserModelId() else {
            continue;
        };
        let id = id_h.to_string_lossy();
        if let Some(keep) = keep_id {
            if id.eq_ignore_ascii_case(keep) {
                continue;
            }
        }
        let is_playing = s
            .GetPlaybackInfo()
            .ok()
            .and_then(|p| p.PlaybackStatus().ok())
            .is_some_and(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
        if is_playing {
            let mut paused = false;
            if let Ok(op) = s.TryPauseAsync() {
                paused = op.get().unwrap_or(false);
            }
            if !paused {
                if let Ok(op) = s.TryTogglePlayPauseAsync() {
                    paused = op.get().unwrap_or(false);
                }
            }
            crate::log(&format!("[smtc] pause_other id={id} ok={paused}"));
        }
    }
}

fn try_play_session(session: &GlobalSystemMediaTransportControlsSession, id: &str) -> bool {
    let is_playing = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|p| p.PlaybackStatus().ok())
        .is_some_and(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
    if is_playing {
        return true;
    }
    let mut played = false;
    if let Ok(op) = session.TryPlayAsync() {
        played = op.get().unwrap_or(false);
    }
    if !played {
        if let Ok(op) = session.TryTogglePlayPauseAsync() {
            played = op.get().unwrap_or(false);
        }
    }
    crate::log(&format!("[smtc] play_target id={id} ok={played}"));
    played
}

fn persist_worker_state(wctx: &mut WorkerContext) {
    upsert_history(&mut wctx.source_history, &wctx.last_record);
    if let Ok(mut hguard) = history_cache_lock().lock() {
        *hguard = wctx.source_history.clone();
    }
    save_persisted_state(&wctx.last_record, &wctx.source_history);
    wctx.last_saved_at = Some(Instant::now());
    wctx.last_saved_key = record_track_key(&wctx.last_record);
    wctx.last_saved_pos = wctx.last_record.position_sec;
}

fn handle_cmd(
    manager: Option<&GlobalSystemMediaTransportControlsSessionManager>,
    wctx: &mut WorkerContext,
    cmd: SmtcCmd,
) {
    match cmd {
        SmtcCmd::Refresh => {}
        SmtcCmd::SelectSession { session_id } => {
            wctx.pending_play = None;
            wctx.launch_status.clear();
            wctx.locked_missing_label = None;
            if session_id.is_empty() {
                wctx.preferred_id = None;
                return;
            }
            // 先归档当前记录，再暂停其他正在播放的音源
            upsert_history(&mut wctx.source_history, &wctx.last_record);
            if let Some(m) = manager {
                pause_sessions(m, Some(&session_id));
            }
            wctx.preferred_id = Some(session_id.clone());
            // 同步加载目标会话的历史记忆，避免切换瞬间闪烁
            let lbl = friendly_source_label(&session_id);
            if let Some(hist) = find_history(&wctx.source_history, Some(&session_id), &lbl) {
                wctx.last_record = hist;
            }
            if let Some(m) = manager {
                if let Some(s) = session_by_id(m, Some(&session_id)) {
                    try_play_session(&s, &session_id);
                }
            }
        }
        SmtcCmd::SelectAppSource {
            label,
            app_path,
            source_id,
        } => {
            // 先把切换前正在播的音源进度保存进历史
            upsert_history(&mut wctx.source_history, &wctx.last_record);

            let matched_id = manager.and_then(|m| {
                find_matching_session_id(m, source_id.as_deref(), Some(&label))
            });

            // 暂停所有非目标的活跃会话，实现“停掉当前、切到选中”
            if let Some(m) = manager {
                pause_sessions(m, matched_id.as_deref());
            }

            let clean_path = if app_path.trim().is_empty() {
                None
            } else {
                Some(app_path.trim().to_string())
            };
            let clean_sid = source_id.filter(|s| !s.trim().is_empty());

            // 从按音源历史取出目标软件上次播放的曲目、封面和进度
            let mut next_rec = find_history(&wctx.source_history, clean_sid.as_deref(), &label)
                .unwrap_or_default();
            next_rec.source_label = label.clone();
            next_rec.app_path = clean_path.or(next_rec.app_path);
            if clean_sid.is_some() {
                next_rec.source_id = clean_sid.clone();
            }
            wctx.last_record = next_rec;

            if let Some(id) = matched_id {
                // 目标音源已注册 SMTC 会话：直接切过去并开始播放
                wctx.pending_play = None;
                wctx.launch_status.clear();
                wctx.locked_missing_label = None;
                wctx.preferred_id = Some(id.clone());
                if let Some(m) = manager {
                    if let Some(s) = session_by_id(m, Some(&id)) {
                        try_play_session(&s, &id);
                    }
                }
            } else {
                // 目标音源尚未上线：锁定等待该会话注册后自动起播（防止 collect_snapshot 回弹到旧会话）
                let initial_session_ids = manager.map(list_session_ids).unwrap_or_default();
                wctx.preferred_id = None;
                wctx.launch_status = "starting".to_string();
                wctx.locked_missing_label = None;
                wctx.pending_play = Some(PendingPlay {
                    target_source_id: clean_sid,
                    target_label: Some(label),
                    deadline: Instant::now() + Duration::from_secs(20),
                    first_seen_at: None,
                    last_attempt: None,
                    attempts: 0,
                    initial_session_ids,
                });
            }
            persist_worker_state(wctx);
        }
        SmtcCmd::SetResolvedAppPath {
            source_id,
            app_path,
        } => {
            let trimmed = app_path.trim();
            if trimmed.is_empty() {
                return;
            }
            let same_source = wctx
                .last_record
                .source_id
                .as_deref()
                .is_some_and(|sid| sid.eq_ignore_ascii_case(&source_id));
            if same_source && wctx.last_record.app_path.as_deref() != Some(trimmed) {
                wctx.last_record.app_path = Some(trimmed.to_string());
                persist_worker_state(wctx);
            }
        }
        SmtcCmd::ArmPendingPlay {
            target_source_id,
            target_label,
        } => {
            let initial_session_ids = manager
                .map(list_session_ids)
                .unwrap_or_default();
            crate::log(&format!(
                "[smtc] arm_pending_play source_id={:?} label={:?} initial_sessions={}",
                target_source_id,
                target_label,
                initial_session_ids.len()
            ));
            wctx.launch_status = "starting".to_string();
            wctx.locked_missing_label = None;
            wctx.pending_play = Some(PendingPlay {
                target_source_id,
                target_label,
                deadline: Instant::now() + Duration::from_secs(20),
                first_seen_at: None,
                last_attempt: None,
                attempts: 0,
                initial_session_ids,
            });
        }
        SmtcCmd::SetVolume { volume } => unsafe {
            let _ = write_system_volume(volume);
        },
        SmtcCmd::ToggleMute => unsafe {
            let _ = toggle_system_mute();
        },
        SmtcCmd::Action { command } => {
            if let Some(m) = manager {
                execute_command(m, wctx.preferred_id.as_deref(), &command);
            }
        }
        SmtcCmd::Seek { position_sec } => {
            if let Some(m) = manager {
                if let Some(s) = session_by_id(m, wctx.preferred_id.as_deref()) {
                    let ticks = (position_sec as i64) * 10_000_000;
                    if let Ok(op) = s.TryChangePlaybackPositionAsync(ticks) {
                        let _ = op.get();
                    }
                }
            }
        }
        SmtcCmd::ToggleShuffle => {
            if let Some(m) = manager {
                if let Some(s) = session_by_id(m, wctx.preferred_id.as_deref()) {
                    let cur = s
                        .GetPlaybackInfo()
                        .ok()
                        .and_then(|p| p.IsShuffleActive().ok())
                        .and_then(|r| r.Value().ok())
                        .unwrap_or(false);
                    if let Ok(op) = s.TryChangeShuffleActiveAsync(!cur) {
                        let _ = op.get();
                    }
                }
            }
        }
        SmtcCmd::CycleRepeat => {
            if let Some(m) = manager {
                if let Some(s) = session_by_id(m, wctx.preferred_id.as_deref()) {
                    let cur = s
                        .GetPlaybackInfo()
                        .ok()
                        .and_then(|p| p.AutoRepeatMode().ok())
                        .and_then(|r| r.Value().ok())
                        .unwrap_or(MediaPlaybackAutoRepeatMode::None);
                    let next = match cur {
                        MediaPlaybackAutoRepeatMode::None => MediaPlaybackAutoRepeatMode::List,
                        MediaPlaybackAutoRepeatMode::List => MediaPlaybackAutoRepeatMode::Track,
                        _ => MediaPlaybackAutoRepeatMode::None,
                    };
                    if let Ok(op) = s.TryChangeAutoRepeatModeAsync(next) {
                        let _ = op.get();
                    }
                }
            }
        }
    }
}

fn list_session_ids(manager: &GlobalSystemMediaTransportControlsSessionManager) -> Vec<String> {
    let mut ids = Vec::new();
    let Ok(list) = manager.GetSessions() else {
        return ids;
    };
    let count = list.Size().unwrap_or(0);
    for i in 0..count {
        if let Ok(s) = list.GetAt(i) {
            if let Ok(id) = s.SourceAppUserModelId() {
                ids.push(id.to_string_lossy());
            }
        }
    }
    ids
}

fn find_matching_session_id(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    source_id: Option<&str>,
    label: Option<&str>,
) -> Option<String> {
    let list = manager.GetSessions().ok()?;
    let count = list.Size().ok()?;
    let label_low = label
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let mut label_match: Option<String> = None;

    for i in 0..count {
        let Ok(s) = list.GetAt(i) else {
            continue;
        };
        let Ok(id_h) = s.SourceAppUserModelId() else {
            continue;
        };
        let id = id_h.to_string_lossy();
        if let Some(target_id) = source_id {
            if id.eq_ignore_ascii_case(target_id) {
                return Some(id);
            }
        }
        if let Some(ref want_lbl) = label_low {
            let sl = friendly_source_label(&id).to_ascii_lowercase();
            let id_low = id.to_ascii_lowercase();
            if sl == *want_lbl
                || sl.contains(want_lbl)
                || want_lbl.contains(&sl)
                || (!want_lbl.is_empty() && id_low.contains(want_lbl))
            {
                if label_match.is_none() {
                    label_match = Some(id);
                }
            }
        }
    }
    label_match
}

fn tick_pending_play(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    wctx: &mut WorkerContext,
) {
    let Some(mut pending) = wctx.pending_play.take() else {
        return;
    };
    let now = Instant::now();
    if now >= pending.deadline {
        crate::log("[smtc] pending play timed out");
        wctx.launch_status = "no_smtc".to_string();
        wctx.locked_missing_label = pending.target_label.clone();
        return;
    }

    let Ok(list) = manager.GetSessions() else {
        wctx.pending_play = Some(pending);
        return;
    };
    let count = list.Size().unwrap_or(0);
    if count == 0 {
        wctx.pending_play = Some(pending);
        return;
    }

    let target_id = find_matching_session_id(
        manager,
        pending.target_source_id.as_deref(),
        pending.target_label.as_deref(),
    )
    .or_else(|| {
        // 如果没匹配到特定 ID/名称，则优先找启动后新注册的会话
        for i in 0..count {
            if let Ok(s) = list.GetAt(i) {
                if let Ok(id_h) = s.SourceAppUserModelId() {
                    let id = id_h.to_string_lossy();
                    if !pending
                        .initial_session_ids
                        .iter()
                        .any(|old| old.eq_ignore_ascii_case(&id))
                    {
                        return Some(id);
                    }
                }
            }
        }
        None
    })
    .or_else(|| {
        // 如果启动前本来就没有任何会话，或者目标信息为空，兜底取当前会话
        if pending.initial_session_ids.is_empty()
            || (pending.target_source_id.is_none() && pending.target_label.is_none())
        {
            manager
                .GetCurrentSession()
                .ok()
                .and_then(|s| s.SourceAppUserModelId().ok())
                .map(|h| h.to_string_lossy())
        } else {
            None
        }
    });

    let Some(chosen_id) = target_id else {
        wctx.pending_play = Some(pending);
        return;
    };

    let Some(session) = session_by_id(manager, Some(&chosen_id)) else {
        wctx.pending_play = Some(pending);
        return;
    };

    let is_playing = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|p| p.PlaybackStatus().ok())
        .is_some_and(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);

    wctx.preferred_id = Some(chosen_id.clone());
    wctx.launch_status.clear();
    wctx.locked_missing_label = None;

    if is_playing {
        crate::log(&format!("[smtc] pending play active: id={chosen_id}"));
        return;
    }

    // 对冷启动新出现的会话先留 1.2s 给客户端恢复登录态与歌单，避免过早连发播放指令触发登录弹窗
    let is_newly_appeared = !pending
        .initial_session_ids
        .iter()
        .any(|old| old.eq_ignore_ascii_case(&chosen_id));
    if is_newly_appeared {
        let seen_at = *pending.first_seen_at.get_or_insert(now);
        if now.duration_since(seen_at) < Duration::from_millis(1200) {
            wctx.pending_play = Some(pending);
            return;
        }
    }

    let should_try = match pending.last_attempt {
        None => true,
        Some(prev) => now.duration_since(prev) >= Duration::from_millis(2500),
    };
    if should_try && pending.attempts < 3 {
        let mut played = false;
        if let Ok(op) = session.TryPlayAsync() {
            played = op.get().unwrap_or(false);
        }
        if !played {
            if let Ok(op) = session.TryTogglePlayPauseAsync() {
                played = op.get().unwrap_or(false);
            }
        }
        pending.attempts += 1;
        pending.last_attempt = Some(now);
        crate::log(&format!(
            "[smtc] pending play attempt={} id={} ok={}",
            pending.attempts, chosen_id, played
        ));
    }

    if pending.attempts < 3 {
        wctx.pending_play = Some(pending);
    } else {
        crate::log(&format!(
            "[smtc] pending play stopped after {} attempts: id={chosen_id}",
            pending.attempts
        ));
    }
}

fn request_manager() -> windows::core::Result<GlobalSystemMediaTransportControlsSessionManager> {
    let op = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?;
    op.get()
}

fn friendly_source_label(source_id: &str) -> String {
    let lower = source_id.to_ascii_lowercase();
    if lower.contains("qqmusic") {
        return "QQ音乐".to_string();
    }
    if lower.contains("cloudmusic") || lower.contains("netease") {
        return "网易云音乐".to_string();
    }
    if lower.contains("spotify") {
        return "Spotify".to_string();
    }
    if lower.contains("kugou") {
        return "酷狗音乐".to_string();
    }
    if lower.contains("kuwo") {
        return "酷我音乐".to_string();
    }
    if lower.contains("apple") && lower.contains("music") {
        return "Apple Music".to_string();
    }
    if lower.contains("msedge") {
        return "Edge 媒体".to_string();
    }
    if lower.contains("chrome") {
        return "Chrome 媒体".to_string();
    }
    let tail = source_id
        .rsplit(['\\', '/', '!'])
        .next()
        .unwrap_or(source_id)
        .trim_end_matches(".exe");
    if tail.is_empty() {
        "系统媒体".to_string()
    } else {
        tail.to_string()
    }
}

fn session_by_id(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    preferred_id: Option<&str>,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    let list = manager.GetSessions().ok()?;
    let count = list.Size().ok()?;
    if count == 0 {
        return None;
    }
    if let Some(target) = preferred_id {
        for i in 0..count {
            if let Ok(s) = list.GetAt(i) {
                if let Ok(id) = s.SourceAppUserModelId() {
                    if id.to_string_lossy() == target {
                        return Some(s);
                    }
                }
            }
        }
    }
    manager.GetCurrentSession().ok().or_else(|| list.GetAt(0).ok())
}

fn execute_command(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    preferred_id: Option<&str>,
    command: &str,
) {
    let Some(session) = session_by_id(manager, preferred_id) else {
        return;
    };
    match command {
        "play_pause" => {
            if let Ok(op) = session.TryTogglePlayPauseAsync() {
                let _ = op.get();
            }
        }
        "next" => {
            if let Ok(op) = session.TrySkipNextAsync() {
                let _ = op.get();
            }
        }
        "prev" => {
            if let Ok(op) = session.TrySkipPreviousAsync() {
                let _ = op.get();
            }
        }
        _ => {}
    }
}

fn apply_record_to_snapshot(out: &mut SmtcSnapshot, rec: &LastTrackRecord, cached: bool) {
    out.is_cached = cached && rec.has_display_data();
    out.source_id = rec.source_id.clone();
    out.source_label = rec.source_label.clone();
    out.source_app_path = rec.app_path.clone();
    out.title = rec.title.clone();
    out.artist = rec.artist.clone();
    out.album = rec.album.clone();
    out.cover_data_url = rec.cover_data_url.clone();
    out.position_sec = rec.position_sec;
    out.duration_sec = rec.duration_sec;
    out.is_playing = false;
}

fn collect_snapshot(
    manager: Option<&GlobalSystemMediaTransportControlsSessionManager>,
    wctx: &mut WorkerContext,
) -> SmtcSnapshot {
    let (volume, muted) = unsafe { read_system_volume() }.unwrap_or((50, false));
    let mut out = SmtcSnapshot {
        volume,
        muted,
        ..Default::default()
    };

    let Some(manager) = manager else {
        apply_record_to_snapshot(&mut out, &wctx.last_record, true);
        return out;
    };
    let Ok(list) = manager.GetSessions() else {
        apply_record_to_snapshot(&mut out, &wctx.last_record, true);
        return out;
    };
    let count = list.Size().unwrap_or(0);
    if count == 0 {
        // 刚才还在播时软件突然退出，确保最新进度落盘
        if wctx.was_playing {
            persist_worker_state(wctx);
            wctx.was_playing = false;
        }
        wctx.preferred_id = None;
        apply_record_to_snapshot(&mut out, &wctx.last_record, true);
        out.launch_status = wctx.launch_status.clone();
        return out;
    }

    let mut sessions = Vec::with_capacity(count as usize);
    let mut raw_sessions = Vec::with_capacity(count as usize);
    for i in 0..count {
        let Ok(s) = list.GetAt(i) else {
            continue;
        };
        let id = s
            .SourceAppUserModelId()
            .map(|h| h.to_string_lossy())
            .unwrap_or_else(|_| format!("session_{i}"));
        let label = friendly_source_label(&id);
        let is_playing = s
            .GetPlaybackInfo()
            .ok()
            .and_then(|p| p.PlaybackStatus().ok())
            .is_some_and(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);

        let (title, artist) = s
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| op.get().ok())
            .map(|props| {
                let t = props.Title().map(|h| h.to_string_lossy()).unwrap_or_default();
                let a = props.Artist().map(|h| h.to_string_lossy()).unwrap_or_default();
                (t, a)
            })
            .unwrap_or_default();

        sessions.push(SmtcSessionItem {
            id,
            label,
            title,
            artist,
            is_playing,
        });
        raw_sessions.push(s);
    }

    if sessions.is_empty() {
        apply_record_to_snapshot(&mut out, &wctx.last_record, true);
        return out;
    }

    let current_id = manager
        .GetCurrentSession()
        .ok()
        .and_then(|s| s.SourceAppUserModelId().ok())
        .map(|h| h.to_string_lossy());

    let chosen_idx = if let Some(ref pending) = wctx.pending_play {
        // 正在等待切换的新音源上线时，若目标尚未出现在活跃会话列表中，
        // 锁定展示目标音源上次记忆，绝不回弹到旧的 QQ音乐/其他会话！
        let want_key = source_bucket_key(
            pending.target_source_id.as_deref(),
            pending.target_label.as_deref().unwrap_or(""),
        );
        let found = sessions.iter().position(|s| {
            pending
                .target_source_id
                .as_deref()
                .is_some_and(|tid| s.id.eq_ignore_ascii_case(tid))
                || (!want_key.is_empty()
                    && source_bucket_key(Some(&s.id), &s.label) == want_key)
        });
        match found {
            Some(i) => i,
            None => {
                apply_record_to_snapshot(&mut out, &wctx.last_record, true);
                out.launch_status = wctx.launch_status.clone();
                out.sessions = sessions;
                return out;
            }
        }
    } else if let Some(ref missing_label) = wctx.locked_missing_label {
        // 超时后若该软件仍未上报 SMTC，保持停留并提示“未检测到 SMTC”；一旦它后来自己注册了就立刻接管！
        let want_key = source_bucket_key(None, missing_label);
        let found = sessions.iter().position(|s| {
            !want_key.is_empty() && source_bucket_key(Some(&s.id), &s.label) == want_key
        });
        match found {
            Some(i) => {
                wctx.locked_missing_label = None;
                wctx.launch_status.clear();
                i
            }
            None => {
                apply_record_to_snapshot(&mut out, &wctx.last_record, true);
                out.launch_status = "no_smtc".to_string();
                out.sessions = sessions;
                return out;
            }
        }
    } else {
        wctx.preferred_id
            .as_deref()
            .and_then(|pid| sessions.iter().position(|s| s.id == pid))
            .or_else(|| {
                current_id
                    .as_deref()
                    .and_then(|cid| sessions.iter().position(|s| s.id == cid))
            })
            .unwrap_or(0)
    };
    let chosen_session = &raw_sessions[chosen_idx];

    let item = &sessions[chosen_idx];
    out.has_active_session = true;
    out.active_session_id = Some(item.id.clone());
    out.source_id = Some(item.id.clone());
    out.source_label = item.label.clone();
    out.title = item.title.clone();
    out.artist = item.artist.clone();
    out.is_playing = item.is_playing;

    if let Ok(props_op) = chosen_session.TryGetMediaPropertiesAsync() {
        if let Ok(props) = props_op.get() {
            out.album = props
                .AlbumTitle()
                .map(|h| h.to_string_lossy())
                .unwrap_or_default();
            let cache_key = format!("{}|{}|{}", item.id, item.title, item.artist);
            out.cover_data_url = resolve_cover_cached(&cache_key, &props);
        }
    }

    if let Ok(pb) = chosen_session.GetPlaybackInfo() {
        out.shuffle = pb
            .IsShuffleActive()
            .ok()
            .and_then(|r| r.Value().ok())
            .unwrap_or(false);
        let repeat = pb
            .AutoRepeatMode()
            .ok()
            .and_then(|r| r.Value().ok())
            .unwrap_or(MediaPlaybackAutoRepeatMode::None);
        out.repeat_mode = match repeat {
            MediaPlaybackAutoRepeatMode::List => "list".to_string(),
            MediaPlaybackAutoRepeatMode::Track => "track".to_string(),
            _ => "none".to_string(),
        };
    }

    if let Ok(tl) = chosen_session.GetTimelineProperties() {
        let to_sec = |ts: windows::core::Result<TimeSpan>| -> u32 {
            ts.map(|d| (d.Duration / 10_000_000).max(0) as u32)
                .unwrap_or(0)
        };
        let pos = to_sec(tl.Position());
        let dur = to_sec(tl.EndTime());
        out.duration_sec = dur;
        out.position_sec = if dur > 0 { pos.min(dur) } else { pos };
    }

    let same_source = wctx
        .last_record
        .source_id
        .as_deref()
        .is_some_and(|sid| sid.eq_ignore_ascii_case(&item.id));
    if same_source {
        out.source_app_path = wctx.last_record.app_path.clone();
    }

    // 活跃会话有实质曲目信息时更新记忆；否则若曲目为空，保留上次记录避免闪烁清空
    let has_live_track = !out.title.is_empty() || out.duration_sec > 0;
    if has_live_track {
        wctx.last_record.source_id = Some(item.id.clone());
        wctx.last_record.source_label = item.label.clone();
        if !same_source && wctx.last_record.source_label != item.label {
            wctx.last_record.app_path = None;
        }
        wctx.last_record.title = out.title.clone();
        wctx.last_record.artist = out.artist.clone();
        wctx.last_record.album = out.album.clone();
        if out.cover_data_url.is_some() {
            wctx.last_record.cover_data_url = out.cover_data_url.clone();
        } else if record_track_key(&wctx.last_record) != format!("{}|{}|{}", item.id, out.title, out.artist) {
            wctx.last_record.cover_data_url = None;
        }
        wctx.last_record.position_sec = out.position_sec;
        wctx.last_record.duration_sec = out.duration_sec;

        let new_key = record_track_key(&wctx.last_record);
        let key_changed = new_key != wctx.last_saved_key;
        let stopped_playing = wctx.was_playing && !out.is_playing;
        let pos_delta = out.position_sec.abs_diff(wctx.last_saved_pos);
        let elapsed_ok = wctx
            .last_saved_at
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(5));
        if key_changed || stopped_playing || (pos_delta >= 5 && elapsed_ok) {
            persist_worker_state(wctx);
        }
        wctx.was_playing = out.is_playing;
        out.is_cached = false;
    } else if wctx.last_record.has_display_data() {
        out.title = wctx.last_record.title.clone();
        out.artist = wctx.last_record.artist.clone();
        out.album = wctx.last_record.album.clone();
        out.cover_data_url = wctx.last_record.cover_data_url.clone();
        out.position_sec = wctx.last_record.position_sec;
        out.duration_sec = wctx.last_record.duration_sec;
        out.is_cached = true;
    }

    out.sessions = sessions;
    out
}

fn record_track_key(rec: &LastTrackRecord) -> String {
    format!(
        "{}|{}|{}",
        rec.source_id.as_deref().unwrap_or(""),
        rec.title,
        rec.artist
    )
}

fn last_record_path() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    Some(PathBuf::from(local).join("Kite").join("music_last.json"))
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str(r#"\""#),
            '\\' => out.push_str(r#"\\"#),
            '\n' => out.push_str(r#"\n"#),
            '\r' => out.push_str(r#"\r"#),
            '\t' => out.push_str(r#"\t"#),
            c if (c as u32) < 0x20 => out.push_str(&format!(r#"\u{:04x}"#, c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn parse_record_obj(obj: &[(String, crate::topbar_webview::JsonVal)]) -> LastTrackRecord {
    let get_str = |k: &str| -> Option<String> {
        match crate::topbar_webview::obj_get(obj, k) {
            Some(crate::topbar_webview::JsonVal::Str(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        }
    };
    let get_u32 = |k: &str| -> u32 {
        match crate::topbar_webview::obj_get(obj, k) {
            Some(crate::topbar_webview::JsonVal::Num(n)) => (*n).max(0.0).round() as u32,
            _ => 0,
        }
    };
    let pos = get_u32("positionSec");
    let dur = get_u32("durationSec");
    LastTrackRecord {
        source_id: get_str("sourceId"),
        source_label: get_str("sourceLabel").unwrap_or_default(),
        app_path: get_str("appPath"),
        title: get_str("title").unwrap_or_default(),
        artist: get_str("artist").unwrap_or_default(),
        album: get_str("album").unwrap_or_default(),
        cover_data_url: get_str("coverUrl"),
        position_sec: if dur > 0 { pos.min(dur) } else { pos },
        duration_sec: dur,
    }
}

#[cfg(test)]
fn parse_last_record(raw: &str) -> Option<LastTrackRecord> {
    let crate::topbar_webview::JsonVal::Obj(obj) = crate::topbar_webview::parse_json(raw)? else {
        return None;
    };
    Some(parse_record_obj(&obj))
}

fn parse_persisted_state(raw: &str) -> (LastTrackRecord, Vec<LastTrackRecord>) {
    let Some(crate::topbar_webview::JsonVal::Obj(obj)) = crate::topbar_webview::parse_json(raw)
    else {
        return (LastTrackRecord::default(), Vec::new());
    };
    let current = parse_record_obj(&obj);
    let mut history = Vec::new();
    if let Some(crate::topbar_webview::JsonVal::Arr(arr)) =
        crate::topbar_webview::obj_get(&obj, "history")
    {
        for item in arr {
            if let crate::topbar_webview::JsonVal::Obj(hobj) = item {
                let rec = parse_record_obj(hobj);
                if rec.has_display_data() {
                    upsert_history(&mut history, &rec);
                }
            }
        }
    }
    if current.has_display_data() {
        upsert_history(&mut history, &current);
    }
    (current, history)
}

fn serialize_last_record(rec: &LastTrackRecord) -> String {
    let source_id_json = match &rec.source_id {
        Some(s) => json_escape(s),
        None => "null".to_string(),
    };
    let app_path_json = match &rec.app_path {
        Some(s) => json_escape(s),
        None => "null".to_string(),
    };
    let cover_json = match &rec.cover_data_url {
        Some(s) => json_escape(s),
        None => "null".to_string(),
    };
    format!(
        r#"{{"sourceId":{},"sourceLabel":{},"appPath":{},"title":{},"artist":{},"album":{},"coverUrl":{},"positionSec":{},"durationSec":{}}}"#,
        source_id_json,
        json_escape(&rec.source_label),
        app_path_json,
        json_escape(&rec.title),
        json_escape(&rec.artist),
        json_escape(&rec.album),
        cover_json,
        rec.position_sec,
        rec.duration_sec
    )
}

fn serialize_persisted_state(current: &LastTrackRecord, history: &[LastTrackRecord]) -> String {
    let base = serialize_last_record(current);
    let mut out = String::from(&base[..base.len() - 1]);
    out.push_str(r#","history":["#);
    for (idx, item) in history.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&serialize_last_record(item));
    }
    out.push_str("]}");
    out
}

fn load_persisted_state() -> (LastTrackRecord, Vec<LastTrackRecord>) {
    let Some(path) = last_record_path() else {
        return (LastTrackRecord::default(), Vec::new());
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return (LastTrackRecord::default(), Vec::new());
    };
    parse_persisted_state(&raw)
}

fn save_persisted_state(current: &LastTrackRecord, history: &[LastTrackRecord]) {
    let Some(path) = last_record_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = serialize_persisted_state(current, history);
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

fn resolve_cover_cached(
    cache_key: &str,
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<String> {
    if let Ok(guard) = cover_cache_lock().lock() {
        if guard.key == cache_key {
            return guard.data_url.clone();
        }
    }
    let data_url = extract_thumbnail_data_url(props);
    if let Ok(mut guard) = cover_cache_lock().lock() {
        guard.key = cache_key.to_string();
        guard.data_url = data_url.clone();
    }
    data_url
}

fn extract_thumbnail_data_url(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<String> {
    let thumb_ref = props.Thumbnail().ok()?;
    let stream: IRandomAccessStreamWithContentType = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 512 * 1024 {
        return None;
    }
    let len = size as u32;
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(len).ok()?.get().ok()?;
    if loaded == 0 {
        return None;
    }
    let mut buf = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut buf).ok()?;
    let ext = detect_image_ext(&buf);
    if let Ok(dir) = crate::apps::icon_cache_dir() {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in &buf {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
        }
        let file_name = format!("cover_{hash:016x}.{ext}");
        let file_path = PathBuf::from(&dir).join(&file_name);
        if !file_path.is_file() {
            let _ = std::fs::write(&file_path, &buf);
            // 清理多余旧封面缓存（保留最新 8 张），防止磁盘堆积
            if let Ok(entries) = std::fs::read_dir(&dir) {
                let mut covers: Vec<(std::time::SystemTime, PathBuf)> = entries
                    .flatten()
                    .filter_map(|e| {
                        let name = e.file_name().to_string_lossy().into_owned();
                        if !name.starts_with("cover_") {
                            return None;
                        }
                        let mtime = e
                            .metadata()
                            .ok()
                            .and_then(|m| m.modified().ok())
                            .unwrap_or(std::time::UNIX_EPOCH);
                        Some((mtime, e.path()))
                    })
                    .collect();
                if covers.len() > 8 {
                    covers.sort_by(|a, b| b.0.cmp(&a.0));
                    for (_, old) in covers.into_iter().skip(8) {
                        let _ = std::fs::remove_file(old);
                    }
                }
            }
        }
        return Some(format!(
            "https://{}/{}",
            crate::apps::ICON_VIRTUAL_HOST,
            file_name
        ));
    }
    let mime = detect_image_mime(&buf);
    let b64 = base64_encode(&buf);
    Some(format!("data:{mime};base64,{b64}"))
}

fn detect_image_ext(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        "png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "jpg"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        "png"
    }
}

fn detect_image_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/png"
    }
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

unsafe fn get_endpoint_volume() -> windows::core::Result<IAudioEndpointVolume> {
    let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
    device.Activate(CLSCTX_ALL, None)
}

unsafe fn read_system_volume() -> windows::core::Result<(u8, bool)> {
    let ep = get_endpoint_volume()?;
    let scalar = ep.GetMasterVolumeLevelScalar()?;
    let muted = ep.GetMute()?.as_bool();
    let pct = (scalar * 100.0).round().clamp(0.0, 100.0) as u8;
    Ok((pct, muted))
}

unsafe fn write_system_volume(volume: u8) -> windows::core::Result<()> {
    let ep = get_endpoint_volume()?;
    let scalar = (volume.min(100) as f32) / 100.0;
    ep.SetMasterVolumeLevelScalar(scalar, std::ptr::null())
}

unsafe fn toggle_system_mute() -> windows::core::Result<()> {
    let ep = get_endpoint_volume()?;
    let cur = ep.GetMute()?.as_bool();
    ep.SetMute(!cur, std::ptr::null())
}

#[cfg(test)]
mod tests {
    use super::{
        apply_record_to_snapshot, find_history, friendly_source_label, parse_last_record,
        parse_persisted_state, serialize_last_record, serialize_persisted_state,
        source_bucket_key, upsert_history, LastTrackRecord, SmtcSnapshot,
    };

    #[test]
    fn formats_friendly_smtc_source_labels() {
        assert_eq!(friendly_source_label("QQMusic.exe"), "QQ音乐");
        assert_eq!(friendly_source_label("cloudmusic.exe"), "网易云音乐");
        assert_eq!(friendly_source_label("Spotify.exe"), "Spotify");
        assert_eq!(friendly_source_label("msedge.exe"), "Edge 媒体");
        assert_eq!(friendly_source_label(""), "系统媒体");
    }

    #[test]
    fn roundtrips_last_record_and_applies_cached_snapshot() {
        let rec = LastTrackRecord {
            source_id: Some("QQMusic.exe".to_string()),
            source_label: "QQ音乐".to_string(),
            app_path: Some(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\QQ音乐.lnk".to_string()),
            title: "夜曲".to_string(),
            artist: "周杰伦".to_string(),
            album: "十一月的萧邦".to_string(),
            cover_data_url: Some("data:image/png;base64,AAAA".to_string()),
            position_sec: 95,
            duration_sec: 226,
        };
        let json = serialize_last_record(&rec);
        let parsed = parse_last_record(&json).expect("should parse serialized last record");
        assert_eq!(parsed, rec);

        let mut snap = SmtcSnapshot::default();
        apply_record_to_snapshot(&mut snap, &parsed, true);
        assert!(snap.is_cached);
        assert!(!snap.has_active_session);
        assert!(!snap.is_playing);
        assert_eq!(snap.title, "夜曲");
        assert_eq!(snap.position_sec, 95);
        assert_eq!(snap.duration_sec, 226);
        assert_eq!(snap.source_label, "QQ音乐");
    }

    #[test]
    fn persists_and_restores_per_source_history() {
        assert_eq!(
            source_bucket_key(Some("Tencent.QQMusic"), "QQ音乐"),
            source_bucket_key(None, "QQ音乐")
        );
        assert_eq!(
            source_bucket_key(Some("cloudmusic.exe"), "网易云音乐"),
            source_bucket_key(None, "网易云音乐 cloudmusic")
        );

        let qq = LastTrackRecord {
            source_id: Some("Tencent.QQMusic".to_string()),
            source_label: "QQ音乐".to_string(),
            app_path: Some(r"C:\QQMusic.lnk".to_string()),
            title: "爱与痛的边缘".to_string(),
            artist: "王菲".to_string(),
            album: String::new(),
            cover_data_url: None,
            position_sec: 42,
            duration_sec: 240,
        };
        let ne = LastTrackRecord {
            source_id: Some("cloudmusic.exe".to_string()),
            source_label: "网易云音乐".to_string(),
            app_path: Some(r"C:\cloudmusic.lnk".to_string()),
            title: "富士山下".to_string(),
            artist: "陈奕迅".to_string(),
            album: String::new(),
            cover_data_url: None,
            position_sec: 88,
            duration_sec: 259,
        };
        let mut hist = Vec::new();
        upsert_history(&mut hist, &qq);
        upsert_history(&mut hist, &ne);
        let json = serialize_persisted_state(&qq, &hist);
        let (cur, loaded_hist) = parse_persisted_state(&json);
        assert_eq!(cur.title, "爱与痛的边缘");
        let got_ne = find_history(&loaded_hist, None, "网易云音乐 cloudmusic")
            .expect("should match NetEase history");
        assert_eq!(got_ne.title, "富士山下");
        assert_eq!(got_ne.position_sec, 88);
    }
}
