use url::Url;

pub const DEFAULT_LOCAL_MODEL_ID: &str = "large-v3-turbo-q5_0";
pub const WHISPER_CPP_PREFIX: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";
pub const TYPHOON_WHISPER_PREFIX: &str =
    "https://huggingface.co/JoaoZaokk/typhoon-whisper-turbo-ggml/resolve/main/";
pub const DISTILL_TH_WHISPER_PREFIX: &str =
    "https://huggingface.co/ohmeet-com/distill-whisper-th-large-v3-ggml/resolve/main/";

pub const ALLOWED_DOWNLOAD_PREFIXES: &[&str] = &[
    WHISPER_CPP_PREFIX,
    TYPHOON_WHISPER_PREFIX,
    DISTILL_TH_WHISPER_PREFIX,
];

#[derive(Debug, Clone, Copy)]
pub struct CatalogModel {
    pub id: &'static str,
    pub filename: &'static str,
    pub repo_prefix: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub size_bytes: u64,
    pub ram_mb: u32,
    pub sha256: &'static str,
    pub recommended: bool,
    pub forced_language: Option<&'static str>,
}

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
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        recommended: true,
        forced_language: None,
    },
    CatalogModel {
        id: "small-q5_1",
        filename: "ggml-small-q5_1.bin",
        repo_prefix: WHISPER_CPP_PREFIX,
        label: "Small (Q5_1)",
        description: "ขนาดเบา ดาวน์โหลดไว เหมาะกับเครื่อง RAM 8 GB หรือโหมด CPU-only",
        size_bytes: 190_085_487,
        ram_mb: 500,
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        recommended: false,
        forced_language: None,
    },
    CatalogModel {
        id: "large-v3-turbo-q8_0",
        filename: "ggml-large-v3-turbo-q8_0.bin",
        repo_prefix: WHISPER_CPP_PREFIX,
        label: "Large v3 Turbo (Q8_0)",
        description: "ความแม่นยำสูงสุดในตระกูล Turbo (~99.9% ของ FP16) ใช้ VRAM/RAM มากขึ้นเล็กน้อย",
        size_bytes: 874_188_075,
        ram_mb: 1600,
        sha256: "317eb69c11673c9de1e1f0d459b253999804ec71ac4c23c17ecf5fbe24e259a1",
        recommended: false,
        forced_language: None,
    },
    CatalogModel {
        id: "typhoon-whisper-turbo-q5_0",
        filename: "ggml-typhoon-whisper-turbo-q5_0.bin",
        repo_prefix: TYPHOON_WHISPER_PREFIX,
        label: "Typhoon Whisper Turbo (Q5_0)",
        description: "โมเดลเฉพาะภาษาไทย (Typhoon) แม่นยำสูงสำหรับภาษาไทยและสำเนียงไทย · ล็อกภาษาไทยอัตโนมัติ",
        size_bytes: 574_041_195,
        ram_mb: 1200,
        sha256: "2ffbb16719beda21f92f351ce66cef1e65cc2996b78556d1f77cbcc94ab88e67",
        recommended: false,
        forced_language: Some("th"),
    },
    CatalogModel {
        id: "distill-whisper-th-large-v3-q8_0",
        filename: "ggml-distill-th-large-v3-q8_0.bin",
        repo_prefix: DISTILL_TH_WHISPER_PREFIX,
        label: "Distill Whisper TH Large v3 (Q8_0)",
        description: "โมเดลเฉพาะภาษาไทยแบบ Distilled (Q8_0) เน้นความละเอียดสูงสำหรับภาษาไทย · ล็อกภาษาไทยอัตโนมัติ",
        size_bytes: 874_188_075,
        ram_mb: 1600,
        sha256: "c482cc6a3079844e8d8712fe0b048bec25d1751b3c289d1da07d570be67c3d32",
        recommended: false,
        forced_language: Some("th"),
    },
];

pub fn find_model(id: &str) -> Option<&'static CatalogModel> {
    CATALOG.iter().find(|m| m.id == id)
}

pub fn download_url(model: &CatalogModel) -> String {
    format!("{}{}", model.repo_prefix, model.filename)
}

pub fn validate_download_url(raw: &str) -> Result<(), String> {
    let parsed = Url::parse(raw).map_err(|_| "URL ดาวน์โหลดโมเดลไม่ถูกต้อง".to_string())?;
    if parsed.scheme() != "https" {
        return Err("อนุญาตเฉพาะลิงก์ดาวน์โหลดแบบ HTTPS เท่านั้น".to_string());
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err("URL ดาวน์โหลดโมเดลไม่อยู่ในรายการที่อนุญาต".to_string());
    }
    let normalized = parsed.as_str();
    let Some(matched_prefix) = ALLOWED_DOWNLOAD_PREFIXES
        .iter()
        .copied()
        .find(|prefix| normalized.starts_with(prefix))
    else {
        return Err("URL ดาวน์โหลดโมเดลไม่อยู่ใน allowlist บน Hugging Face".to_string());
    };
    let tail = &normalized[matched_prefix.len()..];
    if tail.is_empty() || tail.contains('/') || tail.contains("..") {
        return Err("ชื่อไฟล์ใน URL ดาวน์โหลดไม่ถูกต้อง".to_string());
    }
    if !CATALOG
        .iter()
        .any(|m| m.repo_prefix == matched_prefix && m.filename == tail)
    {
        return Err("ไม่อนุญาตให้ดาวน์โหลดไฟล์นอกรายการ catalog".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_five_approved_models_and_default() {
        assert_eq!(CATALOG.len(), 5);
        let default = find_model(DEFAULT_LOCAL_MODEL_ID).expect("default model present");
        assert!(default.recommended);
        for m in CATALOG {
            assert_eq!(m.sha256.len(), 64, "sha256 must be 64 hex chars for {}", m.id);
            assert!(m.sha256.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(validate_download_url(&download_url(m)).is_ok());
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
}
