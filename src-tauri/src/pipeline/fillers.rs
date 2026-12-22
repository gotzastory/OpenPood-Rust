use std::sync::OnceLock;

use regex::Regex;

// `regex` has no lookaround — keep boundary chars via capture groups instead.
fn thai_fillers() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?x)(^|[\s,。.!?])(?:อื้?ม+|เอ[่้]อ+|อ[่๊]า+|อูม+)($|[\s,。.!?])")
            .expect("thai fillers regex")
    })
}

// No "er"/"ah": they are real words ("ห้อง ER", "100 Ah").
fn english_fillers() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(^|[^A-Za-z-])(?:um+|uh+|uhm+|hm+)($|[^A-Za-z-])")
            .expect("english fillers regex")
    })
}

pub fn strip_fillers(text: &str) -> String {
    if text.trim().is_empty() {
        return text.to_string();
    }

    // Each match eats its trailing boundary, so back-to-back fillers need another pass.
    let mut out = text.to_string();
    loop {
        let next = english_fillers()
            .replace_all(&thai_fillers().replace_all(&out, "$1$2"), "$1$2")
            .into_owned();
        if next == out {
            break;
        }
        out = next;
    }
    // No backrefs in `regex` — collapse each comma style separately.
    static COMMAS: OnceLock<[(Regex, &'static str); 3]> = OnceLock::new();
    let commas = COMMAS.get_or_init(|| {
        [
            (Regex::new(r",\s*,+").expect("comma ,"), ","),
            (Regex::new(r"，\s*，+").expect("comma ，"), "，"),
            (Regex::new(r"、\s*、+").expect("comma 、"), "、"),
        ]
    });
    for (re, repl) in commas {
        loop {
            let next = re.replace_all(&out, *repl).into_owned();
            if next == out {
                break;
            }
            out = next;
        }
    }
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
    let thai = THAI.get_or_init(|| Regex::new(r"([\u0E00-\u0E45\u0E47-\u0E7F])\s+([\u0E00-\u0E7F])").unwrap());
    // Capture form only merges pairs; repeat until stable (lookahead did one pass).
    let mut out = text.to_string();
    loop {
        let next = thai.replace_all(&out, "$1$2").into_owned();
        if next == out {
            break;
        }
        out = next;
    }
    out = TABS
        .get_or_init(|| Regex::new(r"[ \t]{2,}").unwrap())
        .replace_all(&out, " ")
        .into_owned();
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_thai_and_english_fillers() {
        assert_eq!(strip_fillers("อืม สวัสดี um hello"), "สวัสดี hello");
    }

    #[test]
    fn keeps_er_and_ah_words() {
        assert_eq!(strip_fillers("ห้อง ER แบต 100 Ah"), "ห้อง ER แบต 100 Ah");
    }

    #[test]
    fn strips_back_to_back_fillers() {
        assert_eq!(strip_fillers("อืม อืม ครับ um um hello"), "ครับ hello");
    }

    #[test]
    fn collapses_duplicate_commas() {
        assert_eq!(strip_fillers("hello,, world，， ok、、"), "hello, world， ok、");
    }

    #[test]
    fn collapses_thai_spaces() {
        assert_eq!(normalize_thai_spacing("วัน นี้"), "วันนี้");
    }
}
