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
    /// Последний выбранный раздел: сохраняется между запусками и обновлениями.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tab: Option<String>,
    #[serde(default)]
    pub show_settings: bool,
    #[serde(default)]
    pub scanner_baud: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanner_port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanner_data_bits: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanner_parity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanner_stop_bits: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanner_flow: Option<String>,
    /// Выбранная категория в разделе «Настройки».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_tab: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch_folder: Option<String>,
    /// Пользовательские параметры этикетки, которые должны пережить перезапуск.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_code_pos: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_date_format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_exp_date_format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_bold_date: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_bold_expiry: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_bold_batch: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_bold_code: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_font_pt: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_font_date: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_font_expiry: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_font_batch: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub single_size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub single_code_pos: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub single_show_code: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quick_show_code: Option<bool>,
    /// Пути сохранения по вкладкам (если отличаются от общего output_dir).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub single_output_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quick_output_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_output_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_output_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converter_output_dir: Option<String>,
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
    /// Масштаб интерфейса, проценты: 70–130, шаг 10, по умолчанию 100.
    pub interface_scale: u16,
    /// Принтер для этикеток (пусто — принтер Windows по умолчанию).
    pub label_printer: String,
    /// Способ печати: «Системный диалог» или «Без диалога».
    pub print_mode: String,
    /// Количество копий задания печати.
    pub print_copies: u32,
    /// Ориентация печати: «Авто по этикетке», «Книжная», «Альбомная».
    pub print_orientation: String,
    /// Смещение печати по X, мм (калибровка термопринтера).
    pub print_offset_x_mm: f32,
    /// Смещение печати по Y, мм.
    pub print_offset_y_mm: f32,
    /// Вписывать PDF в область печати принтера.
    pub print_fit_to_label: bool,
    /// Что делать после успешной отправки задания.
    pub print_after: String,
    /// Показывать прогресс печати.
    pub print_show_progress: bool,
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
            interface_scale: crate::metrics::INTERFACE_SCALE_DEFAULT,
            label_printer: String::new(),
            print_mode: "Системный диалог".to_string(),
            print_copies: 1,
            print_orientation: "Авто по этикетке".to_string(),
            print_offset_x_mm: 0.0,
            print_offset_y_mm: 0.0,
            print_fit_to_label: true,
            print_after: "Ничего не делать".to_string(),
            print_show_progress: true,
        }
    }
}

