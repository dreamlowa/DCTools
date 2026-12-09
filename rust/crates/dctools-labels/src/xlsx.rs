//! XLSX-выгрузка кодов маркировки: 10 листов, как в Python-версии.

use std::collections::HashSet;
use std::path::Path;

use dctools_core::gs1::check_digit;
use dctools_core::gs1_ai::{GS, split_ais};
use rust_xlsxwriter::{Color, Format, Workbook};
use thiserror::Error;

/// Режим экранирования разделителя GS для Excel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscapeMode {
    /// `\x1d` — для 1С.
    Gs,
    /// `\u001d` — для OZON.
    Ozon,
}

impl EscapeMode {
    fn separator(self) -> &'static str {
        match self {
            Self::Gs => r"\x1d",
            Self::Ozon => r"\u001d",
        }
    }
}

#[derive(Debug, Error)]
pub enum XlsxError {
    #[error("нет кодов для XLSX")]
    NoCodes,
    #[error("не удалось сохранить XLSX: {0}")]
    Save(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Parts {
    gtin: String,
    serial: String,
    key91: String,
    sig92: String,
}

fn parts(code: &str) -> Parts {
    let mut parts = Parts {
        gtin: String::new(),
        serial: String::new(),
        key91: String::new(),
        sig92: String::new(),
    };
    if let Some(pairs) = split_ais(code) {
        for (ai, value) in pairs {
            match ai.as_str() {
                "01" => parts.gtin = value,
                "21" => parts.serial = value,
                "91" => parts.key91 = value,
                "92" => parts.sig92 = value,
                _ => {}
            }
        }
    } else if let Some(rest) = code.strip_prefix("01") {
        parts.gtin = rest.chars().take(14).collect();
        let tail: String = rest.chars().skip(14).collect();
        if let Some(after) = tail.strip_prefix("21") {
            parts.serial = after.split(GS).next().unwrap_or("").to_string();
        }
    }
    parts
}

fn gtin_valid(gtin: &str) -> bool {
    if gtin.chars().count() != 14 || !gtin.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let body: String = gtin.chars().take(13).collect();
    let check = gtin.chars().nth(13).and_then(|c| c.to_digit(10));
    match (check_digit(&body), check) {
        (Ok(expected), Some(actual)) => u32::from(expected) == actual,
        _ => false,
    }
}

/// Пишет 10 листов с кодами. Возвращает число строк основного листа.
pub fn write_codes_xlsx(
    path: &Path,
    codes: &[String],
    mode: EscapeMode,
) -> Result<usize, XlsxError> {
    if codes.is_empty() {
        return Err(XlsxError::NoCodes);
    }
    let sep = mode.separator();
    let full: Vec<String> = codes.iter().map(|code| code.replace(GS, sep)).collect();
    let parsed: Vec<Parts> = codes.iter().map(|code| parts(code)).collect();
    let ki: Vec<String> = codes
        .iter()
        .map(|code| code.split(GS).next().unwrap_or("").to_string())
        .collect();

    let mut gtin_counts: Vec<(String, usize)> = Vec::new();
    for item in &parsed {
        if let Some(entry) = gtin_counts.iter_mut().find(|(gtin, _)| gtin == &item.gtin) {
            entry.1 += 1;
        } else {
            gtin_counts.push((item.gtin.clone(), 1));
        }
    }

    let mut seen: HashSet<&str> = HashSet::new();
    let mut duplicates: HashSet<&str> = HashSet::new();
    for code in codes {
        if !seen.insert(code.as_str()) {
            duplicates.insert(code.as_str());
        }
    }

    let header = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0x00DD_EBF7));

    let mut workbook = Workbook::new();

    write_sheet(
        &mut workbook,
        "1. Полный код",
        &["Код маркировки"],
        &header,
        full.iter().map(|code| vec![code.clone()]).collect(),
    )?;

    write_sheet(
        &mut workbook,
        "2. GTIN+Серия+Хвост",
        &["GTIN (01)", "Серийный (21)", "Криптохвост (91/92)"],
        &header,
        parsed
            .iter()
            .map(|p| {
                vec![
                    p.gtin.clone(),
                    p.serial.clone(),
                    format!("{sep}91{}{sep}92{}", p.key91, p.sig92),
                ]
            })
            .collect(),
    )?;

    write_sheet(
        &mut workbook,
        "3. Код идентификации",
        &["Код идентификации (КИ)"],
        &header,
        ki.iter().map(|code| vec![code.clone()]).collect(),
    )?;

