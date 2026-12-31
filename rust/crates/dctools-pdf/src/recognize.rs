//! Распознавание кодов DataMatrix на страницах PDF.
//!
//! Страница рендерится через pdfium в оттенки серого и декодируется `rxing`
//! (порт zxing). Зеркалит поведение Python-версии: один код на страницу,
//! дубликаты внутри страницы отбрасываются.

use std::path::Path;
use std::sync::OnceLock;

use image::{DynamicImage, Rgb, RgbImage, imageops};
use pdfium_render::prelude::*;
use rxing::BarcodeFormat;
use thiserror::Error;

pub use pdfium_render::prelude::Pdfium;

/// Максимальная сторона растра страницы: защищает от гигантских страниц и OOM.
const MAX_RENDER_SIDE: i32 = 4096;

#[derive(Debug, Error)]
pub enum PdfCodesError {
    #[error("не удалось открыть pdfium: {0}")]
    Pdfium(String),
    #[error("не удалось прочитать PDF: {0}")]
    Pdf(String),
    #[error("не удалось отрисовать страницу {0}")]
    Render(usize),
    #[error("операция отменена")]
    Canceled,
}

/// Найденные на странице коды.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageCodes {
    pub page: usize,
    pub codes: Vec<String>,
}

/// Единый на процесс pdfium: крейт запрещает повторную инициализацию.
static PDFIUM: OnceLock<Result<Pdfium, String>> = OnceLock::new();

/// Подключает pdfium из явного пути (обычно `pdfium.dll` рядом с exe).
///
/// Биндинг создаётся один раз и затем переиспользуется: повторный
/// `Pdfium::bind_to_library` вернул бы `PdfiumLibraryBindingsAlreadyInitialized`.
pub fn bind_pdfium(library: &Path) -> Result<&'static Pdfium, PdfCodesError> {
    PDFIUM
        .get_or_init(|| {
            Pdfium::bind_to_library(library)
                .map(Pdfium::new)
                .map_err(|err| err.to_string())
        })
        .as_ref()
        .map_err(|err| PdfCodesError::Pdfium(err.clone()))
}

/// Ширина растра страницы для заданного DPI, ограниченная разумным максимумом.
fn target_render_width(width_pt: f32, dpi: u32) -> i32 {
    let dpi = u16::try_from(dpi).unwrap_or(300);
    let width = ((width_pt.max(1.0) / 72.0) * f32::from(dpi))
        .round()
        .max(1.0) as i32;
    width.min(MAX_RENDER_SIDE)
}

/// Добавляет белую тихую зону по периметру отрисованной страницы.
///
/// Этикетки, свёрстанные по границе страницы (например, PDF из Jasper),
/// могут иметь DataMatrix вплотную к краю без обязательного светлого поля.
/// Декодер `rxing` в таком случае не находит L-образную границу кода, поэтому
/// перед распознаванием добавляем поле, пропорциональное размеру страницы.
fn with_quiet_zone(image: DynamicImage) -> DynamicImage {
    let (width, height) = (image.width(), image.height());
    let margin = (width.min(height) / 20).clamp(24, 96);
    let mut canvas = RgbImage::from_pixel(
        width.saturating_add(margin * 2),
        height.saturating_add(margin * 2),
        Rgb([255, 255, 255]),
    );
    let rgb = image.to_rgb8();
    imageops::replace(&mut canvas, &rgb, i64::from(margin), i64::from(margin));
    DynamicImage::ImageRgb8(canvas)
}

/// Распознаёт коды на всех страницах PDF.
///
/// `dpi` — плотность рендера; 300 совпадает с настройками Python-версии.
pub fn decode_pdf_codes(
    pdfium: &Pdfium,
    path: &Path,
    dpi: u32,
) -> Result<Vec<PageCodes>, PdfCodesError> {
    decode_pdf_codes_with_control(pdfium, path, dpi, || false, |_, _| {})
}

/// Распознаёт коды с проверкой отмены и уведомлением о начале каждой страницы.
///
/// `is_canceled` вызывается перед началом страницы и после рендера/распознавания,
/// поэтому большие PDF можно прервать между страницами. `on_page` получает номер
/// страницы (с 1) и общее количество страниц.
pub fn decode_pdf_codes_with_control<C, P>(
    pdfium: &Pdfium,
    path: &Path,
    dpi: u32,
    is_canceled: C,
    on_page: P,
) -> Result<Vec<PageCodes>, PdfCodesError>
where
    C: Fn() -> bool,
    P: FnMut(usize, usize),
{
    decode_pdf_codes_range_with_control(pdfium, path, dpi, None, is_canceled, on_page)
}

