use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::menu::MenuItem;
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::mpsc::UnboundedSender;

use crate::app_state::{AppState, WidgetState};
use crate::storage;

const STARTUP_DELAY: Duration = Duration::from_secs(5);
const PERIODIC_CHECK_INTERVAL: Duration = Duration::from_secs(2 * 60 * 60);
const SCHEDULER_TICK: Duration = Duration::from_secs(60);
const TRIGGER_COOLDOWN: Duration = Duration::from_secs(20 * 60);
const WAKE_GAP_THRESHOLD: Duration = Duration::from_secs(5 * 60);
const ERROR_BACKOFF_SECS: &[u64] = &[60, 5 * 60, 15 * 60, 30 * 60];
const STATUS_EVENT: &str = "updater:status";
const MAIN_TRAY_ID: &str = "main-tray";
const UPDATER_STATE_FILE: &str = "updater-state.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckReason {
    Startup,
    Periodic,
    ErrorRetry,
    TrayOpen,
    Resume,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdatePhase {
    Disabled,
    Idle,
    Checking,
    Current,
    Available,
    Downloading,
    Downloaded,
    Installing,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub phase: UpdatePhase,
    pub current_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub busy: bool,
}

#[derive(Debug, Clone)]
struct ScheduleState {
    startup_done: bool,
    last_attempt_at: Option<Instant>,
    last_success_at: Option<Instant>,
    error_streak: u32,
    last_tick_wall: SystemTime,
}

