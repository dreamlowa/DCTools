//! PDF по одной этикетке на страницу.
//!
//! Страница равна размеру этикетки (например 15×15 мм): никакого пустого A4.
//! DataMatrix занимает этикетку целиком, тихая зона в один модуль встроена
//! в векторный SVG; подписи рисуются под кодом только если помещаются.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use dctools_core::{code_identification, zint_data_for_label, zint_data_problem};
use printpdf::*;
use thiserror::Error;

use crate::grid::{LabelSize, dm_scale_for};
use crate::uniform::uniform_label_layout;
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
    pub gtin: Option<String>,
    pub production_date: Option<String>,
    pub expiry: Option<String>,
    /// Готовая строка срока годности, например «Срок годности: 2 года».
    pub shelf_life: Option<String>,
    pub batch: Option<String>,
}

/// Расположение DataMatrix на этикетке.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodePos {
    Center,
    Left,
    Right,
}

/// Итоговое расположение DataMatrix: на квадратной этикетке боковая раскладка
/// не имеет смысла (текст рядом с кодом не помещается) — только по центру.
fn effective_code_pos(label_w_mm: f32, label_h_mm: f32, requested: CodePos) -> CodePos {
    if (label_w_mm - label_h_mm).abs() < 0.01 {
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
    /// Печать только текста, без DataMatrix.
    pub without_dm: bool,
    /// Показывать строку GTIN (если она задана в `LabelItem::gtin`).
    pub show_gtin: bool,
    /// Адаптивная «единая» вёрстка: один шрифт, толщина и кегль для всех строк.
    pub uniform_layout: bool,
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
            without_dm: false,
            show_gtin: false,
            uniform_layout: false,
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

/// Одна строка текста для компактной раскладки маленькой квадратной этикетки.
#[derive(Debug, Clone, Copy)]
pub struct SmallLineSpec {
    pub chars: usize,
    /// Желаемый кегль; 0 или меньше — авто.
    pub requested_pt: f32,
}

impl SmallLineSpec {
    #[must_use]
    pub fn for_text(text: &str, requested_pt: f32) -> Self {
        Self {
            chars: text.chars().count(),
            requested_pt,
        }
    }
}

/// Размещение строки на маленькой квадратной этикетке, мм от левого верхнего угла.
///
/// Для верхней/нижней строки `width_mm` — ширина текста, `height_mm` — высота
/// строки; для правой вертикальной строки наоборот: `width_mm` — толщина
/// (высота строки), `height_mm` — длина текста по вертикали.
#[derive(Debug, Clone, Copy)]
pub struct SmallTextPlacement {
    pub font_pt: f32,
    pub x_mm: f32,
    pub y_mm: f32,
    pub width_mm: f32,
    pub height_mm: f32,
}

/// Адаптивная раскладка для этикеток 15×15 и 20×20: DataMatrix занимает
/// максимум свободного места, партия — сверху, даты — справа вертикально.
#[derive(Debug, Clone, Default)]
pub struct SmallSquareLayout {
    pub dm_x_mm: f32,
    pub dm_y_mm: f32,
    pub dm_size_mm: f32,
    pub top: Vec<SmallTextPlacement>,
    pub right: Vec<SmallTextPlacement>,
    pub bottom: Vec<SmallTextPlacement>,
}

/// Применяется ли уплотнённая раскладка «DataMatrix + поля» к размеру.
#[must_use]
pub fn is_small_square_label(width_mm: f32, height_mm: f32) -> bool {
    (width_mm - height_mm).abs() < 0.01 && (14.99..=20.01).contains(&width_mm)
}

/// Рассчитывает адаптивную раскладку для маленькой квадратной этикетки.
///
/// Размеры шрифтов и DataMatrix подбираются от меньшей стороны: поля 3%,
/// зазор 2%, максимальный кегль 0.24 от стороны. Возвращает `None`, если
/// размер не относится к 15×15/20×20 или все списки строк пусты.
#[must_use]
pub fn small_square_layout(
    width_mm: f32,
    height_mm: f32,
    top: &[SmallLineSpec],
    right: &[SmallLineSpec],
    bottom: &[SmallLineSpec],
) -> Option<SmallSquareLayout> {
    if !is_small_square_label(width_mm, height_mm) {
        return None;
    }
    if top.is_empty() && right.is_empty() && bottom.is_empty() {
        return None;
    }
    let s = width_mm.min(height_mm);
    let margin = s * 0.03;
    let gap = s * 0.02;
    let line_gap = s * 0.01;
    let max_pt = s * 0.24;
    let min_pt = 1.5;
    // Чуть больше 0.5em: в Arial цифры/заглавные шире, и PDF не должен
    // вылезать за границы, рассчитанные для превью.
    let char_w = 0.195;
    let line_h_factor = 0.3528 * 1.15;

    let size_line = |spec: &SmallLineSpec, available_mm: f32| -> (f32, f32, f32) {
        let requested = if spec.requested_pt <= 0.0 {
            max_pt
        } else {
            spec.requested_pt.min(max_pt)
        };
        let len = spec.chars.max(1) as f32;
        let fit = available_mm / (len * char_w);
        let pt = requested.min(fit).max(min_pt);
        (pt, len * pt * char_w, pt * line_h_factor)
    };

    let avail_top_width = (s - 2.0 * margin).max(1.0);
    let top_sized: Vec<(f32, f32, f32)> = top
        .iter()
        .map(|spec| size_line(spec, avail_top_width))
        .collect();
    let bottom_sized: Vec<(f32, f32, f32)> = bottom
        .iter()
        .map(|spec| size_line(spec, avail_top_width))
        .collect();

    let stack_h = |items: &[(f32, f32, f32)]| -> f32 {
        if items.is_empty() {
            0.0
        } else {
            items.iter().map(|(_, _, h)| *h).sum::<f32>() + line_gap * (items.len() - 1) as f32
        }
    };
    let top_h = stack_h(&top_sized);
    let bottom_h = stack_h(&bottom_sized);
    let top_gap = if top_sized.is_empty() { 0.0 } else { gap };
    let bottom_gap = if bottom_sized.is_empty() { 0.0 } else { gap };

    // Правая вертикальная колонка должна влезать в свободную высоту между
    // верхней и нижней строками, иначе она наедет на нижний код в PDF.
    let free_h = (s - 2.0 * margin - top_h - top_gap - bottom_h - bottom_gap).max(0.0);
    let avail_right_len = free_h.max(1.0);
    let right_sized: Vec<(f32, f32, f32)> = right
        .iter()
        .map(|spec| size_line(spec, avail_right_len))
        .collect();
    let right_w = stack_h(&right_sized);
    let right_gap = if right_sized.is_empty() { 0.0 } else { gap };
    let free_w = (s - 2.0 * margin - right_w - right_gap).max(0.0);
    let dm_size = free_w.min(free_h).max(0.0);
    let free_top = margin + top_h + top_gap;
    let dm_x = margin + (free_w - dm_size) / 2.0;
    let dm_y = free_top + (free_h - dm_size) / 2.0;
    let center_x = dm_x + dm_size / 2.0;
    let center_y = dm_y + dm_size / 2.0;

    let mut top_placements = Vec::with_capacity(top_sized.len());
    let mut y = margin;
    for (pt, text_w, line_h) in top_sized {
        let w = text_w.min(avail_top_width);
        let x = (center_x - w / 2.0).clamp(margin, (s - margin - w).max(margin));
        top_placements.push(SmallTextPlacement {
            font_pt: pt,
            x_mm: x,
            y_mm: y,
            width_mm: w,
            height_mm: line_h,
        });
        y += line_h + line_gap;
    }

    let mut bottom_placements = Vec::with_capacity(bottom_sized.len());
    let mut y = s - margin - bottom_h;
    for (pt, text_w, line_h) in bottom_sized {
        let w = text_w.min(avail_top_width);
        let x = (center_x - w / 2.0).clamp(margin, (s - margin - w).max(margin));
        bottom_placements.push(SmallTextPlacement {
            font_pt: pt,
            x_mm: x,
            y_mm: y,
            width_mm: w,
            height_mm: line_h,
        });
        y += line_h + line_gap;
    }

    let mut right_placements = Vec::with_capacity(right_sized.len());
    let mut x = dm_x + dm_size + right_gap;
    for (pt, text_w, line_h) in right_sized {
        let h = text_w.min(avail_right_len);
        right_placements.push(SmallTextPlacement {
            font_pt: pt,
            x_mm: x,
            y_mm: center_y - h / 2.0,
            width_mm: line_h,
            height_mm: h,
        });
        x += line_h + line_gap;
    }

    Some(SmallSquareLayout {
        dm_x_mm: dm_x,
        dm_y_mm: dm_y,
        dm_size_mm: dm_size,
        top: top_placements,
        right: right_placements,
        bottom: bottom_placements,
    })
}

struct SmallTextRow {
    text: String,
    bold: bool,
    requested_pt: f32,
}

fn small_lines_for_item(
    item: &LabelItem,
    options: &SheetOptions,
) -> (Vec<SmallTextRow>, Vec<SmallTextRow>, Vec<SmallTextRow>) {
    let mut top = Vec::new();
    if let Some(heading) = &item.heading {
        top.push(SmallTextRow {
            text: heading.clone(),
            bold: options.bold_heading,
            requested_pt: options.font_heading,
        });
    }
    if let Some(price) = &item.price {
        top.push(SmallTextRow {
            text: format!("Цена/EAN: {price}"),
            bold: options.bold_price,
            requested_pt: options.font_price,
        });
    }
    if let Some(batch) = &item.batch {
        top.push(SmallTextRow {
            text: format!("Партия: {batch}"),
            bold: options.bold_batch,
            requested_pt: options.font_batch,
        });
    }

    let mut right = Vec::new();
    if let Some(date) = &item.production_date {
        right.push(SmallTextRow {
            text: format!("Дата изг.: {date}"),
            bold: options.bold_date,
            requested_pt: options.font_date,
        });
    }
    if let Some(expiry) = &item.expiry {
        right.push(SmallTextRow {
            text: format!("Годен до: {expiry}"),
            bold: options.bold_expiry,
            requested_pt: options.font_expiry,
        });
    }

    let mut bottom = Vec::new();
    if options.show_code {
        let identification = code_identification(&item.code).replace('\u{1d}', "");
        if !identification.trim().is_empty() {
            bottom.push(SmallTextRow {
                text: identification,
                bold: options.bold_code,
                requested_pt: options.font_pt,
            });
        }
    }
    (top, right, bottom)
}

/// Строки адаптивной «единой» вёрстки после наименования.
fn uniform_fixed_lines(item: &LabelItem, options: &SheetOptions) -> Vec<String> {
    let mut fixed = Vec::new();
    if let Some(price) = &item.price {
        fixed.push(format!("Цена/EAN: {price}"));
    }
    if let Some(date) = &item.production_date {
        fixed.push(format!("Дата изг.: {date}"));
    }
    if let Some(shelf) = &item.shelf_life {
        fixed.push(shelf.clone());
    }
    if let Some(expiry) = &item.expiry {
        fixed.push(format!("Годен до: {expiry}"));
    }
    if options.show_gtin
        && let Some(gtin) = &item.gtin
        && !gtin.trim().is_empty()
    {
        fixed.push(format!("GTIN {}", gtin.trim()));
    }
    if let Some(batch) = &item.batch {
        fixed.push(format!("Партия: {batch}"));
    }
    if options.show_code && !options.without_dm && !item.code.trim().is_empty() {
        let identification = code_identification(&item.code).replace('\u{1d}', "");
        if !identification.trim().is_empty() {
            fixed.push(identification);
        }
    }
    fixed
}

fn draw_rotated_text(
    layer: &PdfLayerReference,
    text: &str,
    font_size: f32,
    x_mm: f32,
    y_mm: f32,
    font: &IndirectFontRef,
) {
    layer.begin_text_section();
    layer.set_font(font, font_size);
    layer.set_text_matrix(TextMatrix::TranslateRotate(
        Pt::from(Mm(x_mm)),
        Pt::from(Mm(y_mm)),
        90.0,
    ));
    layer.write_text(text.to_string(), font);
    layer.end_text_section();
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
            || item.gtin.is_some()
            || item.production_date.is_some()
            || item.expiry.is_some()
            || item.shelf_life.is_some()
            || item.batch.is_some()
            || options.show_code
    };

    let result = (|| {
        for (index, item) in items.iter().enumerate() {
            if options.uniform_layout {
                let (page_index, layer_index) = if index == 0 {
                    (first_page, first_layer)
                } else {
                    doc.add_page(Mm(label.width_mm), Mm(label.height_mm), "Labels")
                };
                let layer = doc.get_page(page_index).get_layer(layer_index);
                let fixed = uniform_fixed_lines(item, options);
                let name = item.heading.clone().unwrap_or_default();
                let layout = uniform_label_layout(
                    label.width_mm,
                    label.height_mm,
                    options.without_dm,
                    &name,
                    &fixed,
                );
                if !options.without_dm {
                    let data = zint_data_for_label(&item.code, label.width_mm, label.height_mm);
                    if let Some(problem) = zint_data_problem(&data) {
                        return Err(SheetError::Item {
                            index: index + 1,
                            code: short_code(&item.code),
                            reason: format!(
                                "не удалось подготовить данные GS1 для zint: {problem}"
                            ),
                        });
                    }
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
                    let svg =
                        Svg::parse(&svg_text).map_err(|err| SheetError::Svg(err.to_string()))?;
                    let px_w = svg.width.0 as f32;
                    let dm_size = layout.dm_size_mm.max(0.1);
                    let dpi = px_w / (dm_size / 25.4);
                    svg.add_to_layer(
                        &layer,
                        SvgTransform {
                            translate_x: Some(Mm(layout.dm_x_mm).into()),
                            translate_y: Some(
                                Mm(label.height_mm - layout.dm_y_mm - layout.dm_size_mm).into(),
                            ),
                            dpi: Some(dpi),
                            ..Default::default()
                        },
                    );
                }
                let font_mm = layout.font_pt * 0.3528;
                for line in &layout.lines {
                    let baseline_top = line.y_mm + font_mm * 0.8;
                    layer.begin_text_section();
                    layer.set_font(&font, layout.font_pt);
                    layer.set_character_spacing(line.letter_spacing_em * layout.font_pt);
                    layer.set_text_cursor(Mm(line.x_mm), Mm(label.height_mm - baseline_top));
                    layer.write_text(line.text.clone(), &font);
                    layer.end_text_section();
                }
                layer.begin_text_section();
                layer.set_character_spacing(0.0);
                layer.end_text_section();
                continue;
            }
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
            // Подписи разрешены уже с 15×15: для маленьких квадратов ниже
            // используется отдельная адаптивная раскладка.
            let text = has_text(item) && label.width_mm >= 15.0 && label.height_mm >= 15.0;
            let small_data = if text && is_small_square_label(label.width_mm, label.height_mm) {
                let (top, right, bottom) = small_lines_for_item(item, options);
                if top.is_empty() && right.is_empty() && bottom.is_empty() {
                    None
                } else {
                    let top_specs: Vec<SmallLineSpec> = top
                        .iter()
                        .map(|line| SmallLineSpec::for_text(&line.text, line.requested_pt))
                        .collect();
                    let right_specs: Vec<SmallLineSpec> = right
                        .iter()
                        .map(|line| SmallLineSpec::for_text(&line.text, line.requested_pt))
                        .collect();
                    let bottom_specs: Vec<SmallLineSpec> = bottom
                        .iter()
                        .map(|line| SmallLineSpec::for_text(&line.text, line.requested_pt))
                        .collect();
                    small_square_layout(
                        label.width_mm,
                        label.height_mm,
                        &top_specs,
                        &right_specs,
                        &bottom_specs,
                    )
                    .map(|layout| (layout, top, right, bottom))
                }
            } else {
                None
            };

            let (image_w, image_h, image_x, image_y_top) =
                if let Some((layout, _, _, _)) = &small_data {
                    (
                        layout.dm_size_mm,
                        layout.dm_size_mm,
                        layout.dm_x_mm,
                        layout.dm_y_mm,
                    )
                } else {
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
                        CodePos::Center if text => ((avail_w - image_w) / 2.0, 0.0),
                        CodePos::Center => ((avail_w - image_w) / 2.0, (avail_h - image_h) / 2.0),
                    };
                    (image_w, image_h, image_x, image_y_top)
                };
            let dpi = px_w / (image_w.max(0.1) / 25.4);
            svg.add_to_layer(
                &layer,
                SvgTransform {
                    translate_x: Some(Mm(image_x).into()),
                    translate_y: Some(Mm(label.height_mm - image_y_top - image_h).into()),
                    dpi: Some(dpi),
                    ..Default::default()
                },
            );

            if let Some((layout, top, right, bottom)) = &small_data {
                for (line, place) in top.iter().zip(&layout.top) {
                    let baseline_top = place.y_mm + place.font_pt * 0.3528 * 0.8;
                    let font = if line.bold { &font_bold } else { &font };
                    layer.use_text(
                        line.text.clone(),
                        place.font_pt,
                        Mm(place.x_mm),
                        Mm(label.height_mm - baseline_top),
                        font,
                    );
                }
                for (line, place) in right.iter().zip(&layout.right) {
                    let font = if line.bold { &font_bold } else { &font };
                    let font_size_mm = place.font_pt * 0.3528;
                    let baseline_x = place.x_mm + place.width_mm - font_size_mm * 0.2;
                    let baseline_y = label.height_mm - (place.y_mm + place.height_mm);
                    draw_rotated_text(
                        &layer,
                        &line.text,
                        place.font_pt,
                        baseline_x,
                        baseline_y,
                        font,
                    );
                }
                for (line, place) in bottom.iter().zip(&layout.bottom) {
                    let baseline_top = place.y_mm + place.font_pt * 0.3528 * 0.8;
                    let font = if line.bold { &font_bold } else { &font };
                    layer.use_text(
                        line.text.clone(),
                        place.font_pt,
                        Mm(place.x_mm),
                        Mm(label.height_mm - baseline_top),
                        font,
                    );
                }
                continue;
            }

            // Текстовая колонка: по центру — под кодом, сбоку — рядом с ним.
            let gap = options.gap_mm.max(1.0);
            let (text_x, text_w) = match code_pos {
                CodePos::Center => (text_margin, (label.width_mm - 2.0 * text_margin).max(4.0)),
                CodePos::Left => {
                    let x = image_w + gap;
                    (x, (label.width_mm - x - text_margin).max(4.0))
                }
                CodePos::Right => (
                    text_margin,
                    (label.width_mm - image_w - gap - text_margin).max(4.0),
                ),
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
            let mut cursor = if side {
                text_margin + ((label.height_mm - 2.0 * text_margin - total_h) / 2.0).max(0.0)
            } else {
                image_y_top + image_h + 1.0
            };

            for ((line, bold, font_pt, line_w), line_h) in lines.into_iter().zip(heights) {
                // Базовая линия текста идёт ниже верхней кромки строки.
                let baseline = cursor + font_pt * 0.3528 * 0.8;
                if baseline > label.height_mm - text_margin {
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
    fn datamatrix_scale_is_85_percent() {
        assert!((DATAMATRIX_SCALE - 0.85).abs() < 1e-6);
    }

    #[test]
    fn small_square_layout_prioritizes_datamatrix_and_centers_texts() {
        let batch = SmallLineSpec::for_text("Партия: 125", 0.0);
        let date = SmallLineSpec::for_text("Дата изг.: 17.04.2026", 0.0);
        let layout15 = small_square_layout(15.0, 15.0, &[batch], &[date], &[]).expect("15×15");
        let layout20 = small_square_layout(20.0, 20.0, &[batch], &[date], &[]).expect("20×20");

        assert!(layout15.dm_size_mm > 12.0 && layout15.dm_size_mm < 15.0);
        assert!(layout20.dm_size_mm > layout15.dm_size_mm);
        assert!(layout15.dm_size_mm > 12.0);
        assert!(layout20.dm_size_mm > 16.0);

        let cx = layout15.dm_x_mm + layout15.dm_size_mm / 2.0;
        let cy = layout15.dm_y_mm + layout15.dm_size_mm / 2.0;
        let top = layout15.top[0];
        assert!((top.x_mm + top.width_mm / 2.0 - cx).abs() < 0.05);
        assert!(
            top.y_mm > 0.2,
            "партия должна иметь отступ от верхнего края"
        );
        assert!(
            layout15.dm_y_mm > top.y_mm + top.height_mm,
            "DataMatrix должен быть ниже партии"
        );

        let right = layout15.right[0];
        assert!(
            right.x_mm > layout15.dm_x_mm + layout15.dm_size_mm,
            "дата должна быть справа от DataMatrix"
        );
        assert!((right.y_mm + right.height_mm / 2.0 - cy).abs() < 0.05);
        assert!(
            layout15.right[0].height_mm <= 15.0 && layout15.right[0].width_mm < 2.0,
            "вертикальная дата должна влезать по высоте"
        );
        assert!(small_square_layout(25.0, 25.0, &[batch], &[date], &[]).is_none());
    }

    #[test]
    fn small_square_right_column_stays_between_top_and_bottom_code() {
        let batch = SmallLineSpec::for_text("Партия: 125", 0.0);
        let date = SmallLineSpec::for_text("Дата изг.: 17.04.2026", 0.0);
        let code = SmallLineSpec::for_text("010880334803571821ABC123", 0.0);
        let layout = small_square_layout(15.0, 15.0, &[batch], &[date], &[code])
            .expect("15×15 с нижним кодом");
        let top = layout.top[0];
        let right = layout.right[0];
        let bottom = layout.bottom[0];
        assert!(
            right.y_mm >= top.y_mm + top.height_mm,
            "дата не должна заходить на партию"
        );
        assert!(
            right.y_mm + right.height_mm <= bottom.y_mm,
            "дата не должна накладываться на нижний код"
        );
        assert!(bottom.x_mm >= 0.0 && bottom.x_mm + bottom.width_mm <= 15.0);
        assert!(layout.dm_size_mm > 9.0);
    }

    #[test]
    fn small_label_pdf_generates_with_batch_and_short_date() {
        let Some(zint) = Zint::find(None) else {
            eprintln!("zint.exe не найден — тест пропущен");
            return;
        };
        let dir = std::env::temp_dir().join(format!("dctools-small-label-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        let pdf = dir.join("small.pdf");
        let options = SheetOptions {
            label_w_mm: 15.0,
            label_h_mm: 15.0,
            show_code: false,
            ..Default::default()
        };
        let items = vec![LabelItem {
            code: "010880334803571821ABC123/91KEY/92SIG".to_string(),
            production_date: Some("17.04.2026".to_string()),
            batch: Some("125".to_string()),
            ..Default::default()
        }];
        generate_sheet_pdf(&zint, &items, &pdf, &options).expect("PDF 15×15");
        assert!(std::fs::metadata(&pdf).is_ok_and(|m| m.len() > 500));
        let _ = std::fs::remove_dir_all(&dir);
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
    fn uniform_label_without_dm_builds_pdf_without_zint() {
        let dir = std::env::temp_dir().join(format!("dctools-uniform-nodm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        let pdf = dir.join("uniform.pdf");
        let options = SheetOptions {
            label_w_mm: 30.0,
            label_h_mm: 20.0,
            show_code: false,
            without_dm: true,
            show_gtin: true,
            uniform_layout: true,
            ..Default::default()
        };
        let items = vec![LabelItem {
            code: "010880334803571821ABC123/91KEY/92SIG".to_string(),
            heading: Some("Крем для рук увлажняющий с маслом шиповника 50 мл".to_string()),
            production_date: Some("05.2026".to_string()),
            shelf_life: Some("Срок годности: 2 года".to_string()),
            gtin: Some("08803348035718".to_string()),
            ..Default::default()
        }];
        generate_sheet_pdf(&Zint::new("missing-zint.exe"), &items, &pdf, &options)
            .expect("PDF без DataMatrix");
        let doc = lopdf::Document::load(&pdf).expect("разбор PDF");
        let text = document_text(&doc);
        assert!(text.contains("Дата изг.: 05.2026"), "{text:?}");
        assert!(text.contains("Срок годности: 2 года"), "{text:?}");
        assert!(text.contains("GTIN 08803348035718"), "{text:?}");
        assert!(text.contains("50 мл"), "{text:?}");
        let mut has_form = false;
        for object in doc.objects.values() {
            let dict = match object {
                lopdf::Object::Dictionary(dict) => dict,
                lopdf::Object::Stream(stream) => &stream.dict,
                _ => continue,
            };
            if let Ok(subtype) = dict.get(b"Subtype").and_then(lopdf::Object::as_name)
                && subtype == b"Form"
            {
                has_form = true;
            }
        }
        assert!(!has_form, "без ДМ не должно быть SVG-XObject");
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
