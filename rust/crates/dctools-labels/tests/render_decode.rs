//! Замкнутый цикл: код → zint → PNG → распознавание rxing.

use std::path::PathBuf;

use dctools_core::{to_zint_data, zint_data_for_label};
use dctools_labels::Zint;

fn full_code() -> String {
    let gs = '\u{1d}';
    format!("010880334803571821ABC123{gs}91KEY{gs}92SIG")
}

#[test]
fn zint_png_decodes_back_to_source_code() {
    let Some(zint) = Zint::find(None) else {
        eprintln!("zint.exe не найден — тест пропущен");
        return;
    };

    let code = full_code();
    let zint_data = to_zint_data(&code);
    let dir = std::env::temp_dir().join(format!("dctools-zint-cycle-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("временная папка");
    let png: PathBuf = dir.join("code.png");

    zint.render_datamatrix(&zint_data, &png, 4)
        .expect("отрисовка");

    let decoded = rxing::helpers::detect_in_file(
        png.to_str().expect("путь в utf-8"),
        Some(rxing::BarcodeFormat::DATA_MATRIX),
    )
    .expect("распознавание");
    assert_eq!(decoded.getText(), code);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn small_label_keeps_full_code() {
    let Some(zint) = Zint::find(None) else {
        eprintln!("zint.exe не найден — тест пропущен");
        return;
    };

    // В выгрузке ЧЗ GS показаны как «/» — в DataMatrix их быть не должно.
    // Полный код печатается полностью, даже на 15×15.
    let code = "010880334803571821ABC123/91KEY/92SIG";
    let zint_data = zint_data_for_label(code, 15.0, 15.0);
    let dir = std::env::temp_dir().join(format!("dctools-zint-full-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("временная папка");
    let png: PathBuf = dir.join("code.png");

    zint.render_datamatrix(&zint_data, &png, 4)
        .expect("отрисовка");

    let decoded = rxing::helpers::detect_in_file(
        png.to_str().expect("путь в utf-8"),
        Some(rxing::BarcodeFormat::DATA_MATRIX),
    )
    .expect("распознавание");
    assert_eq!(
        decoded.getText(),
        "010880334803571821ABC123\u{1d}91KEY\u{1d}92SIG"
    );
    assert!(!decoded.getText().contains('/'), "в коде остался слэш");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn small_label_encodes_short_93_code() {
    let Some(zint) = Zint::find(None) else {
        eprintln!("zint.exe не найден — тест пропущен");
        return;
    };

    let code = "010880334803571821ABC123\u{1d}93XYZ".to_string();
    let zint_data = zint_data_for_label(&code, 15.0, 15.0);
    let dir = std::env::temp_dir().join(format!("dctools-zint-short-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("временная папка");
    let png: PathBuf = dir.join("code.png");

    zint.render_datamatrix(&zint_data, &png, 4)
        .expect("отрисовка");

    let decoded = rxing::helpers::detect_in_file(
        png.to_str().expect("путь в utf-8"),
        Some(rxing::BarcodeFormat::DATA_MATRIX),
    )
    .expect("распознавание");
    assert_eq!(decoded.getText(), code);

    let _ = std::fs::remove_dir_all(&dir);
}
