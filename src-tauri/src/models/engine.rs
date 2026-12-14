use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use ort::environment::Environment;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use super::catalog::{find_model, EngineKind};
use super::manager::ModelManager;
use super::onnx_fastconformer::FastConformerSessions;
use super::onnx_paxa::PaxaSessions;
use super::onnx_visai::VisaiSessions;
use crate::storage::settings::ComputeDevice;

pub(crate) fn resolve_inference_language(
    model_id: &str,
    requested: Option<&str>,
) -> Option<String> {
    if let Some(forced) = find_model(model_id).and_then(|m| m.forced_language) {
        return Some(forced.to_string());
    }
    requested
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "auto")
        .map(str::to_string)
}

unsafe extern "C" fn abort_callback_trampoline(user_data: *mut c_void) -> bool {
    if user_data.is_null() {
        return false;
    }
    let flag = unsafe { &*(user_data as *const AtomicBool) };
    flag.load(Ordering::SeqCst)
}

pub struct LocalTranscribeRequest {
    pub model_id: String,
    pub compute_device: ComputeDevice,
    pub language: Option<String>,
    pub initial_prompt: String,
    pub samples: Vec<f32>,
    pub abort: Arc<AtomicBool>,
}

/// Thin internal backend boundary so alternative local runtimes (e.g. ONNX/ort)
/// can be swapped without touching callers.
pub trait LocalSttBackend {
    fn transcribe(
        &self,
        req: LocalTranscribeRequest,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;
}

pub struct WhisperEngine {
    manager: Arc<ModelManager>,
}

impl WhisperEngine {
    pub fn new(manager: Arc<ModelManager>) -> Self {
        Self { manager }
    }

    fn cpu_threads() -> i32 {
        std::thread::available_parallelism()
            .map(|n| n.get().min(8) as i32)
            .unwrap_or(4)
    }

    fn vulkan_available() -> bool {
        #[cfg(feature = "local-vulkan")]
        {
            !whisper_rs::vulkan::list_devices().is_empty()
        }
        #[cfg(not(feature = "local-vulkan"))]
        {
            false
        }
    }

    fn load_context(path: &PathBuf, use_gpu: bool) -> Result<Arc<WhisperContext>, String> {
        let mut params = WhisperContextParameters::default();
        params.use_gpu(use_gpu);
        if use_gpu {
            params.flash_attn(true);
        }
        let path_str = path
            .to_str()
            .ok_or_else(|| "เส้นทางไฟล์โมเดลไม่รองรับ UTF-8".to_string())?;
        WhisperContext::new_with_params(path_str, params)
            .map(Arc::new)
            .map_err(|e| format!("{e:?}"))
    }

    fn run_inference(
        ctx: &WhisperContext,
        samples: &[f32],
        language: Option<&str>,
        initial_prompt: &str,
        abort: Arc<AtomicBool>,
    ) -> Result<String, String> {
        if abort.load(Ordering::SeqCst) {
            return Err("ยกเลิกการทำงานแล้ว".to_string());
        }

        let mut state = ctx
            .create_state()
            .map_err(|e| format!("สร้าง whisper state ไม่สำเร็จ: {e:?}"))?;

        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_n_threads(Self::cpu_threads());
        params.set_translate(false);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);

        if let Some(lang) = language.filter(|l| !l.is_empty() && *l != "auto") {
            params.set_language(Some(lang));
        } else {
            params.set_language(None);
        }
        if !initial_prompt.trim().is_empty() {
            params.set_initial_prompt(initial_prompt);
        }

        // Work around whisper-rs 0.16.0 UB/leak in `set_abort_callback_safe`
        // (double-boxes `dyn FnMut` but instantiates `trampoline::<F>`).
        // `abort` stays alive on the stack for the entire `state.full(...)` call.
        let abort_ptr = Arc::as_ptr(&abort) as *mut c_void;
        unsafe {
            params.set_abort_callback(Some(abort_callback_trampoline));
            params.set_abort_callback_user_data(abort_ptr);
        }

