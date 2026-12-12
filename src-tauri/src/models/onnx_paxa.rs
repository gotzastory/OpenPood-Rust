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
const NFFT: usize = 400;
const HOP: usize = 160;
const NMEL: usize = 128;
const N_BINS: usize = NFFT / 2 + 1; // 201
const MAX_CHUNK_SAMPLES: usize = 30 * SAMPLE_RATE;

#[derive(Debug, Clone, Deserialize)]
pub struct PaxaConfig {
    pub chars: Vec<String>,
    pub df: usize,
    pub lf: usize,
    pub up: usize,
    pub upmax: usize,
}

pub struct PaxaSessions {
    cfg: PaxaConfig,
    sess_front: Session,
    sess_pos: Session,
    sess_cut: Session,
    sess_fe: Session,
    sess_sr: Session,
    mel_fb: Vec<f32>,
    hann_win: Vec<f32>,
    fft: Arc<dyn RealToComplex<f32>>,
}

impl PaxaSessions {
    pub fn load(bundle_dir: &Path) -> Result<Self, String> {
        let cfg_path = bundle_dir.join("config.json");
        let cfg_raw = fs::read_to_string(&cfg_path)
            .map_err(|e| format!("อ่าน config.json ของ Paxa ไม่สำเร็จ: {e}"))?;
        let cfg: PaxaConfig = serde_json::from_str(&cfg_raw)
            .map_err(|e| format!("แปลงข้อมูล config.json ของ Paxa ไม่สำเร็จ: {e}"))?;

        let load_session = |filename: &str| -> Result<Session, String> {
            let path = bundle_dir.join(filename);
            OnnxEngine::create_cpu_session_builder()?
                .commit_from_file(&path)
                .map_err(|e| format!("โหลดไฟล์ ONNX '{filename}' ไม่สำเร็จ: {e}"))
        };

        let sess_front = load_session("front.fp32.onnx")?;
        let sess_pos = load_session("pos.fp32.onnx")?;
        let sess_cut = load_session("cut.fp32.onnx")?;
        let sess_fe = load_session("frame_encoder.int8.onnx")?;
        let sess_sr = load_session("syllable_reader.int8.onnx")?;

        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(NFFT);

        Ok(Self {
            cfg,
            sess_front,
            sess_pos,
            sess_cut,
            sess_fe,
            sess_sr,
            mel_fb: build_mel_filterbank(),
            hann_win: build_hann_window_periodic(NFFT),
            fft,
        })
    }

