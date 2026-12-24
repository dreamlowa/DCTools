//! PDF по одной этикетке на страницу.
//!
//! Страница равна размеру этикетки (например 15×15 мм): никакого пустого A4.
//! DataMatrix занимает этикетку целиком, тихая зона в один модуль встроена
//! в векторный SVG; подписи рисуются под кодом только если помещаются.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use dctools_core::{zint_data_for_label, zint_data_problem};
use printpdf::*;
use thiserror::Error;

use crate::grid::{LabelSize, dm_scale_for};
use crate::zint::{Zint, ZintError};

const CHAR_W_MM: f32 = 1.3;

/// Доля меньшей стороны этикетки, которую занимает DataMatrix вместе с
/// тихой зоной (1 модуль по периметру). 0.85 — выбранный пользователем
/// компромисс: поля ~1.1 мм на 15×15, модуль 0.375 мм.
pub const DATAMATRIX_SCALE: f32 = 0.85;

#[derive(Debug, Error)]
pub enum SheetError {
    #[error(transparent)]
    Zint(#[from] ZintError),
    #[error("нет этикеток для PDF")]
    NoItems,
    #[error("этикетка №{index} (код {code}): {reason}")]
    Item {
        index: usize,
        code: String,
        reason: String,
    },
    #[error("не удалось сохранить PDF: {0}")]
    Save(String),
    #[error("не удалось разобрать SVG DataMatrix: {0}")]
    Svg(String),
}

fn short_code(code: &str) -> String {
    let shown: String = code
        .chars()
        .map(|c| if c == '\u{1d}' { '|' } else { c })
        .collect();
    let mut chars = shown.chars();
    let preview: String = chars.by_ref().take(48).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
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
    Top,
    Bottom,
}

/// Итоговое расположение DataMatrix: на квадратной этикетке боковая раскладка
/// не имеет смысла (текст рядом с кодом не помещается) — только по центру.
/// Верх/низ на квадрате допустимы: код над или под текстовым блоком.
fn effective_code_pos(label_w_mm: f32, label_h_mm: f32, requested: CodePos) -> CodePos {
    if (label_w_mm - label_h_mm).abs() < 0.01 && matches!(requested, CodePos::Left | CodePos::Right)
    {
        CodePos::Center
    } else {
        requested
    }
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
    let text_margin = 1.0;
    if label.width_mm <= 2.0 || label.height_mm <= 2.0 {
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

    static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let temp = std::env::temp_dir().join(format!(
        "dctools-sheet-{}-{}",
        std::process::id(),
        TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&temp).map_err(|err| SheetError::Save(err.to_string()))?;

    // Тихая зона уже входит в SVG DataMatrix, поэтому внешние поля не добавляем.
    let avail_w = label.width_mm;
    let avail_h = label.height_mm;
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
            let data = zint_data_for_label(&item.code, label.width_mm, label.height_mm);
            if let Some(problem) = zint_data_problem(&data) {
                return Err(SheetError::Item {
                    index: index + 1,
                    code: short_code(&item.code),
                    reason: format!("не удалось подготовить данные GS1 для zint: {problem}"),
                });
            }

            let (page_index, layer_index) = if index == 0 {
                (first_page, first_layer)
            } else {
                doc.add_page(Mm(label.width_mm), Mm(label.height_mm), "Labels")
            };
            let layer = doc.get_page(page_index).get_layer(layer_index);

            let svg_path = temp.join(format!("{index}.svg"));
            if let Err(err) = zint.render_datamatrix_svg(&data, &svg_path) {
                return Err(SheetError::Item {
                    index: index + 1,
                    code: short_code(&item.code),
                    reason: format!("zint не смог построить DataMatrix: {err}"),
                });
            }
            let svg_text = std::fs::read_to_string(&svg_path)
                .map_err(|err| SheetError::Svg(err.to_string()))?;
            let svg = Svg::parse(&svg_text).map_err(|err| SheetError::Svg(err.to_string()))?;
            let (px_w, px_h) = (svg.width.0 as f32, svg.height.0 as f32);
            let aspect = px_w / px_h;

            // На квадратной этикетке боковая раскладка не имеет смысла.
            let code_pos = effective_code_pos(label.width_mm, label.height_mm, options.code_pos);
            let side = matches!(code_pos, CodePos::Left | CodePos::Right);
            // На этикетке меньше 20 мм подписи не помещаются — только DataMatrix.
            let text = has_text(item) && label.width_mm >= 20.0 && label.height_mm >= 20.0;

            let (image_w, image_h) = if side {
                let h = avail_h.min(avail_w * 0.52) * DATAMATRIX_SCALE;
                let w = (h * aspect).min(avail_w * 0.55);
                (w, (w / aspect).min(avail_h))
            } else if text {
                let mut w = (avail_w.min(avail_h) * DATAMATRIX_SCALE).min(avail_w);
                let mut h = w / aspect;
                if h > avail_h * 0.62 {
                    h = avail_h * 0.62;
                    w = h * aspect;
                }
                (w, h)
            } else {
                let mut w = (avail_w.min(avail_h) * DATAMATRIX_SCALE).min(avail_w);
                let mut h = w / aspect;
                if h > avail_h {
                    h = avail_h;
                    w = h * aspect;
                }
                (w, h)
            };

            let (image_x, image_y_top) = match code_pos {
                CodePos::Left => (0.0, (avail_h - image_h) / 2.0),
                CodePos::Right => (label.width_mm - image_w, (avail_h - image_h) / 2.0),
                CodePos::Center | CodePos::Top if text => ((avail_w - image_w) / 2.0, 0.0),
                CodePos::Bottom if text => ((avail_w - image_w) / 2.0, avail_h - image_h),
                _ => ((avail_w - image_w) / 2.0, (avail_h - image_h) / 2.0),
            };
            let dpi = px_w / (image_w / 25.4);
            svg.add_to_layer(
                &layer,
                SvgTransform {
                    translate_x: Some(Mm(image_x).into()),
                    translate_y: Some(Mm(label.height_mm - image_y_top - image_h).into()),
                    dpi: Some(dpi),
                    ..Default::default()
                },
            );

            // Текстовая колонка: по центру/сверху/снизу — на всю ширину,
            // сбоку — рядом с кодом.
            let gap = options.gap_mm.max(1.0);
            let (text_x, text_w) = match code_pos {
                CodePos::Left => {
                    let x = image_w + gap;
                    (x, (label.width_mm - x - text_margin).max(4.0))
                }
                CodePos::Right => (
                    text_margin,
                    (label.width_mm - image_w - gap - text_margin).max(4.0),
                ),
                CodePos::Center | CodePos::Top | CodePos::Bottom => {
                    (text_margin, (label.width_mm - 2.0 * text_margin).max(4.0))
                }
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
                    for line in wrap(&item.code.replace('\u{1d}', ""), text_w) {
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
            let bottom_pos = matches!(code_pos, CodePos::Bottom) && text;
            let mut cursor = if side {
                text_margin + ((label.height_mm - 2.0 * text_margin - total_h) / 2.0).max(0.0)
            } else if bottom_pos {
                // Код снизу: текст центрируем в свободной полосе над DataMatrix.
                text_margin + ((image_y_top - text_margin - total_h) / 2.0).max(0.0)
            } else {
                image_y_top + image_h + 1.0
            };
            let bottom_limit = if bottom_pos {
                (image_y_top - 0.5).max(text_margin)
            } else {
                label.height_mm - text_margin
            };

            for ((line, bold, font_pt, line_w), line_h) in lines.into_iter().zip(heights) {
                // Базовая линия текста идёт ниже верхней кромки строки.
                let baseline = cursor + font_pt * 0.3528 * 0.8;
                if baseline > bottom_limit {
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
    fn square_label_always_centers_datamatrix() {
        assert_eq!(
            effective_code_pos(15.0, 15.0, CodePos::Left),
            CodePos::Center
        );
        assert_eq!(
            effective_code_pos(25.0, 25.0, CodePos::Right),
            CodePos::Center
        );
        assert_eq!(effective_code_pos(30.0, 20.0, CodePos::Left), CodePos::Left);
        assert_eq!(
            effective_code_pos(20.0, 30.0, CodePos::Right),
            CodePos::Right
        );
    }

    #[test]
    fn square_label_keeps_vertical_code_position() {
        assert_eq!(effective_code_pos(20.0, 20.0, CodePos::Top), CodePos::Top);
        assert_eq!(
            effective_code_pos(20.0, 20.0, CodePos::Bottom),
            CodePos::Bottom
        );
    }

    #[test]
    fn datamatrix_scale_is_85_percent() {
        assert!((DATAMATRIX_SCALE - 0.85).abs() < 1e-6);
    }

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

    #[test]
    fn bad_code_reports_label_number_and_reason() {
        let dir = std::env::temp_dir().join(format!("dctools-sheet-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        let pdf = dir.join("bad.pdf");
        let options = SheetOptions {
            label_w_mm: 15.0,
            label_h_mm: 15.0,
            show_code: false,
            ..Default::default()
        };
        let items = vec![LabelItem {
            code: "Привет".to_string(),
            ..Default::default()
        }];
        let err = generate_sheet_pdf(&Zint::new("zint.exe"), &items, &pdf, &options)
            .expect_err("код с кириллицей должен отклоняться");
        match err {
            SheetError::Item {
                index,
                code,
                reason,
            } => {
                assert_eq!(index, 1);
                assert_eq!(code, "Привет");
                assert!(reason.contains("ASCII"), "{reason}");
            }
            other => panic!("ожидалась ошибка Item, получено {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sheet_pdf_embeds_svg_as_vector_xobject() {
        let Some(zint) = Zint::find(None) else {
            eprintln!("zint.exe не найден — тест пропущен");
            return;
        };
        let dir = std::env::temp_dir().join(format!("dctools-sheet-vector-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        let pdf = dir.join("label.pdf");
        let options = SheetOptions {
            label_w_mm: 15.0,
            label_h_mm: 15.0,
            show_code: false,
            ..Default::default()
        };
        let items = vec![LabelItem {
            code: "010880334803571821ABC123/91KEY/92SIG".to_string(),
            ..Default::default()
        }];
        generate_sheet_pdf(&zint, &items, &pdf, &options).expect("PDF");
        let document = lopdf::Document::load(&pdf).expect("разбор PDF");
        let mut has_form = false;
        for object in document.objects.values() {
            let dict = match object {
                lopdf::Object::Dictionary(dict) => dict,
                lopdf::Object::Stream(stream) => &stream.dict,
                _ => continue,
            };
            let Ok(subtype) = dict.get(b"Subtype").and_then(lopdf::Object::as_name) else {
                continue;
            };
            assert_ne!(
                subtype, b"Image",
                "DataMatrix не должна быть растровым изображением"
            );
            if subtype == b"Form" {
                has_form = true;
            }
        }
        assert!(has_form, "DataMatrix должна быть векторным SVG XObject");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn show_code_prints_identification_code_only_when_enabled() {
        let Some(zint) = Zint::find(None) else {
            eprintln!("zint.exe не найден — тест пропущен");
            return;
        };
        let dir =
            std::env::temp_dir().join(format!("dctools-sheet-show-code-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        let code = "010880334803571821ABC123/91KEY/92SIG".to_string();
        let item = LabelItem {
            code: code.clone(),
            ..Default::default()
        };
        let base = SheetOptions {
            label_w_mm: 25.0,
            label_h_mm: 25.0,
            ..Default::default()
        };
        let pdf_on = dir.join("on.pdf");
        let pdf_off = dir.join("off.pdf");
        generate_sheet_pdf(
            &zint,
            std::slice::from_ref(&item),
            &pdf_on,
            &SheetOptions {
                show_code: true,
                ..base.clone()
            },
        )
        .expect("PDF с кодом");
        generate_sheet_pdf(
            &zint,
            &[item],
            &pdf_off,
            &SheetOptions {
                show_code: false,
                ..base
            },
        )
        .expect("PDF без кода");
        let on = lopdf::Document::load(&pdf_on).expect("разбор on.pdf");
        let off = lopdf::Document::load(&pdf_off).expect("разбор off.pdf");
        let text_on = document_text(&on);
        let text_off = document_text(&off);
        // Код идентификации печатается как есть; у выключенного варианта его нет.
        assert!(text_on.contains("010880334803571821ABC123"), "{text_on:?}");
        assert!(
            !text_off.contains("010880334803571821ABC123"),
            "{text_off:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bottom_code_position_generates_pdf_with_text() {
        let Some(zint) = Zint::find(None) else {
            eprintln!("zint.exe не найден — тест пропущен");
            return;
        };
        let dir = std::env::temp_dir().join(format!("dctools-sheet-bottom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        let pdf = dir.join("bottom.pdf");
        let options = SheetOptions {
            label_w_mm: 20.0,
            label_h_mm: 20.0,
            code_pos: CodePos::Bottom,
            show_code: true,
            ..Default::default()
        };
        let items = vec![LabelItem {
            code: "010880334803571821ABC123/91KEY/92SIG".to_string(),
            heading: Some("Крем для рук".to_string()),
            ..Default::default()
        }];
        generate_sheet_pdf(&zint, &items, &pdf, &options).expect("PDF с кодом снизу");
        let doc = lopdf::Document::load(&pdf).expect("разбор PDF");
        let text = document_text(&doc);
        assert!(text.contains("Крем для рук"), "{text:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Текст всех операций `Tj`/`TJ` страниц документа, раскодированный через
    /// ToUnicode-CMap встроенных шрифтов (printpdf пишет CID-коды).
    fn document_text(doc: &lopdf::Document) -> String {
        let mut cmap: std::collections::HashMap<u16, char> = std::collections::HashMap::new();
        for object in doc.objects.values() {
            let lopdf::Object::Dictionary(dict) = object else {
                continue;
            };
            let Some(lopdf::Object::Reference(to_unicode)) = dict.get(b"ToUnicode").ok() else {
                continue;
            };
            let Ok(stream) = doc
                .get_object(*to_unicode)
                .and_then(lopdf::Object::as_stream)
            else {
                continue;
            };
            let data = stream
                .decompressed_content()
                .unwrap_or_else(|_| stream.content.clone());
            let text = String::from_utf8_lossy(&data);
            let mut in_block = false;
            let mut target: Option<u16> = None;
            for token in text.split_whitespace() {
                if token == "beginbfchar" {
                    in_block = true;
                } else if token == "endbfchar" {
                    in_block = false;
                    target = None;
                } else if in_block && token.starts_with('<') {
                    let hex = token.trim_start_matches('<').trim_end_matches('>');
                    if let Ok(value) = u16::from_str_radix(hex, 16) {
                        if let Some(src) = target.take() {
                            cmap.insert(src, char::from_u32(value as u32).unwrap_or('?'));
                        } else {
                            target = Some(value);
                        }
                    }
                }
            }
        }
        let mut out = String::new();
        let mut push_object = |object: &lopdf::Object| match object {
            lopdf::Object::String(bytes, _) => {
                for pair in bytes.chunks_exact(2) {
                    let code = u16::from_be_bytes([pair[0], pair[1]]);
                    if let Some(ch) = cmap.get(&code) {
                        out.push(*ch);
                    }
                }
            }
            lopdf::Object::Array(items) => {
                for item in items {
                    if let lopdf::Object::String(bytes, _) = item {
                        for pair in bytes.chunks_exact(2) {
                            let code = u16::from_be_bytes([pair[0], pair[1]]);
                            if let Some(ch) = cmap.get(&code) {
                                out.push(*ch);
                            }
                        }
                    }
                }
            }
            _ => {}
        };
        for page_id in doc.get_pages().values() {
            let Ok(content) = doc.get_and_decode_page_content(*page_id) else {
                continue;
            };
            for operation in content.operations {
                if matches!(operation.operator.as_str(), "Tj" | "TJ") {
                    if let Some(first) = operation.operands.first() {
                        push_object(first);
                    }
                }
            }
        }
        out
    }
}
