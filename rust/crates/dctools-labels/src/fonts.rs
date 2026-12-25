//! Шрифты PDF: JetBrains Mono (единственный шрифт этикеток и кодов),
//! встроенный в бинарник.

use std::io::Cursor;

use printpdf::{Error, IndirectFontRef, PdfDocumentReference};

const JETBRAINS_MONO_REGULAR: &[u8] =
    include_bytes!("../../../../ui/assets/fonts/JetBrainsMono-Regular.ttf");
const JETBRAINS_MONO_BOLD: &[u8] =
    include_bytes!("../../../../ui/assets/fonts/JetBrainsMono-Bold.ttf");

/// Обычный и жирный JetBrains Mono для печати этикеток и кодов.
pub(crate) fn load_pair(
    doc: &PdfDocumentReference,
) -> Result<(IndirectFontRef, IndirectFontRef), Error> {
    let regular = doc.add_external_font(Cursor::new(JETBRAINS_MONO_REGULAR))?;
    let bold = doc.add_external_font(Cursor::new(JETBRAINS_MONO_BOLD))?;
    Ok((regular, bold))
}
