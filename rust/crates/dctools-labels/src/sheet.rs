//! PDF по одной этикетке на страницу.
//!
//! Страница равна размеру этикетки (например 15×15 мм): никакого пустого A4.
//! DataMatrix занимает этикетку целиком (поле 1 мм — тихая зона для сканера),
//! подписи рисуются под кодом только если помещаются.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use dctools_core::zint_data_for_label;
use printpdf::image_crate::open as open_image;
use printpdf::*;
use thiserror::Error;

use crate::grid::{LabelSize, dm_scale_for};
use crate::zint::{Zint, ZintError};

const CHAR_W_MM: f32 = 1.3;

#[derive(Debug, Error)]
pub enum SheetError {
    #[error(transparent)]
    Zint(#[from] ZintError),
    #[error("нет этикеток для PDF")]
    NoItems,
    #[error("{0}")]
    Code(String),
    #[error("не удалось прочитать изображение: {0}")]
    Image(String),
    #[error("не удалось сохранить PDF: {0}")]
    Save(String),
}

/// Одна этикетка листа.
#[derive(Debug, Clone, Default)]
pub struct LabelItem {
    pub code: String,
    pub heading: Option<String>,
    pub price: Option<String>,
    pub production_date: Option<String>,
    pub expiry: Option<String>,
    pub batch: Option<String>,
}

/// Расположение DataMatrix на этикетке.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodePos {
    Center,
    Left,
    Right,
}

/// Параметры этикетки.
#[derive(Debug, Clone)]
pub struct SheetOptions {
    pub label_w_mm: f32,
    pub label_h_mm: f32,
    pub margin_mm: f32,
    pub gap_mm: f32,
    pub scale: u32,
    pub show_code: bool,
    pub code_pos: CodePos,
    pub font_pt: f32,
    pub font_heading: f32,
    pub font_price: f32,
    pub font_date: f32,
    pub font_expiry: f32,
    pub font_batch: f32,
    pub bold_heading: bool,
    pub bold_price: bool,
    pub bold_date: bool,
    pub bold_expiry: bool,
    pub bold_batch: bool,
    pub bold_code: bool,
}

impl Default for SheetOptions {
    fn default() -> Self {
        let label_w_mm = 58.0;
        Self {
            label_w_mm,
            label_h_mm: 40.0,
            margin_mm: 1.0,
            gap_mm: 2.0,
            scale: dm_scale_for(label_w_mm),
            show_code: true,
            code_pos: CodePos::Center,
            font_pt: 0.0,
            font_heading: 0.0,
            font_price: 0.0,
            font_date: 0.0,
            font_expiry: 0.0,
            font_batch: 0.0,
            bold_heading: false,
            bold_price: false,
            bold_date: false,
            bold_expiry: false,
            bold_batch: false,
            bold_code: false,
        }
    }
}

