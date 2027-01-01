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

/// 1 пункт в миллиметрах.
const PT_TO_MM: f32 = 0.3528;
/// Ширина глифа JetBrains Mono: моноширинный, advance width 600/1000 em
/// (проверено по hmtx шрифта), отсюда 0,6 em × 0,3528 мм = 0,21168 мм/пт.
/// По этой метрике считаются перенос строк и ширина при центрировании.
const GLYPH_MM_PER_PT: f32 = 0.6 * PT_TO_MM;
/// Межстрочный интервал как доля кегля.
const LINE_HEIGHT_FACTOR: f32 = 1.15;
/// Поля текста по краям этикетки, мм.
const TEXT_MARGIN_MM: f32 = 1.0;
/// Зазор между текстом и DataMatrix, мм.
const TEXT_CODE_GAP_MM: f32 = 1.0;
/// Наименьший кегль, до которого ужимаем текст, чтобы он влез: ниже на
/// термоэтикетке буквы уже не пропечатываются.
const MIN_FONT_PT: f32 = 3.0;
/// Наибольший кегль, который выбирает «авто»-подбор для одной строки.
const MAX_AUTO_FONT_PT: f32 = 12.0;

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

/// Безопасный отступ от краёв этикетки, мм: 1 мм на маленьких,
/// пропорционально до 2,5 мм на крупных. Держит код и подписи подальше
/// от края, чтобы сдвиг этикетки в принтере не срезал содержимое.
fn vertical_safe_margin(label_w_mm: f32, label_h_mm: f32) -> f32 {
    (label_w_mm.min(label_h_mm) * 0.03).clamp(1.0, 2.5)
}

