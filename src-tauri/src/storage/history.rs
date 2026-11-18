use std::fs;
use std::path::PathBuf;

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
pub struct HistoryEncryptionUnavailable;

impl std::fmt::Display for HistoryEncryptionUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ระบบเข้ารหัสประวัติยังไม่พร้อม จึงไม่บันทึกประวัติลงดิสก์")
    }
}

fn history_path() -> PathBuf {
    super::store_directory().join("history.json")
}

fn valid_entry(entry: &HistoryEntry) -> bool {
    !entry.id.is_empty()
        && !entry.text.trim().is_empty()
        && entry.text.len() <= MAX_TEXT_CHARS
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

fn word_count(text: &str) -> u32 {
    text.split_whitespace().count() as u32
}

pub struct HistoryStore {
    path: PathBuf,
    entries: Mutex<Vec<HistoryEntry>>,
    unreadable: Mutex<bool>,
}

impl HistoryStore {
    pub fn load() -> Self {
        let _ = super::ensure_store_dir();
        let path = history_path();
        let (entries, unreadable) = Self::read_file(&path);
        Self {
            path,
            entries: Mutex::new(entries),
            unreadable: Mutex::new(unreadable),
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

    fn persist(&self, entries: &[HistoryEntry]) -> Result<(), HistoryEncryptionUnavailable> {
        if *self.unreadable.lock() {
            return Ok(());
        }
        let doc = HistoryDocument {
            entries: entries.to_vec(),
        };
        let plain = serde_json::to_string(&doc).map_err(|_| HistoryEncryptionUnavailable)?;
        let encrypted = encrypt_blob(&plain).map_err(|_| HistoryEncryptionUnavailable)?;
        let mut blob = Vec::with_capacity(HISTORY_FILE_MAGIC.len() + encrypted.len());
        blob.extend_from_slice(HISTORY_FILE_MAGIC);
        blob.extend_from_slice(&encrypted);
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, &blob).map_err(|_| HistoryEncryptionUnavailable)?;
        fs::rename(&tmp, &self.path).map_err(|_| HistoryEncryptionUnavailable)?;
        Ok(())
    }

    pub fn list(&self) -> Vec<HistoryEntry> {
        self.entries.lock().clone()
    }

    pub fn clear(&self) -> Result<Vec<HistoryEntry>, String> {
        {
            let mut entries = self.entries.lock();
            entries.clear();
            self.persist(&entries).map_err(|_| "ล้างประวัติไม่สำเร็จ".to_string())?;
        }
        Ok(vec![])
    }

    pub fn add(&self, text: String, duration_ms: u64, model: &str) -> Result<HistoryEntry, HistoryEncryptionUnavailable> {
        let entry = HistoryEntry {
            id: Uuid::new_v4().to_string(),
            text: text.clone(),
            model: model.to_string(),
            timestamp: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
            duration_ms,
            word_count: word_count(&text),
        };
        let mut entries = self.entries.lock();
        entries.insert(0, entry.clone());
        *entries = bounded(entries.clone());
        self.persist(&entries)?;
        Ok(entry)
    }

    pub fn stats(&self) -> HistoryStats {
        let entries = self.entries.lock();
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
}