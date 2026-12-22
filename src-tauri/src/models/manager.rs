use std::any::Any;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use parking_lot::Mutex;
use reqwest::header::{LOCATION, RANGE};
use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use super::catalog::{
    artifact_download_url, find_model, validate_download_url, CatalogModel, EngineKind,
    ModelArtifact, CATALOG,
};
use crate::pipeline::provider::wait_for_abort;
use crate::storage;

const PROGRESS_THROTTLE: Duration = Duration::from_millis(150);
const DOWNLOAD_CANCELLED_MSG: &str = "ยกเลิกการดาวน์โหลดแล้ว";
const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelInfo {
    pub id: String,
    pub filename: String,
    pub label: String,
    pub description: String,
    pub size_bytes: u64,
    pub ram_mb: u32,
    pub recommended: bool,
    pub installed: bool,
    pub downloading: bool,
    pub partial_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    pub engine_kind: EngineKind,
    pub license_id: String,
    pub license_attribution: String,
    pub license_source_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license_notice: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LocalModelProgressState {
    Downloading,
    Verifying,
    Ready,
    Cancelled,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelProgress {
    pub model_id: String,
    pub state: LocalModelProgressState,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalRuntimeInfo {
    pub compiled_with_vulkan: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_backend: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loaded_model_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<String>,
}

struct LoadedSlot {
    model_id: String,
    backend: String,
    last_used: Instant,
    handle: Arc<dyn Any + Send + Sync>,
}

struct ActiveDownloadGuard<'a> {
    map: &'a Mutex<HashMap<String, Arc<AtomicBool>>>,
    model_id: String,
}

impl Drop for ActiveDownloadGuard<'_> {
    fn drop(&mut self) {
        self.map.lock().remove(&self.model_id);
    }
}

pub struct ModelManager {
    models_dir: PathBuf,
    active_downloads: Mutex<HashMap<String, Arc<AtomicBool>>>,
    loaded_slot: Mutex<Option<LoadedSlot>>,
    runtime_info: Mutex<LocalRuntimeInfo>,
}

impl ModelManager {
    pub fn new() -> Self {
        Self::with_dir(storage::local_models_directory())
    }

    pub fn with_dir(models_dir: PathBuf) -> Self {
        Self {
            models_dir,
            active_downloads: Mutex::new(HashMap::new()),
            loaded_slot: Mutex::new(None),
            runtime_info: Mutex::new(LocalRuntimeInfo {
                compiled_with_vulkan: cfg!(feature = "local-vulkan"),
                active_backend: None,
                loaded_model_id: None,
                fallback_reason: None,
            }),
        }
    }

    pub fn model_path(&self, model_id: &str) -> PathBuf {
        self.models_dir.join(format!("{model_id}.bin"))
    }

    pub fn part_path(&self, model_id: &str) -> PathBuf {
        self.models_dir.join(format!("{model_id}.bin.part"))
    }

    pub fn bundle_dir(&self, model_id: &str) -> PathBuf {
        self.models_dir.join(model_id)
    }

    /// Defense-in-depth runtime guard ensuring `model.id` and `artifact.local_name`
    /// cannot escape `models_dir` via path separators or traversal segments.
    pub fn validate_safe_path_segment(segment: &str) -> Result<(), String> {
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || segment.contains('/')
            || segment.contains('\\')
            || segment.contains("..")
            || segment.contains(':')
            || segment.contains('\0')
        {
            return Err(format!("ชื่อเส้นทางไฟล์โมเดลไม่ปลอดภัย: '{segment}'"));
        }
        Ok(())
    }

    pub fn artifact_final_path(
        &self,
        model: &CatalogModel,
        artifact: &ModelArtifact,
    ) -> Result<PathBuf, String> {
        Self::validate_safe_path_segment(model.id)?;
        Self::validate_safe_path_segment(artifact.local_name)?;
        if model.uses_bundle_dir() {
            Ok(self.bundle_dir(model.id).join(artifact.local_name))
        } else {
            Ok(self.model_path(model.id))
        }
    }

    pub fn artifact_part_path(
        &self,
        model: &CatalogModel,
        artifact: &ModelArtifact,
    ) -> Result<PathBuf, String> {
        Self::validate_safe_path_segment(model.id)?;
        Self::validate_safe_path_segment(artifact.local_name)?;
        if model.uses_bundle_dir() {
            Ok(self
                .bundle_dir(model.id)
                .join(format!("{}.part", artifact.local_name)))
        } else {
            Ok(self.part_path(model.id))
        }
    }

    pub fn is_model_installed(&self, model: &CatalogModel) -> bool {
        !model.artifacts.is_empty()
            && model.artifacts.iter().all(|a| {
                self.artifact_final_path(model, a)
                    .map(|p| p.is_file())
                    .unwrap_or(false)
            })
    }

    pub fn list_models(&self) -> Vec<LocalModelInfo> {
        let active = self.active_downloads.lock();
        CATALOG
            .iter()
            .map(|m| self.info_for(m, active.contains_key(m.id)))
            .collect()
    }

    fn info_for(&self, m: &CatalogModel, downloading: bool) -> LocalModelInfo {
        let installed = self.is_model_installed(m);
        let partial_bytes = if installed {
            0
        } else {
            m.artifacts
                .iter()
                .map(|a| {
                    if let Ok(final_p) = self.artifact_final_path(m, a) {
                        if final_p.is_file() {
                            return fs::metadata(&final_p).map(|meta| meta.len()).unwrap_or(0);
                        }
                    }
                    self.artifact_part_path(m, a)
                        .ok()
                        .and_then(|part_p| fs::metadata(&part_p).ok())
                        .map(|meta| meta.len())
                        .unwrap_or(0)
                })
                .sum()
        };
        let file_path = if installed {
            let p = if m.uses_bundle_dir() {
                self.bundle_dir(m.id)
            } else {
                self.model_path(m.id)
            };
            Some(p.to_string_lossy().into_owned())
        } else {
            None
        };
        LocalModelInfo {
            id: m.id.to_string(),
            filename: m.filename.to_string(),
            label: m.label.to_string(),
            description: m.description.to_string(),
            size_bytes: m.size_bytes,
            ram_mb: m.ram_mb,
            recommended: m.recommended,
            installed,
            downloading,
            partial_bytes,
            file_path,
            engine_kind: m.engine_kind,
            license_id: m.license.id.to_string(),
            license_attribution: m.license.attribution.to_string(),
            license_source_url: m.license.source_url.to_string(),
            license_notice: m.license.notice.map(str::to_string),
        }
    }

    pub fn runtime_info(&self) -> LocalRuntimeInfo {
        self.runtime_info.lock().clone()
    }

    /// Registers an active loaded model slot (single-slot VRAM/RAM guard).
    /// Drops any previously loaded model before installing the new one.
    pub fn set_loaded_slot(
        &self,
        model_id: String,
        backend: String,
        fallback_reason: Option<String>,
        handle: Arc<dyn Any + Send + Sync>,
    ) {
        {
            let mut slot = self.loaded_slot.lock();
            // Explicitly drop old context before storing the new one.
            *slot = None;
            *slot = Some(LoadedSlot {
                model_id: model_id.clone(),
                backend: backend.clone(),
                last_used: Instant::now(),
                handle,
            });
        }
        let mut info = self.runtime_info.lock();
        info.loaded_model_id = Some(model_id);
        info.active_backend = Some(backend);
        info.fallback_reason = fallback_reason;
    }

    /// Returns the currently loaded handle if it matches model_id (and optional required_backend),
    /// refreshing its last_used timestamp.
    pub fn get_loaded_handle(
        &self,
        model_id: &str,
        required_backend: Option<&str>,
    ) -> Option<(Arc<dyn Any + Send + Sync>, String)> {
        let mut slot = self.loaded_slot.lock();
        let s = slot.as_mut()?;
        if s.model_id != model_id {
            return None;
        }
        if let Some(req) = required_backend {
            if s.backend != req {
                return None;
            }
        }
        s.last_used = Instant::now();
        Some((s.handle.clone(), s.backend.clone()))
    }

    /// Unloads the active model if it has been idle for at least idle_limit and no run is busy.
    pub fn unload_if_idle(&self, idle_limit: Duration, runs_busy: bool) -> bool {
        if runs_busy || idle_limit.is_zero() {
            return false;
        }
        let should_unload = self
            .loaded_slot
            .lock()
            .as_ref()
            .map(|s| s.last_used.elapsed() >= idle_limit)
            .unwrap_or(false);
        if should_unload {
            self.unload_model()
        } else {
            false
        }
    }

    pub fn unload_model(&self) -> bool {
        let had_model = self.loaded_slot.lock().take().is_some();
        let mut info = self.runtime_info.lock();
        info.loaded_model_id = None;
        info.active_backend = None;
        info.fallback_reason = None;
        had_model
    }

    pub fn cancel_download(&self, model_id: &str) -> bool {
        if let Some(flag) = self.active_downloads.lock().get(model_id) {
            flag.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    pub fn delete_model(&self, model_id: &str, runs_busy: bool) -> Result<(), String> {
        let model = find_model(model_id)
            .ok_or_else(|| format!("ไม่พบโมเดล '{model_id}' ในรายการ"))?;
        self.delete_catalog_model(model, runs_busy)
    }

    pub(crate) fn delete_catalog_model(
        &self,
        model: &CatalogModel,
        runs_busy: bool,
    ) -> Result<(), String> {
        if runs_busy {
            return Err("ไม่สามารถลบโมเดลได้ขณะกำลังถอดเสียง กรุณารอให้เสร็จก่อนแล้วลองใหม่".to_string());
        }
        if self.active_downloads.lock().contains_key(model.id) {
            return Err("กรุณายกเลิกการดาวน์โหลดก่อนลบโมเดล".to_string());
        }

        // Unload before removing files to avoid Windows file lock errors.
        let is_loaded = self
            .loaded_slot
            .lock()
            .as_ref()
            .map(|s| s.model_id == model.id)
            .unwrap_or(false);
        if is_loaded {
            self.unload_model();
        }

        Self::validate_safe_path_segment(model.id)?;
        if model.uses_bundle_dir() {
            let dir = self.bundle_dir(model.id);
            if dir.exists() {
                fs::remove_dir_all(&dir)
                    .map_err(|e| format!("ลบโฟลเดอร์โมเดลไม่สำเร็จ: {e}"))?;
            }
        } else {
            let final_path = self.model_path(model.id);
            if final_path.exists() {
                fs::remove_file(&final_path)
                    .map_err(|e| format!("ลบไฟล์โมเดลไม่สำเร็จ: {e}"))?;
            }
            let part_path = self.part_path(model.id);
            if part_path.exists() {
                fs::remove_file(&part_path)
                    .map_err(|e| format!("ลบไฟล์ดาวน์โหลดชั่วคราวไม่สำเร็จ: {e}"))?;
            }
        }
        Ok(())
    }

    fn cleanup_failed_download(&self, model: &CatalogModel) {
        if model.uses_bundle_dir() {
            let _ = fs::remove_dir_all(self.bundle_dir(model.id));
        } else {
            let _ = fs::remove_file(self.part_path(model.id));
        }
    }

    pub async fn download_model<F>(
        &self,
        http: &Client,
        model_id: &str,
        emit: F,
    ) -> Result<LocalModelInfo, String>
    where
        F: FnMut(LocalModelProgress),
    {
        let model = find_model(model_id)
            .ok_or_else(|| format!("ไม่พบโมเดล '{model_id}' ในรายการ"))?;
        let urls: Vec<String> = model
            .artifacts
            .iter()
            .map(|art| artifact_download_url(model, art))
            .collect();
        for url in &urls {
            validate_download_url(url)?;
        }
        self.download_from_urls(http, model, &urls, emit).await
    }

    async fn download_from_urls<F>(
        &self,
        http: &Client,
        model: &CatalogModel,
        urls: &[String],
        mut emit: F,
    ) -> Result<LocalModelInfo, String>
    where
        F: FnMut(LocalModelProgress),
    {
        if model.artifacts.is_empty() || urls.len() != model.artifacts.len() {
            return Err("รายการไฟล์ของโมเดลไม่ครบถ้วน".to_string());
        }

        let cancel_flag = {
            let mut active = self.active_downloads.lock();
            if active.contains_key(model.id) {
                return Err("โมเดลนี้กำลังดาวน์โหลดอยู่แล้ว".to_string());
            }
            let flag = Arc::new(AtomicBool::new(false));
            active.insert(model.id.to_string(), flag.clone());
            flag
        };
        let _guard = ActiveDownloadGuard {
            map: &self.active_downloads,
            model_id: model.id.to_string(),
        };

        fs::create_dir_all(&self.models_dir)
            .map_err(|e| format!("สร้างโฟลเดอร์เก็บโมเดลไม่สำเร็จ: {e}"))?;

        if self.is_model_installed(model) {
            let info = self.info_for(model, false);
            emit(progress(
                model,
                LocalModelProgressState::Ready,
                model.size_bytes,
                model.size_bytes,
            ));
            return Ok(info);
        }

        if model.uses_bundle_dir() {
            fs::create_dir_all(self.bundle_dir(model.id))
                .map_err(|e| format!("สร้างโฟลเดอร์โมเดลไม่สำเร็จ: {e}"))?;
        }

        let total_bytes: u64 = model.artifacts.iter().map(|a| a.size_bytes).sum();
        let mut existing_total: u64 = 0;
        for art in model.artifacts {
            let part_path = self.artifact_part_path(model, art)?;
            existing_total += fs::metadata(&part_path)
                .map(|m| m.len().min(art.size_bytes))
                .unwrap_or(0);
        }

        // Pre-flight free disk space check: require >= remaining * 1.15.
        let remaining_estimate = total_bytes.saturating_sub(existing_total);
        let required_bytes = ((remaining_estimate as f64) * 1.15).ceil() as u64;
        if let Some(available) = available_disk_bytes(&self.models_dir) {
            if available < required_bytes {
                let err = format!(
                    "พื้นที่ดิสก์ไม่เพียงพอ (ต้องการอย่างน้อย {} MB, เหลือ {} MB)",
                    (required_bytes / (1024 * 1024)).max(1),
                    available / (1024 * 1024)
                );
                emit(failed(model, existing_total, total_bytes, &err));
                return Err(err);
            }
        }

        let started_at = Instant::now();
        let mut session_downloaded: u64 = 0;
        let mut completed_prior_bytes: u64 = 0;
        let mut last_emit = Instant::now();

        emit(progress(
            model,
            LocalModelProgressState::Downloading,
            existing_total,
            total_bytes,
        ));

        for (artifact, url) in model.artifacts.iter().zip(urls.iter()) {
            let part_path = self.artifact_part_path(model, artifact)?;
            let mut existing_len = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
            if existing_len > artifact.size_bytes {
                // Corrupt oversized partial file — restart this artifact from byte 0.
                let _ = fs::remove_file(&part_path);
                existing_len = 0;
            }

            let mut artifact_downloaded = existing_len;

            if existing_len < artifact.size_bytes {
                let sent = tokio::select! {
                    biased;
                    _ = wait_for_abort(&cancel_flag) => {
                        emit(progress(
                            model,
                            LocalModelProgressState::Cancelled,
                            completed_prior_bytes + artifact_downloaded,
                            total_bytes,
                        ));
                        return Err(DOWNLOAD_CANCELLED_MSG.to_string());
                    }
                    res = send_following_redirects(http, url, existing_len) => res,
                };
                let resp = sent
                    .map_err(|err| {
                        emit(failed(
                            model,
                            completed_prior_bytes + artifact_downloaded,
                            total_bytes,
                            &err,
                        ));
                        err
                    })?;

                let status = resp.status();
                let mut file = if status == StatusCode::PARTIAL_CONTENT && existing_len > 0 {
                    OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&part_path)
                        .map_err(|e| format!("เปิดไฟล์ชั่วคราวเพื่อโหลดต่อไม่สำเร็จ: {e}"))?
                } else if status == StatusCode::OK {
                    artifact_downloaded = 0;
                    File::create(&part_path)
                        .map_err(|e| format!("สร้างไฟล์ชั่วคราวไม่สำเร็จ: {e}"))?
                } else {
                    let err = format!("เซิร์ฟเวอร์ตอบกลับผิดปกติ (HTTP {})", status.as_u16());
                    emit(failed(
                        model,
                        completed_prior_bytes + artifact_downloaded,
                        total_bytes,
                        &err,
                    ));
                    return Err(err);
                };

                let mut stream = resp.bytes_stream();
                loop {
                    // Race the cancel flag so a stalled connection can still be cancelled.
                    let next = tokio::select! {
                        biased;
                        _ = wait_for_abort(&cancel_flag) => None,
                        next = stream.next() => next,
                    };
                    if cancel_flag.load(Ordering::SeqCst) {
                        let _ = file.flush();
                        let err = DOWNLOAD_CANCELLED_MSG.to_string();
                        emit(progress(
                            model,
                            LocalModelProgressState::Cancelled,
                            completed_prior_bytes + artifact_downloaded,
                            total_bytes,
                        ));
                        return Err(err);
                    }
                    let Some(chunk_res) = next else { break };

                    let chunk = chunk_res.map_err(|e| {
                        let err = format!("การดาวน์โหลดขัดข้องกลางทาง: {e}");
                        emit(failed(
                            model,
                            completed_prior_bytes + artifact_downloaded,
                            total_bytes,
                            &err,
                        ));
                        err
                    })?;

                    file.write_all(&chunk).map_err(|e| {
                        let err = format!("เขียนไฟล์โมเดลลงดิสก์ไม่สำเร็จ: {e}");
                        emit(failed(
                            model,
                            completed_prior_bytes + artifact_downloaded,
                            total_bytes,
                            &err,
                        ));
                        err
                    })?;

                    let n = chunk.len() as u64;
                    artifact_downloaded += n;
                    session_downloaded += n;

                    if last_emit.elapsed() >= PROGRESS_THROTTLE {
                        let elapsed_sec = started_at.elapsed().as_secs_f64().max(0.001);
                        let speed_bps = (session_downloaded as f64 / elapsed_sec) as u64;
                        emit(LocalModelProgress {
                            speed_bps,
                            ..progress(
                                model,
                                LocalModelProgressState::Downloading,
                                completed_prior_bytes + artifact_downloaded,
                                total_bytes,
                            )
                        });
                        last_emit = Instant::now();
                    }
                }

                file.flush()
                    .map_err(|e| format!("บันทึกไฟล์ชั่วคราวไม่สำเร็จ: {e}"))?;
            }

            completed_prior_bytes += artifact_downloaded;
        }

        if cancel_flag.load(Ordering::SeqCst) {
            emit(progress(
                model,
                LocalModelProgressState::Cancelled,
                completed_prior_bytes,
                total_bytes,
            ));
            return Err(DOWNLOAD_CANCELLED_MSG.to_string());
        }

        emit(progress(
            model,
            LocalModelProgressState::Verifying,
            completed_prior_bytes,
            total_bytes,
        ));

        // Verify exact byte size and SHA-256 for every artifact before committing any file.
        for artifact in model.artifacts {
            let part_path = self.artifact_part_path(model, artifact)?;
            let actual_len = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
            if actual_len != artifact.size_bytes {
                self.cleanup_failed_download(model);
                let err = format!(
                    "ขนาดไฟล์โมเดล '{}' ไม่ตรงตามที่กำหนด (ได้ {} bytes, คาดหวัง {} bytes) ระบบได้ลบไฟล์ชั่วคราวแล้ว กรุณาดาวน์โหลดใหม่อีกครั้ง",
                    artifact.local_name, actual_len, artifact.size_bytes
                );
                emit(failed(model, 0, total_bytes, &err));
                return Err(err);
            }

            let part_for_hash = part_path.clone();
            let actual_sha = tokio::task::spawn_blocking(move || compute_sha256(&part_for_hash))
                .await
                .map_err(|e| format!("ตรวจ checksum ไม่สำเร็จ: {e}"))?
                .map_err(|e| format!("อ่านไฟล์เพื่อตรวจ SHA-256 ไม่สำเร็จ: {e}"))?;

            if !actual_sha.eq_ignore_ascii_case(artifact.sha256) {
                self.cleanup_failed_download(model);
                let err = format!(
                    "ไฟล์โมเดล '{}' ที่ดาวน์โหลดไม่ผ่านการตรวจสอบความถูกต้อง (SHA-256 ไม่ตรง) ระบบได้ลบไฟล์ชั่วคราวแล้ว กรุณาดาวน์โหลดใหม่อีกครั้ง",
                    artifact.local_name
                );
                emit(failed(model, 0, total_bytes, &err));
                return Err(err);
            }
        }

        // All artifacts verified — promote every `.part` to its final path atomically.
        let mut promoted: Vec<PathBuf> = Vec::with_capacity(model.artifacts.len());
        for artifact in model.artifacts {
            let part_path = self.artifact_part_path(model, artifact)?;
            let final_path = self.artifact_final_path(model, artifact)?;
            if final_path.exists() {
                let _ = fs::remove_file(&final_path);
            }
            if let Err(e) = fs::rename(&part_path, &final_path) {
                for p in promoted {
                    let _ = fs::remove_file(p);
                }
                self.cleanup_failed_download(model);
                let err = format!("ย้ายไฟล์โมเดลที่ตรวจสอบแล้วไม่สำเร็จ: {e}");
                emit(failed(model, 0, total_bytes, &err));
                return Err(err);
            }
            promoted.push(final_path);
        }

        emit(progress(
            model,
            LocalModelProgressState::Ready,
            total_bytes,
            total_bytes,
        ));

        Ok(self.info_for(model, false))
    }
}

fn progress(
    model: &CatalogModel,
    state: LocalModelProgressState,
    downloaded_bytes: u64,
    total_bytes: u64,
) -> LocalModelProgress {
    LocalModelProgress {
        model_id: model.id.to_string(),
        state,
        downloaded_bytes,
        total_bytes,
        speed_bps: 0,
        error: None,
    }
}

fn failed(
    model: &CatalogModel,
    downloaded_bytes: u64,
    total_bytes: u64,
    err: &str,
) -> LocalModelProgress {
    LocalModelProgress {
        error: Some(err.to_string()),
        ..progress(
            model,
            LocalModelProgressState::Error,
            downloaded_bytes,
            total_bytes,
        )
    }
}

fn is_redirect_status(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    )
}

fn resolve_redirect_target(
    current: &Url,
    location: &str,
    require_https: bool,
) -> Result<Url, String> {
    let next = current
        .join(location.trim())
        .map_err(|_| "ลิงก์ปลายทาง (redirect) สำหรับดาวน์โหลดโมเดลไม่ถูกต้อง".to_string())?;
    if require_https && next.scheme() != "https" {
        return Err("ปฏิเสธ redirect ที่ไม่ใช่ HTTPS เพื่อความปลอดภัย".to_string());
    }
    Ok(next)
}

async fn send_following_redirects(
    http: &Client,
    initial_url: &str,
    range_offset: u64,
) -> Result<Response, String> {
    let mut current = Url::parse(initial_url)
        .map_err(|_| "URL ดาวน์โหลดโมเดลไม่ถูกต้อง".to_string())?;
    let require_https = current.scheme() == "https";

    for _ in 0..=MAX_REDIRECTS {
        let mut req = http.get(current.as_str());
        if range_offset > 0 {
            req = req.header(RANGE, format!("bytes={range_offset}-"));
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("เชื่อมต่อดาวน์โหลดโมเดลไม่สำเร็จ: {e}"))?;

        if !is_redirect_status(resp.status()) {
            return Ok(resp);
        }

        let location = resp
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                format!(
                    "เซิร์ฟเวอร์ตอบกลับ redirect (HTTP {}) โดยไม่มีปลายทาง Location",
                    resp.status().as_u16()
                )
            })?;
        current = resolve_redirect_target(&current, location, require_https)?;
    }

    Err("เซิร์ฟเวอร์ส่งต่อ (redirect) เกินจำนวนครั้งที่กำหนด".to_string())
}

