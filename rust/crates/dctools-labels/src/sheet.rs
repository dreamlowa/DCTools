//! Лист A4 с сеткой этикеток: DataMatrix и подписи в каждой ячейке.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use dctools_core::to_zint_data;
use printpdf::image_crate::open as open_image;
use printpdf::*;
use thiserror::Error;

use crate::grid::{Grid, GridError, LabelSize, dm_scale_for};
use crate::zint::{Zint, ZintError};

const A4_W_MM: f32 = 210.0;
const A4_H_MM: f32 = 297.0;
const FONT_PT: f32 = 6.0;
const CHAR_W_MM: f32 = 1.3;

#[derive(Debug, Error)]
pub enum SheetError {
    #[error(transparent)]
    Zint(#[from] ZintError),
    #[error(transparent)]
    Grid(#[from] GridError),
    #[error("нет этикеток для PDF")]
    NoItems,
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

/// Параметры листа.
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
            margin_mm: 5.0,
            gap_mm: 2.0,
            scale: dm_scale_for(label_w_mm),
            show_code: true,
            code_pos: CodePos::Center,
            font_pt: FONT_PT,
            font_heading: FONT_PT,
            font_price: FONT_PT,
            font_date: FONT_PT,
            font_expiry: FONT_PT,
            font_batch: FONT_PT,
            bold_heading: false,
            bold_price: false,
            bold_date: false,
            bold_expiry: false,
            bold_batch: false,
            bold_code: false,
        }
    }
}

/// Собирает PDF с сеткой этикеток. Возвращает число страниц.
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
    let grid = Grid::fit(label, A4_W_MM, A4_H_MM, options.margin_mm, options.gap_mm)?;

    let (doc, first_page, first_layer) =
        PdfDocument::new("DCTools labels", Mm(A4_W_MM), Mm(A4_H_MM), "Labels");
    let font = doc
        .add_builtin_font(BuiltinFont::Helvetica)
        .map_err(|err| SheetError::Save(err.to_string()))?;
    let font_bold = doc
        .add_builtin_font(BuiltinFont::HelveticaBold)
        .map_err(|err| SheetError::Save(err.to_string()))?;

    let temp = std::env::temp_dir().join(format!("dctools-sheet-{}", std::process::id()));
    std::fs::create_dir_all(&temp).map_err(|err| SheetError::Save(err.to_string()))?;

    let per_page = grid.per_page();
    let pages = grid.pages_for(items.len());

    let result = (|| {
        for page_number in 0..pages {
            let (page_index, layer_index) = if page_number == 0 {
                (first_page, first_layer)
            } else {
                doc.add_page(Mm(A4_W_MM), Mm(A4_H_MM), "Labels")
            };

            for slot in 0..per_page {
                let index = page_number * per_page + slot;
                if index >= items.len() {
                    break;
                }
                let item = &items[index];
                let layer = doc.get_page(page_index).get_layer(layer_index);

                let png = temp.join(format!("{index}.png"));
                zint.render_datamatrix(&to_zint_data(&item.code), &png, options.scale)?;
                let image = open_image(&png).map_err(|err| SheetError::Image(err.to_string()))?;
                let (px_w, px_h) = (image.width() as f32, image.height() as f32);

                let (cell_x, cell_y) = grid.cell_origin(index % per_page);
                let inner_w = label.width_mm - 2.0;
                let max_h = label.height_mm * 0.62;
                let mut image_w = inner_w;
                let mut image_h = image_w * px_h / px_w;
                if image_h > max_h {
                    image_h = max_h;
                    image_w = image_h * px_w / px_h;
                }

                let image_x = match options.code_pos {
                    CodePos::Left => cell_x + 1.0,
                    CodePos::Right => cell_x + label.width_mm - image_w - 1.0,
                    CodePos::Center => cell_x + (label.width_mm - image_w) / 2.0,
                };
                let image_y_top = cell_y + 1.0;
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

                let mut text_y = image_y_top + image_h + 1.5;
                let mut lines: Vec<(String, bool, f32)> = Vec::new();
                if let Some(heading) = &item.heading {
                    for line in wrap(heading, label.width_mm) {
                        lines.push((line, options.bold_heading, options.font_heading));
                    }
                }
                if let Some(price) = &item.price {
                    for line in wrap(&format!("Цена/EAN: {price}"), label.width_mm) {
                        lines.push((line, options.bold_price, options.font_price));
                    }
                }
                if let Some(date) = &item.production_date {
                    for line in wrap(&format!("Дата производства: {date}"), label.width_mm)
                    {
                        lines.push((line, options.bold_date, options.font_date));
                    }
                }
                if let Some(expiry) = &item.expiry {
                    for line in wrap(&format!("Годен до: {expiry}"), label.width_mm) {
                        lines.push((line, options.bold_expiry, options.font_expiry));
                    }
                }
                if let Some(batch) = &item.batch {
                    for line in wrap(&format!("Партия: {batch}"), label.width_mm) {
                        lines.push((line, options.bold_batch, options.font_batch));
                    }
                }
                if options.show_code {
                    for line in wrap(&item.code.replace('\u{1d}', "/"), label.width_mm) {
                        lines.push((line, options.bold_code, options.font_pt));
                    }
                }
                for (line, bold, size) in lines {
                    let font_pt = size.clamp(3.0, 24.0);
                    if text_y + font_pt * 0.35 > cell_y + label.height_mm {
                        break;
                    }
                    let line_font = if bold { &font_bold } else { &font };
                    layer.use_text(
                        line,
                        font_pt,
                        Mm(cell_x + 1.0),
                        Mm(A4_H_MM - text_y),
                        line_font,
                    );
                    text_y += font_pt * 0.45;
                }
            }
        }
        Ok::<usize, SheetError>(pages)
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
