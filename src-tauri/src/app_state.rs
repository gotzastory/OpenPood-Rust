use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use reqwest::Client;
use tauri::{AppHandle, Emitter};

use crate::pipeline::provider::http_client;
use crate::storage::dictionary::DictionaryStore;
use crate::storage::history::HistoryStore;
use crate::storage::settings::{RendererSettings, SettingsStore};
use crate::windows_host::{ForegroundWindow, WinHost};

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

pub struct AppState {
    pub app_handle: AppHandle,
    pub settings: Arc<SettingsStore>,
    pub history: Arc<HistoryStore>,
    pub dictionary: Arc<DictionaryStore>,
    pub win_host: Arc<WinHost>,
    pub http: Client,
    pub transcription_abort: Arc<AtomicBool>,
    pub active_transcriptions: AtomicUsize,
    pub recording_state: Mutex<WidgetState>,
    pub hotkey_pending: AtomicBool,
    pub pending_foreground: Mutex<Option<ForegroundWindow>>,
    pub last_foreground: Mutex<Option<ForegroundWindow>>,
}

impl AppState {
    pub fn new(app_handle: AppHandle) -> Self {
        let settings = Arc::new(SettingsStore::load());
        let history = Arc::new(HistoryStore::load());
        let dictionary = Arc::new(DictionaryStore::load());
        let win_host = Arc::new(WinHost::new());
        win_host.warm();
        Self {
            app_handle,
            settings,
            history,
            dictionary,
            win_host,
            http: http_client(),
            transcription_abort: Arc::new(AtomicBool::new(false)),
            active_transcriptions: AtomicUsize::new(0),
            recording_state: Mutex::new(WidgetState::Idle),
            hotkey_pending: AtomicBool::new(false),
            pending_foreground: Mutex::new(None),
            last_foreground: Mutex::new(None),
        }
    }

    pub fn begin_transcription(&self) {
        self.transcription_abort.store(false, Ordering::SeqCst);
        self.active_transcriptions.fetch_add(1, Ordering::SeqCst);
    }

    pub fn end_transcription(&self) {
        self.active_transcriptions.fetch_sub(1, Ordering::SeqCst);
    }

    pub fn cancel_transcription(&self) {
        self.transcription_abort.store(true, Ordering::SeqCst);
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

    pub fn emit_navigate(&self, route: &str) {
        let _ = self.app_handle.emit("nav:goto", route);
    }

    pub fn emit_toggle_recording(&self, mode: &str) {
        let _ = self.app_handle.emit("hotkey:toggle-recording", mode);
    }

    pub fn emit_cancel_recording(&self) {
        let _ = self.app_handle.emit("hotkey:cancel-recording", ());
    }
}