/// Распознаёт коды с дополнительным ограничением диапазона страниц.
///
/// `page_range` — `Some((с, по))` в нумерации с 1, включительно; `None` — все
/// страницы. Алгоритм декодирования не меняется: просто рендерятся и
/// распознаются только выбранные страницы. `on_page` получает номер страницы
/// внутри выбранного диапазона и их количество.
pub fn decode_pdf_codes_range_with_control<C, P>(
    pdfium: &Pdfium,
    path: &Path,
    dpi: u32,
    page_range: Option<(usize, usize)>,
    is_canceled: C,
    mut on_page: P,
) -> Result<Vec<PageCodes>, PdfCodesError>
where
    C: Fn() -> bool,
    P: FnMut(usize, usize),
{
    let _guard = crate::PDFIUM_LOCK
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    if is_canceled() {
        return Err(PdfCodesError::Canceled);
    }
    let document = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|err| PdfCodesError::Pdf(err.to_string()))?;
    if is_canceled() {
        return Err(PdfCodesError::Canceled);
    }

    let pages = document.pages();
    let total_pages = pages.len() as usize;
    let (first, last) = selected_page_bounds(total_pages, page_range);
    let selected_pages = last
        .saturating_sub(first)
        .saturating_add(usize::from(last >= first));
    let mut result = Vec::with_capacity(selected_pages);
    let mut selected_index = 0usize;
    for (index, page) in pages.iter().enumerate() {
        let page_no = index + 1;
        if page_no < first || page_no > last {
            continue;
        }
        if is_canceled() {
            return Err(PdfCodesError::Canceled);
        }
        selected_index += 1;
        on_page(selected_index, selected_pages);
        let width_pt = page.width().value.max(1.0);
        let target_width = target_render_width(width_pt, dpi);
        let config = PdfRenderConfig::new()
            .set_target_width(target_width)
            .set_maximum_width(MAX_RENDER_SIDE)
            .set_maximum_height(MAX_RENDER_SIDE);

        let image = page
            .render_with_config(&config)
            .map_err(|_| PdfCodesError::Render(page_no))?
            .as_image()
            .map_err(|_| PdfCodesError::Render(page_no))?;
        if is_canceled() {
            return Err(PdfCodesError::Canceled);
        }

        let mut codes: Vec<String> = Vec::new();
        if let Ok(found) = rxing::helpers::detect_multiple_in_image(with_quiet_zone(image)) {
            for item in found {
                if item.getBarcodeFormat() == &BarcodeFormat::DATA_MATRIX {
                    let text = item.getText().to_string();
                    if !text.is_empty() && !codes.contains(&text) {
                        codes.push(text);
                    }
                }
            }
        }
        if is_canceled() {
            return Err(PdfCodesError::Canceled);
        }

        result.push(PageCodes {
            page: page_no,
            codes,
        });
    }
    if is_canceled() {
        return Err(PdfCodesError::Canceled);
    }
    Ok(result)
}

/// Включающие границы выбранных страниц (нумерация с 1); `(1, 0)` — пусто.
fn selected_page_bounds(total_pages: usize, page_range: Option<(usize, usize)>) -> (usize, usize) {
    if total_pages == 0 {
        return (1, 0);
    }
    match page_range {
        Some((from, to)) => {
            let first = from.max(1).min(total_pages);
            let last = to.max(first).min(total_pages);
            (first, last)
        }
        None => (1, total_pages),
    }
}

/// Страница PDF, отрисованная в RGBA-пиксели (для предпросмотра 1:1).
#[derive(Debug, Clone)]
pub struct RenderedPage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Размер страницы PDF в типографских пунктах (1/72 дюйма).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfPageSize {
    pub width_pt: f32,
    pub height_pt: f32,
}

/// Возвращает размеры всех страниц PDF в пунктах — нужно для печати с
/// сохранением пропорций страницы на выбранном принтере.
pub fn pdf_page_sizes(pdfium: &Pdfium, path: &Path) -> Result<Vec<PdfPageSize>, PdfCodesError> {
    let _guard = crate::PDFIUM_LOCK
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    let document = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|err| PdfCodesError::Pdf(err.to_string()))?;
    Ok(document
        .pages()
        .iter()
        .map(|page| PdfPageSize {
            width_pt: page.width().value.max(1.0),
            height_pt: page.height().value.max(1.0),
        })
        .collect())
}

/// Отрисовывает страницу PDF (`page_index` с нуля) в RGBA-пиксели.
///
/// `target_width` — желаемая ширина растра в пикселях, ограничена
/// `MAX_RENDER_SIDE`. Тот же рендер pdfium, что и при распознавании, поэтому
/// предпросмотр совпадает с напечатанной страницей.
pub fn render_pdf_page(
    pdfium: &Pdfium,
    path: &Path,
    page_index: usize,
    target_width: i32,
) -> Result<RenderedPage, PdfCodesError> {
    let _guard = crate::PDFIUM_LOCK
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    let document = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|err| PdfCodesError::Pdf(err.to_string()))?;
    let pages = document.pages();
    if page_index >= pages.len() as usize {
        return Err(PdfCodesError::Render(page_index + 1));
    }
    let page = pages
        .get(page_index as i32)
        .map_err(|_| PdfCodesError::Render(page_index + 1))?;
    let config = PdfRenderConfig::new()
        .set_target_width(target_width.clamp(1, MAX_RENDER_SIDE))
        .set_maximum_width(MAX_RENDER_SIDE)
        .set_maximum_height(MAX_RENDER_SIDE);
    let image = page
        .render_with_config(&config)
        .map_err(|_| PdfCodesError::Render(page_index + 1))?
        .as_image()
        .map_err(|_| PdfCodesError::Render(page_index + 1))?;
    let rgba = image.to_rgba8();
    Ok(RenderedPage {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_render_width_for_huge_pages() {
        assert_eq!(target_render_width(595.0, 300), 2479);
        assert_eq!(target_render_width(1_000_000.0, 300), MAX_RENDER_SIDE);
        assert_eq!(target_render_width(0.0, 300), 4);
    }

    #[test]
    fn page_range_is_clamped_to_document() {
        assert_eq!(selected_page_bounds(5, None), (1, 5));
        assert_eq!(selected_page_bounds(5, Some((2, 4))), (2, 4));
        assert_eq!(selected_page_bounds(5, Some((0, 99))), (1, 5));
        assert_eq!(selected_page_bounds(5, Some((4, 2))), (4, 4));
        assert_eq!(selected_page_bounds(0, None), (1, 0));
    }
}