        state
            .full(params, samples)
            .map_err(|e| format!("{e:?}"))?;

        if abort.load(Ordering::SeqCst) {
            return Err("ยกเลิกการทำงานแล้ว".to_string());
        }

        let mut out = String::new();
        for segment in state.as_iter() {
            if let Ok(text) = segment.to_str_lossy() {
                out.push_str(&text);
            }
        }
        Ok(out.trim().to_string())
    }
}

impl LocalSttBackend for WhisperEngine {
    async fn transcribe(&self, req: LocalTranscribeRequest) -> Result<String, String> {
        let model_path = self.manager.model_path(&req.model_id);
        if !model_path.is_file() {
            return Err(format!(
                "ยังไม่ได้ดาวน์โหลดโมเดลออฟไลน์ '{}' กรุณาเปิดหน้าตั้งค่าเพื่อดาวน์โหลดก่อนใช้งาน",
                req.model_id
            ));
        }
        if req.abort.load(Ordering::SeqCst) {
            return Err("ยกเลิกการทำงานแล้ว".to_string());
        }

        let effective_language =
            resolve_inference_language(&req.model_id, req.language.as_deref());
        let manager = self.manager.clone();
        tokio::task::spawn_blocking(move || -> Result<String, String> {
            let required_backend = match req.compute_device {
                ComputeDevice::Cpu => Some("cpu"),
                ComputeDevice::Gpu => Some("vulkan"),
                ComputeDevice::Auto => None,
            };

            let (mut ctx, mut active_backend) = if let Some((handle, backend)) =
                manager.get_loaded_handle(&req.model_id, required_backend)
            {
                if let Ok(ctx) = handle.downcast::<WhisperContext>() {
                    (ctx, backend)
                } else {
                    manager.unload_model();
                    load_with_fallback(&manager, &req.model_id, &model_path, req.compute_device)?
                }
            } else {
                // Single-slot VRAM guard: drop any previous context before loading.
                manager.unload_model();
                load_with_fallback(&manager, &req.model_id, &model_path, req.compute_device)?
            };

            let res = WhisperEngine::run_inference(
                &ctx,
                &req.samples,
                effective_language.as_deref(),
                &req.initial_prompt,
                req.abort.clone(),
            );

            match res {
                Ok(text) => Ok(text),
                Err(err) => {
                    if req.abort.load(Ordering::SeqCst) {
                        return Err(crate::runtime::CANCELLED_MSG.to_string());
                    }
                    // Tier-2 defensive fallback: if GPU inference failed under Auto, drop GPU
                    // context immediately and retry once on CPU AVX2.
                    if active_backend == "vulkan" && req.compute_device == ComputeDevice::Auto {
                        drop(ctx);
                        manager.unload_model();
                        let cpu_ctx = WhisperEngine::load_context(&model_path, false)
                            .map_err(|cpu_err| {
                                format!("รันบน Vulkan GPU ไม่สำเร็จ ({err}) และสลับ CPU ไม่สำเร็จ ({cpu_err})")
                            })?;
                        manager.set_loaded_slot(
                            req.model_id.clone(),
                            "cpu".to_string(),
                            Some(format!("รันบน Vulkan GPU ไม่สำเร็จ สลับใช้ CPU อัตโนมัติ ({err})")),
                            cpu_ctx.clone(),
                        );
                        ctx = cpu_ctx;
                        active_backend = "cpu".to_string();
                        let _ = active_backend;
                        let abort_for_cpu = req.abort.clone();
                        WhisperEngine::run_inference(
                            &ctx,
                            &req.samples,
                            effective_language.as_deref(),
                            &req.initial_prompt,
                            req.abort,
                        )
                        .map_err(|cpu_err| {
                            if abort_for_cpu.load(Ordering::SeqCst) {
                                crate::runtime::CANCELLED_MSG.to_string()
                            } else {
                                format!("ถอดเสียงแบบออฟไลน์ไม่สำเร็จ (CPU fallback): {cpu_err}")
                            }
                        })
                    } else {
                        Err(format!("ถอดเสียงแบบออฟไลน์ไม่สำเร็จ ({active_backend}): {err}"))
                    }
                }
            }
        })
        .await
        .map_err(|e| format!("เกิดข้อผิดพลาดในเธรดถอดเสียงออฟไลน์: {e}"))?
    }
}

