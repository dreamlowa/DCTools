# Rust-часть DCTools

Поэтапный перенос приложения на Rust. Python-версия продолжает работать,
пока Rust-сборка не достигнет паритета.

## Структура

```
rust/
  Cargo.toml                  # workspace
  crates/
    dctools-core/             # чистая логика: GS1, даты, CSV
```

## Этап 0 (сделано)

- workspace `dctools-*`, CI: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`;
- `dctools-core`: контрольная цифра GS1 (mod 10), проверка и нормализация дат
  этикеток — порт `converter_utils.gs1_check_digit` и `label_dates`;
- юнит-тесты на перенесённые правила.

## Следующие этапы

1. `dctools-pdf`: PDF → CSV (pdfium + lopdf), объединение страниц с закладками.
2. `dctools-labels`: батчи DataMatrix, zint как внешний процесс, XLSX.
3. `dctools-feedback`: отчёты в MAX напрямую и через `feedback_server`.
4. `dctools-update`: проверка `update.json`, скачивание, подмена EXE.
5. UI (Tauri 2 или iced) и упаковка; оба приложения сосуществуют до паритета.

## Сборка

Нужны Rust 1.85+ и MSVC-линкер (Visual Studio Build Tools + Windows SDK).

```
cargo test --manifest-path rust\Cargo.toml
cargo fmt --manifest-path rust\Cargo.toml --all
cargo clippy --manifest-path rust\Cargo.toml --all-targets -- -D warnings
```

## Ограничения

- Без AGPL-зависимостей (PyMuPDF/mupdf не переносятся): только pdfium/lopdf.
- `zint` остаётся внешним exe, лицензия GPL — вызывается как отдельный процесс.
- Формат `DCTools_config.json` совместим с Python-версией.
