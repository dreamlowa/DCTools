//! PDF-этикетки: по одному DataMatrix на страницу A4.
//!
//! DataMatrix занимает лист по максимуму — по центру, с полями 10 мм.
//! Под кодом необязательные строки: наименование, даты, партия, читаемый код.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use dctools_core::to_zint_data;
use printpdf::image_crate::open as open_image;
use printpdf::*;
use thiserror::Error;

use crate::zint::{Zint, ZintError};

const A4_W_MM: f32 = 210.0;
const A4_H_MM: f32 = 297.0;
/// Поля страницы: код не прилипает к краю.
const PAGE_MARGIN_MM: f32 = 10.0;
/// Плотность, под которую подбирается масштаб модуля.
const PRINT_DPI: f32 = 300.0;
const TEXT_FONT_PT: f32 = 8.0;
const TEXT_LINE_MM: f32 = 4.2;
const TEXT_PAD_MM: f32 = 3.0;
/// Оценка ширины глифа: 0,5 em.
const CHAR_W_MM: f32 = 1.6;

#[derive(Debug, Error)]
pub enum LabelsPdfError {
    #[error(transparent)]
    Zint(#[from] ZintError),
    #[error("нет кодов для PDF")]
    NoCodes,
    #[error("не удалось прочитать изображение: {0}")]
    Image(String),
    #[error("не удалось сохранить PDF: {0}")]
    Save(String),
}

/// Одна страница: код и подписи под ним.
#[derive(Debug, Clone, Default)]
pub struct PageCode {
    pub code: String,
    pub lines: Vec<String>,
}

/// Рисует по одному DataMatrix на страницу A4, заполняя лист.
///
/// Возвращает число страниц.
pub fn generate_codes_pdf(
    zint: &Zint,
    pages: &[PageCode],
    output: &Path,
) -> Result<usize, LabelsPdfError> {
    if pages.is_empty() {
        return Err(LabelsPdfError::NoCodes);
    }

    let (doc, first_page, first_layer) =
        PdfDocument::new("DCTools DataMatrix", Mm(A4_W_MM), Mm(A4_H_MM), "Layer 1");
    let (font, _) =
        crate::fonts::load_pair(&doc).map_err(|err| LabelsPdfError::Save(err.to_string()))?;

    static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let temp = std::env::temp_dir().join(format!(
        "dctools-labels-pdf-{}-{}",
        std::process::id(),
        TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&temp).map_err(|err| LabelsPdfError::Save(err.to_string()))?;

    let area_w = A4_W_MM - 2.0 * PAGE_MARGIN_MM;
    let max_chars = (area_w / CHAR_W_MM).floor().max(8.0) as usize;

    let result = (|| {
        for (index, page) in pages.iter().enumerate() {
            let zint_data = to_zint_data(&page.code);

            let lines: Vec<String> = page
                .lines
                .iter()
                .flat_map(|line| wrap_line(line, max_chars))
                .collect();
            let band = if lines.is_empty() {
                0.0
            } else {
                (TEXT_PAD_MM + lines.len() as f32 * TEXT_LINE_MM).min(A4_H_MM * 0.35)
            };
            let area_h = (A4_H_MM - 2.0 * PAGE_MARGIN_MM - band).max(20.0);
            let side_mm = area_w.min(area_h).max(10.0);

            // Пробный рендер в 1 px/модуль: по нему подбирается масштаб под 300 dpi.
            let probe = temp.join(format!("{index}-probe.png"));
            zint.render_datamatrix(&zint_data, &probe, 1)?;
            let modules = open_image(&probe)
                .map_err(|err| LabelsPdfError::Image(err.to_string()))?
                .width()
                .max(1);
            let target_px = (side_mm / 25.4 * PRINT_DPI).round().max(1.0) as u32;
            let scale = target_px.div_ceil(modules).clamp(1, 100);

            let png = temp.join(format!("{index}.png"));
            zint.render_datamatrix(&zint_data, &png, scale)?;
            let image = open_image(&png).map_err(|err| LabelsPdfError::Image(err.to_string()))?;
            let (px_w, px_h) = (image.width() as f32, image.height() as f32);
            let aspect = px_w / px_h;
            let (image_w, image_h) = if aspect >= 1.0 {
                (side_mm, side_mm / aspect)
            } else {
                (side_mm * aspect, side_mm)
            };

            let (page_index, layer_index) = if index == 0 {
                (first_page, first_layer)
            } else {
                doc.add_page(Mm(A4_W_MM), Mm(A4_H_MM), "Layer 1")
            };
            let layer = doc.get_page(page_index).get_layer(layer_index);

            let image_x = (A4_W_MM - image_w) / 2.0;
            let image_y_top = PAGE_MARGIN_MM + (area_h - image_h) / 2.0;
            let dpi = px_w / (image_w / 25.4);
            Image::from_dynamic_image(&image).add_to_layer(
                layer.clone(),
                ImageTransform {
                    translate_x: Some(Mm(image_x)),
                    translate_y: Some(Mm(A4_H_MM - image_y_top - image_h)),
                    dpi: Some(dpi),
                    ..Default::default()
                },
            );

            let mut text_y = PAGE_MARGIN_MM + area_h + TEXT_PAD_MM;
            for line in lines.iter().take(24) {
                if text_y + TEXT_LINE_MM > A4_H_MM - PAGE_MARGIN_MM {
                    break;
                }
                let line_w = line.chars().count() as f32 * TEXT_FONT_PT * 0.1764;
                let x = ((A4_W_MM - line_w) / 2.0).max(PAGE_MARGIN_MM);
                layer.use_text(line, TEXT_FONT_PT, Mm(x), Mm(A4_H_MM - text_y), &font);
                text_y += TEXT_LINE_MM;
            }
        }
        Ok::<usize, LabelsPdfError>(pages.len())
    })();

    if result.is_ok() {
        std::fs::create_dir_all(
            output
                .parent()
                .ok_or_else(|| LabelsPdfError::Save("нет папки результата".to_string()))?,
        )
        .ok();
        let file = File::create(output).map_err(|err| LabelsPdfError::Save(err.to_string()))?;
        doc.save(&mut BufWriter::new(file))
            .map_err(|err| LabelsPdfError::Save(err.to_string()))?;
    }
    let _ = std::fs::remove_dir_all(&temp);
    result
}

/// Режет длинную строку по символам, чтобы она влезала в ширину листа.
fn wrap_line(text: &str, max_chars: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    chars
        .chunks(max_chars.max(1))
        .map(|chunk| chunk.iter().collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(gtin: &str) -> String {
        format!("01{gtin}21ABC{0}91KEY{0}92SIG", '\u{1d}')
    }

    #[test]
    fn writes_one_page_per_code() {
        let Some(zint) = Zint::find(None) else {
            eprintln!("zint.exe не найден — тест пропущен");
            return;
        };
        let dir = std::env::temp_dir().join(format!("dctools-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("временная папка");
        let pdf = dir.join("labels.pdf");
        let pages = vec![
            PageCode {
                code: code("08803348035718"),
                lines: vec!["Крем для рук".to_string()],
            },
            PageCode {
                code: code("00012345600012"),
                lines: Vec::new(),
            },
        ];
        let written = generate_codes_pdf(&zint, &pages, &pdf).expect("PDF");
        assert_eq!(written, 2);
        let bytes = std::fs::read(&pdf).expect("файл");
        assert!(bytes.starts_with(b"%PDF-"), "не PDF");
        assert!(bytes.len() > 2_000, "слишком маленький PDF");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wraps_long_lines() {
        assert_eq!(wrap_line("abc", 10).len(), 1);
        assert_eq!(wrap_line(&"a".repeat(25), 10).len(), 3);
        assert!(wrap_line("", 10).is_empty());
    }
}
