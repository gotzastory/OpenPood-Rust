use std::f64::consts::PI;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use ort::session::Session;
use ort::value::Tensor;
use realfft::{RealFftPlanner, RealToComplex};
use serde::Deserialize;

use super::engine::OnnxEngine;

pub const SAMPLE_RATE: usize = 16_000;
const DEFAULT_N_FFT: usize = 512;
const DEFAULT_WIN: usize = 400;
const DEFAULT_HOP: usize = 160;
const DEFAULT_N_MELS: usize = 80;
const DEFAULT_PREEMPH: f32 = 0.97;
const DEFAULT_LOG_GUARD: f32 = 5.9604645e-8; // 2^-24
const DEFAULT_PAD_TO: usize = 16;
const DEFAULT_VOCAB_SIZE: usize = 2048;
const DEFAULT_MAX_SYMBOLS: usize = 10;
const DEFAULT_PRED_LAYERS: usize = 1;
const DEFAULT_PRED_HIDDEN: usize = 640;
const MAX_CHUNK_SAMPLES: usize = 60 * SAMPLE_RATE;

#[derive(Debug, Clone, Deserialize)]
struct RawFastConformerMeta {
    #[serde(default)]
    sample_rate: Option<usize>,
    #[serde(default)]
    n_mels: Option<usize>,
    #[serde(default)]
    n_fft: Option<usize>,
    #[serde(default)]
    win: Option<usize>,
    #[serde(default)]
    hop: Option<usize>,
    #[serde(default)]
    preemph: Option<f32>,
    #[serde(default)]
    log_guard: Option<f32>,
    #[serde(default)]
    vocab_size: Option<usize>,
    #[serde(default)]
    blank_id: Option<usize>,
    #[serde(default, alias = "tdt_durations")]
    durations: Option<Vec<usize>>,
    #[serde(default)]
    max_symbols: Option<usize>,
    #[serde(default)]
    pred_layers: Option<usize>,
    #[serde(default)]
    pred_hidden: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct FastConformerConfig {
    pub sample_rate: usize,
    pub n_mels: usize,
    pub n_fft: usize,
    pub win: usize,
    pub hop: usize,
    pub preemph: f32,
    pub log_guard: f32,
    pub vocab_size: usize,
    pub blank_id: usize,
    pub durations: Vec<usize>,
    pub max_symbols: usize,
    pub pred_layers: usize,
    pub pred_hidden: usize,
}

impl Default for FastConformerConfig {
    fn default() -> Self {
        Self {
            sample_rate: SAMPLE_RATE,
            n_mels: DEFAULT_N_MELS,
            n_fft: DEFAULT_N_FFT,
            win: DEFAULT_WIN,
            hop: DEFAULT_HOP,
            preemph: DEFAULT_PREEMPH,
            log_guard: DEFAULT_LOG_GUARD,
            vocab_size: DEFAULT_VOCAB_SIZE,
            blank_id: DEFAULT_VOCAB_SIZE,
            durations: vec![0, 1, 2, 3, 4],
            max_symbols: DEFAULT_MAX_SYMBOLS,
            pred_layers: DEFAULT_PRED_LAYERS,
            pred_hidden: DEFAULT_PRED_HIDDEN,
        }
    }
}

impl FastConformerConfig {
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let parsed: RawFastConformerMeta = serde_json::from_str(raw)
            .map_err(|e| format!("แปลงข้อมูล metadata ของ FastConformer ไม่สำเร็จ: {e}"))?;
        let mut cfg = Self::default();
        if let Some(v) = parsed.sample_rate {
            cfg.sample_rate = v;
        }
        if let Some(v) = parsed.n_mels {
            cfg.n_mels = v;
        }
        if let Some(v) = parsed.n_fft {
            cfg.n_fft = v;
        }
        if let Some(v) = parsed.win {
            cfg.win = v;
        }
        if let Some(v) = parsed.hop {
            cfg.hop = v;
        }
        if let Some(v) = parsed.preemph {
            cfg.preemph = v;
        }
        if let Some(v) = parsed.log_guard {
            cfg.log_guard = v;
        }
        if let Some(v) = parsed.vocab_size {
            cfg.vocab_size = v;
        }
        if let Some(v) = parsed.blank_id {
            cfg.blank_id = v;
        }
        if let Some(v) = parsed.durations {
            if !v.is_empty() {
                cfg.durations = v;
            }
        }
        if let Some(v) = parsed.max_symbols {
            cfg.max_symbols = v.max(1);
        }
        if let Some(v) = parsed.pred_layers {
            cfg.pred_layers = v.max(1);
        }
        if let Some(v) = parsed.pred_hidden {
            cfg.pred_hidden = v.max(1);
        }
        Ok(cfg)
    }

