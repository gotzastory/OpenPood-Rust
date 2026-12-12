pub mod app_profiles;
pub mod dictionary;
pub mod history;
pub mod settings;

use std::path::{Path, PathBuf};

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
    fn identifier_matches_tauri_config() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], APP_IDENTIFIER);
    }
}
