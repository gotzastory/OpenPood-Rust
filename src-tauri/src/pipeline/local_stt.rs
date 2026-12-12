use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use crate::models::{LocalSttBackend, LocalSttDispatcher, LocalTranscribeRequest, ModelManager};
use crate::storage::settings::AppSettings;

use super::provider::ProviderRequestError;
use crate::runtime::TH_EN_PROMPT_BIAS;
use super::transcribe::strip_special_tokens;

const REQUIRED_SAMPLE_RATE: u32 = 16_000;
const REQUIRED_CHANNELS: u16 = 1;
const REQUIRED_BITS_PER_SAMPLE: u16 = 16;

/// Converts 16-bit signed little-endian PCM bytes into normalized `[-1.0, 1.0)` f32 samples.
/// Backend-agnostic so Whisper, ONNX, and future local engines share the same audio front-end.
pub fn pcm16_le_bytes_to_f32(data: &[u8]) -> Result<Vec<f32>, String> {
    if data.is_empty() || data.len() % 2 != 0 {
        return Err("ข้อมูลเสียง PCM ในไฟล์ WAV ว่างหรือขนาดไม่ถูกต้อง".to_string());
    }
    let mut samples = Vec::with_capacity(data.len() / 2);
    for pair in data.chunks_exact(2) {
        let s = i16::from_le_bytes([pair[0], pair[1]]);
        samples.push(f32::from(s) / 32768.0);
    }
    Ok(samples)
}

/// Parses a 16 kHz, mono, 16-bit PCM WAV byte slice into normalized f32 samples.
pub fn parse_wav_pcm16_mono_16khz(wav: &[u8]) -> Result<Vec<f32>, String> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err("ไฟล์เสียงไม่ใช่รูปแบบ WAV ที่ถูกต้อง".to_string());
    }

    let mut offset = 12usize;
    let mut fmt_ok = false;
    let mut pcm_bytes: Option<&[u8]> = None;

    while offset + 8 <= wav.len() {
        let chunk_id = &wav[offset..offset + 4];
        let chunk_size = u32::from_le_bytes([
            wav[offset + 4],
            wav[offset + 5],
            wav[offset + 6],
            wav[offset + 7],
        ]) as usize;
        offset += 8;
        if offset + chunk_size > wav.len() {
            return Err("ข้อมูลไฟล์เสียง WAV ไม่สมบูรณ์".to_string());
        }

        if chunk_id == b"fmt " {
            if chunk_size < 16 {
                return Err("WAV fmt chunk สั้นเกินไป".to_string());
            }
            let audio_format = u16::from_le_bytes([wav[offset], wav[offset + 1]]);
            let channels = u16::from_le_bytes([wav[offset + 2], wav[offset + 3]]);
            let sample_rate = u32::from_le_bytes([
                wav[offset + 4],
                wav[offset + 5],
                wav[offset + 6],
                wav[offset + 7],
            ]);
            let bits_per_sample = u16::from_le_bytes([wav[offset + 14], wav[offset + 15]]);
            if audio_format != 1
                || channels != REQUIRED_CHANNELS
                || sample_rate != REQUIRED_SAMPLE_RATE
                || bits_per_sample != REQUIRED_BITS_PER_SAMPLE
            {
                return Err(format!(
                    "Local Whisper รองรับเฉพาะ WAV 16 kHz Mono 16-bit PCM (ได้รับ format={audio_format}, ch={channels}, rate={sample_rate}, bits={bits_per_sample})"
                ));
            }
            fmt_ok = true;
        } else if chunk_id == b"data" {
            pcm_bytes = Some(&wav[offset..offset + chunk_size]);
        }

        // RIFF chunks are word-aligned (padded to even byte boundary).
        offset += chunk_size + (chunk_size % 2);
    }

    if !fmt_ok {
        return Err("ไม่พบข้อมูลรูปแบบเสียง (fmt chunk) ในไฟล์ WAV".to_string());
    }
    let data = pcm_bytes.ok_or_else(|| "ไม่พบข้อมูลเสียง (data chunk) ในไฟล์ WAV".to_string())?;
    pcm16_le_bytes_to_f32(data)
}