    pub fn transcribe(&mut self, samples: &[f32], abort: &AtomicBool) -> Result<String, String> {
        if abort.load(Ordering::SeqCst) {
            return Err("ยกเลิกการทำงานแล้ว".to_string());
        }
        if samples.len() < HOP * 2 {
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
            if chunk.len() < HOP * 2 {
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

        let (mel, t_frames, n_valid) = extract_mel(wav, &self.mel_fb, &self.hann_win, &self.fft);
        if n_valid < 2 {
            return Ok(String::new());
        }
        let olen = (n_valid - 1) / 2 + 1;

        // Stage 1: front.fp32.onnx
        let mel_tensor = Tensor::from_array(([1usize, t_frames, NMEL], mel))
            .map_err(|e| format!("สร้าง mel tensor ไม่สำเร็จ: {e}"))?;
        let olen_tensor = Tensor::from_array((Vec::<usize>::new(), vec![olen as i64]))
            .map_err(|e| format!("สร้าง olen tensor ไม่สำเร็จ: {e}"))?;
        let base_tensor = Tensor::from_array((Vec::<usize>::new(), vec![0i64]))
            .map_err(|e| format!("สร้าง base tensor ไม่สำเร็จ: {e}"))?;

        let (t_out, df, front_data) = {
            let outputs = self
                .sess_front
                .run(ort::inputs![
                    "mel" => mel_tensor,
                    "olen" => olen_tensor,
                    "base" => base_tensor
                ])
                .map_err(|e| format!("รัน Paxa front stage ไม่สำเร็จ: {e}"))?;
            let (shape, data) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("อ่านผลลัพธ์ Paxa front ไม่สำเร็จ: {e}"))?;
            if shape.len() != 3 {
                return Err(format!("รูปร่างผลลัพธ์ Paxa front ไม่ถูกต้อง: {shape:?}"));
            }
            (shape[1] as usize, shape[2] as usize, data.to_vec())
        };

        if abort.load(Ordering::SeqCst) {
            return Err("ยกเลิกการทำงานแล้ว".to_string());
        }

        // Stage 2: pos.fp32.onnx
        let proj_tensor = Tensor::from_array(([1usize, t_out, df], front_data))
            .map_err(|e| format!("สร้าง proj tensor ไม่สำเร็จ: {e}"))?;
        let pos_data = {
            let outputs = self
                .sess_pos
                .run(ort::inputs!["proj" => proj_tensor])
                .map_err(|e| format!("รัน Paxa pos stage ไม่สำเร็จ: {e}"))?;
            let (_, data) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("อ่านผลลัพธ์ Paxa pos ไม่สำเร็จ: {e}"))?;
            data.to_vec()
        };

        if abort.load(Ordering::SeqCst) {
            return Err("ยกเลิกการทำงานแล้ว".to_string());
        }

        // Stage 3: frame_encoder.int8.onnx
        let mut mask = vec![0.0f32; t_out * t_out];
        for row in 0..t_out {
            let base = row * t_out;
            for col in olen..t_out {
                mask[base + col] = -1e9;
            }
        }
        let x_tensor = Tensor::from_array(([1usize, t_out, df], pos_data))
            .map_err(|e| format!("สร้าง frame_encoder x tensor ไม่สำเร็จ: {e}"))?;
        let mask_tensor = Tensor::from_array(([1usize, 1usize, t_out, t_out], mask))
            .map_err(|e| format!("สร้าง frame_encoder mask tensor ไม่สำเร็จ: {e}"))?;
        let past_tensor =
            Tensor::from_array(([self.cfg.lf, 1usize, 0usize, self.cfg.df], Vec::<f32>::new()))
                .map_err(|e| format!("สร้าง frame_encoder past tensor ไม่สำเร็จ: {e}"))?;

        let h_valid: Vec<f32> = {
            let outputs = self
                .sess_fe
                .run(ort::inputs![
                    "x" => x_tensor,
                    "mask" => mask_tensor,
                    "past" => past_tensor
                ])
                .map_err(|e| format!("รัน Paxa frame_encoder ไม่สำเร็จ: {e}"))?;
            let (_, data) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("อ่านผลลัพธ์ Paxa frame_encoder ไม่สำเร็จ: {e}"))?;
            let valid_elems = olen * df;
            if data.len() < valid_elems {
                return Err("ผลลัพธ์จาก Paxa frame_encoder สั้นกว่าที่คาดไว้".to_string());
            }
            data[..valid_elems].to_vec()
        };

        if abort.load(Ordering::SeqCst) {
            return Err("ยกเลิกการทำงานแล้ว".to_string());
        }

        // Stage 4: cut.fp32.onnx (syllable boundary detection, offline head_idx = 0)
        let mut pair = vec![0.0f32; olen * 2 * df];
        for t in 0..olen {
            let dst = t * 2 * df;
            let cur = t * df;
            pair[dst..dst + df].copy_from_slice(&h_valid[cur..cur + df]);
            if t + 1 < olen {
                let nxt = (t + 1) * df;
                pair[dst + df..dst + 2 * df].copy_from_slice(&h_valid[nxt..nxt + df]);
            }
        }
        let pair_tensor = Tensor::from_array(([olen, 2 * df], pair))
            .map_err(|e| format!("สร้าง cut pair tensor ไม่สำเร็จ: {e}"))?;

