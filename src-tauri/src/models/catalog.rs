use url::Url;

pub const DEFAULT_LOCAL_MODEL_ID: &str = "large-v3-turbo-q5_0";
pub const ALLOWED_DOWNLOAD_PREFIX: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";

#[derive(Debug, Clone, Copy)]
pub struct CatalogModel {
    pub id: &'static str,
    pub filename: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub size_bytes: u64,
    pub ram_mb: u32,
    pub sha256: &'static str,
    pub recommended: bool,
}

/// Official GGML models from ggerganov/whisper.cpp (MIT License).
/// Sizes and SHA-256 digests are pinned from the Hugging Face LFS tree.
pub const CATALOG: &[CatalogModel] = &[
    CatalogModel {
        id: "large-v3-turbo-q5_0",
        filename: "ggml-large-v3-turbo-q5_0.bin",
        label: "Large v3 Turbo (Q5_0)",
        description: "แม่นยำสูงทั้งภาษาไทยและคำทับศัพท์อังกฤษ เร็วและคุ้มค่าที่สุดสำหรับ RTX 3050 4 GB และ CPU 6+ cores",
        size_bytes: 574_041_195,
        ram_mb: 1200,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        recommended: true,
    },
    CatalogModel {
        id: "small-q5_1",
        filename: "ggml-small-q5_1.bin",
        label: "Small (Q5_1)",
        description: "ขนาดเบา ดาวน์โหลดไว เหมาะกับเครื่อง RAM 8 GB หรือโหมด CPU-only",
        size_bytes: 190_085_487,
        ram_mb: 500,
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
        recommended: false,
    },
    CatalogModel {
        id: "large-v3-turbo-q8_0",
        filename: "ggml-large-v3-turbo-q8_0.bin",
        label: "Large v3 Turbo (Q8_0)",
        description: "ความแม่นยำสูงสุดในตระกูล Turbo (~99.9% ของ FP16) ใช้ VRAM/RAM มากขึ้นเล็กน้อย",
        size_bytes: 874_188_075,
        ram_mb: 1600,
        sha256: "317eb69c11673c9de1e1f0d459b253999804ec71ac4c23c17ecf5fbe24e259a1",
        recommended: false,
    },
];

pub fn find_model(id: &str) -> Option<&'static CatalogModel> {
    CATALOG.iter().find(|m| m.id == id)
}

pub fn download_url(model: &CatalogModel) -> String {
    format!("{ALLOWED_DOWNLOAD_PREFIX}{}", model.filename)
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
    if !normalized.starts_with(ALLOWED_DOWNLOAD_PREFIX) {
        return Err("URL ดาวน์โหลดโมเดลไม่อยู่ใน allowlist (ggerganov/whisper.cpp)".to_string());
    }
    let tail = &normalized[ALLOWED_DOWNLOAD_PREFIX.len()..];
    if tail.is_empty() || tail.contains('/') || tail.contains("..") {
        return Err("ชื่อไฟล์ใน URL ดาวน์โหลดไม่ถูกต้อง".to_string());
    }
    if !CATALOG.iter().any(|m| m.filename == tail) {
        return Err("ไม่อนุญาตให้ดาวน์โหลดไฟล์นอกรายการ catalog".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_three_approved_models_and_default() {
        assert_eq!(CATALOG.len(), 3);
        let default = find_model(DEFAULT_LOCAL_MODEL_ID).expect("default model present");
        assert!(default.recommended);
        for m in CATALOG {
            assert_eq!(m.sha256.len(), 64, "sha256 must be 64 hex chars for {}", m.id);
            assert!(m.sha256.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(validate_download_url(&download_url(m)).is_ok());
        }
    }

    #[test]
    fn allowlist_rejects_arbitrary_or_malformed_urls() {
        for bad in [
            "http://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin",
            "https://evil.example.com/ggml-small-q5_1.bin",
            "https://huggingface.co/someone-else/repo/resolve/main/ggml-small-q5_1.bin",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-unknown.bin",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/../ggml-small-q5_1.bin",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin?x=1",
        ] {
            assert!(validate_download_url(bad).is_err(), "should reject {bad}");
        }
    }
}