    fn load_from_dir(bundle_dir: &Path) -> Result<Self, String> {
        for name in ["meta.json", "config.json"] {
            let path = bundle_dir.join(name);
            if path.is_file() {
                let raw = fs::read_to_string(&path)
                    .map_err(|e| format!("อ่าน {name} ของ FastConformer ไม่สำเร็จ: {e}"))?;
                return Self::from_json_str(&raw);
            }
        }
        Ok(Self::default())
    }
}

pub struct FastConformerSessions {
    cfg: FastConformerConfig,
    sess_encoder: Session,
    sess_decoder_joint: Session,
    pieces: Vec<String>,
    mel_fb: Vec<f32>,
    hann_win: Vec<f32>,
    fft: Arc<dyn RealToComplex<f32>>,
}

impl FastConformerSessions {
    pub fn load(bundle_dir: &Path) -> Result<Self, String> {
        let cfg = FastConformerConfig::load_from_dir(bundle_dir)?;

        let tok_path = bundle_dir.join("tokenizer.model");
        let tok_bytes = fs::read(&tok_path)
            .map_err(|e| format!("อ่าน tokenizer.model ไม่สำเร็จ: {e}"))?;
        let pieces = parse_spm_pieces(&tok_bytes)?;
        if pieces.is_empty() {
            return Err("tokenizer.model ไม่มีรายการคำศัพท์ (vocab ว่าง)".to_string());
        }

        let enc_path = resolve_onnx_artifact(bundle_dir, &["encoder.int8.onnx", "encoder.onnx"])?;
        let dec_path = resolve_onnx_artifact(
            bundle_dir,
            &["decoder_joint.int8.onnx", "decoder_joint.onnx"],
        )?;

        let sess_encoder = OnnxEngine::create_cpu_session_builder()?
            .commit_from_file(&enc_path)
            .map_err(|e| format!("โหลดไฟล์ encoder ONNX ไม่สำเร็จ: {e}"))?;
        let sess_decoder_joint = OnnxEngine::create_cpu_session_builder()?
            .commit_from_file(&dec_path)
            .map_err(|e| format!("โหลดไฟล์ decoder_joint ONNX ไม่สำเร็จ: {e}"))?;

        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(cfg.n_fft);
        let mel_fb = build_slaney_mel_filterbank(cfg.sample_rate, cfg.n_fft, cfg.n_mels);
        let hann_win = build_centered_hann_window(cfg.n_fft, cfg.win);

        Ok(Self {
            cfg,
            sess_encoder,
            sess_decoder_joint,
            pieces,
            mel_fb,
            hann_win,
            fft,
        })
    }

