//! Извлечение текстового слоя PDF через pdfium.
//!
//! Тест пропускается, если `pdfium.dll` не найден (как и остальные
//! интеграционные тесты крейта).

use std::path::PathBuf;

use dctools_pdf::recognize::bind_pdfium;
use dctools_pdf::text::extract_text;

fn library() -> Option<PathBuf> {
    let local =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/pdfium.dll");
    if local.is_file() {
        return Some(local);
    }
    if let Ok(path) = std::env::var("DCTOOLS_PDFIUM") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

#[test]
fn extracts_text_layer() {
    let Some(library) = library() else {
        eprintln!("pdfium.dll не найден — тест пропущен");
        return;
    };
    let pdfium = bind_pdfium(&library).expect("pdfium");

    let dir = std::env::temp_dir().join(format!("dctools-text-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("папка");
    let pdf = dir.join("text.pdf");
    {
        use printpdf::*;
        let (doc, page, layer) = PdfDocument::new("text", Mm(210.0), Mm(297.0), "Layer");
        let font = doc.add_builtin_font(BuiltinFont::Helvetica).expect("шрифт");
        let layer = doc.get_page(page).get_layer(layer);
        layer.use_text("DCTools text layer", 12.0, Mm(20.0), Mm(20.0), &font);
        let file = std::fs::File::create(&pdf).expect("файл");
        doc.save(&mut std::io::BufWriter::new(file)).expect("PDF");
    }

    let text = extract_text(&pdfium, &pdf).expect("текст");
    assert!(
        text.contains("DCTools text layer"),
        "нет текста в PDF, получено: {text:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