pub async fn transcribe_local(
    manager: Arc<ModelManager>,
    audio: &[u8],
    mime_type: &str,
    settings: &AppSettings,
    dictionary_prompt: &str,
    abort: Arc<AtomicBool>,
) -> Result<String, ProviderRequestError> {
    let base_mime = mime_type.split(';').next().unwrap_or("").trim();
    if base_mime != "audio/wav" {
        return Err(ProviderRequestError::new(
            "โหมด Local Whisper ต้องส่งเสียงเป็นรูปแบบ audio/wav (16 kHz Mono)",
        ));
    }

    let samples = parse_wav_pcm16_mono_16khz(audio).map_err(ProviderRequestError::new)?;

    let mut prompt = String::from(TH_EN_PROMPT_BIAS);
    if !dictionary_prompt.trim().is_empty() {
        prompt.push(' ');
        prompt.push_str(dictionary_prompt.trim());
    }

    let language = if settings.language.trim().is_empty() {
        None
    } else {
        Some(settings.language.trim().to_string())
    };

    let engine = LocalSttDispatcher::new(manager);
    let raw = engine
        .transcribe(LocalTranscribeRequest {
            model_id: settings.local_model_id.clone(),
            compute_device: settings.local_compute_device,
            language,
            initial_prompt: prompt,
            samples,
            abort,
        })
        .await
        .map_err(ProviderRequestError::new)?;

    Ok(strip_special_tokens(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_wav(sample_rate: u32, channels: u16, bits: u16, pcm: &[i16], with_junk: bool) -> Vec<u8> {
        let data_len = (pcm.len() * 2) as u32;
        let byte_rate = sample_rate * u32::from(channels) * u32::from(bits / 8);
        let block_align = channels * (bits / 8);
        let junk_len: u32 = if with_junk { 12 } else { 0 };
        let riff_size = 36 + junk_len + data_len;

        let mut out = Vec::with_capacity((riff_size + 8) as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&riff_size.to_le_bytes());
        out.extend_from_slice(b"WAVE");
        if with_junk {
            out.extend_from_slice(b"JUNK");
            out.extend_from_slice(&4u32.to_le_bytes());
            out.extend_from_slice(&[0u8; 4]);
        }
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for s in pcm {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    #[test]
    fn parses_valid_16khz_mono_wav_and_skips_junk_chunk() {
        let wav = build_wav(16_000, 1, 16, &[0, 16384, -16384, 32767], true);
        let samples = parse_wav_pcm16_mono_16khz(&wav).expect("valid wav");
        assert_eq!(samples.len(), 4);
        assert!((samples[0] - 0.0).abs() < 1e-5);
        assert!((samples[1] - 0.5).abs() < 1e-3);
        assert!((samples[2] + 0.5).abs() < 1e-3);
        assert!(samples[3] > 0.99);
    }

    #[test]
    fn pcm16_le_bytes_to_f32_handles_bounds_and_invalid_lengths() {
        let mut bytes = Vec::new();
        for v in [i16::MIN, -16384, 0, 16384, i16::MAX] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let samples = pcm16_le_bytes_to_f32(&bytes).expect("valid pcm16");
        assert_eq!(samples.len(), 5);
        assert!((samples[0] + 1.0).abs() < 1e-6);
        assert!((samples[1] + 0.5).abs() < 1e-6);
        assert!((samples[2] - 0.0).abs() < 1e-6);
        assert!((samples[3] - 0.5).abs() < 1e-6);
        assert!(samples[4] > 0.9999 && samples[4] < 1.0);

        assert!(pcm16_le_bytes_to_f32(&[]).is_err());
        assert!(pcm16_le_bytes_to_f32(&[0x01, 0x02, 0x03]).is_err());
    }

    #[test]
    fn rejects_invalid_sample_rate_channels_and_headers() {
        let bad_rate = build_wav(44_100, 1, 16, &[0, 1], false);
        assert!(parse_wav_pcm16_mono_16khz(&bad_rate).is_err());

        let stereo = build_wav(16_000, 2, 16, &[0, 1], false);
        assert!(parse_wav_pcm16_mono_16khz(&stereo).is_err());

        assert!(parse_wav_pcm16_mono_16khz(b"not a wav").is_err());
    }
}
