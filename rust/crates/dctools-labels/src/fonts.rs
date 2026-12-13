//! Шрифты PDF: Arial с кириллицей, иначе встроенная Helvetica.

use std::path::PathBuf;

use printpdf::{BuiltinFont, Error, IndirectFontRef, PdfDocumentReference};

fn windows_font(name: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let path = dir.join("Fonts").join(name);
    path.is_file().then_some(path)
}

fn load(
    doc: &PdfDocumentReference,
    file: &str,
    fallback: BuiltinFont,
) -> Result<IndirectFontRef, Error> {
    if let Some(path) = windows_font(file)
        && let Ok(stream) = std::fs::File::open(path)
        && let Ok(handle) = doc.add_external_font(stream)
    {
        return Ok(handle);
    }
    doc.add_builtin_font(fallback)
}

/// Обычный и жирный шрифты: Arial (кириллица), при отсутствии — Helvetica.
pub(crate) fn load_pair(
    doc: &PdfDocumentReference,
) -> Result<(IndirectFontRef, IndirectFontRef), Error> {
    let regular = load(doc, "arial.ttf", BuiltinFont::Helvetica)?;
    let bold = load(doc, "arialbd.ttf", BuiltinFont::HelveticaBold)?;
    Ok((regular, bold))
}