fn load_with_fallback(
    manager: &ModelManager,
    model_id: &str,
    model_path: &PathBuf,
    device: ComputeDevice,
) -> Result<(Arc<WhisperContext>, String), String> {
    match device {
        ComputeDevice::Cpu => {
            let ctx = WhisperEngine::load_context(model_path, false)
                .map_err(|e| format!("โหลดโมเดลบน CPU ไม่สำเร็จ: {e}"))?;
            manager.set_loaded_slot(
                model_id.to_string(),
                "cpu".to_string(),
                None,
                ctx.clone(),
            );
            Ok((ctx, "cpu".to_string()))
        }
        ComputeDevice::Gpu => {
            if !WhisperEngine::vulkan_available() {
                return Err("ไม่พบอุปกรณ์ Vulkan GPU ที่รองรับบนเครื่องนี้ กรุณาเลือกโหมด Auto หรือ CPU".to_string());
            }
            let ctx = WhisperEngine::load_context(model_path, true)
                .map_err(|e| format!("โหลดโมเดลบน Vulkan GPU ไม่สำเร็จ: {e}"))?;
            manager.set_loaded_slot(
                model_id.to_string(),
                "vulkan".to_string(),
                None,
                ctx.clone(),
            );
            Ok((ctx, "vulkan".to_string()))
        }
        ComputeDevice::Auto => {
            if WhisperEngine::vulkan_available() {
                match WhisperEngine::load_context(model_path, true) {
                    Ok(ctx) => {
                        manager.set_loaded_slot(
                            model_id.to_string(),
                            "vulkan".to_string(),
                            None,
                            ctx.clone(),
                        );
                        return Ok((ctx, "vulkan".to_string()));
                    }
                    Err(gpu_err) => {
                        let ctx = WhisperEngine::load_context(model_path, false).map_err(|e| {
                            format!("โหลดโมเดลไม่สำเร็จทั้ง GPU ({gpu_err}) และ CPU ({e})")
                        })?;
                        manager.set_loaded_slot(
                            model_id.to_string(),
                            "cpu".to_string(),
                            Some(format!("โหลด Vulkan GPU ไม่สำเร็จ สลับใช้ CPU อัตโนมัติ ({gpu_err})")),
                            ctx.clone(),
                        );
                        return Ok((ctx, "cpu".to_string()));
                    }
                }
            }
            let ctx = WhisperEngine::load_context(model_path, false)
                .map_err(|e| format!("โหลดโมเดลบน CPU ไม่สำเร็จ: {e}"))?;
            manager.set_loaded_slot(
                model_id.to_string(),
                "cpu".to_string(),
                Some("ไม่พบอุปกรณ์ Vulkan GPU ใช้โหมด CPU อัตโนมัติ".to_string()),
                ctx.clone(),
            );
            Ok((ctx, "cpu".to_string()))
        }
    }
}

/// CPU-only ONNX Runtime (`ort`) backend entry point.
/// Phase 1 provides the verified runtime session builder, single-slot `LoadedSlot` compatibility,
/// and dispatcher wiring; Phase 2/3 plug in Paxa PoopeyASR-50M and FastConformer pipelines.
pub struct OnnxEngine {
    manager: Arc<ModelManager>,
    engine_kind: EngineKind,
}

impl OnnxEngine {
    pub fn new(manager: Arc<ModelManager>, engine_kind: EngineKind) -> Self {
        Self {
            manager,
            engine_kind,
        }
    }

    pub fn cpu_threads() -> usize {
        std::thread::available_parallelism()
            .map(|n| n.get().min(8))
            .unwrap_or(4)
    }