pub fn compute_sha256(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

#[cfg(windows)]
fn available_disk_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let mut wide: Vec<u16> = dir.as_os_str().encode_wide().collect();
    wide.push(0);
    let mut free_bytes: u64 = 0;
    // SAFETY: wide is null-terminated UTF-16 and free_bytes is valid stack memory.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free_bytes),
            None,
            None,
        )
    };
    if ok.is_ok() {
        Some(free_bytes)
    } else {
        None
    }
}

#[cfg(not(windows))]
fn available_disk_bytes(_dir: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn temp_models_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "openpood_model_mgr_{tag}_{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sha256_hex(data: &[u8]) -> &'static str {
        let digest = Sha256::digest(data);
        let mut s = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write;
            let _ = write!(&mut s, "{b:02x}");
        }
        Box::leak(s.into_boxed_str())
    }

    async fn spawn_mock_server(payload: Vec<u8>, support_range: bool, delay_ms: u64) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req_buf = [0u8; 2048];
                let n = sock.read(&mut req_buf).await.unwrap_or(0);
                let req_str = String::from_utf8_lossy(&req_buf[..n]);
                let mut offset = 0usize;
                if support_range {
                    for line in req_str.lines() {
                        if let Some(rest) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            if let Some(start) = rest.split('-').next() {
                                offset = start.trim().parse::<usize>().unwrap_or(0);
                            }
                        }
                    }
                }

                let (status_line, slice) = if support_range && offset > 0 && offset < payload.len() {
                    ("HTTP/1.1 206 Partial Content", &payload[offset..])
                } else {
                    ("HTTP/1.1 200 OK", &payload[..])
                };

                let header = format!(
                    "{status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    slice.len()
                );
                let _ = sock.write_all(header.as_bytes()).await;
                for chunk in slice.chunks(4096) {
                    if delay_ms > 0 {
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    }
                    if sock.write_all(chunk).await.is_err() {
                        break;
                    }
                }
                let _ = sock.shutdown().await;
            }
        });
        format!("http://{addr}/model.bin")
    }

    fn single_file_test_model(payload_len: usize, sha256: &'static str) -> CatalogModel {
        let artifacts: &'static [ModelArtifact] = Box::leak(Box::new([ModelArtifact {
            remote_path: "ggml-small-q5_1.bin",
            local_name: "ggml-small-q5_1.bin",
            size_bytes: payload_len as u64,
            sha256,
        }]));
        CatalogModel {
            id: "small-q5_1",
            filename: "ggml-small-q5_1.bin",
            repo_prefix: crate::models::catalog::WHISPER_CPP_PREFIX,
            label: "Small",
            description: "test",
            size_bytes: payload_len as u64,
            ram_mb: 500,
            recommended: false,
            forced_language: None,
            engine_kind: EngineKind::WhisperGgml,
            artifacts,
            license: crate::models::catalog::ModelLicense {
                id: "MIT",
                attribution: "Test",
                source_url: "https://huggingface.co/ggerganov/whisper.cpp",
                notice: None,
            },
        }
    }

    fn multi_file_test_model(
        id: &'static str,
        artifacts: &'static [ModelArtifact],
    ) -> CatalogModel {
        let total: u64 = artifacts.iter().map(|a| a.size_bytes).sum();
        CatalogModel {
            id,
            filename: id,
            repo_prefix: "https://huggingface.co/example/test-onnx/resolve/main/",
            label: "Test ONNX Bundle",
            description: "multi-file test",
            size_bytes: total,
            ram_mb: 256,
            recommended: false,
            forced_language: Some("th"),
            engine_kind: EngineKind::PaxaOnnx,
            artifacts,
            license: crate::models::catalog::ModelLicense {
                id: "CC-BY-SA-4.0",
                attribution: "Example",
                source_url: "https://huggingface.co/example/test-onnx",
                notice: Some("Attribution required"),
            },
        }
    }

    #[tokio::test]
    async fn download_verifies_sha256_and_renames_atomically() {
        let dir = temp_models_dir("ok");
        let mgr = ModelManager::with_dir(dir.clone());
        let payload = vec![0x42u8; 32 * 1024];
        let model = single_file_test_model(payload.len(), sha256_hex(&payload));
        let url = spawn_mock_server(payload.clone(), true, 0).await;

        let mut events = Vec::new();
        let info = mgr
            .download_from_urls(&Client::new(), &model, &[url], |ev| events.push(ev))
            .await
            .expect("download should succeed");

        assert!(info.installed);
        assert_eq!(info.engine_kind, EngineKind::WhisperGgml);
        assert_eq!(info.license_id, "MIT");
        assert!(!mgr.part_path(model.id).exists());
        assert_eq!(fs::read(mgr.model_path(model.id)).unwrap(), payload);
        assert!(events.iter().any(|e| e.state == LocalModelProgressState::Downloading));
        assert!(events.iter().any(|e| e.state == LocalModelProgressState::Verifying));
        assert_eq!(events.last().unwrap().state, LocalModelProgressState::Ready);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn download_resumes_from_part_file_with_range_206() {
        let dir = temp_models_dir("resume");
        let mgr = ModelManager::with_dir(dir.clone());
        let payload: Vec<u8> = (0..(24 * 1024)).map(|i| (i % 251) as u8).collect();
        let model = single_file_test_model(payload.len(), sha256_hex(&payload));

        // Pre-populate first 10 KB as an interrupted .part file.
        fs::write(mgr.part_path(model.id), &payload[..10_240]).unwrap();
        let url = spawn_mock_server(payload.clone(), true, 0).await;

        let info = mgr
            .download_from_urls(&Client::new(), &model, &[url], |_| {})
            .await
            .expect("resumed download should succeed");

        assert!(info.installed);
        assert_eq!(fs::read(mgr.model_path(model.id)).unwrap(), payload);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn sha256_mismatch_removes_part_file_and_errors() {
        let dir = temp_models_dir("badsha");
        let mgr = ModelManager::with_dir(dir.clone());
        let payload = vec![0x99u8; 8 * 1024];
        let model = single_file_test_model(
            payload.len(),
            "0000000000000000000000000000000000000000000000000000000000000000",
        );
        let url = spawn_mock_server(payload, true, 0).await;

        let err = mgr
            .download_from_urls(&Client::new(), &model, &[url], |_| {})
            .await
            .unwrap_err();
        assert!(err.contains("SHA-256"));
        assert!(!mgr.part_path(model.id).exists());
        assert!(!mgr.model_path(model.id).exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn cancel_works_while_the_server_is_silent() {
        // Silent before the headers, then silent in the middle of the body.
        for prefix in ["", "HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nabc"] {
            let dir = temp_models_dir("cancel_stall");
            let mgr = Arc::new(ModelManager::with_dir(dir.clone()));
            let payload = vec![0x11u8; 1000];
            let model = single_file_test_model(payload.len(), sha256_hex(&payload));
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/m.bin", listener.local_addr().unwrap());
            tokio::spawn(async move {
                let (mut sock, _) = listener.accept().await.unwrap();
                let _ = sock.read(&mut [0u8; 2048]).await;
                let _ = sock.write_all(prefix.as_bytes()).await;
                tokio::time::sleep(Duration::from_secs(30)).await;
            });
            let mgr_cancel = mgr.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(100)).await;
                mgr_cancel.cancel_download("small-q5_1");
            });

            let mut last_state = None;
            let client = Client::new();
            let urls = [url];
            let download = mgr.download_from_urls(&client, &model, &urls, |ev| {
                last_state = Some(ev.state);
            });
            let res = tokio::time::timeout(Duration::from_secs(3), download)
                .await
                .expect("cancel must not wait for the server");

            assert_eq!(res.err().as_deref(), Some(DOWNLOAD_CANCELLED_MSG));
            assert_eq!(last_state, Some(LocalModelProgressState::Cancelled));
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[tokio::test]
    async fn cancel_stops_download_and_keeps_part_for_resume() {
        let dir = temp_models_dir("cancel");
        let mgr = Arc::new(ModelManager::with_dir(dir.clone()));
        let payload = vec![0x11u8; 64 * 1024];
        let model = single_file_test_model(payload.len(), sha256_hex(&payload));
        let url = spawn_mock_server(payload, true, 30).await;

        let mgr_cancel = mgr.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(60)).await;
            mgr_cancel.cancel_download("small-q5_1");
        });

        let mut last_state = None;
        let res = mgr
            .download_from_urls(&Client::new(), &model, &[url], |ev| {
                last_state = Some(ev.state);
            })
            .await;

        assert!(res.is_err());
        assert_eq!(last_state, Some(LocalModelProgressState::Cancelled));
        assert!(mgr.part_path("small-q5_1").exists());
        assert!(!mgr.model_path("small-q5_1").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    async fn spawn_not_found_server() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req_buf = [0u8; 2048];
                let _ = sock.read(&mut req_buf).await;
                let resp =
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });
        format!("http://{addr}/model.bin")
    }

    type EventRow = (LocalModelProgressState, u64, u64, Option<String>);

    /// Runs one download and returns its result and every event except the
    /// time-throttled progress ticks (the only events with a non-zero speed).
    async fn run_and_record(
        mgr: &ModelManager,
        model: &CatalogModel,
        urls: &[String],
        cancel_on_start: bool,
    ) -> (Result<(), String>, Vec<EventRow>) {
        let mut rows = Vec::new();
        let res = mgr
            .download_from_urls(&Client::new(), model, urls, |ev| {
                assert_eq!(ev.model_id, model.id);
                if cancel_on_start && ev.state == LocalModelProgressState::Downloading {
                    mgr.cancel_download(model.id);
                }
                if ev.speed_bps == 0 {
                    rows.push((ev.state, ev.downloaded_bytes, ev.total_bytes, ev.error));
                }
            })
            .await
            .map(|_| ());
        (res, rows)
    }

    #[tokio::test]
    async fn download_event_sequences_are_stable() {
        use LocalModelProgressState::{Cancelled, Downloading, Error, Ready, Verifying};
        let dir = temp_models_dir("events");
        let mgr = ModelManager::with_dir(dir.clone());
        let payload = vec![0x21u8; 8 * 1024];
        let len = payload.len() as u64;
        let good = single_file_test_model(payload.len(), sha256_hex(&payload));

        // Success, then already installed.
        let url = spawn_mock_server(payload.clone(), true, 0).await;
        let (res, rows) = run_and_record(&mgr, &good, &[url], false).await;
        assert_eq!(res, Ok(()));
        assert_eq!(
            rows,
            vec![
                (Downloading, 0, len, None),
                (Verifying, len, len, None),
                (Ready, len, len, None),
            ]
        );
        let (res, rows) = run_and_record(&mgr, &good, &[String::new()], false).await;
        assert_eq!(res, Ok(()));
        assert_eq!(rows, vec![(Ready, len, len, None)]);
        fs::remove_file(mgr.model_path(good.id)).unwrap();

        // SHA-256 mismatch and size mismatch.
        let bad_sha = single_file_test_model(
            payload.len(),
            "0000000000000000000000000000000000000000000000000000000000000000",
        );
        let bad_size = single_file_test_model(payload.len() + 1, sha256_hex(&payload));
        for model in [bad_sha, bad_size] {
            let total = model.size_bytes;
            let url = spawn_mock_server(payload.clone(), true, 0).await;
            let (res, rows) = run_and_record(&mgr, &model, &[url], false).await;
            assert_eq!(
                rows,
                vec![
                    (Downloading, 0, total, None),
                    (Verifying, len, total, None),
                    (Error, 0, total, res.err()),
                ]
            );
            assert!(!mgr.part_path(model.id).exists());
        }

        // Cancel mid-download: Cancelled carries no error but the call fails.
        let url = spawn_mock_server(payload.clone(), true, 0).await;
        let (res, rows) = run_and_record(&mgr, &good, &[url], true).await;
        assert_eq!(res, Err("ยกเลิกการดาวน์โหลดแล้ว".to_string()));
        assert_eq!(
            rows,
            vec![(Downloading, 0, len, None), (Cancelled, 0, len, None)]
        );

        // HTTP error on the second file counts the first file's bytes.
        let artifacts: &'static [ModelArtifact] = Box::leak(Box::new([
            ModelArtifact {
                remote_path: "a.onnx",
                local_name: "a.onnx",
                size_bytes: len,
                sha256: sha256_hex(&payload),
            },
            ModelArtifact {
                remote_path: "b.onnx",
                local_name: "b.onnx",
                size_bytes: len,
                sha256: sha256_hex(&payload),
            },
        ]));
        let bundle = multi_file_test_model("test-events-404", artifacts);
        let urls = [
            spawn_mock_server(payload.clone(), true, 0).await,
            spawn_not_found_server().await,
        ];
        let (res, rows) = run_and_record(&mgr, &bundle, &urls, false).await;
        let err = "เซิร์ฟเวอร์ตอบกลับผิดปกติ (HTTP 404)".to_string();
        assert_eq!(res, Err(err.clone()));
        assert_eq!(
            rows,
            vec![
                (Downloading, 0, 2 * len, None),
                (Error, len, 2 * len, Some(err))
            ]
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_rejects_when_busy_and_unloads_loaded_file_before_remove() {
        let dir = temp_models_dir("delete");
        let mgr = ModelManager::with_dir(dir.clone());
        let path = mgr.model_path("small-q5_1");
        fs::write(&path, b"fake weights").unwrap();

        // Hold an open File handle inside the loaded slot to prove unload drops it
        // before fs::remove_file (critical on Windows where open handles lock files).
        let open_file = File::open(&path).unwrap();
        mgr.set_loaded_slot(
            "small-q5_1".to_string(),
            "cpu".to_string(),
            None,
            Arc::new(open_file),
        );

        assert!(mgr.delete_model("small-q5_1", true).is_err());
        assert!(path.exists());

        mgr.delete_model("small-q5_1", false)
            .expect("delete should unload and remove locked file");
        assert!(!path.exists());
        assert!(mgr.runtime_info().loaded_model_id.is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    async fn spawn_redirect_server(target_url: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req_buf = [0u8; 2048];
                let _ = sock.read(&mut req_buf).await;
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: {target_url}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });
        format!("http://{addr}/resolve/main/model.bin")
    }

    #[tokio::test]
    async fn download_follows_302_redirect_and_preserves_range_with_no_redirect_client() {
        let dir = temp_models_dir("redirect302");
        let mgr = ModelManager::with_dir(dir.clone());
        let payload: Vec<u8> = (0..(24 * 1024)).map(|i| (i % 239) as u8).collect();
        let model = single_file_test_model(payload.len(), sha256_hex(&payload));

        // Pre-populate first 8 KB to prove Range header survives the 302 hop.
        fs::write(mgr.part_path(model.id), &payload[..8_192]).unwrap();
        let cdn_url = spawn_mock_server(payload.clone(), true, 0).await;
        let hf_url = spawn_redirect_server(cdn_url).await;

        // Match production AppState.http which uses Policy::none().
        let no_redirect_client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();

        let info = mgr
            .download_from_urls(&no_redirect_client, &model, &[hf_url], |_| {})
            .await
            .expect("download should follow 302 redirect and resume");

        assert!(info.installed);
        assert_eq!(fs::read(mgr.model_path(model.id)).unwrap(), payload);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn multi_file_bundle_downloads_verifies_all_files_and_deletes_cleanly() {
        let dir = temp_models_dir("bundle_ok");
        let mgr = ModelManager::with_dir(dir.clone());

        let enc = vec![0x12u8; 12 * 1024];
        let dec = vec![0x34u8; 8 * 1024];
        let cfg = br#"{"chars":["a","b"]}"#.to_vec();

        let artifacts: &'static [ModelArtifact] = Box::leak(Box::new([
            ModelArtifact {
                remote_path: "onnx/encoder.onnx",
                local_name: "encoder.onnx",
                size_bytes: enc.len() as u64,
                sha256: sha256_hex(&enc),
            },
            ModelArtifact {
                remote_path: "onnx/decoder.onnx",
                local_name: "decoder.onnx",
                size_bytes: dec.len() as u64,
                sha256: sha256_hex(&dec),
            },
            ModelArtifact {
                remote_path: "config.json",
                local_name: "config.json",
                size_bytes: cfg.len() as u64,
                sha256: sha256_hex(&cfg),
            },
        ]));
        let model = multi_file_test_model("test-paxa-bundle", artifacts);

        let urls = vec![
            spawn_mock_server(enc.clone(), true, 0).await,
            spawn_mock_server(dec.clone(), true, 0).await,
            spawn_mock_server(cfg.clone(), true, 0).await,
        ];

        let mut events = Vec::new();
        let info = mgr
            .download_from_urls(&Client::new(), &model, &urls, |ev| events.push(ev))
            .await
            .expect("multi-file download should succeed");

        assert!(info.installed);
        assert_eq!(info.engine_kind, EngineKind::PaxaOnnx);
        assert_eq!(info.license_id, "CC-BY-SA-4.0");
        assert_eq!(info.license_notice.as_deref(), Some("Attribution required"));
        assert!(mgr.is_model_installed(&model));

        let bdir = mgr.bundle_dir(model.id);
        assert_eq!(fs::read(bdir.join("encoder.onnx")).unwrap(), enc);
        assert_eq!(fs::read(bdir.join("decoder.onnx")).unwrap(), dec);
        assert_eq!(fs::read(bdir.join("config.json")).unwrap(), cfg);
        assert!(!bdir.join("encoder.onnx.part").exists());
        assert_eq!(events.last().unwrap().state, LocalModelProgressState::Ready);

        // Hold an open handle in loaded_slot and verify delete unloads & removes the whole dir.
        let open_file = File::open(bdir.join("encoder.onnx")).unwrap();
        mgr.set_loaded_slot(
            model.id.to_string(),
            "onnx-cpu".to_string(),
            None,
            Arc::new(open_file),
        );
        mgr.delete_catalog_model(&model, false)
            .expect("bundle delete should unload and remove dir");
        assert!(!bdir.exists());
        assert!(!mgr.is_model_installed(&model));

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn multi_file_bundle_sha256_mismatch_rolls_back_entire_bundle() {
        let dir = temp_models_dir("bundle_badsha");
        let mgr = ModelManager::with_dir(dir.clone());

        let file1 = vec![0xAAu8; 4 * 1024];
        let file2 = vec![0xBBu8; 4 * 1024];
        let file3 = vec![0xCCu8; 512];

        let artifacts: &'static [ModelArtifact] = Box::leak(Box::new([
            ModelArtifact {
                remote_path: "front.onnx",
                local_name: "front.onnx",
                size_bytes: file1.len() as u64,
                sha256: sha256_hex(&file1),
            },
            ModelArtifact {
                remote_path: "reader.onnx",
                local_name: "reader.onnx",
                size_bytes: file2.len() as u64,
                // Deliberate mismatch on the second artifact
                sha256: "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
            },
            ModelArtifact {
                remote_path: "config.json",
                local_name: "config.json",
                size_bytes: file3.len() as u64,
                sha256: sha256_hex(&file3),
            },
        ]));
        let model = multi_file_test_model("test-paxa-badsha", artifacts);

        let urls = vec![
            spawn_mock_server(file1, true, 0).await,
            spawn_mock_server(file2, true, 0).await,
            spawn_mock_server(file3, true, 0).await,
        ];

        let err = mgr
            .download_from_urls(&Client::new(), &model, &urls, |_| {})
            .await
            .unwrap_err();
        assert!(err.contains("SHA-256"), "unexpected error: {err}");
        assert!(err.contains("reader.onnx"), "error should name offending file: {err}");
        assert!(!mgr.is_model_installed(&model));
        assert!(
            !mgr.bundle_dir(model.id).exists(),
            "bundle directory must be rolled back on SHA-256 mismatch"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn multi_file_bundle_size_mismatch_rolls_back_entire_bundle() {
        let dir = temp_models_dir("bundle_badsize");
        let mgr = ModelManager::with_dir(dir.clone());

        let actual = vec![0x55u8; 1024];
        let artifacts: &'static [ModelArtifact] = Box::leak(Box::new([ModelArtifact {
            remote_path: "encoder.onnx",
            local_name: "encoder.onnx",
            size_bytes: 2048, // Server returns only 1024 bytes
            sha256: sha256_hex(&actual),
        }]));
        let model = multi_file_test_model("test-paxa-badsize", artifacts);
        let url = spawn_mock_server(actual, true, 0).await;

        let err = mgr
            .download_from_urls(&Client::new(), &model, &[url], |_| {})
            .await
            .unwrap_err();
        assert!(err.contains("encoder.onnx"), "unexpected error: {err}");
        assert!(!mgr.bundle_dir(model.id).exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn artifact_paths_reject_traversal_and_separator_segments() {
        let dir = temp_models_dir("pathguard");
        let mgr = ModelManager::with_dir(dir.clone());
        let good_art = ModelArtifact {
            remote_path: "encoder.onnx",
            local_name: "encoder.onnx",
            size_bytes: 10,
            sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        };
        for bad_name in ["../escape.onnx", "sub/file.onnx", r"sub\file.onnx", "", ".", "..", "C:evil"] {
            let bad_art = ModelArtifact {
                local_name: bad_name,
                ..good_art
            };
            let arts: &'static [ModelArtifact] = Box::leak(Box::new([bad_art]));
            let model = multi_file_test_model("valid-id", arts);
            assert!(mgr.artifact_final_path(&model, &bad_art).is_err(), "should reject {bad_name}");
            assert!(mgr.artifact_part_path(&model, &bad_art).is_err(), "should reject {bad_name}");
        }
        let good_arts: &'static [ModelArtifact] = Box::leak(Box::new([good_art]));
        for bad_id in ["../outside", "a/b", r"a\b", "..", ""] {
            let model = multi_file_test_model(bad_id, good_arts);
            assert!(mgr.artifact_final_path(&model, &good_art).is_err(), "should reject id {bad_id}");
            assert!(mgr.artifact_part_path(&model, &good_art).is_err(), "should reject id {bad_id}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn redirect_target_rejects_https_to_http_downgrade_and_resolves_relative() {
        let base = Url::parse("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/a.bin")
            .unwrap();
        let rel = resolve_redirect_target(&base, "/api/resolve-cache/models/a.bin", true).unwrap();
        assert_eq!(
            rel.as_str(),
            "https://huggingface.co/api/resolve-cache/models/a.bin"
        );
        let abs = resolve_redirect_target(&base, "https://cas-bridge.xethub.hf.co/blob/1", true)
            .unwrap();
        assert_eq!(abs.scheme(), "https");
        assert!(resolve_redirect_target(&base, "http://evil.example.com/a.bin", true).is_err());
    }
}
