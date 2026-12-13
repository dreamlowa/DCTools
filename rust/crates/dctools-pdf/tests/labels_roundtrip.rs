//! Замкнутый цикл: этикетки → PDF → распознавание всех кодов.
//!
//! Требует `pdfium.dll` (см. `decode_pdf.rs`) и `zint.exe`. Без них тест
//! пропускается, чтобы не ломать CI.
//!
//! pdfium можно инициализировать в процессе только один раз, поэтому оба
//! сценария (страница на код и сетка на листе) живут в одном тесте.

use std::path::{Path, PathBuf};

use dctools_labels::{
    LabelItem, PageCode, SheetOptions, Zint, generate_codes_pdf, generate_sheet_pdf,
};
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

fn assert_all_decoded(found: Vec<dctools_pdf::recognize::PageCodes>, expected: &[String]) {
    let decoded: Vec<String> = found.into_iter().flat_map(|page| page.codes).collect();
    for code in expected {
        assert!(
            decoded.iter().any(|got| got == code),
            "код не распознан: {code:?}; найдено {} кодов",
            decoded.len()
        );
    }
}

#[test]
fn labels_and_sheet_pdfs_decode_back() {
    let Some(library) = pdfium_library() else {
        eprintln!("pdfium.dll не найден — тест пропущен");
        return;
    };
    let Some(zint) = Zint::find(None) else {
        eprintln!("zint.exe не найден — тест пропущен");
        return;
    };

    let dir = std::env::temp_dir().join(format!("dctools-labels-roundtrip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("временная папка");
    let pdfium = bind_pdfium(&library).expect("pdfium");

    // 1. Один код — одна страница A4.
    let codes = vec![
        code("08803348035718", "ABC123"),
        code("00012345600012", "XYZ789"),
    ];
    let per_page = dir.join("labels.pdf");
    let page_codes: Vec<PageCode> = codes
        .iter()
        .map(|code| PageCode {
            code: code.clone(),
            lines: Vec::new(),
        })
        .collect();
    let pages = generate_codes_pdf(&zint, &page_codes, &per_page).expect("PDF");
    assert_eq!(pages, codes.len());
    assert_all_decoded(
        decode_pdf_codes(pdfium, &per_page, 300).expect("распознавание"),
        &codes,
    );

    // 2. Сетка: 20 этикеток 58×40 → 2 страницы, все коды читаются.
    let items: Vec<LabelItem> = (0..20)
        .map(|n| LabelItem {
            code: code("08803348035718", &format!("S{n:03}")),
            heading: Some("Крем для рук".to_string()),
            batch: Some("B-42".to_string()),
            ..Default::default()
        })
        .collect();
    let expected: Vec<String> = items.iter().map(|item| item.code.clone()).collect();

    let sheet = dir.join("sheet.pdf");
    let sheet_pages =
        generate_sheet_pdf(&zint, &items, &sheet, &SheetOptions::default()).expect("PDF листа");
    assert_eq!(
        sheet_pages,
        items.len(),
        "по одной этикетке на страницу размером с этикетку"
    );
    assert_all_decoded(
        decode_pdf_codes(pdfium, &sheet, 300).expect("распознавание листа"),
        &expected,
    );

    // 3. Этикетка 15×15: полный код печатается полностью (рекомендация — 20×20),
    // «/» из выгрузки ЧЗ становятся настоящими GS и в код не попадают.
    let small_items = vec![LabelItem {
        code: "010880334803571821ABC123/91KEY/92SIG".to_string(),
        ..Default::default()
    }];
    let small_sheet = dir.join("sheet-15.pdf");
    let small_options = SheetOptions {
        label_w_mm: 15.0,
        label_h_mm: 15.0,
        ..Default::default()
    };
    generate_sheet_pdf(&zint, &small_items, &small_sheet, &small_options).expect("PDF 15×15");
    let decoded_small: Vec<String> = decode_pdf_codes(pdfium, &small_sheet, 600)
        .expect("распознавание 15×15")
        .into_iter()
        .flat_map(|page| page.codes)
        .collect();
    let expected_full = "010880334803571821ABC123\u{1d}91KEY\u{1d}92SIG";
    assert!(
        decoded_small.iter().any(|got| got == expected_full),
        "полный код не распознан: {decoded_small:?}"
    );
    assert!(
        decoded_small.iter().all(|got| !got.contains('/')),
        "в коде остался слэш: {decoded_small:?}"
    );

    // 4. Этикетка 15×15 с укороченным кодом ЧЗ (AI 93): печатается и читается.
    let short_code = "010880334803571821ABC123\u{1d}93XYZ".to_string();
    let short_items = vec![LabelItem {
        code: short_code.clone(),
        ..Default::default()
    }];
    let short_sheet = dir.join("sheet-15-short.pdf");
    generate_sheet_pdf(&zint, &short_items, &short_sheet, &small_options)
        .expect("PDF 15×15 с укороченным кодом");
    let decoded_short: Vec<String> = decode_pdf_codes(pdfium, &short_sheet, 600)
        .expect("распознавание 15×15")
        .into_iter()
        .flat_map(|page| page.codes)
        .collect();
    assert!(
        decoded_short.iter().any(|got| got == &short_code),
        "укороченный код не распознан: {decoded_short:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
