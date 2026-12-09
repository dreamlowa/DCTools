//! Интеграционный тест сборки PDF из страниц (T2).
//!
//! Требует `pdfium.dll` так же, как `decode_pdf.rs`. Собирает три страницы
//! из двух исходных файлов с поворотом и закладкой, затем распознаёт коды
//! на собранном файле через `decode_pdf_codes`, чтобы убедиться в целостности.

use std::path::{Path, PathBuf};

use dctools_pdf::merge::{MergeItem, merge_pdf_pages};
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
    let workspace_candidates =
        [Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/pdfium.dll")];
    let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("pdfium.dll");
    workspace_candidates
        .into_iter()
        .chain([local])
        .find(|candidate| candidate.exists())
}

#[test]
fn merges_pages_with_rotation_and_bookmark() {
    let Some(library) = pdfium_library() else {
        eprintln!(
            "pdfium.dll не найден; тест пропущен (DCTOOLS_PDFIUM или rust/vendor/pdfium/bin)"
        );
        return;
    };
    let pdfium = bind_pdfium(&library).expect("pdfium должен подключаться");

    let fixtures = fixture_dir();
    let a = fixtures.join("merge-a-2p.pdf");
    let b = fixtures.join("merge-b-2p.pdf");
    assert!(a.exists(), "fixture {a:?}");
    assert!(b.exists(), "fixture {b:?}");

    // Из a берём страницу 1, из b — страницу 2 с поворотом, потом страницу 1 из a.
    let items = vec![
        MergeItem {
            path: a.clone(),
            page_index: 0,
            rotation: 0,
        },
        MergeItem {
            path: b.clone(),
            page_index: 1,
            rotation: 90,
        },
        MergeItem {
            path: a.clone(),
            page_index: 0,
            rotation: 0,
        },
    ];

    let target = std::env::temp_dir().join("dctools-merge-result.pdf");
    let _ = std::fs::remove_file(&target);

    let result = merge_pdf_pages(&pdfium, &items, &target, true).expect("merge завершается");
    assert_eq!(
        result.pages, 3,
        "должно быть 3 страницы, проблемы: {:?}",
        result.problems
    );
    let path = result.path.expect("результат сохранён");
    assert!(path.exists(), "результат существует: {path:?}");
    assert_eq!(
        path, target,
        "файл записан по запрошенному пути (его не было)"
    );

    let pages = decode_pdf_codes(&pdfium, &path, 300).expect("результат читается");
    let total: usize = pages.iter().map(|p| p.codes.len()).sum();
    assert_eq!(
        total, 3,
        "в собранном PDF те же 3 кода, страницы: {pages:?}"
    );

    let _ = std::fs::remove_file(&path);

    // Целые файлы: a (2 стр.) + b (2 стр.) = 4 страницы.
    let whole = std::env::temp_dir().join("dctools-merge-whole.pdf");
    let _ = std::fs::remove_file(&whole);
    let whole_result =
        dctools_pdf::merge::merge_pdf_files(&pdfium, &[a.clone(), b.clone()], &whole, true)
            .expect("объединение файлов");
    assert_eq!(whole_result.pages, 4, "две по две страницы");
    let whole_path = whole_result.path.expect("файл сохранён");
    let pages = decode_pdf_codes(&pdfium, &whole_path, 300).expect("читается");
    assert_eq!(pages.iter().map(|p| p.codes.len()).sum::<usize>(), 4);
    let _ = std::fs::remove_file(&whole_path);
}

#[test]
fn merge_picks_unique_name_when_target_exists() {
    let Some(library) = pdfium_library() else {
        eprintln!("pdfium.dll не найден; тест пропущен");
        return;
    };
    let pdfium = bind_pdfium(&library).expect("pdfium должен подключаться");

    let a = fixture_dir().join("merge-a-2p.pdf");
    let target = std::env::temp_dir().join("dctools-merge-collision.pdf");
    std::fs::write(&target, b"%PDF collision").unwrap();

    let items = vec![MergeItem {
        path: a.clone(),
        page_index: 0,
        rotation: 0,
    }];
    let result = merge_pdf_pages(&pdfium, &items, &target, false).expect("merge завершается");
    let path = result.path.expect("результат сохранён");
    assert_ne!(path, target, "существующий файл не перезаписан");
    assert!(path.exists());
    assert!(path.to_string_lossy().contains("(2)"));

    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&target);
}