        let mut ends: Vec<usize> = {
            let outputs = self
                .sess_cut
                .run(ort::inputs!["pair" => pair_tensor])
                .map_err(|e| format!("รัน Paxa cut stage ไม่สำเร็จ: {e}"))?;
            let (shape, data) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("อ่านผลลัพธ์ Paxa cut ไม่สำเร็จ: {e}"))?;
            let cols = if shape.len() >= 2 {
                shape[shape.len() - 1] as usize
            } else {
                1
            };
            let mut found = Vec::new();
            for t in 0..olen {
                if data.get(t * cols).copied().unwrap_or(0.0) > 0.0 {
                    found.push(t);
                }
            }
            found
        };
        if ends.is_empty() {
            ends.push(olen - 1);
        }

        let k = ends.len();
        let seg: Vec<usize> = (0..olen)
            .map(|t| ends.partition_point(|&e| e < t).min(k - 1))
            .collect();

        if abort.load(Ordering::SeqCst) {
            return Err("ยกเลิกการทำงานแล้ว".to_string());
        }

        // Stage 5: syllable_reader.int8.onnx
        let (oh, slot_idx, rep_idx) = build_reader_inputs(&seg, k, self.cfg.up, self.cfg.upmax);
        let p_len = slot_idx.len();

        let h_tensor = Tensor::from_array(([1usize, olen, df], h_valid))
            .map_err(|e| format!("สร้าง syllable_reader h tensor ไม่สำเร็จ: {e}"))?;
        let oh_tensor = Tensor::from_array(([olen, k], oh))
            .map_err(|e| format!("สร้าง syllable_reader oh tensor ไม่สำเร็จ: {e}"))?;
        let slot_tensor = Tensor::from_array(([p_len], slot_idx))
            .map_err(|e| format!("สร้าง syllable_reader slot_idx tensor ไม่สำเร็จ: {e}"))?;
        let rep_tensor = Tensor::from_array(([p_len], rep_idx))
            .map_err(|e| format!("สร้าง syllable_reader rep_idx tensor ไม่สำเร็จ: {e}"))?;

        let text = {
            let outputs = self
                .sess_sr
                .run(ort::inputs![
                    "h" => h_tensor,
                    "oh" => oh_tensor,
                    "slot_idx" => slot_tensor,
                    "rep_idx" => rep_tensor
                ])
                .map_err(|e| format!("รัน Paxa syllable_reader ไม่สำเร็จ: {e}"))?;
            let (shape, data) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("อ่านผลลัพธ์ Paxa syllable_reader ไม่สำเร็จ: {e}"))?;
            let vocab = *shape
                .last()
                .ok_or_else(|| "ผลลัพธ์ syllable_reader ว่าง".to_string())?
                as usize;
            if vocab == 0 {
                return Ok(String::new());
            }
            let steps = data.len() / vocab;
            decode_ctc_greedy(data, steps, vocab, &self.cfg.chars)
        };

        Ok(text.trim().to_string())
    }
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

/// Slaney-normalized Mel filterbank `[N_BINS, NMEL]` matching `pythaiasr/paxa_poopeyasr.py`.
pub fn build_mel_filterbank() -> Vec<f32> {
    let m_min = hz_to_mel_slaney(0.0);
    let m_max = hz_to_mel_slaney((SAMPLE_RATE as f64) / 2.0);
    let n_pts = NMEL + 2;
    let pts: Vec<f64> = (0..n_pts)
        .map(|i| {
            let m = m_min + (m_max - m_min) * (i as f64) / ((n_pts - 1) as f64);
            mel_to_hz_slaney(m)
        })
        .collect();

    let mut fb = vec![0.0f32; N_BINS * NMEL];
    for b in 0..N_BINS {
        let freq = ((SAMPLE_RATE as f64) / 2.0) * (b as f64) / ((N_BINS - 1) as f64);
        for m in 0..NMEL {
            let down = (freq - pts[m]) / (pts[m + 1] - pts[m]);
            let up = (pts[m + 2] - freq) / (pts[m + 2] - pts[m + 1]);
            let weight = down.min(up).max(0.0) * (2.0 / (pts[m + 2] - pts[m]));
            fb[b * NMEL + m] = weight as f32;
        }
    }
    fb
}

/// Periodic Hann window matching `torch.hann_window(n, periodic=True)`.
pub fn build_hann_window_periodic(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| (0.5 - 0.5 * (2.0 * PI * (i as f64) / (n as f64)).cos()) as f32)
        .collect()
}

