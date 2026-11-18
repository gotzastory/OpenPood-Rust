pub mod dictionary;
pub mod history;
pub mod settings;

use std::path::PathBuf;

pub fn store_directory() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("OpenPood")
}

pub fn ensure_store_dir() -> std::io::Result<PathBuf> {
    let dir = store_directory();
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}