//! Интеграционный тест распознавания DataMatrix в PDF.
//!
//! Требует `pdfium.dll`: ищет в `rust/vendor/pdfium/bin/` относительно корня
//! workspace или в переменной `DCTOOLS_PDFIUM`. Без библиотеки тест
//! пропускается, чтобы не ломать CI без скачанных бинарников.

use std::path::{Path, PathBuf};

use dctools_pdf::recognize::{bind_pdfium, decode_pdf_codes};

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

    let pages = decode_pdf_codes(&pdfium, &fixture, 300).expect("PDF читается");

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