/// Возвращает (y_top DataMatrix, y_top текстового блока) для вертикальной
/// раскладки. DataMatrix и текст центрируются как единый блок с безопасными
/// отступами; при `bottom` текст идёт над кодом.
fn vertical_block_positions(
    label_h_mm: f32,
    image_h_mm: f32,
    gap_mm: f32,
    text_h_mm: f32,
    safe_margin_mm: f32,
    bottom: bool,
) -> (f32, f32) {
    let content_h = image_h_mm + gap_mm + text_h_mm;
    let free = (label_h_mm - 2.0 * safe_margin_mm - content_h).max(0.0);
    let block_top = safe_margin_mm + free / 2.0;
    if bottom {
        (block_top + text_h_mm + gap_mm, block_top)
    } else {
        (block_top, block_top + image_h_mm + gap_mm)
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
    let text_margin = TEXT_MARGIN_MM;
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
            // Подписи помещаются на всех размерах, включая 15×15: раскладка
            // адаптивная — под свободную полосу подбирается кегль и перенос.
            // На 15×15 DM занимает 85%, под текст остаётся только узкая
            // полоса, поэтому подписи — только если DM не съедает этикетку.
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

            // Безопасный отступ от краёв: на маленьких этикетках 1 мм,
            // на крупных — пропорционально (до 2,5 мм). DataMatrix и подписи
            // собираются в единый блок и центрируются по вертикали, чтобы
            // этикетка не «прилипала» к верхнему краю и переживала сдвиг
            // этикетки в принтере.
            let safe_margin = vertical_safe_margin(label.width_mm, label.height_mm);
            let code_gap = TEXT_CODE_GAP_MM;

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

            // Поля, которые печатаются текстом. Размер шрифта каждого — или
            // заданный пользователем, или «авто» (подбирается под ширину и
            // свободную высоту, чтобы ничего не отрезалось).
            let fields: Vec<(String, bool, f32)> = if text {
                let mut fields = Vec::new();
                if let Some(heading) = item.heading.as_deref() {
                    fields.push((
                        heading.to_string(),
                        options.bold_heading,
                        options.font_heading,
                    ));
                }
                if let Some(price) = item.price.as_deref() {
                    fields.push((
                        format!("Цена/EAN: {price}"),
                        options.bold_price,
                        options.font_price,
                    ));
                }
                if let Some(date) = item.production_date.as_deref() {
                    fields.push((
                        format!("Дата изг.: {date}"),
                        options.bold_date,
                        options.font_date,
                    ));
                }
                if let Some(expiry) = item.expiry.as_deref() {
                    fields.push((
                        format!("Годен до: {expiry}"),
                        options.bold_expiry,
                        options.font_expiry,
                    ));
                }
                if let Some(batch) = item.batch.as_deref() {
                    fields.push((
                        format!("Партия: {batch}"),
                        options.bold_batch,
                        options.font_batch,
                    ));
                }
                if options.show_code {
                    fields.push((
                        item.code.replace('\u{1d}', ""),
                        options.bold_code,
                        options.font_pt,
                    ));
                }
                fields
            } else {
                Vec::new()
            };

            // Свободная полоса под текст: под кодом (центр/верх), над кодом
            // (низ) или вся высота (сбоку). Для вертикальных раскладок из
            // высоты сразу вычитаем безопасные поля, высоту кода и зазор —
            // подгонка шрифта и центрирование блока используют одну и ту же
            // свободную высоту.
            let bottom_pos = matches!(code_pos, CodePos::Bottom) && text;
            let vertical_text = text && !side;
            let (band_top, band_bottom) = if side {
                (text_margin, label.height_mm - text_margin)
            } else if vertical_text {
                (
                    safe_margin,
                    (label.height_mm - safe_margin - image_h - code_gap).max(safe_margin),
                )
            } else {
                (safe_margin, label.height_mm - safe_margin)
            };
            let avail_h = (band_bottom - band_top).max(0.0);

            // Адаптивность: подбираем кегли так, чтобы весь текстовый блок
            // уложился в свободную полосу (под кодом / над кодом / рядом).
            // «Авто»-поля (manual == 0) ужимаются охотнее; заданные вручную
            // кегли тоже не отрезаем — их ужимаем в последнюю очередь и лишь
            // сверх читаемого минимума. Если всё равно не влезает — убираем
            // подпись кода (она дублирует сам DataMatrix) и подбираем заново.
            let mut active_fields = fields;
            let (mut font_pt, mut wrapped, mut total_h) =
                fit_text_block(&active_fields, text_w, avail_h);
            let fits = total_h <= avail_h + 0.01;
            if options.show_code && active_fields.len() > 1 {
                // Подпись кода дублирует сам DataMatrix. Если из-за неё
                // дата/партия сильно мельчают или не влезают — убираем
                // подпись, чтобы читаемый текст остался крупнее.
                let mut without_code = active_fields.clone();
                without_code.pop();
                let (fp2, wr2, th2) = fit_text_block(&without_code, text_w, avail_h);
                let min_pt = |pts: &[f32]| pts.iter().copied().fold(f32::INFINITY, f32::min);
                let better_readability = min_pt(&fp2) > min_pt(&font_pt) + 0.5;
                if (!fits || better_readability) && th2 <= avail_h + 0.01 {
                    active_fields = without_code;
                    font_pt = fp2;
                    wrapped = wr2;
                    total_h = th2;
                }
            }

            // Положение блока по вертикали: сбоку код стоит по центру высоты,
            // а при вертикальной раскладке DataMatrix и подписи центрируются
            // вместе с безопасными отступами. Если текст не влезает даже на
            // минимальном кегле — прижимаем блок к верхнему безопасному краю.
            let (image_y_top, mut cursor, bottom_limit) = if side {
                (
                    (avail_h - image_h) / 2.0,
                    band_top + ((avail_h - total_h) / 2.0).max(0.0),
                    band_bottom,
                )
            } else if vertical_text {
                let (code_y, text_y) = vertical_block_positions(
                    label.height_mm,
                    image_h,
                    code_gap,
                    total_h,
                    safe_margin,
                    bottom_pos,
                );
                let limit = if bottom_pos {
                    text_y + total_h
                } else {
                    label.height_mm - safe_margin
                };
                (code_y, text_y, limit)
            } else {
                ((avail_h - image_h) / 2.0, 0.0, 0.0)
            };

            let image_x = match code_pos {
                CodePos::Left => 0.0,
                CodePos::Right => label.width_mm - image_w,
                _ => (avail_w - image_w) / 2.0,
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

            let mut lines: Vec<(String, bool, f32, f32, f32)> = Vec::new();
            for (i, (_, bold, _)) in active_fields.iter().enumerate() {
                for line in &wrapped[i] {
                    let line_w = line.chars().count() as f32 * font_pt[i] * GLYPH_MM_PER_PT;
                    let line_h = font_pt[i] * PT_TO_MM * LINE_HEIGHT_FACTOR;
                    lines.push((line.clone(), *bold, font_pt[i], line_w, line_h));
                }
            }

            for (line, bold, font_pt, line_w, line_h) in lines {
                // Базовая линия текста идёт ниже верхней кромки строки.
                let baseline = cursor + font_pt * PT_TO_MM * 0.8;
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

/// Подбирает кегли и перенос строк полей под ширину `text_w` и свободную
/// высоту `avail_h`.
///
/// Возвращает (кегли по полям, перенесённые строки по полям, суммарная
/// высота блока). «Авто»-поля (`manual <= 0`) ужимаются первыми, ручные —
/// в последнюю очередь; ниже `MIN_FONT_PT` не опускаемся.
fn fit_text_block(
    fields: &[(String, bool, f32)],
    text_w: f32,
    avail_h: f32,
) -> (Vec<f32>, Vec<Vec<String>>, f32) {
    let mut font_pt: Vec<f32> = fields
        .iter()
        .map(|&(_, _, pt)| {
            if pt <= 0.0 {
                MAX_AUTO_FONT_PT
            } else {
                pt.clamp(MIN_FONT_PT, 24.0)
            }
        })
        .collect();
    let auto: Vec<bool> = fields.iter().map(|&(_, _, pt)| pt <= 0.0).collect();
    let mut wrapped: Vec<Vec<String>> = vec![Vec::new(); fields.len()];
    let mut total_h = 0.0_f32;
    for _ in 0..240 {
        total_h = 0.0;
        for (i, (text_line, _, _)) in fields.iter().enumerate() {
            let pt = font_pt[i].clamp(MIN_FONT_PT, 24.0);
            font_pt[i] = pt;
            // Перенос — по реальной ширине строки этим кеглем, чтобы символы
            // не вылезали за край и влезало больше текста.
            let chunks = wrap_at(text_line, text_w, pt);
            let line_h = pt * PT_TO_MM * LINE_HEIGHT_FACTOR;
            total_h += chunks.len() as f32 * line_h;
            wrapped[i] = chunks;
        }
        if total_h <= avail_h {
            break;
        }
        // Ужимаем сначала крупнейший «авто»-кегль; если авто-поля уже на
        // минимуме — ручные, но не ниже читаемого минимума.
        let max_of = |want_auto: bool| {
            (0..fields.len())
                .filter(|&i| auto[i] == want_auto && font_pt[i] > MIN_FONT_PT + 1e-3)
                .map(|i| font_pt[i])
                .fold(0.0_f32, f32::max)
        };
        let (want_auto, max_pt) = {
            let a = max_of(true);
            if a > 0.0 {
                (true, a)
            } else {
                (false, max_of(false))
            }
        };
        if max_pt <= 0.0 {
            break;
        }
        let next = (max_pt - 0.25).max(MIN_FONT_PT);
        for i in 0..fields.len() {
            if auto[i] == want_auto && font_pt[i] == max_pt {
                font_pt[i] = next;
            }
        }
    }
    (font_pt, wrapped, total_h)
}

/// Высота шрифта «авто»: подбирается под ширину этикетки и длину строки.
///
/// Ширина глифа JetBrains Mono — 0,6 em (0,21168 мм/пт), 1 пт ≈ 0,3528 мм.
/// Строка ужимается, чтобы дата влезала, а длинный код не вылезал за край.
#[must_use]
pub fn auto_font_pt(width_mm: f32, text_len: usize) -> f32 {
    let available = (width_mm - 2.0).max(3.0);
    let len = text_len.max(1) as f32;
    (available / (len * GLYPH_MM_PER_PT)).clamp(MIN_FONT_PT, MAX_AUTO_FONT_PT)
}

/// Перенос текста по реальной ширине глифов заданного кегля.
///
/// Старается рвать по словам (пробелам): подпись и значение вроде
/// «Дата изг.:» / «08.05.2026» остаются целыми. Слишком длинное слово
/// (например идентификационный код без пробелов) режется по символам.
fn wrap_at(text: &str, width_mm: f32, font_pt: f32) -> Vec<String> {
    let max_chars = ((width_mm / (font_pt * GLYPH_MM_PER_PT)).floor() as usize).max(1);
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let word_chars: Vec<char> = word.chars().collect();
        if word_chars.is_empty() {
            continue;
        }
        let current_len = current.chars().count();
        if current_len > 0 {
            if current_len + 1 + word_chars.len() <= max_chars {
                current.push(' ');
                current.extend(word_chars.iter());
                continue;
            }
            lines.push(std::mem::take(&mut current));
        }
        if word_chars.len() <= max_chars {
            current.extend(word_chars.iter());
        } else {
            let mut start = 0usize;
            while word_chars.len() - start > max_chars {
                lines.push(word_chars[start..start + max_chars].iter().collect());
                start += max_chars;
            }
            current.extend(word_chars[start..].iter());
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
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
    fn vertical_block_is_centered_with_safe_margins() {
        let safe = vertical_safe_margin(25.0, 25.0);
        assert!((safe - 1.0).abs() < 1e-6);
        let (code_y, text_y) = vertical_block_positions(25.0, 15.5, 1.0, 4.0, safe, false);
        let bottom = 25.0 - (text_y + 4.0);
        assert!(
            (code_y - bottom).abs() < 1e-5,
            "код {code_y}, снизу {bottom}"
        );
        assert!(code_y >= safe - 1e-6);
        assert!((text_y - (code_y + 15.5 + 1.0)).abs() < 1e-6);
    }

    #[test]
    fn vertical_block_swaps_for_bottom_code_position() {
        let (code_y, text_y) = vertical_block_positions(25.0, 15.5, 1.0, 4.0, 1.0, true);
        assert!((code_y - (text_y + 4.0 + 1.0)).abs() < 1e-6);
        assert!(code_y + 15.5 <= 25.0 - 1.0 + 1e-5);
        assert!(text_y >= 1.0 - 1e-6);
    }

    #[test]
    fn vertical_block_clamps_to_safe_margin_when_text_is_tall() {
        let (code_y, _) = vertical_block_positions(25.0, 15.5, 1.0, 20.0, 1.0, false);
        assert!((code_y - 1.0).abs() < 1e-6);
        assert!((vertical_safe_margin(58.0, 60.0) - 1.74).abs() < 0.01);
        assert!((vertical_safe_margin(90.0, 60.0) - 1.8).abs() < 0.01);
        assert!((vertical_safe_margin(200.0, 60.0) - 1.8).abs() < 0.01);
    }

    #[test]
    fn wrap_splits_long_text() {
        let lines = wrap_at(&"a".repeat(100), 58.0, 7.0);
        assert!(lines.len() > 1);
        assert_eq!(lines.concat().len(), 100);
    }

    #[test]
    fn wrap_keeps_cyrillic_intact() {
        let text = "Наименование товара длинное";
        let lines = wrap_at(text, 30.0, 7.0);
        assert_eq!(lines.join(" "), text);
    }

    #[test]
    fn wrap_prefers_word_boundary() {
        // «Дата изг.: 08.05.2026» на 18 мм при 7 пт: подпись и значение
        // переносятся целыми словами, а не разрезаются посередине.
        let lines = wrap_at("Дата изг.: 08.05.2026", 18.0, 7.0);
        assert_eq!(lines, vec!["Дата изг.:", "08.05.2026"]);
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

    #[test]
    fn square_sizes_fit_all_text_without_truncation() {
        let Some(zint) = Zint::find(None) else {
            eprintln!("zint.exe не найден — тест пропущен");
            return;
        };
        let dir = std::env::temp_dir().join(format!("dctools-sheet-square-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        // 15×15 по правилу «меньше 20 мм — только DataMatrix», поэтому
        // проверяем квадраты, на которых печатаются подписи.
        for side in [20.0_f32, 25.0] {
            let pdf = dir.join(format!("label-{side}.pdf"));
            let options = SheetOptions {
                label_w_mm: side,
                label_h_mm: side,
                show_code: true,
                ..Default::default()
            };
            let items = vec![LabelItem {
                code: "010880334803571821ABC123/91KEY/92SIG".to_string(),
                production_date: Some("08.05.2026".to_string()),
                expiry: Some("08.05.2027".to_string()),
                batch: Some("LOT-2026-01".to_string()),
                ..Default::default()
            }];
            generate_sheet_pdf(&zint, &items, &pdf, &options)
                .unwrap_or_else(|err| panic!("PDF {side}×{side}: {err}"));
            let doc = lopdf::Document::load(&pdf).expect("разбор PDF");
            let text = document_text(&doc);
            for expected in [
                "Дата изг.: 08.05.2026",
                "Годен до: 08.05.2027",
                "Партия: LOT-2026-01",
            ] {
                assert!(
                    text.contains(expected),
                    "{side}×{side}: текст «{expected}» пропал/обрезан: {text:?}"
                );
            }
        }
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
