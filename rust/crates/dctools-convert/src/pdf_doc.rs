//! PDF из текста и изображений.

use std::fs::File;
use std::io::{BufWriter, Cursor};
use std::path::Path;

use printpdf::{Image, ImageTransform, Mm, PdfDocument, PdfDocumentReference};

use crate::ConvertError;

const FONT_CANDIDATES: [&str; 3] = [
    r"C:\Windows\Fonts\segoeui.ttf",
    r"C:\Windows\Fonts\arial.ttf",
    r"C:\Windows\Fonts\DejaVuSans.ttf",
];

/// Пишет текст в PDF (одна страница A4, по строке на строку).
pub fn write_text(text: &str, output: &Path) -> Result<(), ConvertError> {
    let font_bytes = font_bytes()?;
    let (document, page, layer) = PdfDocument::new("DCTools", Mm(210.0), Mm(297.0), "Layer 1");
    let font = document
        .add_external_font(Cursor::new(font_bytes))
        .map_err(|err| ConvertError::Pdf(err.to_string()))?;
    let layer = document.get_page(page).get_layer(layer);
    let mut y = 280.0;
    for line in text.lines() {
        if y < 18.0 {
            break;
        }
        layer.use_text(line, 11.0, Mm(15.0), Mm(y), &font);
        y -= 6.0;
    }
    save(document, output)
}

/// Вставляет изображение (RGBA) в PDF.
pub fn write_image_rgba(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    output: &Path,
) -> Result<(), ConvertError> {
    use printpdf::image_crate::{DynamicImage, ImageBuffer, Rgba};
    let Some(buffer) = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(width, height, rgba) else {
        return Err(ConvertError::Image(
            "не удалось собрать изображение".to_string(),
        ));
    };
    let image = Image::from_dynamic_image(&DynamicImage::ImageRgba8(buffer));
    let (document, page, layer) = PdfDocument::new("DCTools", Mm(210.0), Mm(297.0), "Layer 1");
    let layer = document.get_page(page).get_layer(layer);
    image.add_to_layer(
        layer,
        ImageTransform {
            translate_x: Some(Mm(10.0)),
            translate_y: Some(Mm(10.0)),
            dpi: Some(96.0),
            ..Default::default()
        },
    );
    save(document, output)
}

fn font_bytes() -> Result<Vec<u8>, ConvertError> {
    for path in FONT_CANDIDATES {
        if let Ok(bytes) = std::fs::read(path) {
            return Ok(bytes);
        }
    }
    Err(ConvertError::Pdf(
        "не найден шрифт с кириллицей".to_string(),
    ))
}

fn save(document: PdfDocumentReference, output: &Path) -> Result<(), ConvertError> {
    let file = File::create(output).map_err(|err| ConvertError::Write(err.to_string()))?;
    let mut writer = BufWriter::new(file);
    document
        .save(&mut writer)
        .map_err(|err| ConvertError::Pdf(err.to_string()))
}
