//! Безопасное логирование и пути хранения конфигурации.
//! ВАЖНО: в журнал никогда не пишутся набранные символы, слова или текст буфера обмена.

use std::fs::{create_dir_all, metadata, rename, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 256 * 1024;

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("EgoistSwitcher")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn log_path() -> PathBuf {
    data_dir().join("app.log")
}

pub fn log_line(msg: &str) {
    let dir = data_dir();
    if create_dir_all(&dir).is_err() {
        return;
    }
    let path = log_path();
    if let Ok(meta) = metadata(&path) {
        if meta.len() >= MAX_LOG_BYTES {
            let prev = dir.join("app.log.prev");
            let _ = rename(&path, prev);
        }
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[{secs}] {msg}");
    }
}