    pub fn transcribe(&mut self, samples: &[f32], abort: &AtomicBool) -> Result<String, String> {
        if abort.load(Ordering::SeqCst) {
            return Err("ยกเลิกการทำงานแล้ว".to_string());
        }
        if samples.len() < self.cfg.hop * 2 {
            return Ok(String::new());
        }
        if samples.len() <= MAX_CHUNK_SAMPLES {
            return self.transcribe_chunk(samples, abort);
        }

        let mut parts = Vec::new();
        for chunk in samples.chunks(MAX_CHUNK_SAMPLES) {
            if abort.load(Ordering::SeqCst) {
                return Err("ยกเลิกการทำงานแล้ว".to_string());
            }
            if chunk.len() < self.cfg.hop * 2 {
                continue;
            }
            let text = self.transcribe_chunk(chunk, abort)?;
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed.to_string());
            }
        }
        Ok(parts.join(" "))
    }

    fn transcribe_chunk(&mut self, wav: &[f32], abort: &AtomicBool) -> Result<String, String> {
        if abort.load(Ordering::SeqCst) {
            return Err("ยกเลิกการทำงานแล้ว".to_string());
        }

        let (feats, t_padded, n_frames) = extract_nemo_mel(
            wav,
            &self.cfg,
            &self.mel_fb,
            &self.hann_win,
            &self.fft,
        );
        if n_frames == 0 {
            return Ok(String::new());
        }

        // Stage 1: FastConformer encoder
        let signal_tensor = Tensor::from_array(([1usize, self.cfg.n_mels, t_padded], feats))
            .map_err(|e| format!("สร้าง audio_signal tensor ไม่สำเร็จ: {e}"))?;
        let length_tensor = Tensor::from_array(([1usize], vec![n_frames as i64]))
            .map_err(|e| format!("สร้าง length tensor ไม่สำเร็จ: {e}"))?;

        let (enc_dim, enc_t_total, enc_len, enc_data) = {
            let outputs = self
                .sess_encoder
                .run(ort::inputs![
                    "audio_signal" => signal_tensor,
                    "length" => length_tensor
                ])
                .map_err(|e| format!("รัน FastConformer encoder ไม่สำเร็จ: {e}"))?;
            let (shape, data) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("อ่านผลลัพธ์ FastConformer encoder ไม่สำเร็จ: {e}"))?;
            if shape.len() != 3 {
                return Err(format!(
                    "รูปร่างผลลัพธ์ FastConformer encoder ไม่ถูกต้อง: {shape:?}"
                ));
            }
            let (_, len_data) = outputs[1]
                .try_extract_tensor::<i64>()
                .map_err(|e| format!("อ่านความยาว FastConformer encoder ไม่สำเร็จ: {e}"))?;
            let d = shape[1] as usize;
            let t_tot = shape[2] as usize;
            let valid_len = len_data
                .first()
                .copied()
                .unwrap_or(t_tot as i64)
                .clamp(0, t_tot as i64) as usize;
            (d, t_tot, valid_len, data.to_vec())
        };

        if enc_len == 0 {
            return Ok(String::new());
        }
        if abort.load(Ordering::SeqCst) {
            return Err("ยกเลิกการทำงานแล้ว".to_string());
        }

        // Stage 2: Greedy TDT decoding loop
        let state_elems = self.cfg.pred_layers * self.cfg.pred_hidden;
        let mut h = vec![0.0f32; state_elems];
        let mut c = vec![0.0f32; state_elems];
        let mut last_token = self.cfg.blank_id as i32;
        let vocab_plus_blank = self.cfg.vocab_size + 1;
        let num_durations = self.cfg.durations.len();

        let mut tokens = Vec::new();
        let mut t = 0usize;
        let mut emitted_at_t = 0usize;
        let mut frame_buf = vec![0.0f32; enc_dim];

        while t < enc_len {
            if abort.load(Ordering::SeqCst) {
                return Err("ยกเลิกการทำงานแล้ว".to_string());
            }

            // Extract frame `t` from `[1, enc_dim, enc_t_total]` -> `[1, enc_dim, 1]`
            for d in 0..enc_dim {
                frame_buf[d] = enc_data[d * enc_t_total + t];
            }

            let enc_frame_tensor = Tensor::from_array(([1usize, enc_dim, 1usize], frame_buf.clone()))
                .map_err(|e| format!("สร้าง encoder_outputs tensor ไม่สำเร็จ: {e}"))?;
            let targets_tensor = Tensor::from_array(([1usize, 1usize], vec![last_token]))
                .map_err(|e| format!("สร้าง targets tensor ไม่สำเร็จ: {e}"))?;
            let target_len_tensor = Tensor::from_array(([1usize], vec![1i32]))
                .map_err(|e| format!("สร้าง target_length tensor ไม่สำเร็จ: {e}"))?;
            let h_tensor = Tensor::from_array((
                [self.cfg.pred_layers, 1usize, self.cfg.pred_hidden],
                h.clone(),
            ))
            .map_err(|e| format!("สร้าง input_states_1 tensor ไม่สำเร็จ: {e}"))?;
            let c_tensor = Tensor::from_array((
                [self.cfg.pred_layers, 1usize, self.cfg.pred_hidden],
                c.clone(),
            ))
            .map_err(|e| format!("สร้าง input_states_2 tensor ไม่สำเร็จ: {e}"))?;

            let (token_id, step, next_h, next_c) = {
                let outputs = self
                    .sess_decoder_joint
                    .run(ort::inputs![
                        "encoder_outputs" => enc_frame_tensor,
                        "targets" => targets_tensor,
                        "target_length" => target_len_tensor,
                        "input_states_1" => h_tensor,
                        "input_states_2" => c_tensor
                    ])
                    .map_err(|e| format!("รัน FastConformer decoder_joint ไม่สำเร็จ: {e}"))?;

                let (_, logits) = outputs[0]
                    .try_extract_tensor::<f32>()
                    .map_err(|e| format!("อ่าน logits จาก decoder_joint ไม่สำเร็จ: {e}"))?;
                if logits.len() < vocab_plus_blank + num_durations {
                    return Err(format!(
                        "ขนาด logits ของ decoder_joint ({}) น้อยกว่าที่คาดไว้ ({})",
                        logits.len(),
                        vocab_plus_blank + num_durations
                    ));
                }

                let token_id = argmax(&logits[..vocab_plus_blank]);
                let dur_idx = argmax(&logits[vocab_plus_blank..vocab_plus_blank + num_durations]);
                let step = self.cfg.durations.get(dur_idx).copied().unwrap_or(1);

                let (_, out_h) = outputs[2]
                    .try_extract_tensor::<f32>()
                    .map_err(|e| format!("อ่าน state h จาก decoder_joint ไม่สำเร็จ: {e}"))?;
                let (_, out_c) = outputs[3]
                    .try_extract_tensor::<f32>()
                    .map_err(|e| format!("อ่าน state c จาก decoder_joint ไม่สำเร็จ: {e}"))?;

                (token_id, step, out_h.to_vec(), out_c.to_vec())
            };

            let action = tdt_step_transition(
                token_id,
                step,
                self.cfg.blank_id,
                emitted_at_t,
                self.cfg.max_symbols,
            );
            if action.emit_token {
                tokens.push(token_id);
                last_token = token_id as i32;
                h = next_h;
                c = next_c;
            }
            t += action.advance_frames;
            emitted_at_t = action.next_emitted_at_t;
        }

        Ok(decode_spm_tokens(&tokens, &self.pieces))
    }
}