/// Computes normalized Log10-Mel spectrogram `[1, T, 128]` from 16 kHz mono f32 samples.
/// Returns `(mel_data, T, n_valid_frames)`.
pub fn extract_mel(
    wav: &[f32],
    mel_fb: &[f32],
    hann_win: &[f32],
    fft: &Arc<dyn RealToComplex<f32>>,
) -> (Vec<f32>, usize, usize) {
    let n_valid = wav.len() / HOP;
    let t_frames = (n_valid.div_ceil(100) * 100).max(100);
    let min_len = t_frames * HOP;

    let mut wav_pad = Vec::with_capacity(wav.len().max(min_len));
    wav_pad.extend_from_slice(wav);
    if wav_pad.len() < min_len {
        wav_pad.resize(min_len, 0.0);
    }

    // Match np.pad(wav, (pad, pad), mode="reflect") where pad = NFFT / 2 = 200.
    let pad = NFFT / 2;
    let src_len = wav_pad.len();
    let mut padded = Vec::with_capacity(src_len + 2 * pad);
    for i in (1..=pad).rev() {
        padded.push(wav_pad[i]);
    }
    padded.extend_from_slice(&wav_pad);
    for i in 0..pad {
        padded.push(wav_pad[src_len - 2 - i]);
    }

    let mut mel = vec![0.0f32; t_frames * NMEL];
    let mut frame_buf = fft.make_input_vec();
    let mut spec_buf = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();
    let mut power = [0.0f32; N_BINS];

    for t in 0..t_frames {
        let start = t * HOP;
        for i in 0..NFFT {
            frame_buf[i] = padded[start + i] * hann_win[i];
        }
        let _ = fft.process_with_scratch(&mut frame_buf, &mut spec_buf, &mut scratch);
        for (b, c) in spec_buf.iter().enumerate() {
            power[b] = c.re * c.re + c.im * c.im;
        }
        let row = &mut mel[t * NMEL..(t + 1) * NMEL];
        for b in 0..N_BINS {
            let p = power[b];
            if p == 0.0 {
                continue;
            }
            let fb_row = &mel_fb[b * NMEL..(b + 1) * NMEL];
            for m in 0..NMEL {
                row[m] += p * fb_row[m];
            }
        }
        for v in row.iter_mut() {
            *v = v.max(1e-10).log10();
        }
    }

    if n_valid > 0 {
        let valid_elems = n_valid * NMEL;
        let mut peak = f32::NEG_INFINITY;
        for &v in &mel[..valid_elems] {
            if v > peak {
                peak = v;
            }
        }
        let floor = peak - 8.0;
        for v in &mut mel[..valid_elems] {
            *v = (v.max(floor) + 4.0) / 4.0;
        }
        for v in &mut mel[valid_elems..] {
            *v = 0.0;
        }
    } else {
        mel.fill(0.0);
    }

    (mel, t_frames, n_valid)
}

/// Builds `(oh [T, K], slot_idx [P], rep_idx [P])` for `syllable_reader.onnx`.
pub fn build_reader_inputs(
    seg: &[usize],
    k: usize,
    up: usize,
    upmax: usize,
) -> (Vec<f32>, Vec<i64>, Vec<i64>) {
    let t_len = seg.len();
    let mut oh = vec![0.0f32; t_len * k];
    let mut nfr = vec![0usize; k];
    for (t, &s) in seg.iter().enumerate() {
        if s < k {
            oh[t * k + s] = 1.0;
            nfr[s] += 1;
        }
    }

    let mut slot_idx = Vec::new();
    let mut rep_idx = Vec::new();
    for (j, &count) in nfr.iter().enumerate() {
        let pl = (up + 2 * (count / 12)).min(upmax);
        for r in 0..pl {
            slot_idx.push(j as i64);
            rep_idx.push(r as i64);
        }
    }
    (oh, slot_idx, rep_idx)
}