    fn shared_environment() -> Result<&'static Environment, String> {
        static ENV: OnceLock<Result<Environment, String>> = OnceLock::new();
        ENV.get_or_init(|| {
            ort::init()
                .with_name("openpood-local-stt")
                .build()
                .map_err(|e| format!("เริ่มต้น ONNX Runtime environment ไม่สำเร็จ: {e}"))
        })
        .as_ref()
        .map_err(Clone::clone)
    }

    /// Creates a CPU-only ONNX Runtime `SessionBuilder` tuned for local edge ASR.
    pub fn create_cpu_session_builder() -> Result<ort::session::builder::SessionBuilder, String> {
        let env = Self::shared_environment()?;
        let builder = Session::builder(env)
            .map_err(|e| format!("เริ่มต้น ONNX Runtime ไม่สำเร็จ: {e}"))?;
        let builder = builder
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| format!("ตั้งค่า ONNX optimization level ไม่สำเร็จ: {e}"))?;
        builder
            .with_intra_threads(Self::cpu_threads())
            .map_err(|e| format!("ตั้งค่าจำนวนเธรด ONNX Runtime ไม่สำเร็จ: {e}"))
    }
}

impl LocalSttBackend for OnnxEngine {
    async fn transcribe(&self, req: LocalTranscribeRequest) -> Result<String, String> {
        if req.abort.load(Ordering::SeqCst) {
            return Err("ยกเลิกการทำงานแล้ว".to_string());
        }
        let Some(model) = find_model(&req.model_id) else {
            return Err(format!("ไม่พบโมเดลออฟไลน์ '{}' ในรายการ", req.model_id));
        };
        if !self.manager.is_model_installed(model) {
            return Err(format!(
                "ยังไม่ได้ดาวน์โหลดโมเดลออฟไลน์ '{}' กรุณาเปิดหน้าตั้งค่าเพื่อดาวน์โหลดก่อนใช้งาน",
                req.model_id
            ));
        }

        match self.engine_kind {
            EngineKind::PaxaOnnx => {
                let manager = self.manager.clone();
                let bundle_dir = manager.bundle_dir(model.id);
                let model_id = req.model_id.clone();
                tokio::task::spawn_blocking(move || -> Result<String, String> {
                    let sessions_arc: Arc<parking_lot::Mutex<PaxaSessions>> =
                        if let Some((handle, _backend)) =
                            manager.get_loaded_handle(&model_id, Some("onnx-cpu"))
                        {
                            if let Ok(s) = handle.downcast::<parking_lot::Mutex<PaxaSessions>>() {
                                s
                            } else {
                                manager.unload_model();
                                let loaded = Arc::new(parking_lot::Mutex::new(
                                    PaxaSessions::load(&bundle_dir)?,
                                ));
                                manager.set_loaded_slot(
                                    model_id.clone(),
                                    "onnx-cpu".to_string(),
                                    None,
                                    loaded.clone(),
                                );
                                loaded
                            }
                        } else {
                            // Single-slot memory guard: drop any previous model before loading.
                            manager.unload_model();
                            let loaded = Arc::new(parking_lot::Mutex::new(
                                PaxaSessions::load(&bundle_dir)?,
                            ));
                            manager.set_loaded_slot(
                                model_id.clone(),
                                "onnx-cpu".to_string(),
                                None,
                                loaded.clone(),
                            );
                            loaded
                        };

                    let mut guard = sessions_arc.lock();
                    guard.transcribe(&req.samples, &req.abort)
                })
                .await
                .map_err(|e| format!("เกิดข้อผิดพลาดในเธรดถอดเสียง ONNX: {e}"))?
            }
            EngineKind::FastConformerOnnx => {
                let manager = self.manager.clone();
                let bundle_dir = manager.bundle_dir(model.id);
                let model_id = req.model_id.clone();
                tokio::task::spawn_blocking(move || -> Result<String, String> {
                    let sessions_arc: Arc<parking_lot::Mutex<FastConformerSessions>> =
                        if let Some((handle, _backend)) =
                            manager.get_loaded_handle(&model_id, Some("onnx-cpu"))
                        {
                            if let Ok(s) =
                                handle.downcast::<parking_lot::Mutex<FastConformerSessions>>()
                            {
                                s
                            } else {
                                manager.unload_model();
                                let loaded = Arc::new(parking_lot::Mutex::new(
                                    FastConformerSessions::load(&bundle_dir)?,
                                ));
                                manager.set_loaded_slot(
                                    model_id.clone(),
                                    "onnx-cpu".to_string(),
                                    None,
                                    loaded.clone(),
                                );
                                loaded
                            }
                        } else {
                            manager.unload_model();
                            let loaded = Arc::new(parking_lot::Mutex::new(
                                FastConformerSessions::load(&bundle_dir)?,
                            ));
                            manager.set_loaded_slot(
                                model_id.clone(),
                                "onnx-cpu".to_string(),
                                None,
                                loaded.clone(),
                            );
                            loaded
                        };

                    let mut guard = sessions_arc.lock();
                    guard.transcribe(&req.samples, &req.abort)
                })
                .await
                .map_err(|e| format!("เกิดข้อผิดพลาดในเธรดถอดเสียง ONNX: {e}"))?
            }
            EngineKind::VisaiOnnx => {
                let manager = self.manager.clone();
                let bundle_dir = manager.bundle_dir(model.id);
                let model_id = req.model_id.clone();
                tokio::task::spawn_blocking(move || -> Result<String, String> {
                    let sessions_arc: Arc<parking_lot::Mutex<VisaiSessions>> =
                        if let Some((handle, _backend)) =
                            manager.get_loaded_handle(&model_id, Some("onnx-cpu"))
                        {
                            if let Ok(s) = handle.downcast::<parking_lot::Mutex<VisaiSessions>>() {
                                s
                            } else {
                                manager.unload_model();
                                let loaded = Arc::new(parking_lot::Mutex::new(
                                    VisaiSessions::load(&bundle_dir)?,
                                ));
                                manager.set_loaded_slot(
                                    model_id.clone(),
                                    "onnx-cpu".to_string(),
                                    None,
                                    loaded.clone(),
                                );
                                loaded
                            }
                        } else {
                            manager.unload_model();
                            let loaded = Arc::new(parking_lot::Mutex::new(
                                VisaiSessions::load(&bundle_dir)?,
                            ));
                            manager.set_loaded_slot(
                                model_id.clone(),
                                "onnx-cpu".to_string(),
                                None,
                                loaded.clone(),
                            );
                            loaded
                        };

                    let mut guard = sessions_arc.lock();
                    guard.transcribe(&req.samples, &req.abort)
                })
                .await
                .map_err(|e| format!("เกิดข้อผิดพลาดในเธรดถอดเสียง ONNX: {e}"))?
            }
            EngineKind::WhisperGgml => {
                Err("โมเดล Whisper ต้องรันผ่าน WhisperEngine".to_string())
            }
        }
    }
}

