//! Запись списка кодов в CSV (по одному коду в строке).

use std::path::Path;

use thiserror::Error;

use crate::gs1_ai::GS;

#[derive(Debug, Error)]
pub enum CsvError {
    #[error("не удалось записать CSV: {0}")]
    Io(String),
}

/// Как показывать разделитель GS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Separator {
    /// Оставить как есть (ASCII 29).
    Raw,
    /// `\x1d` — текстом, для 1С.
    BackslashX1d,
    /// `\u001d` — текстом, для OZON.
    BackslashU001d,
}

/// Пишет коды в CSV: одна строка — один код, разделитель GS по выбору.
///
/// Файл создаётся в UTF-8 без BOM, строки завершаются CRLF (как в Python).
pub fn write_codes_csv(
    path: &Path,
    codes: &[String],
    separator: Separator,
) -> Result<usize, CsvError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let mut text = String::new();
    for code in codes {
        let line = match separator {
            Separator::Raw => code.clone(),
            Separator::BackslashX1d => code.replace(GS, r"\x1d"),
            Separator::BackslashU001d => code.replace(GS, r"\u001d"),
        };
        text.push_str(&line);
        text.push_str("\r\n");
    }
    std::fs::write(path, text.as_bytes()).map_err(|err| CsvError::Io(err.to_string()))?;
    Ok(codes.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code() -> String {
        format!("010880334803571821ABC{0}91KEY{0}92SIG", GS)
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("dctools-csv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("папка");
        dir.join(name)
    }

    #[test]
    fn writes_one_code_per_line() {
        let path = temp_path("raw.csv");
        let count = write_codes_csv(&path, &[code(), code()], Separator::Raw).expect("CSV");
        assert_eq!(count, 2);
        let text = std::fs::read_to_string(&path).expect("файл");
        assert_eq!(text.matches("\r\n").count(), 2);
        assert_eq!(text.matches(GS).count(), 4);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn escapes_for_1c_and_ozon() {
        let path = temp_path("esc.csv");
        write_codes_csv(&path, &[code()], Separator::BackslashX1d).expect("CSV");
        let text = std::fs::read_to_string(&path).expect("файл");
        assert!(text.contains(r"\x1d91KEY"));
        assert!(!text.contains(GS));

        write_codes_csv(&path, &[code()], Separator::BackslashU001d).expect("CSV");
        let text = std::fs::read_to_string(&path).expect("файл");
        assert!(text.contains(r"\u001d91KEY"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn empty_list_writes_empty_file() {
        let path = temp_path("empty.csv");
        let count = write_codes_csv(&path, &[], Separator::Raw).expect("CSV");
        assert_eq!(count, 0);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
        let _ = std::fs::remove_file(&path);
    }
}
