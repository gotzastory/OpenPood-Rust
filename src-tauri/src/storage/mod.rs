pub mod app_profiles;
pub mod dictionary;
pub mod history;
pub mod settings;

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut tmp_name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| std::ffi::OsString::from("data"));
    tmp_name.push(".tmp");
    let tmp_path = path.with_file_name(tmp_name);
    {
        let mut file = File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    fs::rename(&tmp_path, path)
}

pub enum LoadOutcome<T> {
    Loaded(T),
    Missing,
    CorruptBackup { backup_path: String },
    Failed,
}

impl<T> LoadOutcome<T> {
    /// `(data, corrupt backup to warn about, persist_blocked)`
    pub fn or_default(self, default: impl FnOnce() -> T) -> (T, Option<String>, bool) {
        match self {
            Self::Loaded(data) => (data, None, false),
            Self::Missing => (default(), None, false),
            Self::CorruptBackup { backup_path } => (default(), Some(backup_path), false),
            Self::Failed => (default(), None, true),
        }
    }
}

pub fn load_json_or_backup<T: serde::de::DeserializeOwned>(
    path: &Path,
    backup_prefix: &str,
) -> LoadOutcome<T> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return LoadOutcome::Missing,
        Err(_) => return LoadOutcome::Failed,
    };
    if let Ok(parsed) = serde_json::from_str::<T>(&raw) {
        return LoadOutcome::Loaded(parsed);
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let backup_path = path.with_file_name(format!("{backup_prefix}.corrupt-{ts}"));
    match fs::rename(path, &backup_path) {
        Ok(()) => LoadOutcome::CorruptBackup {
            backup_path: backup_path.to_string_lossy().into_owned(),
        },
        Err(_) => LoadOutcome::Failed,
    }
}

/// Must match `identifier` in tauri.conf.json (Tauri's own app data dir name).
pub const APP_IDENTIFIER: &str = "com.openpood.desktop";

/// The Electron app keeps its data in `%APPDATA%\OpenPood`. Its config, API key
/// encryption and history format differ from ours, so this app must never read
/// or write that folder (OpenPood-Rust Issue #4). Importing it is a separate,
/// read-only step (Phase 2).
#[cfg_attr(not(test), allow(dead_code))]
pub const ELECTRON_DATA_DIR_NAME: &str = "OpenPood";

pub fn store_directory() -> PathBuf {
    store_directory_in(&dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")))
}

fn store_directory_in(data_dir: &Path) -> PathBuf {
    data_dir.join(APP_IDENTIFIER)
}

pub fn ensure_store_dir() -> std::io::Result<PathBuf> {
    let dir = store_directory();
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Large local STT model weights (190-875 MB) live under `%LOCALAPPDATA%`
/// rather than `%APPDATA%` (Roaming) so they do not bloat roaming profiles.
pub fn local_models_directory() -> PathBuf {
    local_models_directory_in(&dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")))
}

pub fn local_models_directory_in(local_data_dir: &Path) -> PathBuf {
    local_data_dir.join(APP_IDENTIFIER).join("models")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_dir_is_separate_from_the_electron_app() {
        let data = Path::new(r"C:\Users\someone\AppData\Roaming");
        let dir = store_directory_in(data);
        assert_eq!(dir, data.join("com.openpood.desktop"));
        assert_ne!(dir, data.join(ELECTRON_DATA_DIR_NAME));
        assert!(!dir.starts_with(data.join(ELECTRON_DATA_DIR_NAME)));
    }

    #[test]
    fn local_models_dir_uses_local_appdata_models_subdir() {
        let local = Path::new(r"C:\Users\someone\AppData\Local");
        let dir = local_models_directory_in(local);
        assert_eq!(dir, local.join("com.openpood.desktop").join("models"));
    }

    #[test]
    fn identifier_matches_tauri_config() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], APP_IDENTIFIER);
    }
}
