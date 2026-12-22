//! PDF-этикетки: по одному DataMatrix на страницу A4.
//!
//! Порт `converter.generate_codes_pdf`: код в центре листа, под ним строки
//! с наименованием и разборчивым текстом кода (GS заменяется на `/`).

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use dctools_core::to_zint_data;
use printpdf::image_crate::open as open_image;
use printpdf::*;
use thiserror::Error;

use crate::zint::{Zint, ZintError};

const PT_TO_MM: f32 = 25.4 / 72.0;
const A4_W_MM: f32 = 210.0;
const A4_H_MM: f32 = 297.0;
/// Прямоугольник DataMatrix в пунктах: левый x = 197, правый x = 398,
/// нижний y = 220, верхний y = 421 (как в Python-версии).
const IMAGE_X_PT: f32 = 197.0;
const IMAGE_W_PT: f32 = 201.0;
const IMAGE_TOP_PT: f32 = 421.0;
const TEXT_X_PT: f32 = 135.0;
const TEXT_FIRST_Y_PT: f32 = 500.0;
const TEXT_LINE_PT: f32 = 12.0;
const TEXT_CHARS_PER_LINE: usize = 38;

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

/// Рисует по одному DataMatrix на страницу A4.
///
/// Возвращает число страниц. `label_text` добавляет строки с кодом под меткой.
pub fn generate_codes_pdf(
    zint: &Zint,
    codes: &[String],
    output: &Path,
    label_text: bool,
    scale: u32,
) -> Result<usize, LabelsPdfError> {
    if codes.is_empty() {
        return Err(LabelsPdfError::NoCodes);
    }

    let (doc, first_page, first_layer) =
        PdfDocument::new("DCTools DataMatrix", Mm(A4_W_MM), Mm(A4_H_MM), "Layer 1");
    let font = doc
        .add_builtin_font(BuiltinFont::Helvetica)
        .map_err(|err| LabelsPdfError::Save(err.to_string()))?;

    static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let temp = std::env::temp_dir().join(format!(
        "dctools-labels-pdf-{}-{}",
        std::process::id(),
        TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&temp).map_err(|err| LabelsPdfError::Save(err.to_string()))?;

    let result = (|| {
        for (index, code) in codes.iter().enumerate() {
            let png = temp.join(format!("{index}.png"));
            zint.render_datamatrix(&to_zint_data(code), &png, scale)?;
            let image = open_image(&png).map_err(|err| LabelsPdfError::Image(err.to_string()))?;
            let (image_w, _image_h) = (image.width(), image.height());

            let (page_index, layer_index) = if index == 0 {
                (first_page, first_layer)
            } else {
                doc.add_page(Mm(A4_W_MM), Mm(A4_H_MM), "Layer 1")
            };
            let layer = doc.get_page(page_index).get_layer(layer_index);

            let width_mm = IMAGE_W_PT * PT_TO_MM;
            let dpi = image_w as f32 / (width_mm / 25.4);
            Image::from_dynamic_image(&image).add_to_layer(
                layer.clone(),
                ImageTransform {
                    translate_x: Some(Mm(IMAGE_X_PT * PT_TO_MM)),
                    translate_y: Some(Mm((A4_H_MM / PT_TO_MM - IMAGE_TOP_PT) * PT_TO_MM)),
                    dpi: Some(dpi),
                    ..Default::default()
                },
            );

            if label_text {
                let display = code.replace('\u{1d}', "/");
                for (line, chunk) in display.as_bytes().chunks(TEXT_CHARS_PER_LINE).enumerate() {
                    let text = String::from_utf8_lossy(chunk).to_string();
                    let y_pt = TEXT_FIRST_Y_PT + line as f32 * TEXT_LINE_PT;
                    layer.use_text(
                        text,
                        7.0,
                        Mm(TEXT_X_PT * PT_TO_MM),
                        Mm((A4_H_MM / PT_TO_MM - y_pt) * PT_TO_MM),
                        &font,
                    );
                }
            }
        }
        Ok::<usize, LabelsPdfError>(codes.len())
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
        let codes = vec![code("08803348035718"), code("00012345600012")];
        let pages = generate_codes_pdf(&zint, &codes, &pdf, true, 4).expect("PDF");
        assert_eq!(pages, 2);
        let bytes = std::fs::read(&pdf).expect("файл");
        assert!(bytes.starts_with(b"%PDF-"), "не PDF");
        assert!(bytes.len() > 2_000, "слишком маленький PDF");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