fn resolve_onnx_artifact(bundle_dir: &Path, candidates: &[&str]) -> Result<std::path::PathBuf, String> {
    for name in candidates {
        let p = bundle_dir.join(name);
        if p.is_file() {
            return Ok(p);
        }
    }
    Err(format!(
        "ไม่พบไฟล์โมเดล FastConformer ({}) ในโฟลเดอร์ {}",
        candidates.join(" / "),
        bundle_dir.display()
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TdtTransition {
    pub emit_token: bool,
    pub advance_frames: usize,
    pub next_emitted_at_t: usize,
}

/// Pure state transition for one NeMo Greedy TDT decoding step.
pub(crate) fn tdt_step_transition(
    token_id: usize,
    duration_step: usize,
    blank_id: usize,
    emitted_at_t: usize,
    max_symbols: usize,
) -> TdtTransition {
    if token_id == blank_id {
        TdtTransition {
            emit_token: false,
            advance_frames: duration_step.max(1),
            next_emitted_at_t: 0,
        }
    } else if duration_step > 0 {
        TdtTransition {
            emit_token: true,
            advance_frames: duration_step,
            next_emitted_at_t: 0,
        }
    } else if emitted_at_t + 1 >= max_symbols {
        TdtTransition {
            emit_token: true,
            advance_frames: 1,
            next_emitted_at_t: 0,
        }
    } else {
        TdtTransition {
            emit_token: true,
            advance_frames: 0,
            next_emitted_at_t: emitted_at_t + 1,
        }
    }
}

/// Pure Greedy CTC token decoder (for auxiliary CTC heads sharing the same vocab/blank_id).
#[allow(dead_code)]
pub(crate) fn decode_ctc_token_ids(
    logits: &[f32],
    num_steps: usize,
    vocab_plus_blank: usize,
    blank_id: usize,
) -> Vec<usize> {
    let mut tokens = Vec::new();
    let mut prev: Option<usize> = None;
    for step in 0..num_steps {
        let slice = &logits[step * vocab_plus_blank..(step + 1) * vocab_plus_blank];
        let best = argmax(slice);
        if best != blank_id && prev != Some(best) {
            tokens.push(best);
        }
        prev = Some(best);
    }
    tokens
}

fn argmax(values: &[f32]) -> usize {
    let mut best_idx = 0usize;
    let mut best_val = f32::NEG_INFINITY;
    for (i, &v) in values.iter().enumerate() {
        if v > best_val {
            best_val = v;
            best_idx = i;
        }
    }
    best_idx
}

fn hz_to_mel_slaney(f: f64) -> f64 {
    if f >= 1000.0 {
        15.0 + (f.max(1e-10) / 1000.0).ln() / (6.4_f64.ln() / 27.0)
    } else {
        3.0 * f / 200.0
    }
}

fn mel_to_hz_slaney(m: f64) -> f64 {
    if m >= 15.0 {
        1000.0 * ((6.4_f64.ln() / 27.0) * (m - 15.0)).exp()
    } else {
        200.0 * m / 3.0
    }
}

/// Slaney-normalized Mel filterbank `[n_bins, n_mels]` matching NeMo / librosa `norm="slaney"`.
pub fn build_slaney_mel_filterbank(sample_rate: usize, n_fft: usize, n_mels: usize) -> Vec<f32> {
    let n_bins = n_fft / 2 + 1;
    let fmax = (sample_rate as f64) / 2.0;
    let m_min = hz_to_mel_slaney(0.0);
    let m_max = hz_to_mel_slaney(fmax);
    let n_pts = n_mels + 2;
    let pts: Vec<f64> = (0..n_pts)
        .map(|i| {
            let m = m_min + (m_max - m_min) * (i as f64) / ((n_pts - 1) as f64);
            mel_to_hz_slaney(m)
        })
        .collect();

    let mut fb = vec![0.0f32; n_bins * n_mels];
    for b in 0..n_bins {
        let freq = fmax * (b as f64) / ((n_bins - 1) as f64);
        for m in 0..n_mels {
            let down = (freq - pts[m]) / (pts[m + 1] - pts[m]);
            let up = (pts[m + 2] - freq) / (pts[m + 2] - pts[m + 1]);
            let weight = down.min(up).max(0.0) * (2.0 / (pts[m + 2] - pts[m]));
            fb[b * n_mels + m] = weight as f32;
        }
    }
    fb
}

/// Symmetric Hann window of length `win` centered inside an `n_fft` zero buffer (matching NeMo).
pub fn build_centered_hann_window(n_fft: usize, win: usize) -> Vec<f32> {
    let mut padded = vec![0.0f32; n_fft];
    let left_pad = (n_fft.saturating_sub(win)) / 2;
    let denom = (win.saturating_sub(1)).max(1) as f64;
    for i in 0..win.min(n_fft) {
        let w = 0.5 * (1.0 - (2.0 * PI * (i as f64) / denom).cos());
        padded[left_pad + i] = w as f32;
    }
    padded
}

/// Computes NeMo per-feature normalized Log-Mel spectrogram `[1, n_mels, t_padded]`.
/// Returns `(features_channel_first, t_padded, n_frames)`.
pub fn extract_nemo_mel(
    wav: &[f32],
    cfg: &FastConformerConfig,
    mel_fb: &[f32],
    hann_win: &[f32],
    fft: &Arc<dyn RealToComplex<f32>>,
) -> (Vec<f32>, usize, usize) {
    if wav.is_empty() {
        return (Vec::new(), 0, 0);
    }

    let n_fft = cfg.n_fft;
    let hop = cfg.hop;
    let n_mels = cfg.n_mels;
    let n_bins = n_fft / 2 + 1;
    let n_frames = wav.len() / hop + 1;

    // 1. Pre-emphasis filter: y[0] = x[0], y[i] = x[i] - preemph * x[i - 1]
    let mut sig = Vec::with_capacity(wav.len());
    sig.push(wav[0]);
    if cfg.preemph > 0.0 {
        for i in 1..wav.len() {
            sig.push(wav[i] - cfg.preemph * wav[i - 1]);
        }
    } else {
        sig.extend_from_slice(&wav[1..]);
    }

    // 2. Center reflect padding by `n_fft / 2`
    let pad = n_fft / 2;
    if sig.len() <= pad {
        sig.resize(pad + 1, 0.0);
    }
    let src_len = sig.len();
    let mut padded = Vec::with_capacity(src_len + 2 * pad);
    for i in (1..=pad).rev() {
        padded.push(sig[i]);
    }
    padded.extend_from_slice(&sig);
    for i in 0..pad {
        padded.push(sig[src_len - 2 - i]);
    }

    let t_padded = n_frames.div_ceil(DEFAULT_PAD_TO) * DEFAULT_PAD_TO;
    // Channel-first layout `[n_mels, t_padded]`
    let mut feats = vec![0.0f32; n_mels * t_padded];

    let mut frame_buf = fft.make_input_vec();
    let mut spec_buf = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();
    let mut power = vec![0.0f32; n_bins];
    let mut mel_row = vec![0.0f32; n_mels];

    for t in 0..n_frames {
        let start = t * hop;
        if start + n_fft > padded.len() {
            break;
        }
        for i in 0..n_fft {
            frame_buf[i] = padded[start + i] * hann_win[i];
        }
        let _ = fft.process_with_scratch(&mut frame_buf, &mut spec_buf, &mut scratch);
        for (b, c) in spec_buf.iter().enumerate() {
            power[b] = c.re * c.re + c.im * c.im;
        }
        mel_row.fill(0.0);
        for b in 0..n_bins {
            let p = power[b];
            if p == 0.0 {
                continue;
            }
            let fb_row = &mel_fb[b * n_mels..(b + 1) * n_mels];
            for m in 0..n_mels {
                mel_row[m] += p * fb_row[m];
            }
        }
        for m in 0..n_mels {
            feats[m * t_padded + t] = (mel_row[m] + cfg.log_guard).ln();
        }
    }

    // 3. Per-feature normalization (NeMo: mean / (unbiased_std + 1e-5))
    let inv_n = 1.0 / (n_frames as f64);
    let denom_var = (n_frames.saturating_sub(1)).max(1) as f64;
    for m in 0..n_mels {
        let row = &mut feats[m * t_padded..m * t_padded + n_frames];
        let mean: f64 = row.iter().map(|&v| v as f64).sum::<f64>() * inv_n;
        let var: f64 = row
            .iter()
            .map(|&v| {
                let d = (v as f64) - mean;
                d * d
            })
            .sum::<f64>()
            / denom_var;
        let inv_std = 1.0 / (var.sqrt() + 1e-5);
        for v in row.iter_mut() {
            *v = (((*v as f64) - mean) * inv_std) as f32;
        }
    }

    (feats, t_padded, n_frames)
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Result<u64, String> {
    let mut result = 0u64;
    let mut shift = 0u32;
    while *pos < buf.len() {
        let b = buf[*pos];
        *pos += 1;
        if shift >= 64 {
            return Err("varint ใน tokenizer.model เกินขอบเขต".to_string());
        }
        result |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
    }
    Err("ข้อมูล tokenizer.model ไม่สมบูรณ์ (EOF ระหว่างอ่าน varint)".to_string())
}

fn skip_pb_field(buf: &[u8], pos: &mut usize, wire_type: u64) -> Result<(), String> {
    match wire_type {
        0 => {
            let _ = read_varint(buf, pos)?;
            Ok(())
        }
        1 => {
            let end = pos
                .checked_add(8)
                .filter(|&e| e <= buf.len())
                .ok_or_else(|| "ข้อมูล tokenizer.model ไม่สมบูรณ์ (fixed64)".to_string())?;
            *pos = end;
            Ok(())
        }
        2 => {
            let raw_len = read_varint(buf, pos)?;
            let len = usize::try_from(raw_len)
                .map_err(|_| "ความยาวฟิลด์ใน tokenizer.model เกินขอบเขต".to_string())?;
            let end = pos
                .checked_add(len)
                .filter(|&e| e <= buf.len())
                .ok_or_else(|| "ข้อมูล tokenizer.model ไม่สมบูรณ์ (length-delimited)".to_string())?;
            *pos = end;
            Ok(())
        }
        5 => {
            let end = pos
                .checked_add(4)
                .filter(|&e| e <= buf.len())
                .ok_or_else(|| "ข้อมูล tokenizer.model ไม่สมบูรณ์ (fixed32)".to_string())?;
            *pos = end;
            Ok(())
        }
        _ => Err(format!(
            "wire type ไม่รองรับใน tokenizer.model: {wire_type}"
        )),
    }
}

/// Parses `ModelProto.pieces[].piece` directly from SentencePiece protobuf wire format
/// without requiring C++ libsentencepiece.
pub fn parse_spm_pieces(data: &[u8]) -> Result<Vec<String>, String> {
    let mut pieces = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        let tag = read_varint(data, &mut pos)?;
        let field_num = tag >> 3;
        let wire_type = tag & 0x7;
        if field_num == 1 && wire_type == 2 {
            let raw_len = read_varint(data, &mut pos)?;
            let len = usize::try_from(raw_len)
                .map_err(|_| "ความยาว piece ใน tokenizer.model เกินขอบเขต".to_string())?;
            let end = pos
                .checked_add(len)
                .filter(|&e| e <= data.len())
                .ok_or_else(|| "ข้อมูล piece ใน tokenizer.model เกินขอบเขต".to_string())?;
            let chunk = &data[pos..end];
            pos = end;

            let mut piece_str = String::new();
            let mut p = 0usize;
            while p < chunk.len() {
                let ptag = read_varint(chunk, &mut p)?;
                let pfield = ptag >> 3;
                let pwire = ptag & 0x7;
                if pfield == 1 && pwire == 2 {
                    let raw_plen = read_varint(chunk, &mut p)?;
                    let plen = usize::try_from(raw_plen)
                        .map_err(|_| "ความยาว string ใน tokenizer.model เกินขอบเขต".to_string())?;
                    let pend = p
                        .checked_add(plen)
                        .filter(|&e| e <= chunk.len())
                        .ok_or_else(|| "ข้อมูล string ใน tokenizer.model เกินขอบเขต".to_string())?;
                    piece_str = String::from_utf8_lossy(&chunk[p..pend]).into_owned();
                    p = pend;
                } else {
                    skip_pb_field(chunk, &mut p, pwire)?;
                }
            }
            pieces.push(piece_str);
        } else {
            skip_pb_field(data, &mut pos, wire_type)?;
        }
    }
    Ok(pieces)
}

fn parse_spm_byte_token(piece: &str) -> Option<u8> {
    let inner = piece.strip_prefix("<0x")?.strip_suffix('>')?;
    if inner.len() != 2 {
        return None;
    }
    u8::from_str_radix(inner, 16).ok()
}

/// Decodes SentencePiece token IDs into clean UTF-8 text (supports `<0xNN>` byte fallback,
/// skips control tokens, replaces `▁` with space, and trims).
pub fn decode_spm_tokens(token_ids: &[usize], pieces: &[String]) -> String {
    if token_ids.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let mut byte_buf: Vec<u8> = Vec::new();
    for &id in token_ids {
        let Some(piece) = pieces.get(id) else {
            continue;
        };
        if piece == "<unk>" || piece == "<s>" || piece == "</s>" || piece == "<pad>" {
            continue;
        }
        if let Some(byte) = parse_spm_byte_token(piece) {
            byte_buf.push(byte);
            continue;
        }
        if !byte_buf.is_empty() {
            out.push_str(&String::from_utf8_lossy(&byte_buf));
            byte_buf.clear();
        }
        out.push_str(piece);
    }
    if !byte_buf.is_empty() {
        out.push_str(&String::from_utf8_lossy(&byte_buf));
    }
    out.replace('▁', " ").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_pb_varint(mut n: u64, out: &mut Vec<u8>) {
        loop {
            let mut b = (n & 0x7F) as u8;
            n >>= 7;
            if n != 0 {
                b |= 0x80;
            }
            out.push(b);
            if n == 0 {
                break;
            }
        }
    }

    fn encode_pb_bytes(field_num: u64, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        encode_pb_varint((field_num << 3) | 2, &mut out);
        encode_pb_varint(payload.len() as u64, &mut out);
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn parses_both_typhoon_config_and_opentha_meta_json() {
        let typhoon_json = r#"{
            "repo_id": "typhoon-ai/typhoon-asr-edge",
            "sample_rate": 16000,
            "n_mels": 80,
            "vocab_size": 2048,
            "blank_id": 2048,
            "tdt_durations": [0, 1, 2, 3, 4]
        }"#;
        let cfg1 = FastConformerConfig::from_json_str(typhoon_json).expect("parse typhoon config");
        assert_eq!(cfg1.n_mels, 80);
        assert_eq!(cfg1.vocab_size, 2048);
        assert_eq!(cfg1.blank_id, 2048);
        assert_eq!(cfg1.durations, vec![0, 1, 2, 3, 4]);
        assert_eq!(cfg1.pred_hidden, 640);

        let opentha_json = r#"{
            "vocab_size": 2048,
            "blank_id": 2048,
            "durations": [0, 1, 2, 3, 4],
            "max_symbols": 10,
            "pred_hidden": 640,
            "pred_layers": 1,
            "n_fft": 512,
            "hop": 160,
            "win": 400,
            "preemph": 0.97,
            "log_guard": 5.960464477539063e-08,
            "n_mels": 80
        }"#;
        let cfg2 = FastConformerConfig::from_json_str(opentha_json).expect("parse openthai meta");
        assert_eq!(cfg2.n_fft, 512);
        assert_eq!(cfg2.win, 400);
        assert_eq!(cfg2.hop, 160);
        assert_eq!(cfg2.max_symbols, 10);
        assert_eq!(cfg2.pred_layers, 1);
    }

    #[test]
    fn nemo_mel_80_produces_channel_first_padded_normalized_features() {
        let cfg = FastConformerConfig::default();
        let fb = build_slaney_mel_filterbank(cfg.sample_rate, cfg.n_fft, cfg.n_mels);
        assert_eq!(fb.len(), (cfg.n_fft / 2 + 1) * cfg.n_mels);
        assert!(fb.iter().all(|v| v.is_finite() && *v >= 0.0));

        let win = build_centered_hann_window(cfg.n_fft, cfg.win);
        assert_eq!(win.len(), cfg.n_fft);
        // Zero-padded edges outside centered 400-sample Hann window (left_pad = 56)
        assert_eq!(win[0], 0.0);
        assert_eq!(win[55], 0.0);
        assert!(win[256] > 0.99);
        assert_eq!(win[511], 0.0);

        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(cfg.n_fft);

        // 0.5s sine wave -> n_frames = 8000 / 160 + 1 = 51 -> padded to multiple of 16 = 64
        let wav: Vec<f32> = (0..8_000)
            .map(|i| 0.25 * (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 16_000.0).sin())
            .collect();
        let (feats, t_padded, n_frames) = extract_nemo_mel(&wav, &cfg, &fb, &win, &fft);
        assert_eq!(n_frames, 51);
        assert_eq!(t_padded, 64);
        assert_eq!(feats.len(), 80 * 64);
        assert!(feats.iter().all(|v| v.is_finite()));
        // Padded tail frames [51..64] for each mel channel must be strictly zero
        for m in 0..80 {
            assert!(feats[m * t_padded + n_frames..(m + 1) * t_padded]
                .iter()
                .all(|&v| v == 0.0));
        }
    }

    #[test]
    fn sentencepiece_protobuf_parser_and_decoder_handle_thai_and_english() {
        let mut model_proto = Vec::new();
        for piece in ["<unk>", "▁สวัส", "ดี", "▁ครับ", "▁AI"] {
            let mut sp = encode_pb_bytes(1, piece.as_bytes());
            // Append dummy score field (field 2, wire type 5 = fixed32)
            sp.push((2 << 3) | 5);
            sp.extend_from_slice(&0.0f32.to_le_bytes());
            model_proto.extend_from_slice(&encode_pb_bytes(1, &sp));
        }

        let pieces = parse_spm_pieces(&model_proto).expect("parse synthetic spm model");
        assert_eq!(pieces, vec!["<unk>", "▁สวัส", "ดี", "▁ครับ", "▁AI"]);
        assert_eq!(decode_spm_tokens(&[1, 2, 3, 4], &pieces), "สวัสดี ครับ AI");
        assert_eq!(decode_spm_tokens(&[0, 1, 2], &pieces), "สวัสดี");
    }

    #[test]
    fn tdt_transition_and_ctc_decoder_follow_nemo_rules() {
        // Blank with duration 0 still advances 1 frame to avoid infinite loop.
        assert_eq!(
            tdt_step_transition(2048, 0, 2048, 0, 10),
            TdtTransition {
                emit_token: false,
                advance_frames: 1,
                next_emitted_at_t: 0,
            }
        );
        // Blank with duration 3 jumps 3 frames.
        assert_eq!(
            tdt_step_transition(2048, 3, 2048, 2, 10),
            TdtTransition {
                emit_token: false,
                advance_frames: 3,
                next_emitted_at_t: 0,
            }
        );
        // Token with duration 0 stays on frame and increments emitted_at_t until max_symbols.
        assert_eq!(
            tdt_step_transition(42, 0, 2048, 0, 10),
            TdtTransition {
                emit_token: true,
                advance_frames: 0,
                next_emitted_at_t: 1,
            }
        );
        // Reaching max_symbols forces advancing 1 frame and resetting counter.
        assert_eq!(
            tdt_step_transition(42, 0, 2048, 9, 10),
            TdtTransition {
                emit_token: true,
                advance_frames: 1,
                next_emitted_at_t: 0,
            }
        );
        // Token with duration 2 emits and jumps 2 frames.
        assert_eq!(
            tdt_step_transition(42, 2, 2048, 3, 10),
            TdtTransition {
                emit_token: true,
                advance_frames: 2,
                next_emitted_at_t: 0,
            }
        );

        // Auxiliary CTC greedy decode collapses repeats and drops blank (id=4).
        let seq = [4, 1, 1, 2, 4, 2, 3, 4];
        let vocab_plus_blank = 5;
        let mut logits = vec![-1.0f32; seq.len() * vocab_plus_blank];
        for (t, &tok) in seq.iter().enumerate() {
            logits[t * vocab_plus_blank + tok] = 3.0;
        }
        assert_eq!(decode_ctc_token_ids(&logits, seq.len(), vocab_plus_blank, 4), vec![1, 2, 2, 3]);
    }

    #[test]
    #[ignore = "requires downloaded local typhoon-asr-edge-int8 bundle"]
    fn real_typhoon_edge_bundle_inference_succeeds_on_cpu() {
        let local_app_data =
            std::env::var("LOCALAPPDATA").expect("LOCALAPPDATA must be set on Windows");
        let bundle_dir = std::path::PathBuf::from(local_app_data)
            .join("com.openpood.desktop")
            .join("models")
            .join("typhoon-asr-edge-int8");
        assert!(bundle_dir.is_dir(), "expected bundle at {}", bundle_dir.display());

        let mut sessions =
            FastConformerSessions::load(&bundle_dir).expect("load Typhoon Edge ONNX sessions");
        let samples: Vec<f32> = (0..16_000)
            .map(|i| 0.05 * (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 16_000.0).sin())
            .collect();
        let abort = AtomicBool::new(false);
        let out = sessions.transcribe(&samples, &abort);
        assert!(out.is_ok(), "Typhoon Edge inference failed: {:?}", out.err());
    }

    #[test]
    #[ignore = "requires downloaded local openthai2.1-asr-edge bundle"]
    fn real_opentha_edge_bundle_inference_succeeds_on_cpu() {
        let local_app_data =
            std::env::var("LOCALAPPDATA").expect("LOCALAPPDATA must be set on Windows");
        let bundle_dir = std::path::PathBuf::from(local_app_data)
            .join("com.openpood.desktop")
            .join("models")
            .join("openthai2.1-asr-edge");
        assert!(bundle_dir.is_dir(), "expected bundle at {}", bundle_dir.display());

        let mut sessions =
            FastConformerSessions::load(&bundle_dir).expect("load OpenThai2.1 Edge ONNX sessions");
        let samples: Vec<f32> = (0..16_000)
            .map(|i| 0.05 * (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 16_000.0).sin())
            .collect();
        let abort = AtomicBool::new(false);
        let out = sessions.transcribe(&samples, &abort);
        assert!(out.is_ok(), "OpenThai2.1 Edge inference failed: {:?}", out.err());
    }
}
