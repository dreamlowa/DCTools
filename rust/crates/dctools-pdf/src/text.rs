//! Извлечение текстового слоя из PDF через pdfium.
//!
//! Порт ветки `PDF → TXT` Python-версии: текст страниц склеивается переводами
//! строк. Сканы без текстового слоя дают пустой результат — это нормально.

use std::path::Path;

use pdfium_render::prelude::{Pdfium, PdfiumError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PdfTextError {
    #[error("не удалось открыть PDF: {0}")]
    Open(String),
    #[error("не удалось извлечь текст страницы {page}: {message}")]
    Page { page: usize, message: String },
}

/// Возвращает текст всех страниц, разделяя страницы переводом строки.
pub fn extract_text(pdfium: &Pdfium, path: &Path) -> Result<String, PdfTextError> {
    let _guard = crate::PDFIUM_LOCK
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    let document = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|err: PdfiumError| PdfTextError::Open(err.to_string()))?;

    let mut result = String::new();
    for (index, page) in document.pages().iter().enumerate() {
        let text = page.text().map_err(|err| PdfTextError::Page {
            page: index + 1,
            message: err.to_string(),
        })?;
        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str(&text.all());
    }
    Ok(result)
}
