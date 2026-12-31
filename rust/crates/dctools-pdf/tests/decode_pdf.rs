//! Интеграционный тест распознавания DataMatrix в PDF.
//!
//! Требует `pdfium.dll`: ищет в `rust/vendor/pdfium/bin/` относительно корня
//! workspace или в переменной `DCTOOLS_PDFIUM`. Без библиотеки тест
//! пропускается, чтобы не ломать CI без скачанных бинарников.

use std::path::{Path, PathBuf};

use dctools_pdf::recognize::{
    PdfCodesError, bind_pdfium, decode_pdf_codes, decode_pdf_codes_with_control,
};

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn pdfium_library() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("DCTOOLS_PDFIUM") {
        let path = PathBuf::from(explicit);
        if path.exists() {
            return Some(path);
        }
    }
    let workspace_candidates = [
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/pdfium.dll"),
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/x64/pdfium.dll"),
    ];
    let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("pdfium.dll");
    workspace_candidates
        .into_iter()
        .chain([local])
        .find(|candidate| candidate.exists())
}

#[test]
fn decodes_datamatrix_codes_from_pdf() {
    let Some(library) = pdfium_library() else {
        eprintln!(
            "pdfium.dll не найден; тест пропущен (DCTOOLS_PDFIUM или rust/vendor/pdfium/bin)"
        );
        return;
    };
    let pdfium = bind_pdfium(&library).expect("pdfium должен подключаться");

    let fixture = fixture_dir().join("sample-3-codes.pdf");
    assert!(
        fixture.exists(),
        "фикстура должна существовать: {fixture:?}"
    );

    let pages = decode_pdf_codes(pdfium, &fixture, 300).expect("PDF читается");

    let total: usize = pages.iter().map(|p| p.codes.len()).sum();
    assert_eq!(total, 3, "на PDF три DataMatrix-кода, страницы: {pages:?}");

    let mut all: Vec<String> = pages.iter().flat_map(|p| p.codes.clone()).collect();
    all.sort();
    let expected = vec![
        "010460708953534521WaLd9c1UW0E".to_string(),
        "010460708953534521Xb3Fk2pQv0A1".to_string(),
        "010460708953534521Zc9Rt7mNs2B4".to_string(),
    ];
    assert_eq!(all, expected);
}

#[test]
fn reports_page_progress_and_honors_cancellation() {
    let Some(library) = pdfium_library() else {
        eprintln!(
            "pdfium.dll не найден; тест пропущен (DCTOOLS_PDFIUM или rust/vendor/pdfium/bin)"
        );
        return;
    };
    let pdfium = bind_pdfium(&library).expect("pdfium должен подключаться");
    let fixture = fixture_dir().join("sample-3-codes.pdf");
    assert!(
        fixture.exists(),
        "фикстура должна существовать: {fixture:?}"
    );

    let mut seen = Vec::new();
    let pages = decode_pdf_codes_with_control(
        pdfium,
        &fixture,
        300,
        || false,
        |page, total| seen.push((page, total)),
    )
    .expect("PDF читается");
    assert!(!pages.is_empty());
    assert_eq!(seen.first(), Some(&(1, pages.len())));
    assert_eq!(seen.last(), Some(&(pages.len(), pages.len())));

    let canceled = std::cell::Cell::new(false);
    let mut started = Vec::new();
    let error = decode_pdf_codes_with_control(
        pdfium,
        &fixture,
        300,
        || canceled.get(),
        |page, total| {
            started.push((page, total));
            if page == 1 {
                canceled.set(true);
            }
        },
    )
    .expect_err("после отмены распознавание должно прерваться");
    assert!(matches!(error, PdfCodesError::Canceled));
    assert_eq!(
        started.len(),
        1,
        "после отмены страницы не должны начинаться"
    );
}

#[test]
fn decodes_edge_to_edge_datamatrix_pdf() {
    let Some(library) = pdfium_library() else {
        eprintln!(
            "pdfium.dll не найден; тест пропущен (DCTOOLS_PDFIUM или rust/vendor/pdfium/bin)"
        );
        return;
    };
    let Some(zint) = dctools_labels::Zint::find(None) else {
        eprintln!("zint.exe не найден — тест пропущен");
        return;
    };
    let dir = std::env::temp_dir().join(format!("dctools-tight-datamatrix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("временная папка");

    // DataMatrix без тихой зоны, вставленный в PDF ровно по границе страницы:
    // так выглядят этикетки из Jasper-шаблонов.
    let png = dir.join("tight.png");
    zint.render_datamatrix("[01]08803348035718[21]ABC123", &png, 6)
        .expect("отрисовка DataMatrix");
    let image = printpdf::image_crate::open(&png).expect("PNG открывается");
    let width_mm = image.width() as f32 / 300.0 * 25.4;
    let height_mm = image.height() as f32 / 300.0 * 25.4;
    let pdf_path = dir.join("tight.pdf");
    {
        use printpdf::*;
        let (doc, page, layer) = PdfDocument::new("tight", Mm(width_mm), Mm(height_mm), "Layer");
        let layer = doc.get_page(page).get_layer(layer);
        Image::from_dynamic_image(&image).add_to_layer(
            layer,
            ImageTransform {
                translate_x: Some(Mm(0.0)),
                translate_y: Some(Mm(0.0)),
                dpi: Some(300.0),
                ..Default::default()
            },
        );
        let file = std::fs::File::create(&pdf_path).expect("PDF-файл");
        doc.save(&mut std::io::BufWriter::new(file))
            .expect("сохранение PDF");
    }

    let pdfium = bind_pdfium(&library).expect("pdfium подключается");
    let pages = decode_pdf_codes(pdfium, &pdf_path, 300).expect("PDF читается");
    let decoded: Vec<String> = pages.into_iter().flat_map(|page| page.codes).collect();
    assert_eq!(
        decoded,
        vec!["010880334803571821ABC123".to_string()],
        "DataMatrix у самого края страницы должен распознаваться"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
