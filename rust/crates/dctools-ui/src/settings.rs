//! Настройки Rust-приложения: путь для сохранения, размер этикетки, DPI.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<String>,
    #[serde(default)]
    pub auto_theme: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_update: Option<String>,
}

/// Значения, которые берём из общего конфига Python-версии.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SharedConfig {
    pub output_dir: Option<String>,
    pub label_size: Option<String>,
}

/// Ищет `DCTools_config.json` рядом с exe и в текущей папке.
#[must_use]
pub fn shared_config_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("DCTools_config.json"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("DCTools_config.json"));
    }
    candidates.into_iter().find(|path| path.is_file())
}

/// Читает общий конфиг, не изменяя файл.
///
/// Понимает ключи Python-версии: `last_output_dir` и `dm_label_size`.
/// Чужие ключи не трогаются, файл только читается.
#[must_use]
pub fn read_shared_config(path: &Path) -> SharedConfig {
    let Ok(text) = std::fs::read_to_string(path) else {
        return SharedConfig::default();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return SharedConfig::default();
    };
    SharedConfig {
        output_dir: string_field(&value, "last_output_dir"),
        label_size: string_field(&value, "dm_label_size"),
    }
}

fn string_field(value: &Value, key: &str) -> Option<String> {
    let text = value.get(key)?.as_str()?.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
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

    /// Читает настройки Rust и дополняет недостающее из общего конфига.
    #[must_use]
    pub fn load_merged(rust_path: &Path, shared_path: Option<&Path>) -> Self {
        let mut settings = Self::load(rust_path);
        if let Some(path) = shared_path {
            settings.apply_shared(&read_shared_config(path));
        }
        settings
    }

    /// Подставляет значения общего конфига туда, где у Rust их нет.
    pub fn apply_shared(&mut self, shared: &SharedConfig) {
        if self.output_dir.is_none() {
            self.output_dir = shared.output_dir.clone();
        }
        if self.label_size.is_none() {
            self.label_size = shared.label_size.clone();
        }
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

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dctools-settings-{}-{tag}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("папка");
        dir
    }

    #[test]
    fn round_trip() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("rust-settings.json");
        let settings = Settings {
            output_dir: Some(r"C:\Users\me\Downloads".to_string()),
            label_size: Some("15 × 15".to_string()),
            dpi: Some(400),
            skin: Some("aurora".to_string()),
            auto_theme: true,
            recent_files: vec![r"C:\Users\me\Downloads\codes.csv".to_string()],
            skipped_update: Some("binary:2.0.7:20261216-161119".to_string()),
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
        let dir = temp_dir("bad");
        let path = dir.join("bad.json");
        std::fs::write(&path, "{не json").expect("файл");
        assert_eq!(Settings::load(&path), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shared_config_reads_python_keys() {
        let dir = temp_dir("shared");
        let path = dir.join("DCTools_config.json");
        std::fs::write(
            &path,
            r#"{"last_output_dir":"D:\\Выгрузки","dm_label_size":"58 × 40","theme":"dark"}"#,
        )
        .expect("файл");
        let shared = read_shared_config(&path);
        assert_eq!(shared.output_dir.as_deref(), Some(r"D:\Выгрузки"));
        assert_eq!(shared.label_size.as_deref(), Some("58 × 40"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shared_config_is_read_only() {
        let dir = temp_dir("readonly");
        let path = dir.join("DCTools_config.json");
        let original = r#"{"last_output_dir":"C:\\Temp","dm_label_size":"25 × 25"}"#;
        std::fs::write(&path, original).expect("файл");
        let _ = Settings::load_merged(&dir.join("нет-настроек.json"), Some(&path));
        assert_eq!(std::fs::read_to_string(&path).expect("файл"), original);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn merged_keeps_rust_values_and_fills_missing() {
        let dir = temp_dir("merged");
        let shared = dir.join("DCTools_config.json");
        std::fs::write(
            &shared,
            r#"{"last_output_dir":"C:\\из-питона","dm_label_size":"58 × 40"}"#,
        )
        .expect("файл");

        let rust = dir.join("rust-settings.json");
        Settings {
            output_dir: Some(r"C:\из-rust".to_string()),
            label_size: None,
            dpi: Some(300),
            skin: None,
            auto_theme: false,
            recent_files: Vec::new(),
            skipped_update: None,
        }
        .save(&rust)
        .expect("файл");

        let merged = Settings::load_merged(&rust, Some(&shared));
        assert_eq!(merged.output_dir.as_deref(), Some(r"C:\из-rust"));
        assert_eq!(merged.label_size.as_deref(), Some("58 × 40"));
        assert_eq!(merged.dpi, Some(300));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_shared_values_are_ignored() {
        let dir = temp_dir("empty");
        let path = dir.join("DCTools_config.json");
        std::fs::write(&path, r#"{"last_output_dir":"","dm_label_size":"  "}"#).expect("файл");
        assert_eq!(read_shared_config(&path), SharedConfig::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
