//! Чтение и запись XLSX: строки таблицы ↔ лист Excel.

use std::path::Path;

use calamine::{Reader, open_workbook_auto};
use rust_xlsxwriter::Workbook;

use crate::ConvertError;

/// Читает первый лист XLSX в строки.
pub fn read_rows(path: &Path) -> Result<Vec<Vec<String>>, ConvertError> {
    let mut workbook =
        open_workbook_auto(path).map_err(|err| ConvertError::Xlsx(err.to_string()))?;
    first_sheet_rows(&mut workbook)
}

/// Читает первый лист из байтов XLSX.
#[cfg(test)]
pub fn read_rows_bytes(bytes: &[u8]) -> Result<Vec<Vec<String>>, ConvertError> {
    use std::io::Cursor;

    use calamine::open_workbook_auto_from_rs;
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|err| ConvertError::Xlsx(err.to_string()))?;
    first_sheet_rows(&mut workbook)
}

fn first_sheet_rows<R: std::io::Read + std::io::Seek>(
    workbook: &mut calamine::Sheets<R>,
) -> Result<Vec<Vec<String>>, ConvertError> {
    let Some(name) = workbook.sheet_names().first().cloned() else {
        return Ok(Vec::new());
    };
    let range = workbook
        .worksheet_range(&name)
        .map_err(|err| ConvertError::Xlsx(err.to_string()))?;
    Ok(range
        .rows()
        .map(|row| row.iter().map(ToString::to_string).collect())
        .collect())
}

/// Собирает XLSX из строк.
pub fn write_rows(rows: &[Vec<String>]) -> Result<Vec<u8>, ConvertError> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    for (row_index, row) in rows.iter().enumerate() {
        for (column_index, value) in row.iter().enumerate() {
            if value.is_empty() {
                continue;
            }
            sheet
                .write_string(row_index as u32, column_index as u16, value)
                .map_err(|err| ConvertError::Xlsx(err.to_string()))?;
        }
    }
    workbook
        .save_to_buffer()
        .map_err(|err| ConvertError::Xlsx(err.to_string()))
}

/// Собирает XLSX из нескольких листов: `(название, строки)`.
pub fn write_sheets(sheets: &[(String, Vec<Vec<String>>)]) -> Result<Vec<u8>, ConvertError> {
    let mut workbook = Workbook::new();
    for (name, rows) in sheets {
        let sheet = workbook.add_worksheet();
        sheet
            .set_name(name)
            .map_err(|err| ConvertError::Xlsx(err.to_string()))?;
        for (row_index, row) in rows.iter().enumerate() {
            for (column_index, value) in row.iter().enumerate() {
                if value.is_empty() {
                    continue;
                }
                sheet
                    .write_string(row_index as u32, column_index as u16, value)
                    .map_err(|err| ConvertError::Xlsx(err.to_string()))?;
            }
        }
    }
    workbook
        .save_to_buffer()
        .map_err(|err| ConvertError::Xlsx(err.to_string()))
}

/// Строки → текст с табуляцией между ячейками.
#[must_use]
pub fn rows_to_text(rows: &[Vec<String>]) -> String {
    rows.iter()
        .map(|row| row.join("\t"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Строки → CSV с точкой с запятой (как ждёт русский Excel).
#[must_use]
pub fn rows_to_csv(rows: &[Vec<String>]) -> String {
    rows.iter()
        .map(|row| {
            row.iter()
                .map(|cell| quote_cell(cell))
                .collect::<Vec<_>>()
                .join(";")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn quote_cell(cell: &str) -> String {
    if cell.contains([';', ',', '"', '\n', '\r']) {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_string()
    }
}
