use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use parking_lot::Mutex;
use reqwest::Client;
use tauri::{AppHandle, Emitter};

use crate::models::{LocalModelProgress, ModelManager};
use crate::pipeline::provider::http_client;
use crate::runtime::widget::WidgetRuntime;
use crate::storage::app_profiles::AppProfilesStore;
use crate::storage::dictionary::DictionaryStore;
use crate::storage::history::HistoryStore;
use crate::storage::settings::{RendererSettings, SettingsStore};
use crate::windows_host::ForegroundWindow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetState {
    Idle,
    Starting,
    Recording,
    Processing,
    Skipped,
}

impl WidgetState {
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "idle" => Some(Self::Idle),
            "starting" => Some(Self::Starting),
            "recording" => Some(Self::Recording),
            "processing" => Some(Self::Processing),
            "skipped" => Some(Self::Skipped),
            _ => None,
        }
    }
}

/// One transcription at a time, and one abort flag per run request id.
/// The widget sends run and cancel for the same id as two IPC calls that can
/// arrive in either order, so whichever arrives first creates the flag.
#[derive(Default)]
pub struct RunSlots {
    active: AtomicUsize,
    current: Mutex<Option<String>>,
    aborts: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl RunSlots {
    /// Takes the single run slot, or returns None while another run holds it.
    pub fn begin(&self, request_id: &str) -> Option<Arc<AtomicBool>> {
        self.active
            .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst)
            .ok()?;
        *self.current.lock() = Some(request_id.to_owned());
        Some(self.aborts.lock().entry(request_id.to_owned()).or_default().clone())
    }

    pub fn end(&self, request_id: &str) {
        self.aborts.lock().remove(request_id);
        *self.current.lock() = None;
        self.active.store(0, Ordering::SeqCst);
    }

    pub fn is_running(&self, id: &str) -> bool {
        self.current.lock().as_deref() == Some(id)
    }

    // shortcut: a cancel for a run that already ended, or never got sent, leaves
    // one small entry until exit; prune if cancels ever become frequent.
    pub fn cancel(&self, request_id: &str) {
        self.aborts
            .lock()
            .entry(request_id.to_owned())
            .or_default()
            .store(true, Ordering::SeqCst);
    }

    pub fn is_busy(&self) -> bool {
        self.active.load(Ordering::SeqCst) > 0
    }
}

pub struct AppState {
    pub app_handle: AppHandle,
    pub settings: Arc<SettingsStore>,
    pub history: Arc<HistoryStore>,
    pub dictionary: Arc<DictionaryStore>,
    pub app_profiles: Arc<AppProfilesStore>,
    pub local_models: Arc<ModelManager>,
    pub http: Client,
    pub runs: RunSlots,
    pub recording_state: Mutex<WidgetState>,
    pub hotkey_pending_since: AtomicU64,
    pub pending_foreground: Mutex<Option<ForegroundWindow>>,
    pub widget: WidgetRuntime,
}

impl AppState {
    fn now_ms() -> u64 {
        static START: OnceLock<Instant> = OnceLock::new();
        (START.get_or_init(Instant::now).elapsed().as_millis() as u64).max(1)
    }

    pub fn is_pending_at(since: u64, now_ms: u64) -> bool {
        since != 0 && now_ms.saturating_sub(since) < crate::runtime::HOTKEY_PENDING_TIMEOUT_MS
    }

    pub fn is_hotkey_pending(&self) -> bool {
        Self::is_pending_at(self.hotkey_pending_since.load(Ordering::SeqCst), Self::now_ms())
    }

    pub fn set_hotkey_pending(&self, pending: bool) {
        let value = if pending { Self::now_ms() } else { 0 };
        self.hotkey_pending_since.store(value, Ordering::SeqCst);
    }

    pub fn new(app_handle: AppHandle) -> Self {
        let settings = Arc::new(SettingsStore::load());
        let history = Arc::new(HistoryStore::load());
        let dictionary = Arc::new(DictionaryStore::load());
        let app_profiles = Arc::new(AppProfilesStore::load());
        let local_models = Arc::new(ModelManager::new());
        Self {
            app_handle,
            settings,
            history,
            dictionary,
            app_profiles,
            local_models,
            http: http_client(),
            runs: RunSlots::default(),
            recording_state: Mutex::new(WidgetState::Idle),
            hotkey_pending_since: AtomicU64::new(0),
            pending_foreground: Mutex::new(None),
            widget: WidgetRuntime::default(),
        }
    }

    pub fn renderer_settings(&self) -> RendererSettings {
        self.settings.get_renderer()
    }

    pub fn emit_history_updated(&self) {
        let _ = self.app_handle.emit("history:updated", ());
    }

    pub fn emit_provider_changed(&self) {
        let _ = self.app_handle.emit("provider:changed", ());
    }

    pub fn emit_widget_changed(&self) {
        let _ = self.app_handle.emit("widget:changed", ());
    }

    pub fn emit_local_model_progress(&self, progress: &LocalModelProgress) {
        let _ = self.app_handle.emit("local-model:progress", progress);
    }

    pub fn emit_cancel_recording(&self) {
        let _ = self.app_handle.emit("hotkey:cancel-recording", ());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_that_arrives_before_begin_still_aborts_the_run() {
        let runs = RunSlots::default();
        runs.cancel("a");
        let abort = runs.begin("a").expect("slot free");
        assert!(abort.load(Ordering::SeqCst));
    }

    #[test]
    fn cancel_during_a_run_aborts_only_that_run() {
        let runs = RunSlots::default();
        let a = runs.begin("a").unwrap();
        runs.cancel("a");
        assert!(a.load(Ordering::SeqCst));
        runs.end("a");
        let b = runs.begin("b").unwrap();
        assert!(!b.load(Ordering::SeqCst));
    }

    #[test]
    fn second_run_is_refused_until_the_first_ends() {
        let runs = RunSlots::default();
        let _a = runs.begin("a").unwrap();
        assert!(runs.begin("b").is_none());
        assert!(runs.is_busy());
        runs.end("a");
        assert!(!runs.is_busy());
        assert!(!runs.is_running("a"));
        assert!(runs.begin("b").is_some());
    }

    #[test]
    fn run_slots_tracks_current_request_id() {
        let runs = RunSlots::default();
        let _a = runs.begin("a").unwrap();
        assert!(runs.is_running("a"));
        assert!(!runs.is_running("b"));
        runs.end("a");
        assert!(!runs.is_running("a"));
    }

    #[test]
    fn hotkey_pending_expires_after_timeout() {
        assert!(!AppState::is_pending_at(0, 100));
        assert!(AppState::is_pending_at(1000, 1100));
        assert!(!AppState::is_pending_at(1000, 3001));
    }
}
