use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use ort::session::Session;
use ort::value::Tensor;
use serde::Deserialize;

use super::engine::{split_at_quiet, OnnxEngine};
use super::onnx_fastconformer::{decode_spm_tokens, parse_spm_pieces};

pub const SAMPLE_RATE: usize = 16_000;
const MIN_AUDIO_SAMPLES: usize = 320;
const MAX_CHUNK_SAMPLES: usize = 30 * SAMPLE_RATE;
const DEFAULT_BLANK_ID: i64 = 0;
const DEFAULT_TEXT0: usize = 888;
const BYTE_TOKEN_START: usize = 256;
const TIMESTAMP_TOKEN_START: usize = 512;

#[derive(Debug, Clone, Deserialize)]
struct RawVisaiSpec {
    #[serde(default)]
    vocab: Option<RawVisaiVocab>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawVisaiVocab {
    #[serde(default)]
    blank: Option<i64>,
    #[serde(default)]
    text0: Option<usize>,
    #[serde(default)]
    tokenizer: Option<String>,
}

#[derive(Debug, Clone)]
pub struct VisaiConfig {
    pub blank_id: i64,
    pub text0: usize,
    pub tokenizer_filename: String,
}

impl Default for VisaiConfig {
    fn default() -> Self {
        Self {
            blank_id: DEFAULT_BLANK_ID,
            text0: DEFAULT_TEXT0,
            tokenizer_filename: "tokenizer.model".to_string(),
        }
    }
}

impl VisaiConfig {
    pub fn from_spec_json(raw: &str) -> Result<Self, String> {
        let parsed: RawVisaiSpec = serde_json::from_str(raw)
            .map_err(|e| format!("แปลงข้อมูล spec.json ของ VISAI ไม่สำเร็จ: {e}"))?;
        let mut cfg = Self::default();
        if let Some(vocab) = parsed.vocab {
            if let Some(b) = vocab.blank {
                cfg.blank_id = b;
            }
            if let Some(t0) = vocab.text0 {
                cfg.text0 = t0;
            }
            if let Some(tok) = vocab.tokenizer {
                if !tok.is_empty() && !tok.contains('/') && !tok.contains('\\') && tok != ".." {
                    cfg.tokenizer_filename = tok;
                }
            }
        }
        Ok(cfg)
    }

    fn load_from_dir(bundle_dir: &Path) -> Result<Self, String> {
        let spec_path = bundle_dir.join("spec.json");
        if spec_path.is_file() {
            let raw = fs::read_to_string(&spec_path)
                .map_err(|e| format!("อ่าน spec.json ของ VISAI ไม่สำเร็จ: {e}"))?;
            return Self::from_spec_json(&raw);
        }
        Ok(Self::default())
    }
}

/// VISAI OpenSpeech Offline Flash CTC ONNX session.
/// `encoder5_ctc.fp32.onnx` fuses the 80-bin Slaney log-mel frontend (with `mel_stats.json`),
/// 18-layer FastConformer encoder, and CTC argmax into a single ONNX graph taking raw 16 kHz PCM.
pub struct VisaiSessions {
    cfg: VisaiConfig,
    sess_encoder_ctc: Session,
    pieces: Vec<String>,
}

impl VisaiSessions {
    pub fn load(bundle_dir: &Path) -> Result<Self, String> {
        let cfg = VisaiConfig::load_from_dir(bundle_dir)?;

        let tok_path = bundle_dir.join(&cfg.tokenizer_filename);
        let tok_bytes = fs::read(&tok_path)
            .map_err(|e| format!("อ่าน {} ของ VISAI ไม่สำเร็จ: {e}", cfg.tokenizer_filename))?;
        let pieces = parse_spm_pieces(&tok_bytes)?;
        if pieces.is_empty() {
            return Err("tokenizer.model ของ VISAI ไม่มีรายการคำศัพท์ (vocab ว่าง)".to_string());
        }

        let enc_path = bundle_dir.join("encoder5_ctc.fp32.onnx");
        if !enc_path.is_file() {
            return Err(format!(
                "ไม่พบไฟล์ encoder5_ctc.fp32.onnx ในโฟลเดอร์ {}",
                bundle_dir.display()
            ));
        }

        let sess_encoder_ctc = OnnxEngine::create_cpu_session_builder()?
            .commit_from_file(&enc_path)
            .map_err(|e| format!("โหลดไฟล์ encoder5_ctc.fp32.onnx ไม่สำเร็จ: {e}"))?;

        Ok(Self {
            cfg,
            sess_encoder_ctc,
            pieces,
        })
    }

    pub fn transcribe(&mut self, samples: &[f32], abort: &AtomicBool) -> Result<String, String> {
        if abort.load(Ordering::SeqCst) {
            return Err(crate::runtime::CANCELLED_MSG.to_string());
        }
        if samples.len() < MIN_AUDIO_SAMPLES {
            return Ok(String::new());
        }

        // Join collapsed token IDs across 30s windows and detokenize once so SentencePiece
        // handles word boundaries cleanly at chunk joins (matching VISAI reference runtime).
        let mut all_tokens = Vec::new();
        for chunk in split_at_quiet(samples, MAX_CHUNK_SAMPLES) {
            if abort.load(Ordering::SeqCst) {
                return Err(crate::runtime::CANCELLED_MSG.to_string());
            }
            if chunk.len() < MIN_AUDIO_SAMPLES {
                continue;
            }
            let chunk_tokens = self.encode_chunk_ctc(chunk)?;
            all_tokens.extend(chunk_tokens);
        }

        if abort.load(Ordering::SeqCst) {
            return Err(crate::runtime::CANCELLED_MSG.to_string());
        }

        let filtered = visai_filter_token_ids(&all_tokens, self.cfg.text0);
        Ok(decode_spm_tokens(&filtered, &self.pieces))
    }

