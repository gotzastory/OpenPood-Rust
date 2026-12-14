use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::crypto::{decrypt_blob, encrypt_blob};
use crate::runtime::{MAX_HISTORY_BYTES, MAX_HISTORY_ENTRIES, MAX_TEXT_CHARS};

pub const HISTORY_FILE_MAGIC: &[u8] = b"OPENPOOD-HISTORY-1\n";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub text: String,
    pub model: String,
    pub timestamp: u64,
    pub duration_ms: u64,
    pub word_count: u32,
}

#[derive(Serialize, Deserialize)]
struct HistoryDocument {
    entries: Vec<HistoryEntry>,
}

#[derive(Debug)]
pub enum HistoryPersistError {
    Unreadable,
    Io,
}

impl std::fmt::Display for HistoryPersistError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable => f.write_str(
                "ไฟล์ประวัติเดิมอ่านไม่ได้ ครั้งนี้เก็บไว้ชั่วคราวในแอป ไปที่หน้า History เพื่อสำรองและรีเซ็ต",
            ),
            Self::Io => f.write_str("บันทึกประวัติไม่สำเร็จ กรุณาตรวจสอบพื้นที่หรือสิทธิ์เขียนไฟล์"),
        }
    }
}

fn history_path() -> PathBuf {
    super::store_directory().join("history.json")
}

fn valid_entry(entry: &HistoryEntry) -> bool {
    !entry.id.is_empty()
        && !entry.text.trim().is_empty()
        && entry.text.chars().count() <= MAX_TEXT_CHARS
        && !entry.model.is_empty()
        && entry.duration_ms < u64::MAX / 2
}

fn bounded(mut entries: Vec<HistoryEntry>) -> Vec<HistoryEntry> {
    entries.retain(valid_entry);
    let mut bytes = br#"{"entries":[]}"#.len();
    let mut kept = Vec::new();
    for entry in entries {
        let size = serde_json::to_string(&entry).map(|j| j.len() + 1).unwrap_or(0);
        if kept.len() >= MAX_HISTORY_ENTRIES || bytes + size > MAX_HISTORY_BYTES {
            break;
        }
        kept.push(entry);
        bytes += size;
    }
    kept
}

fn is_thai_char(ch: char) -> bool {
    matches!(ch, '\u{0E00}'..='\u{0E7F}')
}

fn is_thai_combining_mark(ch: char) -> bool {
    matches!(
        ch,
        '\u{0E31}'
            | '\u{0E34}'..='\u{0E3A}'
            | '\u{0E47}'..='\u{0E4E}'
    )
}

/// Counts words across both whitespace-delimited scripts (English/numbers) and
/// unspaced Thai runs so Thai dictation WPM isn't collapsed to 1 word per sentence.
/// shortcut: heuristic Thai word estimator (~4.5 base chars/word), upgrade to `icu_segmenter` if exact dictionary word boundaries are ever required.
pub(crate) fn count_words(text: &str) -> u32 {
    let mut total: u32 = 0;
    let mut thai_base_chars: usize = 0;
    let mut in_non_thai_word = false;

    let flush_thai = |base_chars: &mut usize, count: &mut u32| {
        if *base_chars > 0 {
            let estimated = ((*base_chars as f64) / 4.5).ceil().max(1.0) as u32;
            *count += estimated;
            *base_chars = 0;
        }
    };

    for ch in text.chars() {
        if is_thai_char(ch) {
            if in_non_thai_word {
                total += 1;
                in_non_thai_word = false;
            }
            if !is_thai_combining_mark(ch) && ch != '\u{0E3F}' && ch != '\u{0E46}' {
                thai_base_chars += 1;
            }
        } else if ch.is_alphanumeric() {
            flush_thai(&mut thai_base_chars, &mut total);
            in_non_thai_word = true;
        } else {
            flush_thai(&mut thai_base_chars, &mut total);
            if in_non_thai_word {
                total += 1;
                in_non_thai_word = false;
            }
        }
    }

    flush_thai(&mut thai_base_chars, &mut total);
    if in_non_thai_word {
        total += 1;
    }
    total
}

pub struct HistoryStore {
    path: PathBuf,
    entries: Mutex<Vec<HistoryEntry>>,
    unreadable: Mutex<bool>,
    notified_unreadable: AtomicBool,
}

impl HistoryStore {
    pub fn load() -> Self {
        let _ = super::ensure_store_dir();
        Self::load_from_path(history_path())
    }

    pub(crate) fn load_from_path(path: PathBuf) -> Self {
        let (entries, unreadable) = Self::read_file(&path);
        Self {
            path,
            entries: Mutex::new(entries),
            unreadable: Mutex::new(unreadable),
            notified_unreadable: AtomicBool::new(false),
        }
    }

