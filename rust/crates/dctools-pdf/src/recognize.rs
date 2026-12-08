//! Распознавание кодов DataMatrix на страницах PDF.
//!
//! Страница рендерится через pdfium в оттенки серого и декодируется `rxing`
//! (порт zxing). Зеркалит поведение Python-версии: один код на страницу,
//! дубликаты внутри страницы отбрасываются.

use std::path::Path;

use pdfium_render::prelude::*;
use rxing::BarcodeFormat;
use thiserror::Error;

pub use pdfium_render::prelude::Pdfium;

#[derive(Debug, Error)]
pub enum PdfCodesError {
    #[error("не удалось открыть pdfium: {0}")]
    Pdfium(String),
    #[error("не удалось прочитать PDF: {0}")]
    Pdf(String),
    #[error("не удалось отрисовать страницу {0}")]
    Render(usize),
}

/// Найденные на странице коды.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageCodes {
    pub page: usize,
    pub codes: Vec<String>,
}

/// Подключает pdfium из явного пути (обычно `pdfium.dll` рядом с exe).
pub fn bind_pdfium(library: &Path) -> Result<Pdfium, PdfCodesError> {
    let bindings =
        Pdfium::bind_to_library(library).map_err(|err| PdfCodesError::Pdfium(err.to_string()))?;
    Ok(Pdfium::new(bindings))
}

/// Распознаёт коды на всех страницах PDF.
///
/// `dpi` — плотность рендера; 300 совпадает с настройками Python-версии.
pub fn decode_pdf_codes(
    pdfium: &Pdfium,
    path: &Path,
    dpi: u32,
) -> Result<Vec<PageCodes>, PdfCodesError> {
    let document = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|err| PdfCodesError::Pdf(err.to_string()))?;

    let mut result = Vec::new();
    for (index, page) in document.pages().iter().enumerate() {
        let width_pt = page.width().value.max(1.0);
        let target_width = ((width_pt / 72.0) * f32::from(u16::try_from(dpi).unwrap_or(300)))
            .round()
            .max(1.0) as i32;
        let config = PdfRenderConfig::new().set_target_width(target_width);

        let image = page
            .render_with_config(&config)
            .map_err(|_| PdfCodesError::Render(index + 1))?
            .as_image()
            .map_err(|_| PdfCodesError::Render(index + 1))?;

        let mut codes: Vec<String> = Vec::new();
        if let Ok(found) = rxing::helpers::detect_multiple_in_image(image) {
            for item in found {
                if item.getBarcodeFormat() == &BarcodeFormat::DATA_MATRIX {
                    let text = item.getText().to_string();
                    if !text.is_empty() && !codes.contains(&text) {
                        codes.push(text);
                    }
                }
            }
        }

        result.push(PageCodes {
            page: index + 1,
            codes,
        });
    }
    Ok(result)
}
