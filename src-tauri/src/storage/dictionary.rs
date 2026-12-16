use std::collections::HashSet;
use std::path::PathBuf;

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

use crate::pipeline::fillers::normalize_thai_spacing;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrectionRule {
    pub from: String,
    pub to: String,
    #[serde(default = "default_true")]
    pub space_between: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DictionaryFile {
    #[serde(default)]
    words: Vec<String>,
    #[serde(default)]
    corrections: Vec<CorrectionRule>,
}

fn dictionary_path() -> PathBuf {
    super::store_directory().join("dictionary.json")
}

pub struct DictionaryStore {
    path: PathBuf,
    data: RwLock<DictionaryFile>,
    load_warning: parking_lot::Mutex<Option<String>>,
    persist_blocked: bool,
}

fn is_ascii_alnum(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
}

struct CorrectionMatcher {
    pattern_chars: Vec<char>,
    pattern_lower: Vec<char>,
    to: String,
    space_between: bool,
    is_ascii: bool,
    explicit: bool,
    order: usize,
}

fn build_matchers(rules: &[CorrectionRule]) -> Vec<CorrectionMatcher> {
    let mut matchers = Vec::new();
    let mut explicit_keys = HashSet::new();

    let valid_rules: Vec<(usize, String, String, bool)> = rules
        .iter()
        .enumerate()
        .filter_map(|(order, r)| {
            let from = r.from.trim().to_string();
            let to = r.to.trim().to_string();
            if from.is_empty() || to.is_empty() {
                None
            } else {
                Some((order, from, to, r.space_between))
            }
        })
        .collect();

    // An explicit rule always gets a matcher; a normalized variant only when its key is still free.
    let mut push = |order: usize, from: &str, to: &str, space_between: bool, explicit: bool| {
        let is_ascii = from.is_ascii();
        let key = if is_ascii {
            format!("a:{}", from.to_ascii_lowercase())
        } else {
            format!("u:{from}")
        };
        if !explicit_keys.insert(key) && !explicit {
            return;
        }
        let pattern_chars: Vec<char> = from.chars().collect();
        let pattern_lower = if is_ascii {
            pattern_chars.iter().map(|c| c.to_ascii_lowercase()).collect()
        } else {
            pattern_chars.clone()
        };
        matchers.push(CorrectionMatcher {
            pattern_chars,
            pattern_lower,
            to: to.to_string(),
            space_between,
            is_ascii,
            explicit,
            order,
        });
    };

    for (order, from, to, space_between) in &valid_rules {
        push(*order, from, to, *space_between, true);
    }

    for (order, from, to, space_between) in &valid_rules {
        let normalized = normalize_thai_spacing(from);
        if !normalized.is_empty() && normalized != *from {
            push(*order, &normalized, to, *space_between, false);
        }
    }

    matchers.sort_by(|a, b| {
        b.pattern_chars
            .len()
            .cmp(&a.pattern_chars.len())
            .then_with(|| b.explicit.cmp(&a.explicit))
            .then_with(|| a.order.cmp(&b.order))
    });

    matchers
}

fn matches_at(chars: &[char], start: usize, matcher: &CorrectionMatcher) -> bool {
    let len = matcher.pattern_chars.len();
    if start + len > chars.len() {
        return false;
    }
    if matcher.is_ascii {
        for j in 0..len {
            if chars[start + j].to_ascii_lowercase() != matcher.pattern_lower[j] {
                return false;
            }
        }
        true
    } else {
        for j in 0..len {
            if chars[start + j] != matcher.pattern_chars[j] {
                return false;
            }
        }
        true
    }
}

pub fn apply_corrections_to_text(text: &str, rules: &[CorrectionRule]) -> String {
    let matchers = build_matchers(rules);
    if matchers.is_empty() || text.is_empty() {
        return text.to_string();
    }

    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut last_was_rule = false;
    let mut last_space_between = false;
    let mut last_rule_from_ends_ascii = false;
    let mut i = 0;

    while i < chars.len() {
        let matched = matchers.iter().find(|m| matches_at(&chars, i, m));
        if let Some(m) = matched {
            let out_last = out.chars().last();
            let to_first = m.to.chars().next();
            let from_first = m.pattern_chars.first().copied();
            let from_last = m.pattern_chars.last().copied();

            if let (Some(ol), Some(tf)) = (out_last, to_first) {
                if is_ascii_alnum(ol) && is_ascii_alnum(tf) {
                    let should_space = if last_was_rule {
                        last_space_between && m.space_between
                    } else {
                        m.space_between && !from_first.is_some_and(is_ascii_alnum)
                    };
                    if should_space {
                        out.push(' ');
                    }
                }
            }

            out.push_str(&m.to);
            last_was_rule = true;
            last_space_between = m.space_between;
            last_rule_from_ends_ascii = from_last.is_some_and(is_ascii_alnum);
            i += m.pattern_chars.len();
        } else {
            let ch = chars[i];
            if last_was_rule
                && last_space_between
                && !last_rule_from_ends_ascii
                && out.chars().last().is_some_and(is_ascii_alnum)
                && is_ascii_alnum(ch)
            {
                out.push(' ');
            }
            out.push(ch);
            last_was_rule = false;
            last_space_between = false;
            last_rule_from_ends_ascii = false;
            i += 1;
        }
    }

    out
}

impl DictionaryStore {
    pub fn load() -> Self {
        let _ = super::ensure_store_dir();
        Self::load_from(dictionary_path())
    }

    pub(crate) fn load_from(path: PathBuf) -> Self {
        let (data, load_warning, persist_blocked) =
            super::load_json_or_backup::<DictionaryFile>(&path, "dictionary.json")
                .or_default(Default::default);
        Self {
            path,
            data: RwLock::new(data),
            load_warning: parking_lot::Mutex::new(load_warning),
            persist_blocked,
        }
    }

    pub fn take_load_warning(&self) -> Option<String> {
        self.load_warning.lock().take()
    }

    fn persist(&self, data: &DictionaryFile) -> Result<(), String> {
        if self.persist_blocked {
            return Err("ไฟล์พจนานุกรมเดิมอ่านไม่ได้ จึงไม่บันทึกทับ กรุณาตรวจสิทธิ์ไฟล์".to_string());
        }
        let json = serde_json::to_string_pretty(data)
            .map_err(|_| "บันทึกพจนานุกรมไม่สำเร็จ".to_string())?;
        super::write_atomic(&self.path, json.as_bytes())
            .map_err(|_| "บันทึกพจนานุกรมไม่สำเร็จ".to_string())
    }

    pub fn list_words(&self) -> Vec<String> {
        self.data.read().words.clone()
    }

    pub fn set_words(&self, words: Vec<String>) -> Result<Vec<String>, String> {
        let mut seen = HashSet::new();
        let cleaned: Vec<String> = words
            .into_iter()
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty() && seen.insert(w.clone()))
            .collect();
        {
            let mut data = self.data.write();
            let mut next = data.clone();
            next.words = cleaned.clone();
            self.persist(&next)?;
            *data = next;
        }
        Ok(cleaned)
    }

    pub fn list_corrections(&self) -> Vec<CorrectionRule> {
        self.data.read().corrections.clone()
    }

    pub fn set_corrections(&self, rules: Vec<CorrectionRule>) -> Result<Vec<CorrectionRule>, String> {
        let cleaned: Vec<CorrectionRule> = rules
            .into_iter()
            .map(|r| CorrectionRule {
                from: r.from.trim().to_string(),
                to: r.to.trim().to_string(),
                space_between: r.space_between,
            })
            .filter(|r| !r.from.is_empty() && !r.to.is_empty())
            .collect();
        {
            let mut data = self.data.write();
            let mut next = data.clone();
            next.corrections = cleaned.clone();
            self.persist(&next)?;
            *data = next;
        }
        Ok(cleaned)
    }

    pub fn apply_corrections(&self, text: &str) -> String {
        let rules = self.data.read().corrections.clone();
        apply_corrections_to_text(text, &rules)
    }

    pub fn dictionary_prompt(&self) -> String {
        let words = self.data.read().words.clone();
        if words.is_empty() {
            return String::new();
        }
        format!("คำศัพท์ที่มักพูดถึง เช่น {}", words.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(from: &str, to: &str, space_between: bool) -> CorrectionRule {
        CorrectionRule {
            from: from.to_string(),
            to: to.to_string(),
            space_between,
        }
    }

    #[test]
    fn longest_match_and_space_between() {
        let rules = vec![
            rule("คอร์ส", "Claude", true),
            rule("โค้ด", "Code", true),
            rule("คอร์สโค้ด", "Claude Code", true),
        ];
        assert_eq!(apply_corrections_to_text("คอร์สโค้ด", &rules), "Claude Code");

        let pair = vec![rule("คอร์ส", "Claude", true), rule("โค้ด", "Code", true)];
        assert_eq!(apply_corrections_to_text("ใช้คอร์สโค้ดวันนี้", &pair), "ใช้Claude Codeวันนี้");

        let glued = vec![rule("โอเพ่น", "Open", false), rule("พุด", "Pood", false)];
        assert_eq!(apply_corrections_to_text("โอเพ่นพุด", &glued), "OpenPood");
    }

    #[test]
    fn mixed_literal_english_and_thai_spaced_alias() {
        assert_eq!(
            apply_corrections_to_text("คอร์สCode", &[rule("คอร์ส", "Claude", true)]),
            "Claude Code"
        );
        assert_eq!(
            apply_corrections_to_text("Claudeโค้ด", &[rule("โค้ด", "Code", true)]),
            "Claude Code"
        );
        assert_eq!(
            apply_corrections_to_text("decode", &[rule("code", "Code", true)]),
            "deCode"
        );
        assert_eq!(
            apply_corrections_to_text("คอร์สโค้ด", &[rule("คอร์ส โค้ด", "Claude Code", true)]),
            "Claude Code"
        );
    }

    #[test]
    fn legacy_json_without_space_between_defaults_to_true() {
        let parsed: CorrectionRule = serde_json::from_str(r#"{"from":"คอร์ส","to":"Claude"}"#).unwrap();
        assert!(parsed.space_between);
    }

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("openpood-dict-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn corrupt_file_is_backed_up_byte_for_byte() {
        for raw in [&b"{broken"[..], br#"{"words":"x"}"#, b""] {
            let dir = temp_dir();
            let path = dir.join("dictionary.json");
            std::fs::write(&path, raw).expect("write");

            let store = DictionaryStore::load_from(path.clone());
            assert!(store.list_words().is_empty());
            let backup = store.take_load_warning().expect("warning expected");
            assert!(backup.contains("dictionary.json.corrupt-"));
            store.set_words(strings(&["new"])).expect("save after backup");
            assert_eq!(std::fs::read(&backup).expect("read backup"), raw);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn unreadable_file_is_never_overwritten() {
        let dir = temp_dir();
        let folder = dir.join("folder.json");
        std::fs::create_dir_all(&folder).expect("dir sentinel");
        let binary = dir.join("binary.json");
        std::fs::write(&binary, [0xFF, 0xFE]).expect("write");

        for path in [folder.clone(), binary.clone()] {
            let store = DictionaryStore::load_from(path);
            let err = store.set_words(strings(&["a"])).expect_err("blocked");
            assert!(err.contains("อ่านไม่ได้"));
            assert!(store.set_corrections(vec![rule("a", "b", true)]).is_err());
            assert!(store.list_words().is_empty());
            assert!(store.list_corrections().is_empty());
        }
        assert!(folder.is_dir());
        assert_eq!(std::fs::read(&binary).expect("read"), [0xFF, 0xFE]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_and_older_files_load_without_warning() {
        let dir = temp_dir();
        let missing = DictionaryStore::load_from(dir.join("none.json"));
        assert!(missing.list_words().is_empty());
        assert!(missing.take_load_warning().is_none());
        missing.set_words(strings(&["a"])).expect("save");

        for raw in [r#"{"words":["a"]}"#, r#"{"corrections":[{"from":"x","to":"y"}]}"#] {
            let path = dir.join("old.json");
            std::fs::write(&path, raw).expect("write");
            let store = DictionaryStore::load_from(path);
            assert!(store.take_load_warning().is_none());
            assert_eq!(store.list_words().len() + store.list_corrections().len(), 1);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_words_dedupes_and_keeps_order() {
        let dir = temp_dir();
        let path = dir.join("dictionary.json");
        let store = DictionaryStore::load_from(path.clone());
        let expected = strings(&["b", "a", "c"]);

        let saved = store.set_words(strings(&["b", " a ", "b", "", "c"])).expect("save");
        assert_eq!(saved, expected);
        assert_eq!(store.list_words(), expected);
        let reloaded = DictionaryStore::load_from(path);
        assert_eq!(reloaded.list_words(), expected);
        assert!(reloaded.dictionary_prompt().ends_with("b, a, c"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_save_keeps_memory_unchanged() {
        let dir = temp_dir();
        let path = dir.join("dictionary.json");
        let store = DictionaryStore::load_from(path.clone());
        store.set_words(strings(&["old"])).expect("save");
        store.set_corrections(vec![rule("a", "b", true)]).expect("save");
        std::fs::remove_file(&path).expect("remove");
        std::fs::create_dir_all(&path).expect("block writes");

        assert!(store.set_words(strings(&["new"])).is_err());
        assert!(store.set_corrections(vec![rule("c", "d", true)]).is_err());
        assert_eq!(store.list_words(), strings(&["old"]));
        assert_eq!(store.list_corrections(), vec![rule("a", "b", true)]);

        std::fs::remove_dir_all(&path).expect("unblock");
        store.set_words(strings(&["new"])).expect("save again");
        assert_eq!(store.list_words(), strings(&["new"]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