    fn read_file(path: &PathBuf) -> (Vec<HistoryEntry>, bool) {
        let raw = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return (vec![], false),
            Err(_) => return (vec![], true),
        };
        if raw.is_empty() {
            return (vec![], false);
        }
        if raw.starts_with(HISTORY_FILE_MAGIC) {
            match decrypt_blob(&raw[HISTORY_FILE_MAGIC.len()..]) {
                Ok(plain) => match serde_json::from_str::<HistoryDocument>(&plain) {
                    Ok(doc) => return (bounded(doc.entries), false),
                    Err(_) => return (vec![], true),
                },
                Err(_) => return (vec![], true),
            }
        }
        match serde_json::from_slice::<HistoryDocument>(&raw) {
            Ok(doc) => (bounded(doc.entries), false),
            Err(_) => (vec![], true),
        }
    }

    pub fn should_notify_unreadable(&self) -> bool {
        !self.notified_unreadable.swap(true, Ordering::SeqCst)
    }

    fn persist(&self, entries: &[HistoryEntry]) -> Result<(), HistoryPersistError> {
        if *self.unreadable.lock() {
            return Err(HistoryPersistError::Unreadable);
        }
        let doc = HistoryDocument {
            entries: entries.to_vec(),
        };
        let plain = serde_json::to_string(&doc).map_err(|_| HistoryPersistError::Io)?;
        let encrypted = encrypt_blob(&plain).map_err(|_| HistoryPersistError::Io)?;
        let mut blob = Vec::with_capacity(HISTORY_FILE_MAGIC.len() + encrypted.len());
        blob.extend_from_slice(HISTORY_FILE_MAGIC);
        blob.extend_from_slice(&encrypted);
        super::write_atomic(&self.path, &blob).map_err(|_| HistoryPersistError::Io)?;
        Ok(())
    }

    pub fn list(&self) -> Vec<HistoryEntry> {
        self.entries.lock().clone()
    }

    pub fn clear(&self) -> Result<Vec<HistoryEntry>, String> {
        let mut entries = self.entries.lock();
        let prev_unreadable = {
            let mut flag = self.unreadable.lock();
            let prev = *flag;
            *flag = false;
            prev
        };
        if prev_unreadable {
            if self.path.exists() {
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                let backup = self.path.with_file_name(format!("history.json.corrupt-{ts}"));
                if fs::rename(&self.path, &backup).is_err() {
                    *self.unreadable.lock() = true;
                    return Err("สำรองไฟล์ประวัติที่เสียหายไม่สำเร็จ".to_string());
                }
            }
            if self.persist(&entries).is_err() {
                *self.unreadable.lock() = true;
                return Err("ล้างประวัติไม่สำเร็จ".to_string());
            }
            self.notified_unreadable.store(false, Ordering::SeqCst);
            return Ok(entries.clone());
        }
        let empty: Vec<HistoryEntry> = Vec::new();
        if self.persist(&empty).is_err() {
            *self.unreadable.lock() = prev_unreadable;
            return Err("ล้างประวัติไม่สำเร็จ".to_string());
        }
        entries.clear();
        Ok(vec![])
    }

    pub fn delete(&self, id: &str) -> Result<Vec<HistoryEntry>, String> {
        let trimmed = id.trim();
        let mut entries = self.entries.lock();
        if trimmed.is_empty() {
            return Ok(entries.clone());
        }
        let mut next = entries.clone();
        let before = next.len();
        next.retain(|entry| entry.id != trimmed);
        if next.len() != before {
            self.persist(&next)
                .map_err(|_| "ลบรายการไม่สำเร็จ".to_string())?;
            *entries = next;
        }
        Ok(entries.clone())
    }

    pub fn add(&self, text: String, duration_ms: u64, model: &str) -> Result<HistoryEntry, HistoryPersistError> {
        let entry = HistoryEntry {
            id: Uuid::new_v4().to_string(),
            text: text.clone(),
            model: model.to_string(),
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
            duration_ms,
            word_count: count_words(&text),
        };
        let mut entries = self.entries.lock();
        entries.insert(0, entry.clone());
        *entries = bounded(entries.clone());
        self.persist(&entries)?;
        Ok(entry)
    }

    pub fn stats(&self) -> HistoryStats {
        let entries = self.entries.lock();
        let unreadable = *self.unreadable.lock();
        let total_words: u32 = entries.iter().map(|e| e.word_count).sum();
        let total_ms: u64 = entries.iter().map(|e| e.duration_ms).sum();
        let total_minutes = total_ms as f64 / 60_000.0;
        let wpm = if total_minutes > 0.0 {
            (total_words as f64 / total_minutes).round() as u32
        } else {
            0
        };
        HistoryStats {
            sessions: entries.len(),
            total_words,
            total_minutes: (total_minutes * 10.0).round() / 10.0,
            wpm,
            unreadable,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryStats {
    pub sessions: usize,
    pub total_words: u32,
    pub total_minutes: f64,
    pub wpm: u32,
    #[serde(default)]
    pub unreadable: bool,
}

#[cfg(test)]
mod tests {
    use super::{count_words, HistoryStore};

    fn unique_temp_history_path(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "openpood-history-{tag}-{}-{}.json",
            std::process::id(),
            uuid::Uuid::new_v4()
        ))
    }

    #[test]
    fn counts_thai_english_and_mixed_words_accurately() {
        assert_eq!(count_words(""), 0);
        assert_eq!(count_words("   ...  "), 0);
        assert_eq!(count_words("hello world 123"), 3);
        assert!(count_words("สวัสดีครับวันนี้สบายดีไหม") >= 4);
        assert_eq!(count_words("สวัสดีครับ"), 2);
        assert!(count_words("เดี๋ยวพรุ่งนี้เราจะเดโมตัว OpenPood เวอร์ชันใหม่") >= 6);
    }

    #[test]
    fn flags_corrupt_history_unreadable_and_recovers_on_clear() {
        let path = unique_temp_history_path("corrupt");
        std::fs::write(&path, b"{not-valid-json").expect("write corrupt file");

        let store = HistoryStore::load_from_path(path.clone());
        assert!(store.list().is_empty());
        assert!(store.stats().unreadable);

        let cleared = store.clear().expect("clear corrupt history");
        assert!(cleared.is_empty());
        assert!(!store.stats().unreadable);

        let added = store
            .add("สวัสดีครับวันนี้สบายดีไหม".into(), 3000, "test-model")
            .expect("add after recovery");
        assert!(added.word_count >= 4);
        assert_eq!(store.list().len(), 1);

        let reloaded = HistoryStore::load_from_path(path.clone());
        assert!(!reloaded.stats().unreadable);
        assert_eq!(reloaded.list().len(), 1);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn deletes_single_entry_and_persists_remaining() {
        let path = unique_temp_history_path("delete");
        let store = HistoryStore::load_from_path(path.clone());

        let first = store
            .add("รายการแรก".into(), 1000, "model-a")
            .expect("add first");
        let second = store
            .add("รายการที่สอง".into(), 2000, "model-b")
            .expect("add second");
        assert_eq!(store.list().len(), 2);

        let remaining = store.delete(&first.id).expect("delete first");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, second.id);

        let reloaded = HistoryStore::load_from_path(path.clone());
        assert_eq!(reloaded.list().len(), 1);
        assert_eq!(reloaded.list()[0].id, second.id);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn unreadable_add_returns_err_keeps_memory_and_clear_backs_up() {
        let dir = std::env::temp_dir().join(format!("openpood-hist-t4-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("history.json");
        std::fs::write(&path, b"{corrupt-data").expect("write corrupt");

        let store = HistoryStore::load_from_path(path.clone());
        assert!(store.stats().unreadable);

        let err = store
            .add("บันทึกชั่วคราว".into(), 1200, "test-model")
            .expect_err("add while unreadable must return Err");
        assert!(err.to_string().contains("สำรองและรีเซ็ต"));
        assert_eq!(store.list().len(), 1);
        assert!(store.should_notify_unreadable());
        assert!(!store.should_notify_unreadable());

        let recovered = store.clear().expect("clear backs up and persists memory");
        assert_eq!(recovered.len(), 1);
        assert!(!store.stats().unreadable);

        let backups: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("history.json.corrupt-"))
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(std::fs::read(backups[0].path()).unwrap(), b"{corrupt-data");

        let reloaded = HistoryStore::load_from_path(path);
        assert_eq!(reloaded.list().len(), 1);
        assert_eq!(reloaded.list()[0].text, "บันทึกชั่วคราว");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn valid_entry_checks_unicode_char_count() {
        use super::{valid_entry, HistoryEntry, MAX_TEXT_CHARS};
        let ok_entry = HistoryEntry {
            id: "1".into(),
            text: "ก".repeat(40_000),
            model: "m".into(),
            timestamp: 1,
            duration_ms: 100,
            word_count: 1,
        };
        assert!(valid_entry(&ok_entry));

        let too_long = HistoryEntry {
            id: "2".into(),
            text: "a".repeat(MAX_TEXT_CHARS + 1),
            model: "m".into(),
            timestamp: 1,
            duration_ms: 100,
            word_count: 1,
        };
        assert!(!valid_entry(&too_long));
    }
}