impl AppPrefs {
    /// Сбрасывает только настройки экрана «Печать», остальные поля не трогает.
    pub fn reset_print_prefs(&mut self) {
        let defaults = Self::default();
        self.label_printer = defaults.label_printer;
        self.print_mode = defaults.print_mode;
        self.print_copies = defaults.print_copies;
        self.print_orientation = defaults.print_orientation;
        self.print_offset_x_mm = defaults.print_offset_x_mm;
        self.print_offset_y_mm = defaults.print_offset_y_mm;
        self.print_fit_to_label = defaults.print_fit_to_label;
        self.print_after = defaults.print_after;
        self.print_show_progress = defaults.print_show_progress;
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
    /// Запись атомарная: сначала во временный файл, затем замена.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|err| std::io::Error::other(err.to_string()))?;
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, text)?;
        match std::fs::rename(&temp, path) {
            Ok(()) => Ok(()),
            Err(first_err) => {
                // Windows: rename может не заменить существующий файл, если
                // его держит антивирус или другой процесс. Удаляем старый и
                // повторяем; при провале возвращаем первую ошибку.
                let _ = std::fs::remove_file(path);
                std::fs::rename(&temp, path).map_err(|_| first_err)
            }
        }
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
        let prefs = AppPrefs {
            interface_scale: 120,
            label_printer: "Zebra ZD230".to_string(),
            print_copies: 3,
            ..Default::default()
        };
        let settings = Settings {
            output_dir: Some(r"C:\Users\me\Downloads".to_string()),
            label_size: Some("15 × 15".to_string()),
            dpi: Some(400),
            skin: Some("dolphin".to_string()),
            auto_theme: true,
            recent_files: vec![r"C:\Users\me\Downloads\codes.csv".to_string()],
            skipped_update: Some("binary:2.0.7:20261216-161119".to_string()),
            prefs,
            last_tab: Some("single".to_string()),
            show_settings: true,
            scanner_baud: 115200,
            scanner_port: Some("COM4".to_string()),
            scanner_data_bits: Some(7),
            scanner_parity: Some("Even".to_string()),
            scanner_stop_bits: Some(2),
            scanner_flow: Some("RTS/CTS".to_string()),
            settings_tab: Some(3),
            watch_folder: Some(r"C:\Scan".to_string()),
            label_code_pos: Some("left".to_string()),
            label_date_format: Some("ДД.ММ.ГГГГ".to_string()),
            label_exp_date_format: Some("ММ.ГГГГ".to_string()),
            label_bold_date: Some(true),
            label_bold_expiry: Some(false),
            label_bold_batch: Some(true),
            label_bold_code: Some(false),
            label_font_pt: Some(7.5),
            label_font_date: Some(6.0),
            label_font_expiry: Some(6.5),
            label_font_batch: Some(5.5),
            single_size: Some("30 × 20".to_string()),
            single_code_pos: Some("bottom".to_string()),
            single_show_code: Some(false),
            quick_show_code: Some(false),
            single_output_dir: Some(r"C:\Out\Single".to_string()),
            quick_output_dir: Some(r"C:\Out\Quick".to_string()),
            pdf_output_dir: Some(r"C:\Out\Pdf".to_string()),
            merge_output_dir: Some(r"C:\Out\Merge".to_string()),
            converter_output_dir: Some(r"C:\Out\Convert".to_string()),
        };
        settings.save(&path).expect("сохранение");
        assert_eq!(Settings::load(&path), settings);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_config_without_ui_state_gets_defaults() {
        let settings: Settings = serde_json::from_str(
            r#"{"output_dir":"D:\\out","prefs":{"language":"Русский","interface_scale":110}}"#,
        )
        .expect("старый конфиг читается");
        assert_eq!(settings.output_dir.as_deref(), Some(r"D:\out"));
        assert!(settings.last_tab.is_none());
        assert!(!settings.show_settings);
        assert_eq!(settings.scanner_baud, 0);
        assert!(settings.scanner_port.is_none());
        assert!(settings.watch_folder.is_none());
        assert!(settings.label_code_pos.is_none());
        assert!(settings.label_date_format.is_none());
        assert!(settings.single_size.is_none());
        assert!(settings.single_code_pos.is_none());
        assert_eq!(settings.prefs.interface_scale, 110);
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
            ..Settings::default()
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

    #[test]
    fn old_config_without_print_keys_gets_print_defaults() {
        let settings: Settings = serde_json::from_str(r#"{"prefs":{"language":"Русский"}}"#)
            .expect("старый конфиг читается");
        let defaults = AppPrefs::default();
        assert_eq!(settings.prefs.print_mode, defaults.print_mode);
        assert_eq!(settings.prefs.print_copies, defaults.print_copies);
        assert_eq!(settings.prefs.print_orientation, defaults.print_orientation);
        assert_eq!(settings.prefs.print_offset_x_mm, 0.0);
        assert_eq!(settings.prefs.print_offset_y_mm, 0.0);
        assert!(settings.prefs.print_fit_to_label);
        assert_eq!(settings.prefs.print_after, defaults.print_after);
        assert!(settings.prefs.print_show_progress);
    }

    #[test]
    fn reset_print_prefs_changes_only_print_screen_fields() {
        let mut prefs = AppPrefs {
            language: "English".to_string(),
            label_printer: "Zebra ZD230".to_string(),
            print_mode: "Без диалога".to_string(),
            print_copies: 7,
            print_orientation: "Альбомная".to_string(),
            print_offset_x_mm: 1.5,
            print_offset_y_mm: -2.0,
            print_fit_to_label: false,
            print_after: "Открыть папку с PDF".to_string(),
            print_show_progress: false,
            strict_gtin_check: true,
            ..Default::default()
        };

        prefs.reset_print_prefs();

        let defaults = AppPrefs::default();
        assert_eq!(prefs.label_printer, defaults.label_printer);
        assert_eq!(prefs.print_mode, defaults.print_mode);
        assert_eq!(prefs.print_copies, defaults.print_copies);
        assert_eq!(prefs.print_orientation, defaults.print_orientation);
        assert_eq!(prefs.print_offset_x_mm, defaults.print_offset_x_mm);
        assert_eq!(prefs.print_offset_y_mm, defaults.print_offset_y_mm);
        assert_eq!(prefs.print_fit_to_label, defaults.print_fit_to_label);
        assert_eq!(prefs.print_after, defaults.print_after);
        assert_eq!(prefs.print_show_progress, defaults.print_show_progress);
        assert_eq!(prefs.language, "English");
        assert!(prefs.strict_gtin_check);
    }

    #[test]
    fn old_config_without_interface_scale_gets_default_100() {
        let settings: Settings = serde_json::from_str(r#"{"prefs":{"language":"Русский"}}"#)
            .expect("старый конфиг читается");
        assert_eq!(settings.prefs.interface_scale, 100);
    }

    #[test]
    fn interface_scale_round_trips() {
        let prefs = AppPrefs {
            interface_scale: 120,
            ..Default::default()
        };
        let json = serde_json::to_string(&prefs).expect("сериализация");
        let restored: AppPrefs = serde_json::from_str(&json).expect("десериализация");
        assert_eq!(restored.interface_scale, 120);
    }
}