/// Greedy CTC decoder matching `PaxaPoopeyASR._decode_text`:
/// collapses consecutive duplicate tokens and skips `<blank>` (0) and `<unk>` (1).
pub fn decode_ctc_greedy(
    logits: &[f32],
    num_steps: usize,
    vocab_size: usize,
    chars: &[String],
) -> String {
    let mut out = String::new();
    let mut prev = 0usize;
    for step in 0..num_steps {
        let slice = &logits[step * vocab_size..(step + 1) * vocab_size];
        let mut best_idx = 0usize;
        let mut best_val = f32::NEG_INFINITY;
        for (i, &v) in slice.iter().enumerate() {
            if v > best_val {
                best_val = v;
                best_idx = i;
            }
        }
        if best_idx != prev && best_idx > 1 {
            if let Some(ch) = chars.get(best_idx) {
                out.push_str(ch);
            }
        }
        prev = best_idx;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mel_filterbank_and_extract_mel_produce_valid_shapes_and_norm() {
        let fb = build_mel_filterbank();
        assert_eq!(fb.len(), N_BINS * NMEL);
        assert!(fb.iter().all(|v| v.is_finite() && *v >= 0.0));
        assert!(fb.iter().copied().fold(0.0f32, f32::max) > 0.0);

        let win = build_hann_window_periodic(NFFT);
        assert_eq!(win.len(), NFFT);
        assert!(win[0].abs() < 1e-6);
        assert!((win[NFFT / 2] - 1.0).abs() < 1e-6);

        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(NFFT);

        // 0.5s sine wave at 440 Hz (8000 samples -> 50 valid frames, padded to T = 100)
        let wav: Vec<f32> = (0..8_000)
            .map(|i| 0.25 * (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 16_000.0).sin())
            .collect();
        let (mel, t_frames, n_valid) = extract_mel(&wav, &fb, &win, &fft);
        assert_eq!(n_valid, 50);
        assert_eq!(t_frames, 100);
        assert_eq!(mel.len(), 100 * NMEL);
        // Padded frames (>= n_valid) must be strictly zeroed.
        assert!(mel[50 * NMEL..].iter().all(|&v| v == 0.0));
        // Valid frames must be finite and within normalized dynamic range.
        assert!(mel[..50 * NMEL].iter().all(|v| v.is_finite()));
    }

    #[test]
    fn build_reader_inputs_matches_reference_formula() {
        // 2 slots: slot 0 has 14 frames (up + 2*(14/12) = 8), slot 1 has 3 frames (up = 6)
        let mut seg = vec![0usize; 14];
        seg.extend_from_slice(&[1, 1, 1]);
        let (oh, slot_idx, rep_idx) = build_reader_inputs(&seg, 2, 6, 12);
        assert_eq!(oh.len(), 17 * 2);
        assert_eq!(slot_idx.len(), 8 + 6);
        assert_eq!(rep_idx.len(), 8 + 6);
        assert_eq!(&slot_idx[..8], &[0; 8]);
        assert_eq!(&slot_idx[8..], &[1; 6]);
        assert_eq!(&rep_idx[..8], &[0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(&rep_idx[8..], &[0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn decode_ctc_collapses_repeats_and_skips_blank_and_unk_for_thai_and_english() {
        let chars: Vec<String> = vec![
            "<blank>", "<unk>", " ", "a", "i", "ส", "ว", "ั", "ด", "ี",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let vocab = chars.len();
        // Sequence: [blank, ส, ส, ว, blank, ั, ส, ด, ี, unk, ' ', a, a, i, blank] -> "สวัสดี ai"
        let seq = [0, 5, 5, 6, 0, 7, 5, 8, 9, 1, 2, 3, 3, 4, 0];
        let mut logits = vec![-5.0f32; seq.len() * vocab];
        for (step, &tok) in seq.iter().enumerate() {
            logits[step * vocab + tok] = 5.0;
        }
        let decoded = decode_ctc_greedy(&logits, seq.len(), vocab, &chars);
        assert_eq!(decoded, "สวัสดี ai");
    }

    #[test]
    #[ignore = "requires downloaded local paxa-poopeyasr-50m-int8 bundle"]
    fn real_paxa_bundle_inference_succeeds_on_cpu() {
        let local_app_data =
            std::env::var("LOCALAPPDATA").expect("LOCALAPPDATA must be set on Windows");
        let bundle_dir = std::path::PathBuf::from(local_app_data)
            .join("com.openpood.desktop")
            .join("models")
            .join("paxa-poopeyasr-50m-int8");
        assert!(bundle_dir.is_dir(), "expected bundle at {}", bundle_dir.display());

        let mut sessions = PaxaSessions::load(&bundle_dir).expect("load Paxa ONNX sessions");
        let samples: Vec<f32> = (0..16_000)
            .map(|i| 0.05 * (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 16_000.0).sin())
            .collect();
        let abort = AtomicBool::new(false);
        let out = sessions.transcribe(&samples, &abort);
        assert!(out.is_ok(), "Paxa inference failed: {:?}", out.err());
    }
}
