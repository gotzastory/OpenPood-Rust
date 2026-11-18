use std::sync::OnceLock;

use regex::Regex;

fn thai_fillers() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?x)(?<=^|[\s,。.!?])(?:อื้?ม+|เอ[่้]อ+|อ[่๊]า+|อูม+)(?=$|[\s,。.!?])")
            .expect("thai fillers regex")
    })
}

fn english_fillers() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?<!-)\b(?:um+|uh+|uhm+|er+|ah+|hm+)\b(?!-)").expect("english fillers regex")
    })
}

pub fn strip_fillers(text: &str) -> String {
    if text.trim().is_empty() {
        return text.to_string();
    }

    let mut out = thai_fillers().replace_all(text, "").to_string();
    out = english_fillers().replace_all(&out, "").to_string();
    static COMMA: OnceLock<Regex> = OnceLock::new();
    out = COMMA
        .get_or_init(|| Regex::new(r"([,，、])\s*\1+").unwrap())
        .replace_all(&out, "$1")
        .into_owned();
    static TRIM: OnceLock<Regex> = OnceLock::new();
    out = TRIM
        .get_or_init(|| Regex::new(r"^[,\s]+|[,\s]+$").unwrap())
        .replace_all(&out, "")
        .into_owned();
    static SPACE: OnceLock<Regex> = OnceLock::new();
    out = SPACE
        .get_or_init(|| Regex::new(r"\s{2,}").unwrap())
        .replace_all(&out, " ")
        .into_owned();
    out.trim().to_string()
}

pub fn normalize_thai_spacing(text: &str) -> String {
    static THAI: OnceLock<Regex> = OnceLock::new();
    static TABS: OnceLock<Regex> = OnceLock::new();
    let mut out = THAI
        .get_or_init(|| Regex::new(r"([฀-๿])\s+(?=[฀-๿])").unwrap())
        .replace_all(text, "$1")
        .into_owned();
    out = TABS
        .get_or_init(|| Regex::new(r"[ \t]{2,}").unwrap())
        .replace_all(&out, " ")
        .into_owned();
    out.trim().to_string()
}