    write_sheet(
        &mut workbook,
        "4. GTIN + Кол-во",
        &["GTIN", "Кол-во"],
        &header,
        gtin_counts
            .iter()
            .map(|(gtin, count)| vec![gtin.clone(), count.to_string()])
            .collect(),
    )?;

    write_sheet(
        &mut workbook,
        "5. Части по колонкам",
        &["GTIN", "Серийный", "Ключ 91", "Подпись 92"],
        &header,
        parsed
            .iter()
            .map(|p| {
                vec![
                    p.gtin.clone(),
                    p.serial.clone(),
                    p.key91.clone(),
                    p.sig92.clone(),
                ]
            })
            .collect(),
    )?;

    write_sheet(
        &mut workbook,
        "6. Код + Статус GTIN",
        &["Код маркировки", "Статус GTIN"],
        &header,
        full.iter()
            .zip(&parsed)
            .map(|(code, p)| {
                vec![
                    code.clone(),
                    if gtin_valid(&p.gtin) {
                        "OK"
                    } else {
                        "Ошибка"
                    }
                    .to_string(),
                ]
            })
            .collect(),
    )?;

    write_sheet(
        &mut workbook,
        "7. Код + Дубль",
        &["Код маркировки", "Дубль"],
        &header,
        full.iter()
            .zip(codes)
            .map(|(display, raw)| {
                vec![
                    display.clone(),
                    if duplicates.contains(raw.as_str()) {
                        "да"
                    } else {
                        "нет"
                    }
                    .to_string(),
                ]
            })
            .collect(),
    )?;

    write_sheet(
        &mut workbook,
        "8. Для 1С",
        &["Код (для 1С)"],
        &header,
        codes
            .iter()
            .map(|code| vec![code.replace(GS, r"\x1d")])
            .collect(),
    )?;

    write_sheet(
        &mut workbook,
        "9. Для OZON",
        &["Код (для OZON)"],
        &header,
        codes
            .iter()
            .map(|code| vec![code.replace(GS, r"\u001d")])
            .collect(),
    )?;

    write_sheet(
        &mut workbook,
        "10. Номер + Код",
        &["№", "Код маркировки"],
        &header,
        full.iter()
            .enumerate()
            .map(|(index, code)| vec![(index + 1).to_string(), code.clone()])
            .collect(),
    )?;

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    workbook
        .save(path)
        .map_err(|err: rust_xlsxwriter::XlsxError| XlsxError::Save(err.to_string()))?;
    Ok(codes.len())
}

fn write_sheet(
    workbook: &mut Workbook,
    name: &str,
    headers: &[&str],
    header_format: &Format,
    rows: Vec<Vec<String>>,
) -> Result<(), XlsxError> {
    let sheet = workbook.add_worksheet();
    sheet
        .set_name(name)
        .map_err(|err| XlsxError::Save(err.to_string()))?;
    for (col, title) in headers.iter().enumerate() {
        sheet
            .write_string_with_format(0, col as u16, *title, header_format)
            .map_err(|err| XlsxError::Save(err.to_string()))?;
    }
    for (row, values) in rows.iter().enumerate() {
        for (col, value) in values.iter().enumerate() {
            sheet
                .write_string((row + 1) as u32, col as u16, value)
                .map_err(|err| XlsxError::Save(err.to_string()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(serial: &str) -> String {
        format!("010880334803571821{serial}{0}91KEY{0}92SIG", GS)
    }

    #[test]
    fn parts_are_extracted() {
        let p = parts(&code("ABC"));
        assert_eq!(p.gtin, "08803348035718");
        assert_eq!(p.serial, "ABC");
        assert_eq!(p.key91, "KEY");
        assert_eq!(p.sig92, "SIG");
    }

    #[test]
    fn writes_valid_xlsx() {
        let dir = std::env::temp_dir().join(format!("dctools-xlsx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("папка");
        let file = dir.join("codes.xlsx");
        let rows = write_codes_xlsx(
            &file,
            &[code("ABC"), code("XYZ"), code("ABC")],
            EscapeMode::Gs,
        )
        .expect("xlsx");
        assert_eq!(rows, 3);
        let bytes = std::fs::read(&file).expect("файл");
        assert!(bytes.starts_with(b"PK"), "не xlsx (нет zip-заголовка)");
        assert!(bytes.len() > 5_000, "файл подозрительно маленький");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_input_rejected() {
        let err = write_codes_xlsx(Path::new("x.xlsx"), &[], EscapeMode::Gs);
        assert!(matches!(err, Err(XlsxError::NoCodes)));
    }
}
