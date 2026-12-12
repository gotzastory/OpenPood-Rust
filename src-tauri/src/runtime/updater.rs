use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::app_state::{AppState, WidgetState};

const INITIAL_CHECK_DELAY: Duration = Duration::from_secs(15);
const PERIODIC_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const STATUS_EVENT: &str = "updater:status";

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

struct UpdaterInner {
    status: UpdateStatus,
    pending_update: Option<Update>,
    downloaded_bytes: Option<Vec<u8>>,
}

pub struct UpdaterManager {
    inner: Mutex<UpdaterInner>,
    /// Guards check/download/install so only one updater transition runs at a time.
    op_lock: tokio::sync::Mutex<()>,
}

impl UpdaterManager {
    pub fn new(current_version: String) -> Self {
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
            }),
            op_lock: tokio::sync::Mutex::new(()),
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
        next
    }

    pub fn start_background_checks(app: AppHandle) {
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(INITIAL_CHECK_DELAY).await;
            loop {
                let phase = app.state::<UpdaterManager>().status(&app).phase;
                if matches!(
                    phase,
                    UpdatePhase::Idle | UpdatePhase::Current | UpdatePhase::Error
                ) && !is_app_busy(&app)
                {
                    let manager = app.state::<UpdaterManager>();
                    let _ = manager.check_for_updates(&app).await;
                }
                tokio::time::sleep(PERIODIC_CHECK_INTERVAL).await;
            }
        });
    }

    pub async fn check_for_updates(&self, app: &AppHandle) -> UpdateStatus {
        let Ok(_guard) = self.op_lock.try_lock() else {
            return self.status(app);
        };
        let current_version = self.inner.lock().status.current_version.clone();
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
                }
                self.set_and_emit(
                    app,
                    UpdateStatus {
                        phase: UpdatePhase::Available,
                        current_version,
                        version: Some(version),
                        release_notes,
                        percent: None,
                        error: None,
                        busy: false,
                    },
                )
            }
            Ok(None) => {
                {
                    let mut inner = self.inner.lock();
                    inner.pending_update = None;
                    inner.downloaded_bytes = None;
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
            Err(err) => self.set_and_emit(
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
            ),
        }
    }

    pub async fn download_update(&self, app: &AppHandle) -> UpdateStatus {
        let Ok(_guard) = self.op_lock.try_lock() else {
            return self.status(app);
        };
        let (update, current_version, version, release_notes) = {
            let inner = self.inner.lock();
            let Some(update) = inner.pending_update.clone() else {
                return self.status(app);
            };
            (
                update,
                inner.status.current_version.clone(),
                inner.status.version.clone(),
                inner.status.release_notes.clone(),
            )
        };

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
                        app_for_progress.state::<UpdaterManager>().inner.lock().status = next.clone();
                        let _ = app_for_progress.emit(STATUS_EVENT, &next);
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

        let (update, bytes, current_version, version, release_notes) = {
            let inner = self.inner.lock();
            let (Some(update), Some(bytes)) = (
                inner.pending_update.clone(),
                inner.downloaded_bytes.clone(),
            ) else {
                return self.status(app);
            };
            (
                update,
                bytes,
                inner.status.current_version.clone(),
                inner.status.version.clone(),
                inner.status.release_notes.clone(),
            )
        };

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
}
