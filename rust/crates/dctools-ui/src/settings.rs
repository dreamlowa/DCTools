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
    #[serde(default)]
    pub prefs: AppPrefs,
}

/// Расширенные настройки разделов «Настройки» (предложения из HTML-макета).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPrefs {
    pub language: String,
    pub start_screen: String,
    pub check_updates_on_start: bool,
    pub confirm_on_close: bool,
    pub restore_last_screen: bool,
    pub show_onboarding_hints: bool,
    pub default_font: String,
    pub default_bold: bool,
    pub code_input_mode: String,
    pub show_batch_default: bool,
    pub show_prod_date_default: bool,
    pub show_expiry_default: bool,
    pub show_code_default: bool,
    /// Движок вкладки «Этикетки DataMatrix»: JasperReports (true) или
    /// встроенная вёрстка (false).
    pub labels_jasper: bool,
    pub pdf_page_format: String,
    pub pdf_orientation: String,
    pub pdf_layout: String,
    pub pdf_margin_mm: f32,
    pub pdf_gap_mm: f32,
    pub pdf_cut_marks: bool,
    pub pdf_quality: String,
    pub pdf_embed_fonts: bool,
    pub pdf_compress: bool,
    pub auto_validate_on_load: bool,
    pub strict_gtin_check: bool,
    pub stop_on_validation_error: bool,
    pub skip_duplicates: bool,
    pub templates_dir: String,
    pub logs_dir: String,
    pub open_folder_after_generate: bool,
    pub log_level: String,
    pub log_retention_days: u32,
    pub log_max_mb: u32,
    pub log_auto_cleanup: bool,
    pub sidebar_expanded: bool,
    /// Принтер для этикеток (пусто — спрашивать при печати).
    pub label_printer: String,
}

impl Default for AppPrefs {
    fn default() -> Self {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let docs = std::env::var_os("USERPROFILE")
            .map(|p| PathBuf::from(p).join("Documents"))
            .unwrap_or_else(std::env::temp_dir);
        Self {
            language: "Русский".to_string(),
            start_screen: "Этикетки DataMatrix".to_string(),
            check_updates_on_start: true,
            confirm_on_close: true,
            restore_last_screen: true,
            show_onboarding_hints: false,
            default_font: "Авто".to_string(),
            default_bold: false,
            code_input_mode: "Авто (из файла)".to_string(),
            show_batch_default: true,
            show_prod_date_default: true,
            show_expiry_default: true,
            show_code_default: true,
            labels_jasper: true,
            pdf_page_format: "A4".to_string(),
            pdf_orientation: "Книжная".to_string(),
            pdf_layout: "1 этикетка / страница".to_string(),
            pdf_margin_mm: 5.0,
            pdf_gap_mm: 2.0,
            pdf_cut_marks: false,
            pdf_quality: "Высокое (300 dpi)".to_string(),
            pdf_embed_fonts: true,
            pdf_compress: true,
            auto_validate_on_load: true,
            strict_gtin_check: false,
            stop_on_validation_error: true,
            skip_duplicates: false,
            templates_dir: docs
                .join("DC Tools")
                .join("templates")
                .display()
                .to_string(),
            logs_dir: base.join("DCTools").join("logs").display().to_string(),
            open_folder_after_generate: true,
            log_level: "INFO".to_string(),
            log_retention_days: 30,
            log_max_mb: 10,
            log_auto_cleanup: true,
            sidebar_expanded: false,
            label_printer: String::new(),
        }
    }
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
            skin: Some("dolphin".to_string()),
            auto_theme: true,
            recent_files: vec![r"C:\Users\me\Downloads\codes.csv".to_string()],
            skipped_update: Some("binary:2.0.7:20261216-161119".to_string()),
            prefs: AppPrefs::default(),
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
            prefs: AppPrefs::default(),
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
