//! Конвертация изображений: PNG ↔ JPG и изображение → PDF.

use std::path::Path;

use image::ImageFormat;

use crate::{ConvertError, Format};

/// Конвертирует изображение в нужный формат.
pub fn convert(input: &Path, output: &Path, to: Format) -> Result<(), ConvertError> {
    let bytes = std::fs::read(input).map_err(|err| ConvertError::Read(err.to_string()))?;
    let dynamic =
        image::load_from_memory(&bytes).map_err(|err| ConvertError::Image(err.to_string()))?;
    if to == Format::Pdf {
        let rgba = dynamic.to_rgba8();
        let (width, height) = rgba.dimensions();
        return crate::pdf_doc::write_image_rgba(width, height, rgba.into_raw(), output);
    }
    match to {
        Format::Png => dynamic
            .save_with_format(output, ImageFormat::Png)
            .map_err(|err| ConvertError::Image(err.to_string())),
        Format::Jpg => dynamic
            .save_with_format(output, ImageFormat::Jpeg)
            .map_err(|err| ConvertError::Image(err.to_string())),
        other => Err(ConvertError::Unsupported(format!(
            "вывод в {}",
            other.title()
        ))),
    }
}
