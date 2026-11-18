use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrectionRule {
    pub from: String,
    pub to: String,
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
}

impl DictionaryStore {
    pub fn load() -> Self {
        let _ = super::ensure_store_dir();
        let path = dictionary_path();
        let data = if path.exists() {
            fs::read_to_string(&path)
                .ok()
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default()
        } else {
            DictionaryFile::default()
        };
        Self {
            path,
            data: RwLock::new(data),
        }
    }

    fn persist(&self, data: &DictionaryFile) -> Result<(), String> {
        let json = serde_json::to_string_pretty(data)
            .map_err(|_| "บันทึกพจนานุกรมไม่สำเร็จ".to_string())?;
        fs::write(&self.path, json).map_err(|_| "บันทึกพจนานุกรมไม่สำเร็จ".to_string())
    }

    pub fn list_words(&self) -> Vec<String> {
        self.data.read().words.clone()
    }

    pub fn set_words(&self, words: Vec<String>) -> Result<Vec<String>, String> {
        let cleaned: Vec<String> = words
            .into_iter()
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        {
            let mut data = self.data.write();
            data.words = cleaned.clone();
            self.persist(&data)?;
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
            })
            .filter(|r| !r.from.is_empty() && !r.to.is_empty())
            .collect();
        {
            let mut data = self.data.write();
            data.corrections = cleaned.clone();
            self.persist(&data)?;
        }
        Ok(cleaned)
    }

    pub fn apply_corrections(&self, text: &str) -> String {
        let rules = self.data.read().corrections.clone();
        rules.iter().fold(text.to_string(), |result, rule| {
            if rule.from.is_empty() {
                return result;
            }
            if rule.from.bytes().all(|b| b.is_ascii()) {
                let pattern = regex::escape(&rule.from);
                regex::Regex::new(&format!("(?i){pattern}"))
                    .map(|re| re.replace_all(&result, rule.to.as_str()).into_owned())
                    .unwrap_or(result)
            } else {
                result.replace(&rule.from, &rule.to)
            }
        })
    }

    pub fn dictionary_prompt(&self) -> String {
        let words = self.data.read().words.clone();
        if words.is_empty() {
            return String::new();
        }
        format!("คำศัพท์ที่มักพูดถึง เช่น {}", words.join(", "))
    }
}