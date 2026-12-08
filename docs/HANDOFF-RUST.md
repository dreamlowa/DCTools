# Передача: продолжение работы дома

Состояние на 2026-12-08 (рабочий ПК). Python-версия стабильна (1.9.94),
Rust-миграция идёт параллельно и не меняет поставку.

## Что уже сделано

- Переименование DMTools → DCTools во всех живых файлах, релиз **1.9.94**.
- Инструменты: Rust 1.100.1 (MSVC), VS Build Tools 2022 + Windows SDK
  10.0.26100, rustfmt/clippy/rust-analyzer, Prettier 3.
- `rust/` этап 0: `dctools-core` — GS1, даты этикеток, коды ЧЗ, CSV.
  25 тестов, clippy и fmt чистые.
- `rust/` этап 1 (начат): `dctools-pdf` — pdfium + rxing, CLI
  `dctools-pdf <файл.pdf>`. Собирается, clippy чистый; на реальных PDF ещё
  не проверялся.

## Как продолжить дома

```powershell
# 1. Подтянуть репозиторий
git pull --ff-only

# 2. Проверить Rust-часть
cargo test --manifest-path rust\Cargo.toml

# 3. pdfium не хранится в git — скачать заново
#    https://github.com/bblanchon/pdfium-binaries/releases/latest
#    pdfium-win-x64.tgz → распаковать в rust\vendor\pdfium
#    (нужен rust/vendor/pdfium/bin/pdfium.dll)

# 4. Проверить распознавание на тестовом PDF
cargo run --manifest-path rust\Cargo.toml -p dctools-pdf -- .\тест.pdf --dpi 300
```

## Следующие шаги

1. Прогнать `dctools-pdf` на реальном PDF «Честного знака», сверить коды с
   Python-версией (`decode_pdf_codes`), добавить фикстуру и тест.
2. Перенести объединение PDF: `merge_pdf_pages` (страницы, поворот, закладки).
3. `dctools-labels`: zint как внешний процесс, XLSX.
4. `dctools-feedback` и `dctools-update`, затем UI (Tauri 2 или iced).

## Что мешает

- `.github/workflows/rust.yml` создан локально, но не пушится: у gh-токена нет
  scope `workflow`. Дома выполнить `gh auth refresh -s workflow` и закоммитить
  файл — CI начнёт проверять Rust.
