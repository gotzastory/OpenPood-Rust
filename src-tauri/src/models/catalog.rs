use serde::{Deserialize, Serialize};
use url::Url;

pub const DEFAULT_LOCAL_MODEL_ID: &str = "large-v3-turbo-q5_0";
pub const WHISPER_CPP_PREFIX: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";
pub const TYPHOON_WHISPER_PREFIX: &str =
    "https://huggingface.co/JoaoZaokk/typhoon-whisper-turbo-ggml/resolve/main/";
pub const DISTILL_TH_WHISPER_PREFIX: &str =
    "https://huggingface.co/ohmeet-com/distill-whisper-th-large-v3-ggml/resolve/main/";
pub const PAXA_POOPEY_ONNX_PREFIX: &str =
    "https://huggingface.co/pythainlp/pythaiasr-paxa-poopeyasr-50m-onnx/resolve/main/";
pub const TYPHOON_EDGE_ONNX_PREFIX: &str =
    "https://huggingface.co/pythainlp/pythaiasr-typhoon-asr-edge-onnx/resolve/main/";
pub const OPENTHAI21_EDGE_ONNX_PREFIX: &str =
    "https://huggingface.co/iapp/OpenThai2.1-ASR-Edge-20261205/resolve/main/";
pub const VISAI_OPENSPEECH_ONNX_PREFIX: &str =
    "https://huggingface.co/VISAI-AI/visai-openspeech-offline-flash-preview/resolve/main/";

