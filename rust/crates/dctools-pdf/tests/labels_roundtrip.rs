//! Замкнутый цикл: этикетки → PDF → распознавание всех кодов.
//!
//! Требует `pdfium.dll` (см. `decode_pdf.rs`) и `zint.exe`. Без них тест
//! пропускается, чтобы не ломать CI.

use std::path::{Path, PathBuf};

use dctools_labels::{Zint, generate_codes_pdf};
use dctools_pdf::recognize::{bind_pdfium, decode_pdf_codes};

fn pdfium_library() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("DCTOOLS_PDFIUM") {
        let path = PathBuf::from(explicit);
        if path.exists() {
            return Some(path);
        }
    }
    [
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/pdfium.dll"),
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/x64/pdfium.dll"),
        Path::new(env!("CARGO_MANIFEST_DIR")).join("pdfium.dll"),
    ]
    .into_iter()
    .find(|candidate| candidate.exists())
}

fn code(gtin: &str, serial: &str) -> String {
    let gs = '\u{1d}';
    format!("01{gtin}21{serial}{gs}91KEY{gs}92SIG")
}

#[test]
fn labels_pdf_decodes_back_to_source_codes() {
    let Some(library) = pdfium_library() else {
        eprintln!("pdfium.dll не найден — тест пропущен");
        return;
    };
    let Some(zint) = Zint::find(None) else {
        eprintln!("zint.exe не найден — тест пропущен");
        return;
    };

    let codes = vec![
        code("08803348035718", "ABC123"),
        code("00012345600012", "XYZ789"),
    ];

    let dir = std::env::temp_dir().join(format!("dctools-labels-roundtrip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("временная папка");
    let pdf = dir.join("labels.pdf");

    let pages = generate_codes_pdf(&zint, &codes, &pdf, true, 4).expect("PDF");
    assert_eq!(pages, codes.len());

    let pdfium = bind_pdfium(&library).expect("pdfium");
    let found = decode_pdf_codes(&pdfium, &pdf, 300).expect("распознавание");

    let decoded: Vec<String> = found.into_iter().flat_map(|page| page.codes).collect();
    for expected in &codes {
        assert!(
            decoded.iter().any(|got| got == expected),
            "код не распознан: {expected:?}; найдено: {decoded:?}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}
