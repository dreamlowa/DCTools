//! Печать PDF на выбранный принтер Windows (Win32 GDI).
//!
//! Своя печать нужна по двум причинам: Windows не даёт надёжного shell-верба
//! `print` для PDF (он закреплён за программой просмотра), а принтер этикеток
//! должен получать страницу в формате этикетки (например, 15 × 15 мм), а не
//! уходить молча на принтер по умолчанию с бумагой A4.

use std::path::Path;

use dctools_pdf::recognize::{PdfCodesError, bind_pdfium, pdf_page_sizes};

/// Ошибка печати.
#[derive(Debug)]
pub enum PrintError {
    /// Не найден pdfium, PDF повреждён или пуст.
    Pdf(String),
    /// Сохранённый принтер не найден.
    PrinterNotFound(String),
    /// Ошибка вызова Win32.
    Windows(String),
}

impl std::fmt::Display for PrintError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pdf(message) => write!(f, "{message}"),
            Self::PrinterNotFound(name) => write!(f, "принтер «{name}» не найден"),
            Self::Windows(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for PrintError {}

impl From<PdfCodesError> for PrintError {
    fn from(err: PdfCodesError) -> Self {
        Self::Pdf(err.to_string())
    }
}

/// Список принтеров Windows: локальные и подключённые сетевые.
#[must_use]
pub fn available_printers() -> Vec<String> {
    imp::available_printers()
}

/// Принтер Windows по умолчанию (который выбран в системе). `None` — принтер
/// по умолчанию не задан.
#[must_use]
pub fn default_printer() -> Option<String> {
    imp::default_printer()
}

/// Показывает стандартный диалог печати Windows и возвращает имя выбранного
/// принтера. `Ok(None)` — пользователь отменил выбор.
pub fn choose_printer() -> Result<Option<String>, PrintError> {
    imp::choose_printer()
}

/// Сравнивает имена принтеров без учёта регистра (Windows считает имена
/// регистронезависимыми).
#[must_use]
fn same_printer(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Выбирает принтер для печати без диалога: сохранённый в настройках, если он
/// есть в системе, иначе принтер Windows по умолчанию. `None` — ни сохранённый,
/// ни принтер по умолчанию недоступны (тогда нужно спросить пользователя).
#[must_use]
pub fn preferred_printer(
    saved: &str,
    printers: &[String],
    default: Option<&str>,
) -> Option<String> {
    let saved = saved.trim();
    if !saved.is_empty() && printers.iter().any(|name| same_printer(name, saved)) {
        return Some(saved.to_string());
    }
    let default = default?.trim();
    if default.is_empty() {
        return None;
    }
    printers
        .iter()
        .find(|name| same_printer(name, default))
        .cloned()
}

/// Параметры задания печати из окна подтверждения.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrintOptions {
    /// Число копий всего задания (1 — как раньше).
    pub copies: u32,
    /// Смещение печати по X, мм (положительное — вправо).
    pub offset_x_mm: f32,
    /// Смещение печати по Y, мм (положительное — вниз).
    pub offset_y_mm: f32,
    /// DPI растра страницы; `None` — прежний эвристический рендер (x2).
    pub quality_dpi: Option<u32>,
    /// Напечатать только первую страницу (пробная этикетка).
    pub first_page_only: bool,
}

impl Default for PrintOptions {
    fn default() -> Self {
        Self {
            copies: 1,
            offset_x_mm: 0.0,
            offset_y_mm: 0.0,
            quality_dpi: None,
            first_page_only: false,
        }
    }
}

/// Печатает PDF на указанный принтер: каждая страница выводится в натуральную
/// величину (уменьшается только если не помещается в область печати) и
/// выравнивается по центру. Возвращает число напечатанных страниц.
pub fn print_pdf_with(
    printer: &str,
    pdf_path: &Path,
    doc_name: &str,
    options: &PrintOptions,
) -> Result<usize, PrintError> {
    if !pdf_path.is_file() {
        return Err(PrintError::Pdf(format!(
            "файл не найден: {}",
            pdf_path.display()
        )));
    }
    let library = crate::paths::pdfium_library()
        .ok_or_else(|| PrintError::Pdf("не найден pdfium.dll".to_string()))?;
    let pdfium = bind_pdfium(&library)?;
    let pages = pdf_page_sizes(pdfium, pdf_path)?;
    if pages.is_empty() {
        return Err(PrintError::Pdf("в PDF нет страниц".to_string()));
    }
    imp::print_pages(printer, pdfium, pdf_path, &pages, doc_name, options)
}

/// Перевод смещения из миллиметров в пиксели устройства.
fn offset_px(mm: f32, dpi: i32) -> i32 {
    if !mm.is_finite() {
        return 0;
    }
    (f64::from(mm) * f64::from(dpi) / 25.4).round() as i32
}

/// Ширина растра страницы для выбранного качества печати (DPI).
fn quality_render_width(page_w_pt: f32, dpi: u32) -> i32 {
    let width = (f64::from(page_w_pt) / 72.0 * f64::from(dpi)).round() as i32;
    width.clamp(120, 2400)
}

/// Размеры прямоугольника печати страницы в пикселях устройства.
///
/// Страница печатается в натуральную величину (пункты × DPI / 72) и только
/// уменьшается, если не помещается в область печати принтера; затем
/// выравнивается по центру. `render_width` — ширина растра pdfium с запасом
/// x2 (не меньше 600 px), чтобы мелкий текст этикетки и DataMatrix оставались
/// чёткими после уменьшения.
fn page_layout(
    page_w_pt: f32,
    page_h_pt: f32,
    dpi_x: i32,
    dpi_y: i32,
    horz: i32,
    vert: i32,
) -> (i32, i32, i32, i32, i32) {
    let page_w = (f64::from(page_w_pt) / 72.0 * f64::from(dpi_x)).max(1.0);
    let page_h = (f64::from(page_h_pt) / 72.0 * f64::from(dpi_y)).max(1.0);
    let scale = (f64::from(horz) / page_w)
        .min(f64::from(vert) / page_h)
        .min(1.0);
    let dest_w = ((page_w * scale).round() as i32).clamp(1, horz);
    let dest_h = ((page_h * scale).round() as i32).clamp(1, vert);
    let dest_x = (horz - dest_w) / 2;
    let dest_y = (vert - dest_h) / 2;
    let render_width = dest_w.saturating_mul(2).clamp(600, 2400);
    (dest_x, dest_y, dest_w, dest_h, render_width)
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use dctools_pdf::recognize::{PdfPageSize, Pdfium, RenderedPage, render_pdf_page};
    use windows_sys::Win32::Foundation::{GetLastError, GlobalFree, HGLOBAL};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDCW, DIB_RGB_COLORS, DeleteDC, GetDeviceCaps,
        HALFTONE, HDC, HORZRES, LOGPIXELSX, LOGPIXELSY, RGBQUAD, SRCCOPY, SetStretchBltMode,
        StretchDIBits, VERTRES,
    };
    use windows_sys::Win32::Graphics::Printing::{
        EnumPrintersW, GetDefaultPrinterW, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL,
        PRINTER_INFO_4W,
    };
    use windows_sys::Win32::Storage::Xps::{
        AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, DEVNAMES, PD_HIDEPRINTTOFILE, PD_NOPAGENUMS, PD_NOSELECTION,
        PD_NOWARNING, PD_RETURNDC, PRINTDLGW, PrintDlgW,
    };

    use super::{PrintError, PrintOptions, offset_px, page_layout, quality_render_width};

    fn wide(text: &str) -> Vec<u16> {
        std::ffi::OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    unsafe fn wide_ptr_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while unsafe { *ptr.add(len) } != 0 {
            len += 1;
        }
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) })
    }

    pub fn available_printers() -> Vec<String> {
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        unsafe {
            let mut needed = 0u32;
            let mut returned = 0u32;
            EnumPrintersW(
                flags,
                std::ptr::null(),
                4,
                std::ptr::null_mut(),
                0,
                &mut needed,
                &mut returned,
            );
            if needed == 0 {
                return Vec::new();
            }
            let mut buffer = vec![0u8; needed as usize];
            if EnumPrintersW(
                flags,
                std::ptr::null(),
                4,
                buffer.as_mut_ptr(),
                needed,
                &mut needed,
                &mut returned,
            ) == 0
            {
                return Vec::new();
            }
            let stride = std::mem::size_of::<PRINTER_INFO_4W>();
            let mut names = Vec::new();
            for index in 0..returned as usize {
                let info = &*(buffer.as_ptr().add(index * stride) as *const PRINTER_INFO_4W);
                let name = wide_ptr_to_string(info.pPrinterName);
                if !name.is_empty() {
                    names.push(name);
                }
            }
            names
        }
    }

    unsafe fn free_dialog(dialog: &mut PRINTDLGW) {
        if dialog.hDC != 0 {
            unsafe {
                DeleteDC(dialog.hDC);
            }
            dialog.hDC = 0;
        }
        if !dialog.hDevMode.is_null() {
            unsafe {
                let _ = GlobalFree(dialog.hDevMode);
            }
            dialog.hDevMode = std::ptr::null_mut();
        }
        if !dialog.hDevNames.is_null() {
            unsafe {
                let _ = GlobalFree(dialog.hDevNames);
            }
            dialog.hDevNames = std::ptr::null_mut();
        }
    }

    unsafe fn printer_name_from_devnames(handle: HGLOBAL) -> Option<String> {
        if handle.is_null() {
            return None;
        }
        let ptr = unsafe { GlobalLock(handle) } as *const u8;
        if ptr.is_null() {
            return None;
        }
        let offset = unsafe { (*(ptr as *const DEVNAMES)).wDeviceOffset } as usize;
        let name = unsafe { wide_ptr_to_string(ptr.add(offset) as *const u16) };
        unsafe {
            let _ = GlobalUnlock(handle);
        }
        (!name.is_empty()).then_some(name)
    }

    /// Принтер Windows по умолчанию: сначала узнаём длину имени, затем само имя.
    pub fn default_printer() -> Option<String> {
        unsafe {
            let mut length = 0u32;
            GetDefaultPrinterW(std::ptr::null_mut(), &mut length);
            if length == 0 {
                return None;
            }
            let mut buffer = vec![0u16; length as usize];
            if GetDefaultPrinterW(buffer.as_mut_ptr(), &mut length) == 0 {
                return None;
            }
            let name = wide_ptr_to_string(buffer.as_ptr());
            (!name.is_empty()).then_some(name)
        }
    }

    pub fn choose_printer() -> Result<Option<String>, PrintError> {
        unsafe {
            let mut dialog = PRINTDLGW {
                lStructSize: std::mem::size_of::<PRINTDLGW>() as u32,
                hwndOwner: 0,
                hDevMode: std::ptr::null_mut(),
                hDevNames: std::ptr::null_mut(),
                hDC: 0,
                Flags: PD_RETURNDC
                    | PD_NOSELECTION
                    | PD_NOPAGENUMS
                    | PD_NOWARNING
                    | PD_HIDEPRINTTOFILE,
                nFromPage: 0,
                nToPage: 0,
                nMinPage: 0,
                nMaxPage: 0,
                nCopies: 1,
                hInstance: 0,
                lCustData: 0,
                lpfnPrintHook: None,
                lpfnSetupHook: None,
                lpPrintTemplateName: std::ptr::null(),
                lpSetupTemplateName: std::ptr::null(),
                hPrintTemplate: std::ptr::null_mut(),
                hSetupTemplate: std::ptr::null_mut(),
            };
            let ok = PrintDlgW(&mut dialog);
            if ok == 0 {
                let error = CommDlgExtendedError();
                free_dialog(&mut dialog);
                if error == 0 {
                    return Ok(None);
                }
                return Err(PrintError::Windows(format!(
                    "ошибка диалога печати (код {error})"
                )));
            }
            let selected = printer_name_from_devnames(dialog.hDevNames);
            free_dialog(&mut dialog);
            // Пустое имя в успешно закрытом диалоге — тот же отказ от выбора,
            // а не техническая ошибка: не пугаем пользователя красной строкой.
            match selected {
                Some(name) if !name.trim().is_empty() => Ok(Some(name)),
                _ => Ok(None),
            }
        }
    }

    struct DcGuard(HDC);

    impl Drop for DcGuard {
        fn drop(&mut self) {
            unsafe {
                DeleteDC(self.0);
            }
        }
    }

    pub fn print_pages(
        printer: &str,
        pdfium: &Pdfium,
        pdf_path: &Path,
        pages: &[PdfPageSize],
        doc_name: &str,
        options: &PrintOptions,
    ) -> Result<usize, PrintError> {
        let needle = printer.trim().to_lowercase();
        let found = available_printers()
            .iter()
            .any(|name| name.to_lowercase() == needle);
        if !found {
            return Err(PrintError::PrinterNotFound(printer.to_string()));
        }

        let driver = wide("WINSPOOL");
        let device = wide(printer);
        let hdc = unsafe {
            CreateDCW(
                driver.as_ptr(),
                device.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if hdc == 0 {
            return Err(PrintError::Windows(format!(
                "не удалось открыть принтер «{printer}» (код ошибки {})",
                unsafe { GetLastError() }
            )));
        }
        let _dc = DcGuard(hdc);

        let (horz, vert, dpi_x, dpi_y) = unsafe {
            (
                GetDeviceCaps(hdc, HORZRES as i32),
                GetDeviceCaps(hdc, VERTRES as i32),
                GetDeviceCaps(hdc, LOGPIXELSX as i32).max(1),
                GetDeviceCaps(hdc, LOGPIXELSY as i32).max(1),
            )
        };
        if horz <= 0 || vert <= 0 {
            return Err(PrintError::Windows(format!(
                "принтер «{printer}» не сообщил размер области печати"
            )));
        }

        let doc_wide = wide(doc_name);
        let info = DOCINFOW {
            cbSize: std::mem::size_of::<DOCINFOW>() as i32,
            lpszDocName: doc_wide.as_ptr(),
            lpszOutput: std::ptr::null(),
            lpszDatatype: std::ptr::null(),
            fwType: 0,
        };
        if unsafe { StartDocW(hdc, &info) } <= 0 {
            return Err(PrintError::Windows(format!(
                "принтер «{printer}» не принял задание печати (код ошибки {})",
                unsafe { GetLastError() }
            )));
        }

        let result = print_all_pages(
            hdc, pdfium, pdf_path, pages, horz, vert, dpi_x, dpi_y, options,
        );
        match result {
            Ok(count) => {
                if unsafe { EndDoc(hdc) } <= 0 {
                    return Err(PrintError::Windows(format!(
                        "принтер «{printer}» не завершил печать (код ошибки {})",
                        unsafe { GetLastError() }
                    )));
                }
                Ok(count)
            }
            Err(err) => {
                unsafe {
                    AbortDoc(hdc);
                }
                Err(err)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn print_all_pages(
        hdc: HDC,
        pdfium: &Pdfium,
        pdf_path: &Path,
        pages: &[PdfPageSize],
        horz: i32,
        vert: i32,
        dpi_x: i32,
        dpi_y: i32,
        options: &PrintOptions,
    ) -> Result<usize, PrintError> {
        let copies = options.copies.max(1) as usize;
        let shift_x = offset_px(options.offset_x_mm, dpi_x);
        let shift_y = offset_px(options.offset_y_mm, dpi_y);
        let page_limit = if options.first_page_only {
            pages.len().min(1)
        } else {
            pages.len()
        };
        let mut mode_set = false;
        let mut printed = 0usize;
        for (index, size) in pages.iter().take(page_limit).enumerate() {
            let (dest_x, dest_y, dest_w, dest_h, default_render_width) =
                page_layout(size.width_pt, size.height_pt, dpi_x, dpi_y, horz, vert);
            let dest_x = dest_x + shift_x;
            let dest_y = dest_y + shift_y;
            let render_width = options.quality_dpi.map_or(default_render_width, |dpi| {
                quality_render_width(size.width_pt, dpi)
            });
            let page = render_pdf_page(pdfium, pdf_path, index, render_width)?;
            for _ in 0..copies {
                if unsafe { StartPage(hdc) } <= 0 {
                    return Err(PrintError::Windows(format!(
                        "не удалось начать страницу {} (код ошибки {})",
                        index + 1,
                        unsafe { GetLastError() }
                    )));
                }
                if !mode_set {
                    unsafe {
                        SetStretchBltMode(hdc, HALFTONE);
                    }
                    mode_set = true;
                }
                let drawn = unsafe { draw_page(hdc, &page, dest_x, dest_y, dest_w, dest_h) };
                if drawn <= 0 {
                    unsafe {
                        let _ = EndPage(hdc);
                    }
                    return Err(PrintError::Windows(format!(
                        "не удалось вывести страницу {} на печать (код ошибки {})",
                        index + 1,
                        unsafe { GetLastError() }
                    )));
                }
                if unsafe { EndPage(hdc) } <= 0 {
                    return Err(PrintError::Windows(format!(
                        "не удалось завершить страницу {} (код ошибки {})",
                        index + 1,
                        unsafe { GetLastError() }
                    )));
                }
                printed += 1;
            }
        }
        Ok(printed)
    }

    unsafe fn draw_page(
        hdc: HDC,
        page: &RenderedPage,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> i32 {
        if page.width == 0 || page.height == 0 {
            return 0;
        }
        // GDI ждёт 32-битный DIB в порядке BGRA; альфа-канал не нужен.
        let mut pixels = page.rgba.clone();
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            pixel[3] = 0;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: page.width as i32,
                // отрицательная высота — DIB без переворота строк (top-down)
                biHeight: -(page.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        unsafe {
            StretchDIBits(
                hdc,
                x,
                y,
                width,
                height,
                0,
                0,
                page.width as i32,
                page.height as i32,
                pixels.as_ptr() as *const c_void,
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            )
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;

    use dctools_pdf::recognize::{PdfPageSize, Pdfium};

    use super::{PrintError, PrintOptions};

    fn unsupported() -> PrintError {
        PrintError::Windows("печать поддерживается только в Windows".to_string())
    }

    pub fn available_printers() -> Vec<String> {
        Vec::new()
    }

    pub fn default_printer() -> Option<String> {
        None
    }

    pub fn choose_printer() -> Result<Option<String>, PrintError> {
        Err(unsupported())
    }

    pub fn print_pages(
        _printer: &str,
        _pdfium: &Pdfium,
        _pdf_path: &Path,
        _pages: &[PdfPageSize],
        _doc_name: &str,
        _options: &PrintOptions,
    ) -> Result<usize, PrintError> {
        Err(unsupported())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_printer_wins_when_available() {
        let printers = vec!["Zebra".to_string(), "HP".to_string()];
        assert_eq!(
            preferred_printer("Zebra", &printers, Some("HP")),
            Some("Zebra".to_string())
        );
    }

    #[test]
    fn missing_saved_printer_falls_back_to_windows_default() {
        let printers = vec!["Zebra".to_string(), "HP".to_string()];
        assert_eq!(
            preferred_printer("Старый принтер", &printers, Some("hp")),
            Some("HP".to_string())
        );
        assert_eq!(
            preferred_printer("", &printers, Some("HP")),
            Some("HP".to_string())
        );
    }

    #[test]
    fn no_saved_or_default_returns_none() {
        let printers = vec!["Zebra".to_string()];
        assert_eq!(preferred_printer("", &printers, None), None);
        assert_eq!(preferred_printer("Zebra", &[], Some("Zebra")), None);
        assert_eq!(preferred_printer("", &printers, Some("")), None);
    }

    #[test]
    fn label_prints_at_actual_size() {
        // Этикетка 15 × 15 мм (42,52 pt) на термическом принтере 203 dpi:
        // печатается 1:1 и по центру области печати.
        let (x, y, w, h, render_width) = page_layout(42.52, 42.52, 203, 203, 120, 120);
        assert_eq!((w, h), (120, 120));
        assert_eq!((x, y), (0, 0));
        assert_eq!(render_width, 600);
    }

    #[test]
    fn oversized_page_is_scaled_to_printable_area() {
        // A4 (595 × 842 pt) при 300 dpi — 2479 × 3508 px; область печати
        // принтера меньше по высоте, страница уменьшается с сохранением
        // пропорций и центрируется.
        let (x, y, w, h, render_width) = page_layout(595.0, 842.0, 300, 300, 2479, 3300);
        assert!(w < 2479 && h <= 3300);
        assert!(x >= 0 && y >= 0);
        assert!(render_width <= 2400);
        let ratio = f64::from(w) / f64::from(h);
        let expected = 595.0 / 842.0;
        assert!((ratio - expected).abs() < 0.01);
    }

    #[test]
    fn page_never_enlarged_on_a4_printer() {
        // Маленькая этикетка на обычной A4-области печати не растягивается.
        let (x, y, w, h, _) = page_layout(42.52, 42.52, 300, 300, 2479, 3508);
        assert_eq!((w, h), (177, 177));
        assert!(x > 0 && y > 0);
    }

    #[test]
    fn offset_mm_is_converted_to_device_pixels() {
        assert_eq!(offset_px(0.0, 300), 0);
        assert_eq!(offset_px(25.4, 300), 300);
        assert_eq!(offset_px(-1.0, 254), -10);
        assert_eq!(offset_px(f32::NAN, 300), 0);
    }

    #[test]
    fn quality_dpi_controls_render_width() {
        assert_eq!(quality_render_width(42.52, 600), 354);
        assert_eq!(quality_render_width(42.52, 203), 120);
        assert_eq!(quality_render_width(595.0, 300), 2400);
    }

    #[test]
    fn default_print_options_keep_old_behaviour() {
        let options = PrintOptions::default();
        assert_eq!(options.copies, 1);
        assert_eq!(options.offset_x_mm, 0.0);
        assert_eq!(options.offset_y_mm, 0.0);
        assert!(options.quality_dpi.is_none());
        assert!(!options.first_page_only);
    }
}
