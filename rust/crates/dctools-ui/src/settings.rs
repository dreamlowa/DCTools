//! Настройки Rust-приложения: папка вывода, размер этикетки, DPI.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi: Option<u32>,
}

/// Путь к файлу настроек: `%APPDATA%\DCTools\rust-settings.json`.
#[must_use]
pub fn settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("DCTools").join("rust-settings.json")
}

impl Settings {
    /// Читает настройки; при любой ошибке возвращает значения по умолчанию.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Сохраняет настройки, создавая папку при необходимости.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|err| std::io::Error::other(err.to_string()))?;
        std::fs::write(path, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let dir = std::env::temp_dir().join(format!("dctools-settings-{}", std::process::id()));
        let path = dir.join("rust-settings.json");
        let settings = Settings {
            output_dir: Some(r"C:\Users\me\Downloads".to_string()),
            label_size: Some("15 × 15".to_string()),
            dpi: Some(400),
        };
        settings.save(&path).expect("сохранение");
        assert_eq!(Settings::load(&path), settings);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_gives_defaults() {
        let path = std::env::temp_dir().join("dctools-no-settings.json");
        let _ = std::fs::remove_file(&path);
        assert_eq!(Settings::load(&path), Settings::default());
    }

    #[test]
    fn broken_json_gives_defaults() {
        let dir = std::env::temp_dir().join(format!("dctools-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("папка");
        let path = dir.join("bad.json");
        std::fs::write(&path, "{не json").expect("файл");
        assert_eq!(Settings::load(&path), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