pub const ALLOWED_DOWNLOAD_PREFIXES: &[&str] = &[
    WHISPER_CPP_PREFIX,
    TYPHOON_WHISPER_PREFIX,
    DISTILL_TH_WHISPER_PREFIX,
    PAXA_POOPEY_ONNX_PREFIX,
    TYPHOON_EDGE_ONNX_PREFIX,
    OPENTHAI21_EDGE_ONNX_PREFIX,
    VISAI_OPENSPEECH_ONNX_PREFIX,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EngineKind {
    WhisperGgml,
    PaxaOnnx,
    FastConformerOnnx,
    VisaiOnnx,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelArtifact {
    /// Path relative to `CatalogModel.repo_prefix` on Hugging Face (e.g. "onnx/encoder.onnx").
    pub remote_path: &'static str,
    /// Relative filename stored inside the bundle directory `models/<model_id>/`.
    /// Must be a single safe filename without path separators.
    pub local_name: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelLicense {
    pub id: &'static str,
    pub attribution: &'static str,
    pub source_url: &'static str,
    pub notice: Option<&'static str>,
}

#[derive(Debug, Clone, Copy)]
pub struct CatalogModel {
    pub id: &'static str,
    pub filename: &'static str,
    pub repo_prefix: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub size_bytes: u64,
    pub ram_mb: u32,
    pub recommended: bool,
    pub forced_language: Option<&'static str>,
    pub engine_kind: EngineKind,
    pub artifacts: &'static [ModelArtifact],
    pub license: ModelLicense,
}

impl CatalogModel {
    /// Whisper single-file `.bin` models keep their legacy flat file layout (`models/<id>.bin`)
    /// for 100% backward compatibility with existing user downloads.
    /// Multi-file bundles and ONNX models use a dedicated directory (`models/<id>/`).
    pub const fn uses_bundle_dir(&self) -> bool {
        self.artifacts.len() > 1 || !matches!(self.engine_kind, EngineKind::WhisperGgml)
    }
}

const WHISPER_MIT_LICENSE: ModelLicense = ModelLicense {
    id: "MIT",
    attribution: "OpenAI Whisper / ggerganov/whisper.cpp",
    source_url: "https://huggingface.co/ggerganov/whisper.cpp",
    notice: None,
};

const TYPHOON_WHISPER_LICENSE: ModelLicense = ModelLicense {
    id: "Apache-2.0",
    attribution: "SCB 10X Typhoon / JoaoZaokk",
    source_url: "https://huggingface.co/JoaoZaokk/typhoon-whisper-turbo-ggml",
    notice: None,
};

const DISTILL_TH_WHISPER_LICENSE: ModelLicense = ModelLicense {
    id: "MIT",
    attribution: "Biodatlab / ohmeet-com",
    source_url: "https://huggingface.co/ohmeet-com/distill-whisper-th-large-v3-ggml",
    notice: None,
};

const PAXA_POOPEY_LICENSE: ModelLicense = ModelLicense {
    id: "CC-BY-SA-4.0",
    attribution: "Paxa Labs / PyThaiNLP",
    source_url: "https://huggingface.co/pythainlp/pythaiasr-paxa-poopeyasr-50m-onnx",
    notice: Some("น้ำหนักโมเดลใช้สัญญาอนุญาต CC-BY-SA-4.0 (ต้องระบุที่มา Paxa Labs / PyThaiNLP)"),
};

const TYPHOON_EDGE_LICENSE: ModelLicense = ModelLicense {
    id: "CC-BY-SA-4.0",
    attribution: "SCB 10X Typhoon / PyThaiNLP",
    source_url: "https://huggingface.co/pythainlp/pythaiasr-typhoon-asr-edge-onnx",
    notice: Some("น้ำหนักโมเดลใช้สัญญาอนุญาต CC-BY-SA-4.0 (ต้องระบุที่มา SCB 10X Typhoon / PyThaiNLP)"),
};

const OPENTHAI21_EDGE_LICENSE: ModelLicense = ModelLicense {
    id: "OpenThai Community 1.0 (< $10M/yr)",
    attribution: "iApp Technology / OpenThai",
    source_url: "https://huggingface.co/iapp/OpenThai2.1-ASR-Edge-20261205",
    notice: Some("ใช้ฟรีรวมเชิงพาณิชย์สำหรับองค์กรที่มีรายได้/งบประมาณไม่เกิน $10M USD/ปี (OpenThai Community License 1.0)"),
};

const VISAI_OPENSPEECH_LICENSE: ModelLicense = ModelLicense {
    id: "CC-BY-SA-4.0",
    attribution: "VISAI OpenSpeech by VISAI AI",
    source_url: "https://huggingface.co/VISAI-AI/visai-openspeech-offline-flash-preview",
    notice: Some("น้ำหนักโมเดลใช้สัญญาอนุญาต CC-BY-SA-4.0 (ต้องระบุที่มา VISAI OpenSpeech by VISAI AI · Powered by VISAI OpenSpeech)"),
};

const VISAI_OPENSPEECH_OFFLINE_FLASH_ARTIFACTS: &[ModelArtifact] = &[
    ModelArtifact {
        remote_path: "encoder5_ctc.fp32.onnx",
        local_name: "encoder5_ctc.fp32.onnx",
        size_bytes: 1_055_311_655,
        sha256: "c277a31e02e51b93eac669a5a91914062ca181af35e6e9c107dfad3177a7f648",
    },
    ModelArtifact {
        remote_path: "tokenizer.model",
        local_name: "tokenizer.model",
        size_bytes: 437_113,
        sha256: "09932f3fff6cd869cc91de5bfb4f76599bff373e22bc1d26fe334a21dba3775f",
    },
    ModelArtifact {
        remote_path: "spec.json",
        local_name: "spec.json",
        size_bytes: 213_429,
        sha256: "dbffe1b3eb828259fae4aa581bc51bb5b897a01f63eadbfc13a003c4f6c802f2",
    },
    ModelArtifact {
        remote_path: "config.json",
        local_name: "config.json",
        size_bytes: 564,
        sha256: "f51fe895fe2f872050fbfb51cc4394167bf7623ea3cf168ed24c475eff58e644",
    },
];

const TYPHOON_EDGE_INT8_ARTIFACTS: &[ModelArtifact] = &[
    ModelArtifact {
        remote_path: "encoder.int8.onnx",
        local_name: "encoder.int8.onnx",
        size_bytes: 37_776_336,
        sha256: "f662f442c25614e14d229a245ddb49da5cb3eeca56f2e1b688ef128b7ef22569",
    },
    ModelArtifact {
        remote_path: "decoder_joint.int8.onnx",
        local_name: "decoder_joint.int8.onnx",
        size_bytes: 6_518_880,
        sha256: "d9d1b9ec10c9e7084d3321709c5ea3507ef4d3ac6137b3b4e5144951f55c3d88",
    },
    ModelArtifact {
        remote_path: "tokenizer.model",
        local_name: "tokenizer.model",
        size_bytes: 39_812,
        sha256: "583a8eff9711bf6aef637d83ee617c5fcf8d56b25cb18f3a9b3f3ed45402f1f9",
    },
    ModelArtifact {
        remote_path: "config.json",
        local_name: "config.json",
        size_bytes: 308,
        sha256: "d5ad3ac0cd487c2657dcdc1bd104002398308b10ead9d642b45592486ddceba6",
    },
];

const OPENTHAI21_EDGE_ARTIFACTS: &[ModelArtifact] = &[
    ModelArtifact {
        remote_path: "onnx/encoder.onnx",
        local_name: "encoder.onnx",
        size_bytes: 115_283_854,
        sha256: "8a0ea0e3d1b840b69cbc2feeabbf00e11a7c15ca9acc5928b88788cdaa7917e1",
    },
    ModelArtifact {
        remote_path: "onnx/decoder_joint.onnx",
        local_name: "decoder_joint.onnx",
        size_bytes: 25_941_828,
        sha256: "e6639872668e2707c9af28f59abca759940e5b5d308972df3fa077d25456c9e2",
    },
    ModelArtifact {
        remote_path: "onnx/tokenizer.model",
        local_name: "tokenizer.model",
        size_bytes: 41_929,
        sha256: "c822212df292d1f21ed12733a45e5c6dc646e9cb566026f88f47ec7827b6f3a6",
    },
    ModelArtifact {
        remote_path: "onnx/meta.json",
        local_name: "meta.json",
        size_bytes: 441,
        sha256: "22a041ce7206149c640053c78f77f450bf4eea01fe0b26c244e3e8d884fa143c",
    },
];

const PAXA_POOPEY_INT8_ARTIFACTS: &[ModelArtifact] = &[
    ModelArtifact {
        remote_path: "front.fp32.onnx",
        local_name: "front.fp32.onnx",
        size_bytes: 1_615_657,
        sha256: "555d29d5c69e048fbc3c33ed23375638d245dfec1493da6d5c0edb9926233b28",
    },
    ModelArtifact {
        remote_path: "pos.fp32.onnx",
        local_name: "pos.fp32.onnx",
        size_bytes: 1_146_067,
        sha256: "94ae5f8ba1491bf4c3bea9b5229bf993636f1ed3484e5998e4cdebb6677c1367",
    },
    ModelArtifact {
        remote_path: "cut.fp32.onnx",
        local_name: "cut.fp32.onnx",
        size_bytes: 5_254_751,
        sha256: "5de13f6d64a6483872cb107cba45ba9d15ef95c1852b2797618cc69d587b3552",
    },
    ModelArtifact {
        remote_path: "frame_encoder.int8.onnx",
        local_name: "frame_encoder.int8.onnx",
        size_bytes: 14_459_287,
        sha256: "1bf00da2300473c3f8091a259a18afd3a764c59003057a7be7c2371fb0983192",
    },
    ModelArtifact {
        remote_path: "syllable_reader.int8.onnx",
        local_name: "syllable_reader.int8.onnx",
        size_bytes: 34_775_520,
        sha256: "56414283640ddf05bcf035c879ee6d9b4537d8dce3c0e244784dcadc86a37ad7",
    },
    ModelArtifact {
        remote_path: "config.json",
        local_name: "config.json",
        size_bytes: 1_109,
        sha256: "78358f5c3641330c906baa889367943c5d7d145d3c88a234f4112a7b24c4ca4b",
    },
];

/// Official GGML models from ggerganov/whisper.cpp and verified Thai GGML repos.
/// Sizes and SHA-256 digests are pinned from the Hugging Face LFS tree.
pub const CATALOG: &[CatalogModel] = &[
    CatalogModel {
        id: "large-v3-turbo-q5_0",
        filename: "ggml-large-v3-turbo-q5_0.bin",
        repo_prefix: WHISPER_CPP_PREFIX,
        label: "Large v3 Turbo (Q5_0)",
        description: "แม่นยำสูงทั้งภาษาไทยและคำทับศัพท์อังกฤษ เร็วและคุ้มค่าที่สุดสำหรับ RTX 3050 4 GB และ CPU 6+ cores",
        size_bytes: 574_041_195,
        ram_mb: 1200,
        recommended: true,
        forced_language: None,
        engine_kind: EngineKind::WhisperGgml,
        artifacts: &[ModelArtifact {
            remote_path: "ggml-large-v3-turbo-q5_0.bin",
            local_name: "ggml-large-v3-turbo-q5_0.bin",
            size_bytes: 574_041_195,
            sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        }],
        license: WHISPER_MIT_LICENSE,
    },
    CatalogModel {
        id: "small-q5_1",
        filename: "ggml-small-q5_1.bin",
        repo_prefix: WHISPER_CPP_PREFIX,
        label: "Small (Q5_1)",
        description: "ขนาดเบา ดาวน์โหลดไว เหมาะกับเครื่อง RAM 8 GB หรือโหมด CPU-only",
        size_bytes: 190_085_487,
        ram_mb: 500,
        recommended: false,
        forced_language: None,
        engine_kind: EngineKind::WhisperGgml,
        artifacts: &[ModelArtifact {
            remote_path: "ggml-small-q5_1.bin",
            local_name: "ggml-small-q5_1.bin",
            size_bytes: 190_085_487,
            sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        }],
        license: WHISPER_MIT_LICENSE,
    },
    CatalogModel {
        id: "large-v3-turbo-q8_0",
        filename: "ggml-large-v3-turbo-q8_0.bin",
        repo_prefix: WHISPER_CPP_PREFIX,
        label: "Large v3 Turbo (Q8_0)",
        description: "ความแม่นยำสูงสุดในตระกูล Turbo (~99.9% ของ FP16) ใช้ VRAM/RAM มากขึ้นเล็กน้อย",
        size_bytes: 874_188_075,
        ram_mb: 1600,
        recommended: false,
        forced_language: None,
        engine_kind: EngineKind::WhisperGgml,
        artifacts: &[ModelArtifact {
            remote_path: "ggml-large-v3-turbo-q8_0.bin",
            local_name: "ggml-large-v3-turbo-q8_0.bin",
            size_bytes: 874_188_075,
            sha256: "317eb69c11673c9de1e1f0d459b253999804ec71ac4c23c17ecf5fbe24e259a1",
        }],
        license: WHISPER_MIT_LICENSE,
    },
    CatalogModel {
        id: "typhoon-whisper-turbo-q5_0",
        filename: "ggml-typhoon-whisper-turbo-q5_0.bin",
        repo_prefix: TYPHOON_WHISPER_PREFIX,
        label: "Typhoon Whisper Turbo (Q5_0)",
        description: "โมเดลเฉพาะภาษาไทย (Typhoon) แม่นยำสูงสำหรับภาษาไทยและสำเนียงไทย · ล็อกภาษาไทยอัตโนมัติ",
        size_bytes: 574_041_195,
        ram_mb: 1200,
        recommended: false,
        forced_language: Some("th"),
        engine_kind: EngineKind::WhisperGgml,
        artifacts: &[ModelArtifact {
            remote_path: "ggml-typhoon-whisper-turbo-q5_0.bin",
            local_name: "ggml-typhoon-whisper-turbo-q5_0.bin",
            size_bytes: 574_041_195,
            sha256: "2ffbb16719beda21f92f351ce66cef1e65cc2996b78556d1f77cbcc94ab88e67",
        }],
        license: TYPHOON_WHISPER_LICENSE,
    },
    CatalogModel {
        id: "distill-whisper-th-large-v3-q8_0",
        filename: "ggml-distill-th-large-v3-q8_0.bin",
        repo_prefix: DISTILL_TH_WHISPER_PREFIX,
        label: "Distill Whisper TH Large v3 (Q8_0)",
        description: "โมเดลเฉพาะภาษาไทยแบบ Distilled (Q8_0) เน้นความละเอียดสูงสำหรับภาษาไทย · ล็อกภาษาไทยอัตโนมัติ",
        size_bytes: 874_188_075,
        ram_mb: 1600,
        recommended: false,
        forced_language: Some("th"),
        engine_kind: EngineKind::WhisperGgml,
        artifacts: &[ModelArtifact {
            remote_path: "ggml-distill-th-large-v3-q8_0.bin",
            local_name: "ggml-distill-th-large-v3-q8_0.bin",
            size_bytes: 874_188_075,
            sha256: "c482cc6a3079844e8d8712fe0b048bec25d1751b3c289d1da07d570be67c3d32",
        }],
        license: DISTILL_TH_WHISPER_LICENSE,
    },
    CatalogModel {
        id: "paxa-poopeyasr-50m-int8",
        filename: "paxa-poopeyasr-50m-int8",
        repo_prefix: PAXA_POOPEY_ONNX_PREFIX,
        label: "Paxa PoopeyASR 50M (INT8)",
        description: "โมเดล ONNX Edge ขนาดจิ๋ว (57 MB) เด่นภาษาไทย + อังกฤษสลับภาษา รันไวมากบน CPU โดยไม่ต้องใช้การ์ดจอ",
        size_bytes: 57_252_391,
        ram_mb: 320,
        recommended: false,
        forced_language: None,
        engine_kind: EngineKind::PaxaOnnx,
        artifacts: PAXA_POOPEY_INT8_ARTIFACTS,
        license: PAXA_POOPEY_LICENSE,
    },
    CatalogModel {
        id: "typhoon-asr-edge-int8",
        filename: "typhoon-asr-edge-int8",
        repo_prefix: TYPHOON_EDGE_ONNX_PREFIX,
        label: "Typhoon ASR Edge (INT8)",
        description: "FastConformer TDT ขนาดเล็กที่สุด (44 MB) ถอดเสียงภาษาไทยไวมากบน CPU โดยไม่ต้องใช้การ์ดจอ",
        size_bytes: 44_335_336,
        ram_mb: 256,
        recommended: false,
        forced_language: Some("th"),
        engine_kind: EngineKind::FastConformerOnnx,
        artifacts: TYPHOON_EDGE_INT8_ARTIFACTS,
        license: TYPHOON_EDGE_LICENSE,
    },
    CatalogModel {
        id: "openthai2.1-asr-edge",
        filename: "openthai2.1-asr-edge",
        repo_prefix: OPENTHAI21_EDGE_ONNX_PREFIX,
        label: "OpenThai2.1 ASR Edge",
        description: "FastConformer TDT ความละเอียด FP32 (141 MB) แม่นยำสูงสำหรับภาษาไทย รันบน CPU · ฟรีเมื่อรายได้ < $10M/ปี",
        size_bytes: 141_268_052,
        ram_mb: 420,
        recommended: false,
        forced_language: Some("th"),
        engine_kind: EngineKind::FastConformerOnnx,
        artifacts: OPENTHAI21_EDGE_ARTIFACTS,
        license: OPENTHAI21_EDGE_LICENSE,
    },
    CatalogModel {
        id: "visai-openspeech-offline-flash",
        filename: "visai-openspeech-offline-flash",
        repo_prefix: VISAI_OPENSPEECH_ONNX_PREFIX,
        label: "VISAI OpenSpeech (Flash CTC)",
        description: "337M FP32 แม่นยำสูงมาก ไทย + อังกฤษ + จีน (โหมด Flash CTC) · ไฟล์ใหญ่ ~1.01 GB รันบน CPU ช้ากว่าโมเดล Edge",
        size_bytes: 1_055_962_761,
        ram_mb: 2400,
        recommended: false,
        forced_language: None,
        engine_kind: EngineKind::VisaiOnnx,
        artifacts: VISAI_OPENSPEECH_OFFLINE_FLASH_ARTIFACTS,
        license: VISAI_OPENSPEECH_LICENSE,
    },
];

pub fn find_model(id: &str) -> Option<&'static CatalogModel> {
    CATALOG.iter().find(|m| m.id == id)
}

pub fn artifact_download_url(model: &CatalogModel, artifact: &ModelArtifact) -> String {
    format!("{}{}", model.repo_prefix, artifact.remote_path)
}

pub fn validate_download_url(raw: &str) -> Result<(), String> {
    validate_download_url_against(raw, ALLOWED_DOWNLOAD_PREFIXES, CATALOG)
}

pub(crate) fn validate_download_url_against(
    raw: &str,
    allowed_prefixes: &[&str],
    catalog: &[CatalogModel],
) -> Result<(), String> {
    let parsed = Url::parse(raw).map_err(|_| "URL ดาวน์โหลดโมเดลไม่ถูกต้อง".to_string())?;
    if parsed.scheme() != "https" {
        return Err("อนุญาตเฉพาะลิงก์ดาวน์โหลดแบบ HTTPS เท่านั้น".to_string());
    }
    if parsed.host_str() != Some("huggingface.co") {
        return Err("URL ดาวน์โหลดโมเดลไม่อยู่ใน allowlist บน Hugging Face".to_string());
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err("URL ดาวน์โหลดโมเดลไม่อยู่ในรายการที่อนุญาต".to_string());
    }
    let normalized = parsed.as_str();
    let Some(matched_prefix) = allowed_prefixes
        .iter()
        .copied()
        .find(|prefix| normalized.starts_with(prefix))
    else {
        return Err("URL ดาวน์โหลดโมเดลไม่อยู่ใน allowlist บน Hugging Face".to_string());
    };
    let tail = &normalized[matched_prefix.len()..];
    if tail.is_empty()
        || tail.starts_with('/')
        || tail.ends_with('/')
        || tail.contains("//")
        || tail.contains('\\')
        || tail.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return Err("ชื่อไฟล์ใน URL ดาวน์โหลดไม่ถูกต้อง".to_string());
    }
    if !catalog.iter().any(|m| {
        m.repo_prefix == matched_prefix
            && m.artifacts.iter().any(|a| a.remote_path == tail)
    }) {
        return Err("ไม่อนุญาตให้ดาวน์โหลดไฟล์นอกรายการ catalog".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_nine_approved_models_and_default() {
        assert_eq!(CATALOG.len(), 9);
        let default = find_model(DEFAULT_LOCAL_MODEL_ID).expect("default model present");
        assert!(default.recommended);
        let paxa = find_model("paxa-poopeyasr-50m-int8").expect("paxa model present");
        assert_eq!(paxa.engine_kind, EngineKind::PaxaOnnx);
        assert_eq!(paxa.artifacts.len(), 6);
        assert_eq!(paxa.license.id, "CC-BY-SA-4.0");
        assert!(paxa.uses_bundle_dir());

        let typhoon_edge = find_model("typhoon-asr-edge-int8").expect("typhoon edge present");
        assert_eq!(typhoon_edge.engine_kind, EngineKind::FastConformerOnnx);
        assert_eq!(typhoon_edge.artifacts.len(), 4);
        assert_eq!(typhoon_edge.license.id, "CC-BY-SA-4.0");
        assert!(typhoon_edge.uses_bundle_dir());

        let opentha = find_model("openthai2.1-asr-edge").expect("openthai2.1 edge present");
        assert_eq!(opentha.engine_kind, EngineKind::FastConformerOnnx);
        assert_eq!(opentha.artifacts.len(), 4);
        assert!(opentha.license.id.contains("OpenThai Community 1.0"));
        assert!(opentha.uses_bundle_dir());

        let visai = find_model("visai-openspeech-offline-flash").expect("visai model present");
        assert_eq!(visai.engine_kind, EngineKind::VisaiOnnx);
        assert_eq!(visai.artifacts.len(), 4);
        assert_eq!(visai.license.id, "CC-BY-SA-4.0");
        assert_eq!(visai.license.attribution, "VISAI OpenSpeech by VISAI AI");
        assert!(visai.uses_bundle_dir());
        for m in CATALOG {
            assert!(!m.artifacts.is_empty(), "model {} must declare artifacts", m.id);
            let sum: u64 = m.artifacts.iter().map(|a| a.size_bytes).sum();
            assert_eq!(sum, m.size_bytes, "size_bytes sum mismatch for {}", m.id);
            assert!(!m.license.id.is_empty());
            assert!(!m.license.attribution.is_empty());
            assert!(m.license.source_url.starts_with("https://"));
            for art in m.artifacts {
                assert_eq!(art.sha256.len(), 64, "sha256 must be 64 hex chars for {}", m.id);
                assert!(art.sha256.chars().all(|c| c.is_ascii_hexdigit()));
                assert!(!art.local_name.contains('/') && !art.local_name.contains('\\'));
                assert!(validate_download_url(&artifact_download_url(m, art)).is_ok());
            }
        }
        assert_eq!(
            find_model("typhoon-whisper-turbo-q5_0").and_then(|m| m.forced_language),
            Some("th")
        );
        assert_eq!(
            find_model("distill-whisper-th-large-v3-q8_0").and_then(|m| m.forced_language),
            Some("th")
        );
        assert_eq!(
            find_model("large-v3-turbo-q5_0").and_then(|m| m.forced_language),
            None
        );
    }

    #[test]
    fn allowlist_rejects_arbitrary_or_malformed_urls() {
        for bad in [
            "http://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin",
            "http://huggingface.co/JoaoZaokk/typhoon-whisper-turbo-ggml/resolve/main/ggml-typhoon-whisper-turbo-q5_0.bin",
            "https://evil.example.com/ggml-small-q5_1.bin",
            "https://huggingface.co/someone-else/repo/resolve/main/ggml-small-q5_1.bin",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-unknown.bin",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-typhoon-whisper-turbo-q5_0.bin",
            "https://huggingface.co/JoaoZaokk/typhoon-whisper-turbo-ggml/resolve/main/ggml-small-q5_1.bin",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/../ggml-small-q5_1.bin",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin?x=1",
        ] {
            assert!(validate_download_url(bad).is_err(), "should reject {bad}");
        }
    }

    #[test]
    fn multi_file_bundle_allowlist_supports_nested_paths_and_rejects_traversal() {
        const TEST_PREFIX: &str = "https://huggingface.co/example/thai-onnx/resolve/main/";
        const TEST_ARTIFACTS: &[ModelArtifact] = &[
            ModelArtifact {
                remote_path: "onnx/encoder.onnx",
                local_name: "encoder.onnx",
                size_bytes: 100,
                sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            },
            ModelArtifact {
                remote_path: "config.json",
                local_name: "config.json",
                size_bytes: 20,
                sha256: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            },
        ];
        const TEST_CATALOG: &[CatalogModel] = &[CatalogModel {
            id: "test-onnx-bundle",
            filename: "test-onnx-bundle",
            repo_prefix: TEST_PREFIX,
            label: "Test ONNX",
            description: "Test",
            size_bytes: 120,
            ram_mb: 256,
            recommended: false,
            forced_language: Some("th"),
            engine_kind: EngineKind::PaxaOnnx,
            artifacts: TEST_ARTIFACTS,
            license: ModelLicense {
                id: "CC-BY-SA-4.0",
                attribution: "Example",
                source_url: "https://huggingface.co/example/thai-onnx",
                notice: None,
            },
        }];

        assert!(TEST_CATALOG[0].uses_bundle_dir());
        assert!(validate_download_url_against(
            "https://huggingface.co/example/thai-onnx/resolve/main/onnx/encoder.onnx",
            &[TEST_PREFIX],
            TEST_CATALOG
        )
        .is_ok());
        assert!(validate_download_url_against(
            "https://huggingface.co/example/thai-onnx/resolve/main/config.json",
            &[TEST_PREFIX],
            TEST_CATALOG
        )
        .is_ok());
        assert!(validate_download_url_against(
            "https://huggingface.co/example/thai-onnx/resolve/main/onnx/../secret.bin",
            &[TEST_PREFIX],
            TEST_CATALOG
        )
        .is_err());
        assert!(validate_download_url_against(
            "https://huggingface.co/example/thai-onnx/resolve/main/other.onnx",
            &[TEST_PREFIX],
            TEST_CATALOG
        )
        .is_err());
    }
}