    fn encode_chunk_ctc(&mut self, wav: &[f32]) -> Result<Vec<usize>, String> {
        let len = wav.len();
        let audio_tensor = Tensor::from_array(([1usize, len], wav.to_vec()))
            .map_err(|e| format!("สร้าง audio tensor ของ VISAI ไม่สำเร็จ: {e}"))?;
        let lens_tensor = Tensor::from_array(([1usize], vec![len as i64]))
            .map_err(|e| format!("สร้าง audio_lens tensor ของ VISAI ไม่สำเร็จ: {e}"))?;

        let outputs = self
            .sess_encoder_ctc
            .run(ort::inputs![
                "audio" => audio_tensor,
                "audio_lens" => lens_tensor
            ])
            .map_err(|e| format!("รัน VISAI encoder5_ctc ไม่สำเร็จ: {e}"))?;

        let (_, enc_lens) = outputs["enc_lens"]
            .try_extract_tensor::<i64>()
            .map_err(|e| format!("อ่าน enc_lens จาก VISAI ไม่สำเร็จ: {e}"))?;
        let (_, ctc_ids) = outputs["ctc_ids"]
            .try_extract_tensor::<i64>()
            .map_err(|e| format!("อ่าน ctc_ids จาก VISAI ไม่สำเร็จ: {e}"))?;

        let valid_frames = enc_lens
            .first()
            .copied()
            .unwrap_or(ctc_ids.len() as i64)
            .clamp(0, ctc_ids.len() as i64) as usize;

        Ok(visai_ctc_collapse(&ctc_ids[..valid_frames], self.cfg.blank_id))
    }
}

/// Collapses consecutive duplicate CTC frame predictions and removes `blank_id` (0).
pub fn visai_ctc_collapse(frame_ids: &[i64], blank_id: i64) -> Vec<usize> {
    let mut out = Vec::new();
    let mut prev: Option<i64> = None;
    for &id in frame_ids {
        if prev != Some(id) && id != blank_id && id >= 0 {
            if let Ok(u) = usize::try_from(id) {
                out.push(u);
            }
        }
        prev = Some(id);
    }
    out
}

/// Applies VISAI's detokenizer keep rule (`speech_server/text.py`):
/// keeps byte-fallback tokens (`256..512`) and text pieces (`>= text0`),
/// dropping special tokens (`0..256`) and timestamp tokens (`512..text0`).
pub fn visai_filter_token_ids(ids: &[usize], text0: usize) -> Vec<usize> {
    ids.iter()
        .copied()
        .filter(|&id| id >= BYTE_TOKEN_START && !(TIMESTAMP_TOKEN_START <= id && id < text0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_visai_spec_json_vocab_fields() {
        let sample = r#"{
            "name": "flash-offline-1811-p10",
            "vocab": {
                "size": 21885,
                "padded": 21888,
                "tokenizer": "tokenizer.model",
                "text0": 888,
                "blank": 0,
                "pad": 1,
                "eot": 3
            }
        }"#;
        let cfg = VisaiConfig::from_spec_json(sample).expect("parse visai spec");
        assert_eq!(cfg.blank_id, 0);
        assert_eq!(cfg.text0, 888);
        assert_eq!(cfg.tokenizer_filename, "tokenizer.model");
    }

    #[test]
    fn ctc_collapse_and_visai_filter_drop_blanks_specials_and_timestamps() {
        // 0 = blank, 18 = <|th|>, 512 = <|t0|>, 256..511 = byte tokens, 888+ = text pieces
        let raw = [0, 18, 18, 888, 888, 0, 889, 512, 890, 0, 890];
        let collapsed = visai_ctc_collapse(&raw, 0);
        assert_eq!(collapsed, vec![18, 888, 889, 512, 890, 890]);

        let kept = visai_filter_token_ids(&collapsed, 888);
        assert_eq!(kept, vec![888, 889, 890, 890]);
    }

    #[test]
    fn spm_decoder_decodes_visai_byte_fallback_and_multilingual_pieces() {
        // UTF-8 bytes for "ส" = 0xE0 0xB8 0xAA
        let mut pieces = vec!["<unk>".to_string(); 892];
        pieces[256] = "<0xE0>".to_string();
        pieces[257] = "<0xB8>".to_string();
        pieces[258] = "<0xAA>".to_string();
        pieces[888] = "วัสดี".to_string();
        pieces[889] = "▁AI".to_string();
        pieces[890] = "▁你好".to_string();

        let ids = visai_filter_token_ids(&[18, 256, 257, 258, 888, 512, 889, 890], 888);
        assert_eq!(decode_spm_tokens(&ids, &pieces), "สวัสดี AI 你好");
    }

    #[test]
    #[ignore = "requires downloaded local visai-openspeech-offline-flash bundle (~1.01 GB)"]
    fn real_visai_offline_flash_bundle_inference_succeeds_on_cpu() {
        let local_app_data =
            std::env::var("LOCALAPPDATA").expect("LOCALAPPDATA must be set on Windows");
        let bundle_dir = std::path::PathBuf::from(local_app_data)
            .join("com.openpood.desktop")
            .join("models")
            .join("visai-openspeech-offline-flash");
        assert!(bundle_dir.is_dir(), "expected bundle at {}", bundle_dir.display());

        let mut sessions =
            VisaiSessions::load(&bundle_dir).expect("load VISAI OpenSpeech ONNX session");
        let samples: Vec<f32> = (0..32_000)
            .map(|i| 0.05 * (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 16_000.0).sin())
            .collect();
        let abort = AtomicBool::new(false);
        let out = sessions.transcribe(&samples, &abort);
        assert!(out.is_ok(), "VISAI inference failed: {:?}", out.err());
    }
}