/// Собирает PDF: по одной этикетке на страницу, страница = размер этикетки.
///
/// Возвращает число страниц.
pub fn generate_sheet_pdf(
    zint: &Zint,
    items: &[LabelItem],
    output: &Path,
    options: &SheetOptions,
) -> Result<usize, SheetError> {
    if items.is_empty() {
        return Err(SheetError::NoItems);
    }
    let label = LabelSize {
        width_mm: options.label_w_mm,
        height_mm: options.label_h_mm,
    };
    let margin = 1.0;
    if label.width_mm <= 2.0 * margin || label.height_mm <= 2.0 * margin {
        return Err(SheetError::Save(
            "слишком маленький размер этикетки".to_string(),
        ));
    }

    let (doc, first_page, first_layer) = PdfDocument::new(
        "DCTools labels",
        Mm(label.width_mm),
        Mm(label.height_mm),
        "Labels",
    );
    let (font, font_bold) =
        crate::fonts::load_pair(&doc).map_err(|err| SheetError::Save(err.to_string()))?;

    let temp = std::env::temp_dir().join(format!("dctools-sheet-{}", std::process::id()));
    std::fs::create_dir_all(&temp).map_err(|err| SheetError::Save(err.to_string()))?;

    let avail_w = label.width_mm - 2.0 * margin;
    let avail_h = label.height_mm - 2.0 * margin;
    let has_text = |item: &LabelItem| {
        item.heading.is_some()
            || item.price.is_some()
            || item.production_date.is_some()
            || item.expiry.is_some()
            || item.batch.is_some()
            || options.show_code
    };

    let result = (|| {
        for (index, item) in items.iter().enumerate() {
            let data = zint_data_for_label(&item.code, label.width_mm, label.height_mm).map_err(
                |err| {
                    let head: String = item.code.chars().take(24).collect();
                    SheetError::Code(format!("{err}: код «{head}…»"))
                },
            )?;

            let (page_index, layer_index) = if index == 0 {
                (first_page, first_layer)
            } else {
                doc.add_page(Mm(label.width_mm), Mm(label.height_mm), "Labels")
            };
            let layer = doc.get_page(page_index).get_layer(layer_index);

            let png = temp.join(format!("{index}.png"));
            zint.render_datamatrix(&data, &png, options.scale)?;
            let image = open_image(&png).map_err(|err| SheetError::Image(err.to_string()))?;
            let (px_w, px_h) = (image.width() as f32, image.height() as f32);
            let aspect = px_w / px_h;

            // На квадратной этикетке боковая раскладка не имеет смысла.
            let code_pos = if (label.width_mm - label.height_mm).abs() < 0.01 {
                CodePos::Center
            } else {
                options.code_pos
            };
            let side = matches!(code_pos, CodePos::Left | CodePos::Right);
            // На этикетке меньше 20 мм подписи не помещаются — только DataMatrix.
            let text = has_text(item) && label.width_mm >= 20.0 && label.height_mm >= 20.0;

            let (image_w, image_h) = if side {
                let h = avail_h.min(avail_w * 0.52);
                let w = (h * aspect).min(avail_w * 0.55);
                (w, (w / aspect).min(avail_h))
            } else if text {
                let mut w = avail_w;
                let mut h = w / aspect;
                if h > avail_h * 0.62 {
                    h = avail_h * 0.62;
                    w = h * aspect;
                }
                (w, h)
            } else {
                let mut w = avail_w;
                let mut h = w / aspect;
                if h > avail_h {
                    h = avail_h;
                    w = h * aspect;
                }
                (w, h)
            };

            let (image_x, image_y_top) = match code_pos {
                CodePos::Left => (margin, margin + (avail_h - image_h) / 2.0),
                CodePos::Right => (
                    label.width_mm - margin - image_w,
                    margin + (avail_h - image_h) / 2.0,
                ),
                CodePos::Center if text => (margin + (avail_w - image_w) / 2.0, margin),
                CodePos::Center => (
                    margin + (avail_w - image_w) / 2.0,
                    margin + (avail_h - image_h) / 2.0,
                ),
            };
            let dpi = px_w / (image_w / 25.4);
            Image::from_dynamic_image(&image).add_to_layer(
                layer.clone(),
                ImageTransform {
                    translate_x: Some(Mm(image_x)),
                    translate_y: Some(Mm(label.height_mm - image_y_top - image_h)),
                    dpi: Some(dpi),
                    ..Default::default()
                },
            );

            // Текстовая колонка: по центру — под кодом, сбоку — рядом с ним.
            let gap = options.gap_mm.max(1.0);
            let (text_x, text_w) = match code_pos {
                CodePos::Center => (margin, avail_w),
                CodePos::Left => (margin + image_w + gap, (avail_w - image_w - gap).max(4.0)),
                CodePos::Right => (margin, (avail_w - image_w - gap).max(4.0)),
            };

            let mut raw_lines: Vec<(String, bool, f32)> = Vec::new();
            if text {
                if let Some(heading) = &item.heading {
                    for line in wrap(heading, text_w) {
                        raw_lines.push((line, options.bold_heading, options.font_heading));
                    }
                }
                if let Some(price) = &item.price {
                    for line in wrap(&format!("Цена/EAN: {price}"), text_w) {
                        raw_lines.push((line, options.bold_price, options.font_price));
                    }
                }
                if let Some(date) = &item.production_date {
                    for line in wrap(&format!("Дата производства: {date}"), text_w)
                    {
                        raw_lines.push((line, options.bold_date, options.font_date));
                    }
                }
                if let Some(expiry) = &item.expiry {
                    for line in wrap(&format!("Годен до: {expiry}"), text_w) {
                        raw_lines.push((line, options.bold_expiry, options.font_expiry));
                    }
                }
                if let Some(batch) = &item.batch {
                    for line in wrap(&format!("Партия: {batch}"), text_w) {
                        raw_lines.push((line, options.bold_batch, options.font_batch));
                    }
                }
                if options.show_code {
                    for line in wrap(&item.code.replace('\u{1d}', "/"), text_w) {
                        raw_lines.push((line, options.bold_code, options.font_pt));
                    }
                }
            }

            let mut lines: Vec<(String, bool, f32, f32)> = Vec::new();
            for (line, bold, size) in raw_lines {
                let font_pt = if size <= 0.0 {
                    auto_font_pt(text_w, line.chars().count())
                } else {
                    size
                }
                .clamp(3.0, 24.0);
                let line_w = line.chars().count() as f32 * font_pt * 0.1764;
                lines.push((line, bold, font_pt, line_w));
            }

            let heights: Vec<f32> = lines
                .iter()
                .map(|(_, _, pt, _)| pt * 0.3528 * 1.15)
                .collect();
            let total_h: f32 = heights.iter().sum();
            let mut cursor = if side {
                margin + ((avail_h - total_h) / 2.0).max(0.0)
            } else {
                image_y_top + image_h + 1.0
            };

            for ((line, bold, font_pt, line_w), line_h) in lines.into_iter().zip(heights) {
                // Базовая линия текста идёт ниже верхней кромки строки.
                let baseline = cursor + font_pt * 0.3528 * 0.8;
                if baseline > label.height_mm - margin {
                    break;
                }
                let x = text_x + ((text_w - line_w) / 2.0).max(0.0);
                let line_font = if bold { &font_bold } else { &font };
                layer.use_text(
                    line,
                    font_pt,
                    Mm(x),
                    Mm(label.height_mm - baseline),
                    line_font,
                );
                cursor += line_h;
            }
        }
        Ok::<usize, SheetError>(items.len())
    })();

    if result.is_ok() {
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        let file = File::create(output).map_err(|err| SheetError::Save(err.to_string()))?;
        doc.save(&mut BufWriter::new(file))
            .map_err(|err| SheetError::Save(err.to_string()))?;
    }
    let _ = std::fs::remove_dir_all(&temp);
    result
}

/// Высота шрифта «авто»: подбирается под ширину этикетки и длину строки.
///
/// Оценка: ширина глифа ≈ 0,5 em, 1 пт ≈ 0,3528 мм. Строка ужимается,
/// чтобы 10 символов даты влезали, а длинный код не вылезал за край.
#[must_use]
pub fn auto_font_pt(width_mm: f32, text_len: usize) -> f32 {
    let available = (width_mm - 2.0).max(3.0);
    let len = text_len.max(1) as f32;
    (available / (len * 0.1764)).clamp(3.0, 12.0)
}

fn wrap(text: &str, width_mm: f32) -> Vec<String> {
    let max_chars = ((width_mm - 2.0) / CHAR_W_MM).floor().max(4.0) as usize;
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    chars
        .chunks(max_chars)
        .map(|chunk| chunk.iter().collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_splits_long_text() {
        let lines = wrap(&"a".repeat(100), 58.0);
        assert!(lines.len() > 1);
        assert_eq!(lines.concat().len(), 100);
    }

    #[test]
    fn wrap_keeps_cyrillic_intact() {
        let text = "Наименование товара длинное";
        let lines = wrap(text, 30.0);
        assert_eq!(lines.concat(), text);
    }
}
