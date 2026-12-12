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

use super::catalog::{download_url, find_model, validate_download_url, CatalogModel, CATALOG};
use crate::storage;

const PROGRESS_THROTTLE: Duration = Duration::from_millis(150);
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

    pub fn list_models(&self) -> Vec<LocalModelInfo> {
        let active = self.active_downloads.lock();
        CATALOG
            .iter()
            .map(|m| self.info_for(m, active.contains_key(m.id)))
            .collect()
    }

    fn info_for(&self, m: &CatalogModel, downloading: bool) -> LocalModelInfo {
        let final_path = self.model_path(m.id);
        let part_path = self.part_path(m.id);
        let installed = final_path.is_file();
        let partial_bytes = if installed {
            0
        } else {
            fs::metadata(&part_path).map(|meta| meta.len()).unwrap_or(0)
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
            file_path: if installed {
                Some(final_path.to_string_lossy().into_owned())
            } else {
                None
            },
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
        if find_model(model_id).is_none() {
            return Err(format!("ไม่พบโมเดล '{model_id}' ในรายการ"));
        }
        if runs_busy {
            return Err("ไม่สามารถลบโมเดลได้ขณะกำลังถอดเสียง กรุณารอให้เสร็จก่อนแล้วลองใหม่".to_string());
        }
        if self.active_downloads.lock().contains_key(model_id) {
            return Err("กรุณายกเลิกการดาวน์โหลดก่อนลบโมเดล".to_string());
        }

        // Unload before removing file to avoid Windows file lock errors.
        let is_loaded = self
            .loaded_slot
            .lock()
            .as_ref()
            .map(|s| s.model_id == model_id)
            .unwrap_or(false);
        if is_loaded {
            self.unload_model();
        }

        let final_path = self.model_path(model_id);
        if final_path.exists() {
            fs::remove_file(&final_path)
                .map_err(|e| format!("ลบไฟล์โมเดลไม่สำเร็จ: {e}"))?;
        }
        let part_path = self.part_path(model_id);
        if part_path.exists() {
            fs::remove_file(&part_path)
                .map_err(|e| format!("ลบไฟล์ดาวน์โหลดชั่วคราวไม่สำเร็จ: {e}"))?;
        }
        Ok(())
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
        let url = download_url(model);
        validate_download_url(&url)?;
        self.download_from_url(http, model, &url, emit).await
    }

    async fn download_from_url<F>(
        &self,
        http: &Client,
        model: &CatalogModel,
        url: &str,
        mut emit: F,
    ) -> Result<LocalModelInfo, String>
    where
        F: FnMut(LocalModelProgress),
    {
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

        let final_path = self.model_path(model.id);
        if final_path.is_file() {
            let info = self.info_for(model, false);
            emit(LocalModelProgress {
                model_id: model.id.to_string(),
                state: LocalModelProgressState::Ready,
                downloaded_bytes: model.size_bytes,
                total_bytes: model.size_bytes,
                speed_bps: 0,
                error: None,
            });
            return Ok(info);
        }

        let part_path = self.part_path(model.id);
        let existing_len = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);

        // Pre-flight free disk space check: require >= remaining * 1.15.
        let remaining_estimate = model.size_bytes.saturating_sub(existing_len);
        let required_bytes = ((remaining_estimate as f64) * 1.15).ceil() as u64;
        if let Some(available) = available_disk_bytes(&self.models_dir) {
            if available < required_bytes {
                let err = format!(
                    "พื้นที่ดิสก์ไม่เพียงพอ (ต้องการอย่างน้อย {} MB, เหลือ {} MB)",
                    (required_bytes / (1024 * 1024)).max(1),
                    available / (1024 * 1024)
                );
                emit(LocalModelProgress {
                    model_id: model.id.to_string(),
                    state: LocalModelProgressState::Error,
                    downloaded_bytes: existing_len,
                    total_bytes: model.size_bytes,
                    speed_bps: 0,
                    error: Some(err.clone()),
                });
                return Err(err);
            }
        }

        let mut downloaded = existing_len;
        let total_bytes = model.size_bytes;

        if existing_len < total_bytes {
            let resp = send_following_redirects(http, url, existing_len)
                .await
                .map_err(|err| {
                    emit(LocalModelProgress {
                        model_id: model.id.to_string(),
                        state: LocalModelProgressState::Error,
                        downloaded_bytes: downloaded,
                        total_bytes,
                        speed_bps: 0,
                        error: Some(err.clone()),
                    });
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
                downloaded = 0;
                File::create(&part_path)
                    .map_err(|e| format!("สร้างไฟล์ชั่วคราวไม่สำเร็จ: {e}"))?
            } else {
                let err = format!("เซิร์ฟเวอร์ตอบกลับผิดปกติ (HTTP {})", status.as_u16());
                emit(LocalModelProgress {
                    model_id: model.id.to_string(),
                    state: LocalModelProgressState::Error,
                    downloaded_bytes: downloaded,
                    total_bytes,
                    speed_bps: 0,
                    error: Some(err.clone()),
                });
                return Err(err);
            };

            let started_at = Instant::now();
            let session_start_bytes = downloaded;
            let mut last_emit = Instant::now();

            emit(LocalModelProgress {
                model_id: model.id.to_string(),
                state: LocalModelProgressState::Downloading,
                downloaded_bytes: downloaded,
                total_bytes,
                speed_bps: 0,
                error: None,
            });

            let mut stream = resp.bytes_stream();
            while let Some(chunk_res) = stream.next().await {
                if cancel_flag.load(Ordering::SeqCst) {
                    let _ = file.flush();
                    let err = "ยกเลิกการดาวน์โหลดแล้ว".to_string();
                    emit(LocalModelProgress {
                        model_id: model.id.to_string(),
                        state: LocalModelProgressState::Cancelled,
                        downloaded_bytes: downloaded,
                        total_bytes,
                        speed_bps: 0,
                        error: None,
                    });
                    return Err(err);
                }

                let chunk = chunk_res.map_err(|e| {
                    let err = format!("การดาวน์โหลดขัดข้องกลางทาง: {e}");
                    emit(LocalModelProgress {
                        model_id: model.id.to_string(),
                        state: LocalModelProgressState::Error,
                        downloaded_bytes: downloaded,
                        total_bytes,
                        speed_bps: 0,
                        error: Some(err.clone()),
                    });
                    err
                })?;

                file.write_all(&chunk).map_err(|e| {
                    let err = format!("เขียนไฟล์โมเดลลงดิสก์ไม่สำเร็จ: {e}");
                    emit(LocalModelProgress {
                        model_id: model.id.to_string(),
                        state: LocalModelProgressState::Error,
                        downloaded_bytes: downloaded,
                        total_bytes,
                        speed_bps: 0,
                        error: Some(err.clone()),
                    });
                    err
                })?;

                downloaded += chunk.len() as u64;

                if last_emit.elapsed() >= PROGRESS_THROTTLE {
                    let elapsed_sec = started_at.elapsed().as_secs_f64().max(0.001);
                    let speed_bps = ((downloaded - session_start_bytes) as f64 / elapsed_sec) as u64;
                    emit(LocalModelProgress {
                        model_id: model.id.to_string(),
                        state: LocalModelProgressState::Downloading,
                        downloaded_bytes: downloaded,
                        total_bytes,
                        speed_bps,
                        error: None,
                    });
                    last_emit = Instant::now();
                }
            }

            file.flush()
                .map_err(|e| format!("บันทึกไฟล์ชั่วคราวไม่สำเร็จ: {e}"))?;
        }

        if cancel_flag.load(Ordering::SeqCst) {
            emit(LocalModelProgress {
                model_id: model.id.to_string(),
                state: LocalModelProgressState::Cancelled,
                downloaded_bytes: downloaded,
                total_bytes,
                speed_bps: 0,
                error: None,
            });
            return Err("ยกเลิกการดาวน์โหลดแล้ว".to_string());
        }

        emit(LocalModelProgress {
            model_id: model.id.to_string(),
            state: LocalModelProgressState::Verifying,
            downloaded_bytes: downloaded,
            total_bytes,
            speed_bps: 0,
            error: None,
        });

        let part_for_hash = part_path.clone();
        let actual_sha = tokio::task::spawn_blocking(move || compute_sha256(&part_for_hash))
            .await
            .map_err(|e| format!("ตรวจ checksum ไม่สำเร็จ: {e}"))?
            .map_err(|e| format!("อ่านไฟล์เพื่อตรวจ SHA-256 ไม่สำเร็จ: {e}"))?;

        if !actual_sha.eq_ignore_ascii_case(model.sha256) {
            let _ = fs::remove_file(&part_path);
            let err = "ไฟล์โมเดลที่ดาวน์โหลดไม่ผ่านการตรวจสอบความถูกต้อง (SHA-256 ไม่ตรง) ระบบได้ลบไฟล์ชั่วคราวแล้ว กรุณาดาวน์โหลดใหม่อีกครั้ง".to_string();
            emit(LocalModelProgress {
                model_id: model.id.to_string(),
                state: LocalModelProgressState::Error,
                downloaded_bytes: 0,
                total_bytes,
                speed_bps: 0,
                error: Some(err.clone()),
            });
            return Err(err);
        }

        if final_path.exists() {
            let _ = fs::remove_file(&final_path);
        }
        fs::rename(&part_path, &final_path)
            .map_err(|e| format!("ย้ายไฟล์โมเดลที่ตรวจสอบแล้วไม่สำเร็จ: {e}"))?;

        emit(LocalModelProgress {
            model_id: model.id.to_string(),
            state: LocalModelProgressState::Ready,
            downloaded_bytes: total_bytes,
            total_bytes,
            speed_bps: 0,
            error: None,
        });

        Ok(self.info_for(model, false))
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

    #[tokio::test]
    async fn download_verifies_sha256_and_renames_atomically() {
        let dir = temp_models_dir("ok");
        let mgr = ModelManager::with_dir(dir.clone());
        let payload = vec![0x42u8; 32 * 1024];
        let model = CatalogModel {
            id: "small-q5_1",
            filename: "ggml-small-q5_1.bin",
            repo_prefix: crate::models::catalog::WHISPER_CPP_PREFIX,
            label: "Small",
            description: "test",
            size_bytes: payload.len() as u64,
            ram_mb: 500,
            sha256: sha256_hex(&payload),
            recommended: false,
            forced_language: None,
        };
        let url = spawn_mock_server(payload.clone(), true, 0).await;

        let mut events = Vec::new();
        let info = mgr
            .download_from_url(&Client::new(), &model, &url, |ev| events.push(ev))
            .await
            .expect("download should succeed");

        assert!(info.installed);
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
        let model = CatalogModel {
            id: "small-q5_1",
            filename: "ggml-small-q5_1.bin",
            repo_prefix: crate::models::catalog::WHISPER_CPP_PREFIX,
            label: "Small",
            description: "test",
            size_bytes: payload.len() as u64,
            ram_mb: 500,
            sha256: sha256_hex(&payload),
            recommended: false,
            forced_language: None,
        };

        // Pre-populate first 10 KB as an interrupted .part file.
        fs::write(mgr.part_path(model.id), &payload[..10_240]).unwrap();
        let url = spawn_mock_server(payload.clone(), true, 0).await;

        let info = mgr
            .download_from_url(&Client::new(), &model, &url, |_| {})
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
        let model = CatalogModel {
            id: "small-q5_1",
            filename: "ggml-small-q5_1.bin",
            repo_prefix: crate::models::catalog::WHISPER_CPP_PREFIX,
            label: "Small",
            description: "test",
            size_bytes: payload.len() as u64,
            ram_mb: 500,
            sha256: "0000000000000000000000000000000000000000000000000000000000000000",
            recommended: false,
            forced_language: None,
        };
        let url = spawn_mock_server(payload, true, 0).await;

        let err = mgr
            .download_from_url(&Client::new(), &model, &url, |_| {})
            .await
            .unwrap_err();
        assert!(err.contains("SHA-256"));
        assert!(!mgr.part_path(model.id).exists());
        assert!(!mgr.model_path(model.id).exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn cancel_stops_download_and_keeps_part_for_resume() {
        let dir = temp_models_dir("cancel");
        let mgr = Arc::new(ModelManager::with_dir(dir.clone()));
        let payload = vec![0x11u8; 64 * 1024];
        let model = CatalogModel {
            id: "small-q5_1",
            filename: "ggml-small-q5_1.bin",
            repo_prefix: crate::models::catalog::WHISPER_CPP_PREFIX,
            label: "Small",
            description: "test",
            size_bytes: payload.len() as u64,
            ram_mb: 500,
            sha256: sha256_hex(&payload),
            recommended: false,
            forced_language: None,
        };
        let url = spawn_mock_server(payload, true, 30).await;

        let mgr_cancel = mgr.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(60)).await;
            mgr_cancel.cancel_download("small-q5_1");
        });

        let mut last_state = None;
        let res = mgr
            .download_from_url(&Client::new(), &model, &url, |ev| {
                last_state = Some(ev.state);
            })
            .await;

        assert!(res.is_err());
        assert_eq!(last_state, Some(LocalModelProgressState::Cancelled));
        assert!(mgr.part_path("small-q5_1").exists());
        assert!(!mgr.model_path("small-q5_1").exists());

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
        let model = CatalogModel {
            id: "small-q5_1",
            filename: "ggml-small-q5_1.bin",
            repo_prefix: crate::models::catalog::WHISPER_CPP_PREFIX,
            label: "Small",
            description: "test",
            size_bytes: payload.len() as u64,
            ram_mb: 500,
            sha256: sha256_hex(&payload),
            recommended: false,
            forced_language: None,
        };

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
            .download_from_url(&no_redirect_client, &model, &hf_url, |_| {})
            .await
            .expect("download should follow 302 redirect and resume");

        assert!(info.installed);
        assert_eq!(fs::read(mgr.model_path(model.id)).unwrap(), payload);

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