impl Default for ScheduleState {
    fn default() -> Self {
        Self {
            startup_done: false,
            last_attempt_at: None,
            last_success_at: None,
            error_streak: 0,
            last_tick_wall: SystemTime::now(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct UpdaterPersistedState {
    last_notified_version: Option<String>,
    last_seen_version: Option<String>,
    open_after_update_version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Launch {
    Fresh,
    Same,
    Upgraded,
    Downgraded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsNew {
    pub version: String,
}

struct UpdaterInner {
    status: UpdateStatus,
    pending_update: Option<Update>,
    downloaded_bytes: Option<Vec<u8>>,
    schedule: ScheduleState,
    trigger_tx: Option<UnboundedSender<CheckReason>>,
    tray_update_item: Option<MenuItem<Wry>>,
    persisted: UpdaterPersistedState,
    whats_new: Option<String>,
    state_path: PathBuf,
    pending_notify: Option<String>,
    last_tray_key: Option<(UpdatePhase, Option<String>, Option<u32>)>,
}

pub struct UpdaterManager {
    inner: Mutex<UpdaterInner>,
    /// Guards check/download/install so only one updater transition runs at a time.
    op_lock: tokio::sync::Mutex<()>,
}

impl UpdaterManager {
    pub fn new(current_version: String, onboarding_completed: bool) -> Self {
        Self::new_with_path(current_version, onboarding_completed, updater_state_path())
    }

    fn new_with_path(
        current_version: String,
        onboarding_completed: bool,
        state_path: PathBuf,
    ) -> Self {
        let mut persisted = load_state_from(&state_path);
        let mut whats_new = None;
        match classify_launch(
            persisted.last_seen_version.as_deref(),
            &current_version,
            onboarding_completed,
        ) {
            Launch::Fresh | Launch::Downgraded => {
                persisted.last_seen_version = Some(current_version.clone());
                if let Err(err) = persist_state_to(&state_path, &persisted) {
                    eprintln!("[updater] persist updater-state failed: {err}");
                }
            }
            Launch::Upgraded => {
                whats_new = Some(current_version.clone());
            }
            Launch::Same => {}
        }
        Self {
            inner: Mutex::new(UpdaterInner {
                status: UpdateStatus {
                    phase: UpdatePhase::Idle,
                    current_version,
                    version: None,
                    release_notes: None,
                    percent: None,
                    error: None,
                    busy: false,
                },
                pending_update: None,
                downloaded_bytes: None,
                schedule: ScheduleState::default(),
                trigger_tx: None,
                tray_update_item: None,
                persisted,
                whats_new,
                state_path,
                pending_notify: None,
                last_tray_key: None,
            }),
            op_lock: tokio::sync::Mutex::new(()),
        }
    }

    pub fn whats_new(&self) -> Option<WhatsNew> {
        self.inner
            .lock()
            .whats_new
            .as_ref()
            .map(|v| WhatsNew { version: v.clone() })
    }

    pub fn ack_whats_new(&self, version: &str) {
        let mut inner = self.inner.lock();
        if inner.whats_new.as_deref() != Some(version) {
            return;
        }
        inner.whats_new = None;
        inner.persisted.last_seen_version = Some(version.to_string());
        if let Err(err) = persist_state_to(&inner.state_path, &inner.persisted) {
            eprintln!("[updater] ack_whats_new persist failed: {err}");
        }
    }

    pub fn take_open_after_update(&self, current: &str) -> bool {
        let mut inner = self.inner.lock();
        let Some(marker) = inner.persisted.open_after_update_version.take() else {
            return false;
        };
        if let Err(err) = persist_state_to(&inner.state_path, &inner.persisted) {
            eprintln!("[updater] clear open_after_update_version failed: {err}");
        }
        marker == current
    }

    pub fn set_tray_update_item(&self, item: MenuItem<Wry>) {
        self.inner.lock().tray_update_item = Some(item);
    }

    pub fn trigger(&self, reason: CheckReason) {
        if let Some(tx) = self.inner.lock().trigger_tx.clone() {
            let _ = tx.send(reason);
        }
    }

    pub fn status(&self, app: &AppHandle) -> UpdateStatus {
        let mut s = self.inner.lock().status.clone();
        s.busy = is_app_busy(app);
        s
    }

    fn set_and_emit(&self, app: &AppHandle, mut next: UpdateStatus) -> UpdateStatus {
        next.busy = is_app_busy(app);
        self.inner.lock().status = next.clone();
        let _ = app.emit(STATUS_EVENT, &next);
        self.sync_tray(app, &next);
        next
    }

    fn sync_tray(&self, app: &AppHandle, status: &UpdateStatus) {
        let pct_bucket = if status.phase == UpdatePhase::Downloading {
            Some(((status.percent.unwrap_or(0.0) / 10.0).floor() * 10.0).clamp(0.0, 100.0) as u32)
        } else {
            None
        };
        let key = (status.phase, status.version.clone(), pct_bucket);
        let item = {
            let mut inner = self.inner.lock();
            if inner.last_tray_key.as_ref() == Some(&key) {
                return;
            }
            inner.last_tray_key = Some(key);
            inner.tray_update_item.clone()
        };

        let (tooltip, menu_label) = tray_labels(status);
        if let Some(tray) = app.tray_by_id(MAIN_TRAY_ID) {
            let _ = tray.set_tooltip(Some(&tooltip));
        }
        if let Some(menu_item) = item {
            let _ = menu_item.set_text(&menu_label);
        }
    }

    fn maybe_notify_available(&self, app: &AppHandle, version: &str) {
        let should_send = {
            let mut inner = self.inner.lock();
            if inner.persisted.last_notified_version.as_deref() == Some(version) {
                inner.pending_notify = None;
                return;
            }
            if is_app_busy(app) {
                inner.pending_notify = Some(version.to_string());
                return;
            }
            true
        };
        if should_send {
            self.send_and_record_notification(app, version);
        }
    }

    pub fn flush_pending_notification(&self, app: &AppHandle) {
        let version = {
            let mut inner = self.inner.lock();
            if inner.status.phase != UpdatePhase::Available {
                inner.pending_notify = None;
                return;
            }
            let Some(v) = inner.pending_notify.clone() else {
                return;
            };
            if inner.persisted.last_notified_version.as_deref() == Some(v.as_str()) {
                inner.pending_notify = None;
                return;
            }
            if is_app_busy(app) {
                return;
            }
            v
        };
        self.send_and_record_notification(app, &version);
    }

    fn send_and_record_notification(&self, app: &AppHandle, version: &str) {
        match show_update_notification(app, version) {
            Ok(()) => {
                let mut inner = self.inner.lock();
                inner.persisted.last_notified_version = Some(version.to_string());
                inner.pending_notify = None;
                if let Err(err) = persist_state_to(&inner.state_path, &inner.persisted) {
                    eprintln!("[updater] save last_notified_version failed: {err}");
                }
            }
            Err(_) => {
                self.inner.lock().pending_notify = Some(version.to_string());
            }
        }
    }

    pub fn start_background_checks(app: AppHandle) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<CheckReason>();
        app.state::<UpdaterManager>().inner.lock().trigger_tx = Some(tx);

        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(STARTUP_DELAY).await;
            run_if_due(&app, CheckReason::Startup).await;

            let mut tick = tokio::time::interval(SCHEDULER_TICK);
            tick.tick().await;
            loop {
                tokio::select! {
                    _ = tick.tick() => {
                        if woke_from_sleep(&app) {
                            run_if_due(&app, CheckReason::Resume).await;
                        }
                        run_if_due(&app, CheckReason::ErrorRetry).await;
                        run_if_due(&app, CheckReason::Periodic).await;
                        app.state::<UpdaterManager>().flush_pending_notification(&app);
                    }
                    Some(reason) = rx.recv() => {
                        run_if_due(&app, reason).await;
                    }
                }
            }
        });
    }

    pub async fn check_for_updates(&self, app: &AppHandle) -> UpdateStatus {
        let Ok(_guard) = self.op_lock.try_lock() else {
            return self.status(app);
        };
        let current_version = {
            let mut inner = self.inner.lock();
            if matches!(
                inner.status.phase,
                UpdatePhase::Checking
                    | UpdatePhase::Downloading
                    | UpdatePhase::Downloaded
                    | UpdatePhase::Installing
                    | UpdatePhase::Disabled
            ) {
                let mut s = inner.status.clone();
                s.busy = is_app_busy(app);
                return s;
            }
            inner.schedule.startup_done = true;
            inner.schedule.last_attempt_at = Some(Instant::now());
            inner.status.current_version.clone()
        };

        self.set_and_emit(
            app,
            UpdateStatus {
                phase: UpdatePhase::Checking,
                current_version: current_version.clone(),
                version: None,
                release_notes: None,
                percent: None,
                error: None,
                busy: false,
            },
        );

        let updater = match app.updater() {
            Ok(u) => u,
            Err(err) => {
                {
                    let mut inner = self.inner.lock();
                    inner.schedule.error_streak = inner.schedule.error_streak.saturating_add(1);
                }
                return self.set_and_emit(
                    app,
                    UpdateStatus {
                        phase: UpdatePhase::Error,
                        current_version,
                        version: None,
                        release_notes: None,
                        percent: None,
                        error: Some(format_updater_error(&err.to_string())),
                        busy: false,
                    },
                );
            }
        };

        match updater.check().await {
            Ok(Some(update)) => {
                let version = update.version.clone();
                let release_notes = update
                    .body
                    .clone()
                    .filter(|body| !body.trim().is_empty());
                {
                    let mut inner = self.inner.lock();
                    inner.pending_update = Some(update);
                    inner.downloaded_bytes = None;
                    inner.schedule.last_success_at = Some(Instant::now());
                    inner.schedule.error_streak = 0;
                }
                let next = self.set_and_emit(
                    app,
                    UpdateStatus {
                        phase: UpdatePhase::Available,
                        current_version,
                        version: Some(version.clone()),
                        release_notes,
                        percent: None,
                        error: None,
                        busy: false,
                    },
                );
                self.maybe_notify_available(app, &version);
                next
            }
            Ok(None) => {
                {
                    let mut inner = self.inner.lock();
                    inner.pending_update = None;
                    inner.downloaded_bytes = None;
                    inner.pending_notify = None;
                    inner.schedule.last_success_at = Some(Instant::now());
                    inner.schedule.error_streak = 0;
                }
                self.set_and_emit(
                    app,
                    UpdateStatus {
                        phase: UpdatePhase::Current,
                        current_version,
                        version: None,
                        release_notes: None,
                        percent: None,
                        error: None,
                        busy: false,
                    },
                )
            }
            Err(err) => {
                {
                    let mut inner = self.inner.lock();
                    inner.schedule.error_streak = inner.schedule.error_streak.saturating_add(1);
                }
                self.set_and_emit(
                    app,
                    UpdateStatus {
                        phase: UpdatePhase::Error,
                        current_version,
                        version: None,
                        release_notes: None,
                        percent: None,
                        error: Some(format_updater_error(&err.to_string())),
                        busy: false,
                    },
                )
            }
        }
    }

    // These release `inner` on return. Never call `status()` while holding it:
    // parking_lot mutexes are not reentrant.
    fn pending_download(&self) -> Option<(Update, UpdateStatus)> {
        let inner = self.inner.lock();
        Some((inner.pending_update.clone()?, inner.status.clone()))
    }

    fn pending_install(&self) -> Option<(Update, Vec<u8>, UpdateStatus)> {
        let inner = self.inner.lock();
        Some((
            inner.pending_update.clone()?,
            inner.downloaded_bytes.clone()?,
            inner.status.clone(),
        ))
    }

    pub async fn download_update(&self, app: &AppHandle) -> UpdateStatus {
        let Ok(_guard) = self.op_lock.try_lock() else {
            return self.status(app);
        };
        let Some((update, current)) = self.pending_download() else {
            return self.status(app);
        };
        let UpdateStatus {
            current_version,
            version,
            release_notes,
            ..
        } = current;

        self.set_and_emit(
            app,
            UpdateStatus {
                phase: UpdatePhase::Downloading,
                current_version: current_version.clone(),
                version: version.clone(),
                release_notes: release_notes.clone(),
                percent: Some(0.0),
                error: None,
                busy: false,
            },
        );

        let downloaded = Arc::new(Mutex::new(0u64));
        let last_pct = Arc::new(Mutex::new(0i32));
        let app_for_progress = app.clone();
        let current_for_progress = current_version.clone();
        let version_for_progress = version.clone();
        let notes_for_progress = release_notes.clone();

        let result = update
            .download(
                move |chunk_len, content_len| {
                    let mut total = downloaded.lock();
                    *total = total.saturating_add(chunk_len as u64);
                    let pct = compute_percent(*total, content_len);
                    let bucket = pct.round() as i32;
                    let mut prev = last_pct.lock();
                    if bucket > *prev {
                        *prev = bucket;
                        let next = UpdateStatus {
                            phase: UpdatePhase::Downloading,
                            current_version: current_for_progress.clone(),
                            version: version_for_progress.clone(),
                            release_notes: notes_for_progress.clone(),
                            percent: Some(pct),
                            error: None,
                            busy: is_app_busy(&app_for_progress),
                        };
                        let manager = app_for_progress.state::<UpdaterManager>();
                        manager.inner.lock().status = next.clone();
                        let _ = app_for_progress.emit(STATUS_EVENT, &next);
                        manager.sync_tray(&app_for_progress, &next);
                    }
                },
                || {},
            )
            .await;

        match result {
            Ok(bytes) => {
                self.inner.lock().downloaded_bytes = Some(bytes);
                self.set_and_emit(
                    app,
                    UpdateStatus {
                        phase: UpdatePhase::Downloaded,
                        current_version,
                        version,
                        release_notes,
                        percent: Some(100.0),
                        error: None,
                        busy: false,
                    },
                )
            }
            Err(err) => self.set_and_emit(
                app,
                UpdateStatus {
                    phase: UpdatePhase::Error,
                    current_version,
                    version,
                    release_notes,
                    percent: None,
                    error: Some(format_updater_error(&err.to_string())),
                    busy: false,
                },
            ),
        }
    }

    pub async fn install_update(&self, app: &AppHandle) -> UpdateStatus {
        let Ok(_guard) = self.op_lock.try_lock() else {
            return self.status(app);
        };
        if is_app_busy(app) {
            return self.status(app);
        }

        let Some((update, bytes, current)) = self.pending_install() else {
            return self.status(app);
        };
        let UpdateStatus {
            current_version,
            version,
            release_notes,
            ..
        } = current;

        let installing = self.set_and_emit(
            app,
            UpdateStatus {
                phase: UpdatePhase::Installing,
                current_version: current_version.clone(),
                version: version.clone(),
                release_notes: release_notes.clone(),
                percent: Some(100.0),
                error: None,
                busy: false,
            },
        );

        if let Some(target_version) = version.as_ref() {
            let mut inner = self.inner.lock();
            inner.persisted.open_after_update_version = Some(target_version.clone());
            if let Err(err) = persist_state_to(&inner.state_path, &inner.persisted) {
                eprintln!("[updater] persist open_after_update_version failed: {err}");
            }
        }

        match update.install(&bytes) {
            Ok(()) => installing,
            Err(err) => self.set_and_emit(
                app,
                UpdateStatus {
                    phase: UpdatePhase::Error,
                    current_version,
                    version,
                    release_notes,
                    percent: None,
                    error: Some(format_updater_error(&err.to_string())),
                    busy: false,
                },
            ),
        }
    }
}

async fn run_if_due(app: &AppHandle, reason: CheckReason) {
    let manager = app.state::<UpdaterManager>();
    let due = {
        let inner = manager.inner.lock();
        should_check(
            &inner.schedule,
            inner.status.phase,
            inner.status.version.is_some(),
            reason,
            Instant::now(),
        )
    };
    if due {
        let _ = manager.check_for_updates(app).await;
    }
}

fn woke_from_sleep(app: &AppHandle) -> bool {
    let now_wall = SystemTime::now();
    let manager = app.state::<UpdaterManager>();
    let mut inner = manager.inner.lock();
    let prev = inner.schedule.last_tick_wall;
    inner.schedule.last_tick_wall = now_wall;
    is_wake_gap(prev, now_wall)
}

fn error_backoff(streak: u32) -> Duration {
    let idx = (streak.saturating_sub(1) as usize).min(ERROR_BACKOFF_SECS.len() - 1);
    Duration::from_secs(ERROR_BACKOFF_SECS[idx])
}

fn should_check(
    s: &ScheduleState,
    phase: UpdatePhase,
    has_target_version: bool,
    reason: CheckReason,
    now: Instant,
) -> bool {
    if matches!(
        phase,
        UpdatePhase::Checking
            | UpdatePhase::Downloading
            | UpdatePhase::Downloaded
            | UpdatePhase::Installing
            | UpdatePhase::Disabled
    ) {
        return false;
    }

    match reason {
        CheckReason::Manual => true,
        CheckReason::Startup => phase == UpdatePhase::Idle && !s.startup_done,
        CheckReason::Periodic => {
            matches!(phase, UpdatePhase::Idle | UpdatePhase::Current)
                && s.last_success_at
                    .is_none_or(|t| now.saturating_duration_since(t) >= PERIODIC_CHECK_INTERVAL)
        }
        CheckReason::ErrorRetry => {
            phase == UpdatePhase::Error
                && !has_target_version
                && s.last_attempt_at
                    .is_none_or(|t| now.saturating_duration_since(t) >= error_backoff(s.error_streak))
        }
        CheckReason::TrayOpen | CheckReason::Resume => {
            matches!(phase, UpdatePhase::Idle | UpdatePhase::Current | UpdatePhase::Error)
                && s.last_attempt_at
                    .is_none_or(|t| now.saturating_duration_since(t) >= TRIGGER_COOLDOWN)
        }
    }
}

fn is_wake_gap(prev_wall: SystemTime, now_wall: SystemTime) -> bool {
    now_wall
        .duration_since(prev_wall)
        .is_ok_and(|d| d > SCHEDULER_TICK + WAKE_GAP_THRESHOLD)
}

fn tray_labels(status: &UpdateStatus) -> (String, String) {
    let v = status.version.as_deref().unwrap_or("");
    match status.phase {
        UpdatePhase::Available => (
            format!("OpenPood · มีอัปเดต v{v}"),
            format!("● อัปเดตเป็น v{v}"),
        ),
        UpdatePhase::Error if status.version.is_some() => (
            format!("OpenPood · มีอัปเดต v{v}"),
            format!("● อัปเดตเป็น v{v}"),
        ),
        UpdatePhase::Downloading => {
            let pct =
                ((status.percent.unwrap_or(0.0) / 10.0).floor() * 10.0).clamp(0.0, 100.0) as u32;
            (
                format!("OpenPood · กำลังดาวน์โหลด v{v} ({pct}%)"),
                format!("กำลังดาวน์โหลด v{v}…"),
            )
        }
        UpdatePhase::Downloaded => (
            format!("OpenPood · พร้อมติดตั้ง v{v}"),
            format!("● ติดตั้ง v{v} และเปิดใหม่"),
        ),
        _ => ("OpenPood".into(), "อัปเดตเวอร์ชัน".into()),
    }
}

fn show_update_notification(app: &AppHandle, version: &str) -> Result<(), String> {
    app.notification()
        .builder()
        .title("มี OpenPood เวอร์ชันใหม่")
        .body(format!(
            "เวอร์ชัน {version} พร้อมแล้ว คลิกไอคอน Tray เพื่อเปิดหน้าอัปเดต"
        ))
        .show()
        .map_err(|e| e.to_string())
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix('v').or_else(|| trimmed.strip_prefix('V')).unwrap_or(trimmed);
    let mut parts = stripped.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn classify_launch(
    last_seen: Option<&str>,
    current: &str,
    onboarding_completed: bool,
) -> Launch {
    if !onboarding_completed {
        return Launch::Fresh;
    }
    let Some(prev) = last_seen else {
        return Launch::Upgraded;
    };
    if prev == current {
        return Launch::Same;
    }
    match (parse_semver(prev), parse_semver(current)) {
        (Some(p), Some(c)) => match c.cmp(&p) {
            std::cmp::Ordering::Equal => Launch::Same,
            std::cmp::Ordering::Greater => Launch::Upgraded,
            std::cmp::Ordering::Less => Launch::Downgraded,
        },
        _ => Launch::Upgraded,
    }
}

fn updater_state_path() -> PathBuf {
    storage::store_directory().join(UPDATER_STATE_FILE)
}

fn load_state_from(path: &Path) -> UpdaterPersistedState {
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return UpdaterPersistedState::default();
        }
        Err(err) => {
            eprintln!("[updater] read updater-state failed: {err}");
            return UpdaterPersistedState::default();
        }
    };
    match serde_json::from_str::<UpdaterPersistedState>(&raw) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("[updater] parse updater-state failed: {err}");
            UpdaterPersistedState::default()
        }
    }
}