/// Top-level local STT backend dispatcher routing requests by `CatalogModel.engine_kind`.
pub struct LocalSttDispatcher {
    manager: Arc<ModelManager>,
}

impl LocalSttDispatcher {
    pub fn new(manager: Arc<ModelManager>) -> Self {
        Self { manager }
    }

    pub fn resolve_engine_kind(model_id: &str) -> Result<EngineKind, String> {
        find_model(model_id)
            .map(|m| m.engine_kind)
            .ok_or_else(|| format!("ไม่พบโมเดลออฟไลน์ '{model_id}' ในรายการ"))
    }
}

impl LocalSttBackend for LocalSttDispatcher {
    async fn transcribe(&self, req: LocalTranscribeRequest) -> Result<String, String> {
        let engine_kind = Self::resolve_engine_kind(&req.model_id)?;
        match engine_kind {
            EngineKind::WhisperGgml => {
                WhisperEngine::new(self.manager.clone())
                    .transcribe(req)
                    .await
            }
            EngineKind::PaxaOnnx | EngineKind::FastConformerOnnx | EngineKind::VisaiOnnx => {
                OnnxEngine::new(self.manager.clone(), engine_kind)
                    .transcribe(req)
                    .await
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn vulkan_device_enumeration_succeeds_without_panicking() {
        #[cfg(feature = "local-vulkan")]
        {
            let devices = whisper_rs::vulkan::list_devices();
            // On RTX 3050 dev machine this returns >= 1 device; on headless CI it may be 0.
            for dev in &devices {
                assert!(!dev.name.trim().is_empty());
                assert!(dev.vram.total >= dev.vram.free);
            }
        }
    }

    #[test]
    fn idle_unload_respects_busy_flag_and_timeout() {
        let dir = std::env::temp_dir().join(format!("openpood_idle_{}", uuid::Uuid::new_v4()));
        let mgr = ModelManager::with_dir(dir);
        mgr.set_loaded_slot(
            "small-q5_1".to_string(),
            "cpu".to_string(),
            None,
            Arc::new(42u32),
        );
        // Busy run must never unload.
        assert!(!mgr.unload_if_idle(Duration::from_nanos(1), true));
        assert!(mgr.runtime_info().loaded_model_id.is_some());

        // Long timeout must not unload immediately.
        assert!(!mgr.unload_if_idle(Duration::from_secs(300), false));
        assert!(mgr.runtime_info().loaded_model_id.is_some());

        // Tiny timeout when idle unloads cleanly.
        std::thread::sleep(Duration::from_millis(5));
        assert!(mgr.unload_if_idle(Duration::from_millis(1), false));
        assert!(mgr.runtime_info().loaded_model_id.is_none());
    }

    #[test]
    fn abort_callback_trampoline_reads_atomic_flag_correctly() {
        assert!(!unsafe { abort_callback_trampoline(std::ptr::null_mut()) });

        let flag = Arc::new(AtomicBool::new(false));
        let ptr = Arc::as_ptr(&flag) as *mut c_void;
        assert!(!unsafe { abort_callback_trampoline(ptr) });

        flag.store(true, Ordering::SeqCst);
        assert!(unsafe { abort_callback_trampoline(ptr) });
    }

    #[test]
    fn thai_finetuned_models_force_thai_language() {
        for thai_model in [
            "typhoon-whisper-turbo-q5_0",
            "distill-whisper-th-large-v3-q8_0",
        ] {
            assert_eq!(
                resolve_inference_language(thai_model, None).as_deref(),
                Some("th")
            );
            assert_eq!(
                resolve_inference_language(thai_model, Some("en")).as_deref(),
                Some("th")
            );
            assert_eq!(
                resolve_inference_language(thai_model, Some("auto")).as_deref(),
                Some("th")
            );
        }
        assert_eq!(
            resolve_inference_language("large-v3-turbo-q5_0", None),
            None
        );
        assert_eq!(
            resolve_inference_language("large-v3-turbo-q5_0", Some("en")).as_deref(),
            Some("en")
        );
    }

    fn pb_len_delim(field_num: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(payload.len() + 4);
        out.push((field_num << 3) | 2);
        let mut n = payload.len();
        loop {
            let mut byte = (n & 0x7f) as u8;
            n >>= 7;
            if n != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if n == 0 {
                break;
            }
        }
        out.extend_from_slice(payload);
        out
    }

    /// Builds a minimal valid ONNX IR v7 / opset 11 Identity graph (`float32[2] -> float32[2]`).
    fn minimal_onnx_identity_model() -> Vec<u8> {
        let mut node = Vec::new();
        node.extend_from_slice(&pb_len_delim(1, b"x"));
        node.extend_from_slice(&pb_len_delim(2, b"y"));
        node.extend_from_slice(&pb_len_delim(4, b"Identity"));

        let value_info = |name: &[u8]| {
            let dim = vec![0x08, 0x02]; // dim_value = 2
            let shape = pb_len_delim(1, &dim);
            let mut tensor_type = vec![0x08, 0x01]; // elem_type = FLOAT (1)
            tensor_type.extend_from_slice(&pb_len_delim(2, &shape));
            let type_proto = pb_len_delim(1, &tensor_type);
            let mut vi = pb_len_delim(1, name);
            vi.extend_from_slice(&pb_len_delim(2, &type_proto));
            vi
        };

        let mut graph = Vec::new();
        graph.extend_from_slice(&pb_len_delim(1, &node));
        graph.extend_from_slice(&pb_len_delim(2, b"identity_graph"));
        graph.extend_from_slice(&pb_len_delim(11, &value_info(b"x")));
        graph.extend_from_slice(&pb_len_delim(12, &value_info(b"y")));

        let opset = vec![0x10, 0x0B]; // version = 11

        let mut model = vec![0x08, 0x07]; // ir_version = 7
        model.extend_from_slice(&pb_len_delim(7, &graph));
        model.extend_from_slice(&pb_len_delim(8, &opset));
        model
    }

    #[test]
    fn ort_cpu_session_loads_runs_identity_model_and_fits_loaded_slot() {
        let model_bytes = minimal_onnx_identity_model();
        let mut session = OnnxEngine::create_cpu_session_builder()
            .expect("create CPU session builder")
            .commit_from_memory(&model_bytes)
            .expect("load minimal ONNX identity model on CPU");

        let input = ort::value::Tensor::from_array(([2usize], vec![1.5f32, -2.25f32]))
            .expect("create input tensor");
        let outputs = session
            .run(ort::inputs!["x" => input])
            .expect("run ONNX identity inference");
        let (shape, data) = outputs["y"]
            .try_extract_tensor::<f32>()
            .expect("extract f32 output tensor");
        assert_eq!(&**shape, &[2i64]);
        assert_eq!(data, &[1.5f32, -2.25f32]);
        drop(outputs);

        // Prove an ONNX Session fits in ModelManager's type-erased single LoadedSlot.
        let dir = std::env::temp_dir().join(format!("openpood_ort_slot_{}", uuid::Uuid::new_v4()));
        let mgr = ModelManager::with_dir(dir);
        let boxed: Arc<parking_lot::Mutex<Session>> = Arc::new(parking_lot::Mutex::new(session));
        mgr.set_loaded_slot(
            "test-onnx".to_string(),
            "onnx-cpu".to_string(),
            None,
            boxed,
        );
        let (handle, backend) = mgr
            .get_loaded_handle("test-onnx", Some("onnx-cpu"))
            .expect("slot should return stored ONNX session");
        assert_eq!(backend, "onnx-cpu");
        assert!(handle.downcast::<parking_lot::Mutex<Session>>().is_ok());
        assert!(mgr.unload_model());
        assert!(mgr.runtime_info().loaded_model_id.is_none());
    }

    #[tokio::test]
    async fn dispatcher_routes_whisper_models_and_rejects_unknown_id() {
        assert_eq!(
            LocalSttDispatcher::resolve_engine_kind("large-v3-turbo-q5_0"),
            Ok(EngineKind::WhisperGgml)
        );
        assert_eq!(
            LocalSttDispatcher::resolve_engine_kind("typhoon-whisper-turbo-q5_0"),
            Ok(EngineKind::WhisperGgml)
        );
        assert_eq!(
            LocalSttDispatcher::resolve_engine_kind("paxa-poopeyasr-50m-int8"),
            Ok(EngineKind::PaxaOnnx)
        );
        assert_eq!(
            LocalSttDispatcher::resolve_engine_kind("typhoon-asr-edge-int8"),
            Ok(EngineKind::FastConformerOnnx)
        );
        assert_eq!(
            LocalSttDispatcher::resolve_engine_kind("openthai2.1-asr-edge"),
            Ok(EngineKind::FastConformerOnnx)
        );
        assert_eq!(
            LocalSttDispatcher::resolve_engine_kind("visai-openspeech-offline-flash"),
            Ok(EngineKind::VisaiOnnx)
        );
        assert!(LocalSttDispatcher::resolve_engine_kind("non-existent-model").is_err());

        let dir = std::env::temp_dir().join(format!("openpood_disp_{}", uuid::Uuid::new_v4()));
        let mgr = Arc::new(ModelManager::with_dir(dir));
        let dispatcher = LocalSttDispatcher::new(mgr);

        // Unknown model ID fails immediately at dispatcher boundary.
        let err = dispatcher
            .transcribe(LocalTranscribeRequest {
                model_id: "unknown-model".to_string(),
                compute_device: ComputeDevice::Cpu,
                language: None,
                initial_prompt: String::new(),
                samples: vec![0.0; 160],
                abort: Arc::new(AtomicBool::new(false)),
            })
            .await
            .unwrap_err();
        assert!(err.contains("ไม่พบโมเดลออฟไลน์"));

        // Known Whisper model not downloaded yet routes to WhisperEngine and reports not installed.
        let err = dispatcher
            .transcribe(LocalTranscribeRequest {
                model_id: "small-q5_1".to_string(),
                compute_device: ComputeDevice::Cpu,
                language: None,
                initial_prompt: String::new(),
                samples: vec![0.0; 160],
                abort: Arc::new(AtomicBool::new(false)),
            })
            .await
            .unwrap_err();
        assert!(err.contains("ยังไม่ได้ดาวน์โหลดโมเดลออฟไลน์"));
    }

    #[test]
    #[ignore = "requires downloaded local large-v3-turbo-q5_0.bin model"]
    fn real_model_inference_vulkan_and_cpu_succeed() {
        let local_app_data =
            std::env::var("LOCALAPPDATA").expect("LOCALAPPDATA must be set on Windows");
        let model_path = PathBuf::from(local_app_data)
            .join("com.openpood.desktop")
            .join("models")
            .join("large-v3-turbo-q5_0.bin");
        assert!(
            model_path.is_file(),
            "expected local model at {}",
            model_path.display()
        );

        // 1.5s of 16 kHz mono audio (quiet 440 Hz sine wave)
        let sample_count = 16_000 + 8_000;
        let samples: Vec<f32> = (0..sample_count)
            .map(|i| 0.05 * (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 16_000.0).sin())
            .collect();

        // 1. Vulkan GPU inference (use_gpu = true, flash_attn = true)
        if WhisperEngine::vulkan_available() {
            let gpu_ctx = WhisperEngine::load_context(&model_path, true)
                .expect("load Vulkan context");
            let abort = Arc::new(AtomicBool::new(false));
            let gpu_out = WhisperEngine::run_inference(
                &gpu_ctx,
                &samples,
                None,
                "สวัสดีครับ",
                abort,
            );
            assert!(
                gpu_out.is_ok(),
                "Vulkan inference failed: {:?}",
                gpu_out.err()
            );
            drop(gpu_ctx);
        }

        // 2. CPU inference (use_gpu = false, flash_attn = false)
        let cpu_ctx = WhisperEngine::load_context(&model_path, false)
            .expect("load CPU context");
        let abort = Arc::new(AtomicBool::new(false));
        let cpu_out = WhisperEngine::run_inference(
            &cpu_ctx,
            &samples,
            Some("th"),
            "สวัสดีครับ",
            abort,
        );
        assert!(
            cpu_out.is_ok(),
            "CPU inference failed: {:?}",
            cpu_out.err()
        );

        // 3. Pre-aborted request must abort cleanly
        let aborted = Arc::new(AtomicBool::new(true));
        let abort_res = WhisperEngine::run_inference(&cpu_ctx, &samples, Some("th"), "", aborted);
        assert!(abort_res.is_err());
    }
}