fn persist_state_to(path: &Path, state: &UpdaterPersistedState) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    storage::write_atomic(path, json.as_bytes()).map_err(|e| e.to_string())
}

fn is_app_busy(app: &AppHandle) -> bool {
    let Some(state) = app.try_state::<AppState>() else {
        return false;
    };
    let recording = *state.recording_state.lock();
    state.runs.is_busy() || !matches!(recording, WidgetState::Idle | WidgetState::Skipped)
}

fn compute_percent(downloaded: u64, total: Option<u64>) -> f64 {
    match total {
        Some(len) if len > 0 => ((downloaded as f64 / len as f64) * 100.0).clamp(0.0, 100.0),
        _ => 0.0,
    }
}

fn format_updater_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("pubkey") || lower.contains("public key") || lower.contains("empty") && lower.contains("key") {
        return "ยังไม่ได้ตั้งค่ากุญแจตรวจสอบลายเซ็นอัปเดต (pubkey)".into();
    }
    if lower.contains("signature") {
        return "ตรวจสอบลายเซ็นไฟล์อัปเดตไม่ผ่าน".into();
    }
    if lower.contains("404") || lower.contains("not found") {
        return "ยังไม่พบไฟล์อัปเดต (latest.json) บน GitHub Releases".into();
    }
    if lower.contains("dns") || lower.contains("timed out") || lower.contains("connect") || lower.contains("network") {
        return "เชื่อมต่อเซิร์ฟเวอร์อัปเดตไม่ได้ กรุณาตรวจสอบอินเทอร์เน็ตแล้วลองใหม่".into();
    }
    format!("เช็กหรือดาวน์โหลดอัปเดตไม่สำเร็จ ({raw})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_serializes_with_camel_case_keys_matching_frontend() {
        let status = UpdateStatus {
            phase: UpdatePhase::Downloading,
            current_version: "0.1.0".into(),
            version: Some("0.2.0".into()),
            release_notes: Some("Bug fixes".into()),
            percent: Some(42.5),
            error: None,
            busy: false,
        };
        let value = serde_json::to_value(&status).unwrap();
        assert_eq!(value["phase"], "downloading");
        assert_eq!(value["currentVersion"], "0.1.0");
        assert_eq!(value["version"], "0.2.0");
        assert_eq!(value["releaseNotes"], "Bug fixes");
        assert_eq!(value["percent"], 42.5);
        assert_eq!(value["busy"], false);
        assert!(value.get("error").is_none());
    }

    #[test]
    fn computes_bounded_progress_percent() {
        assert_eq!(compute_percent(0, None), 0.0);
        assert_eq!(compute_percent(50, Some(200)), 25.0);
        assert_eq!(compute_percent(500, Some(200)), 100.0);
    }

    #[test]
    fn formats_known_updater_errors_in_thai() {
        assert!(format_updater_error("invalid pubkey").contains("pubkey"));
        assert!(format_updater_error("HTTP 404 Not Found").contains("latest.json"));
        assert!(format_updater_error("signature verification failed").contains("ลายเซ็น"));
    }

    #[test]
    fn error_backoff_follows_1m_5m_15m_30m_cap() {
        assert_eq!(error_backoff(0), Duration::from_secs(60));
        assert_eq!(error_backoff(1), Duration::from_secs(60));
        assert_eq!(error_backoff(2), Duration::from_secs(5 * 60));
        assert_eq!(error_backoff(3), Duration::from_secs(15 * 60));
        assert_eq!(error_backoff(4), Duration::from_secs(30 * 60));
        assert_eq!(error_backoff(10), Duration::from_secs(30 * 60));
    }

    #[test]
    fn should_check_enforces_schedule_and_preserves_downloaded_state() {
        let base = Instant::now();
        let mut s = ScheduleState::default();

        // Startup runs once in Idle
        assert!(should_check(&s, UpdatePhase::Idle, false, CheckReason::Startup, base));
        s.startup_done = true;
        assert!(!should_check(&s, UpdatePhase::Idle, false, CheckReason::Startup, base));

        // Periodic checks after 2h from last_success_at
        s.last_success_at = Some(base);
        assert!(!should_check(
            &s,
            UpdatePhase::Current,
            false,
            CheckReason::Periodic,
            base + Duration::from_secs(2 * 60 * 60 - 1)
        ));
        assert!(should_check(
            &s,
            UpdatePhase::Current,
            false,
            CheckReason::Periodic,
            base + Duration::from_secs(2 * 60 * 60)
        ));

        // ErrorRetry uses backoff when no target version, skips when target version exists (download error)
        s.last_attempt_at = Some(base);
        s.error_streak = 2; // 5m
        assert!(!should_check(
            &s,
            UpdatePhase::Error,
            false,
            CheckReason::ErrorRetry,
            base + Duration::from_secs(4 * 60)
        ));
        assert!(should_check(
            &s,
            UpdatePhase::Error,
            false,
            CheckReason::ErrorRetry,
            base + Duration::from_secs(5 * 60)
        ));
        assert!(!should_check(
            &s,
            UpdatePhase::Error,
            true,
            CheckReason::ErrorRetry,
            base + Duration::from_secs(60 * 60)
        ));

        // TrayOpen and Resume respect 20m cooldown
        assert!(!should_check(
            &s,
            UpdatePhase::Current,
            false,
            CheckReason::TrayOpen,
            base + Duration::from_secs(19 * 60)
        ));
        assert!(should_check(
            &s,
            UpdatePhase::Current,
            false,
            CheckReason::TrayOpen,
            base + Duration::from_secs(20 * 60)
        ));
        assert!(should_check(
            &s,
            UpdatePhase::Current,
            false,
            CheckReason::Resume,
            base + Duration::from_secs(20 * 60)
        ));

        // Available suppresses auto-checks, allows Manual
        assert!(!should_check(
            &s,
            UpdatePhase::Available,
            true,
            CheckReason::Periodic,
            base + Duration::from_secs(3 * 60 * 60)
        ));
        assert!(!should_check(
            &s,
            UpdatePhase::Available,
            true,
            CheckReason::TrayOpen,
            base + Duration::from_secs(3 * 60 * 60)
        ));
        assert!(should_check(
            &s,
            UpdatePhase::Available,
            true,
            CheckReason::Manual,
            base
        ));

        // Downloaded blocks ALL reasons including Manual (F6)
        for reason in [
            CheckReason::Startup,
            CheckReason::Periodic,
            CheckReason::ErrorRetry,
            CheckReason::TrayOpen,
            CheckReason::Resume,
            CheckReason::Manual,
        ] {
            assert!(!should_check(
                &s,
                UpdatePhase::Downloaded,
                true,
                reason,
                base + Duration::from_secs(24 * 60 * 60)
            ));
        }
    }

    #[test]
    fn should_check_blocks_exactly_the_in_flight_and_disabled_phases() {
        let s = ScheduleState::default();
        let allowed = |phase| should_check(&s, phase, false, CheckReason::Manual, Instant::now());
        for phase in [
            UpdatePhase::Checking,
            UpdatePhase::Downloading,
            UpdatePhase::Downloaded,
            UpdatePhase::Installing,
            UpdatePhase::Disabled,
        ] {
            assert!(!allowed(phase), "{phase:?} must block checks");
        }
        for phase in [
            UpdatePhase::Idle,
            UpdatePhase::Current,
            UpdatePhase::Available,
            UpdatePhase::Error,
        ] {
            assert!(allowed(phase), "{phase:?} must allow a manual check");
        }
    }

    #[test]
    fn is_wake_gap_detects_sleep_over_threshold() {
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        assert!(!is_wake_gap(t0, t0 + Duration::from_secs(60)));
        assert!(!is_wake_gap(t0, t0 + Duration::from_secs(360)));
        assert!(is_wake_gap(t0, t0 + Duration::from_secs(361)));
    }

    #[test]
    fn tray_labels_match_phases_and_10_percent_steps() {
        let mut status = UpdateStatus {
            phase: UpdatePhase::Available,
            current_version: "0.2.2".into(),
            version: Some("0.2.3".into()),
            release_notes: None,
            percent: None,
            error: None,
            busy: false,
        };
        let (tip, menu) = tray_labels(&status);
        assert_eq!(tip, "OpenPood · มีอัปเดต v0.2.3");
        assert_eq!(menu, "● อัปเดตเป็น v0.2.3");

        status.phase = UpdatePhase::Downloading;
        status.percent = Some(37.0);
        let (tip, menu) = tray_labels(&status);
        assert_eq!(tip, "OpenPood · กำลังดาวน์โหลด v0.2.3 (30%)");
        assert_eq!(menu, "กำลังดาวน์โหลด v0.2.3…");

        status.phase = UpdatePhase::Downloaded;
        let (tip, menu) = tray_labels(&status);
        assert_eq!(tip, "OpenPood · พร้อมติดตั้ง v0.2.3");
        assert_eq!(menu, "● ติดตั้ง v0.2.3 และเปิดใหม่");

        status.phase = UpdatePhase::Current;
        status.version = None;
        let (tip, menu) = tray_labels(&status);
        assert_eq!(tip, "OpenPood");
        assert_eq!(menu, "อัปเดตเวอร์ชัน");
    }

    #[test]
    fn updater_state_persists_and_handles_missing_or_corrupt_files() {
        let dir = std::env::temp_dir().join(format!("openpood-updater-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("updater-state.json");

        assert_eq!(load_state_from(&path), UpdaterPersistedState::default());

        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "{not valid json").unwrap();
        assert_eq!(load_state_from(&path), UpdaterPersistedState::default());

        let legacy = r#"{"lastNotifiedVersion":"0.2.3"}"#;
        std::fs::write(&path, legacy).unwrap();
        let parsed = load_state_from(&path);
        assert_eq!(parsed.last_notified_version.as_deref(), Some("0.2.3"));
        assert_eq!(parsed.last_seen_version, None);
        assert_eq!(parsed.open_after_update_version, None);

        let state = UpdaterPersistedState {
            last_notified_version: Some("0.2.4".to_string()),
            last_seen_version: Some("0.2.3".to_string()),
            open_after_update_version: None,
        };
        persist_state_to(&path, &state).unwrap();
        assert_eq!(load_state_from(&path), state);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classify_launch_matches_table() {
        assert_eq!(classify_launch(None, "0.2.4", false), Launch::Fresh);
        assert_eq!(classify_launch(None, "0.2.4", true), Launch::Upgraded);
        assert_eq!(classify_launch(Some("0.2.4"), "0.2.4", true), Launch::Same);
        assert_eq!(classify_launch(Some("0.2.3"), "0.2.4", true), Launch::Upgraded);
        assert_eq!(classify_launch(Some("0.3.0"), "0.2.4", true), Launch::Downgraded);
        assert_eq!(classify_launch(Some("garbage"), "0.2.4", true), Launch::Upgraded);
        assert_eq!(classify_launch(Some("0.2.3"), "0.2.4", false), Launch::Fresh);
    }

    #[test]
    fn whats_new_lifecycle_and_regression_f4() {
        let dir = std::env::temp_dir().join(format!("openpood-wn-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("updater-state.json");

        // AC-W1-8: Fresh install stamps lastSeenVersion immediately.
        let fresh = UpdaterManager::new_with_path("0.2.4".into(), false, path.clone());
        assert_eq!(fresh.whats_new(), None);
        assert_eq!(load_state_from(&path).last_seen_version.as_deref(), Some("0.2.4"));

        // Upgrade from 0.2.3 -> 0.2.4
        persist_state_to(
            &path,
            &UpdaterPersistedState {
                last_notified_version: None,
                last_seen_version: Some("0.2.3".into()),
                open_after_update_version: Some("0.2.4".into()),
            },
        )
        .unwrap();
        let mgr = UpdaterManager::new_with_path("0.2.4".into(), true, path.clone());
        assert_eq!(mgr.whats_new(), Some(WhatsNew { version: "0.2.4".into() }));

        // AC-W1-6: take_open_after_update returns true once, then false; mismatch clears and returns false.
        assert!(mgr.take_open_after_update("0.2.4"));
        assert!(!mgr.take_open_after_update("0.2.4"));
        assert_eq!(load_state_from(&path).open_after_update_version, None);

        {
            let mut inner = mgr.inner.lock();
            inner.persisted.open_after_update_version = Some("0.2.3".into());
            persist_state_to(&inner.state_path, &inner.persisted).unwrap();
        }
        assert!(!mgr.take_open_after_update("0.2.4"));
        assert_eq!(load_state_from(&path).open_after_update_version, None);

        // AC-W1-5: ack with wrong version does not change state; ack with right version is idempotent.
        mgr.ack_whats_new("0.2.3");
        assert_eq!(mgr.whats_new(), Some(WhatsNew { version: "0.2.4".into() }));
        mgr.ack_whats_new("0.2.4");
        assert_eq!(mgr.whats_new(), None);
        mgr.ack_whats_new("0.2.4");
        assert_eq!(mgr.whats_new(), None);
        assert_eq!(load_state_from(&path).last_seen_version.as_deref(), Some("0.2.4"));

        // AC-W1-3: F4 regression — updating lastNotifiedVersion preserves lastSeenVersion.
        {
            let mut inner = mgr.inner.lock();
            inner.persisted.last_notified_version = Some("0.2.5".into());
            persist_state_to(&inner.state_path, &inner.persisted).unwrap();
        }
        let reloaded = load_state_from(&path);
        assert_eq!(reloaded.last_notified_version.as_deref(), Some("0.2.5"));
        assert_eq!(reloaded.last_seen_version.as_deref(), Some("0.2.4"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_update_or_bytes_leaves_inner_unlocked() {
        let dir = std::env::temp_dir().join(format!("openpood-updater-{}", uuid::Uuid::new_v4()));
        let mgr = UpdaterManager::new_with_path("0.2.4".into(), false, dir.join("state.json"));

        assert!(mgr.pending_download().is_none());
        assert!(mgr.inner.try_lock().is_some());
        assert!(mgr.pending_install().is_none());
        assert!(mgr.inner.try_lock().is_some());

        // Bytes without a pending update must not install either.
        mgr.inner.lock().downloaded_bytes = Some(vec![1]);
        assert!(mgr.pending_install().is_none());
        assert!(mgr.inner.try_lock().is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
