# Передача: продолжение работы дома

Обновлено 2026-12-09. Этот файл — единственная точка входа:
прочитай его целиком перед первой командой.

## 0. Чек-ин в начале сессии

```powershell
git pull --ff-only
cargo test --manifest-path rust\Cargo.toml
```

Ожидается: ветка `main`, последний коммит — про проверки/журнал, 30 тестов
Rust зелёные. Если тесты не собираются — смотри раздел 2
(окружение) и раздел 8 (грабли).

## 1. Состояние проекта

- **Python-версия DCTools 1.9.94** — рабочая поставка, релиз на GitHub
  (`dreamlowa/DCTools`), EXE + установщик. Её не ломаем.
- **Rust-миграция** идёт параллельно в `rust/`, на поставку пока не влияет.
- **Этап 0 — готов**: `dctools-core` (GS1, даты, коды ЧЗ, CSV), 25 тестов.
- **Этап 1 (T1) — готов**: `dctools-pdf` распознаёт DataMatrix, CLI с `--csv`
  и кодами возврата, фикстура и интеграционный тест.
- **Этап 2 (T2) — готов**: сборка PDF из страниц (поворот, закладки,
  уникальное имя), юнит- и интеграционные тесты.
- **CI** `.github/workflows/rust.yml` работает: fmt, clippy, test — зелёные.
- **T3 — сделано**: `dctools-labels` — zint sidecar, PDF «код на страницу»,
  сетка этикеток на A4, XLSX на 10 листов; замкнутые тесты распознавания.
- **T4a — сделано**: `dctools-feedback` (MAX: отчёт, вложения, отправка).
- **T4 — сделано**: `dctools-feedback` (MAX) и `dctools-update` (update.json,
  сравнение версий, скачивание, проверка `MZ`, подмена EXE).
- **T5 начат**: `dctools-ui` на eframe 0.31 (egui) — экраны этикеток и PDF → CSV;
  eframe 0.38 не подходит: `rxing` жёстко требует `image = 0.25.8`.
- **T5 продолжение**: добавлено объединение PDF (экран + `merge_pdf_files`).
- **Дальше**: журнал операций, упаковка Rust-EXE (pdfium.dll и zint.exe рядом).
- Последние коммиты: `6995fb9` (dctools-pdf + этот файл), `7f3820e` (журнал),
  `478eb4e` (этап 0), `0507158` (переименование в DCTools, 1.9.94).

## 2. Окружение с нуля (новый ПК)

```powershell
winget install --id Rustlang.Rustup -e
winget install --id Microsoft.VisualStudio.2022.BuildTools -e `
  --override "--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
winget install --id Microsoft.WindowsSDK.10.0.26100 -e
winget install --id OpenJS.NodeJS.LTS -e

# компоненты Rust и расширения VS Code
rustup default stable
rustup component add rustfmt clippy rust-analyzer
code --install-extension rust-lang.rust-analyzer
code --install-extension esbenp.prettier-vscode
npm.cmd install -g prettier
```

Проверка:

```powershell
rustc --version        # 1.100+
cargo --version
cargo test --manifest-path rust\Cargo.toml
```

Python-версия (нужна только для сверки и релизов):
`.\.venv-build\Scripts\python.exe -m unittest discover -s tests`.

## 3. pdfium (не хранится в git)

```powershell
New-Item -ItemType Directory -Force rust\vendor\pdfium | Out-Null
Invoke-WebRequest "https://github.com/bblanchon/pdfium-binaries/releases/latest/download/pdfium-win-x64.tgz" -OutFile "$env:TEMP\pdfium.tgz"
tar -xzf "$env:TEMP\pdfium.tgz" -C rust\vendor\pdfium
```

Нужен файл `rust/vendor/pdfium/bin/pdfium.dll`. CLI ищет его по
`--pdfium <путь>` или переменной `DCTOOLS_PDFIUM`.

## 4. Структура Rust-части

```
rust/
  Cargo.toml                 # workspace, члены: crates/*
  crates/dctools-core/       # чистая логика, без UI
    src/gs1.rs               # контрольная цифра GS1 (mod 10)
    src/gs1_ai.rs            # разбор AI, [01]…[21]…[91]…[92], усечённые коды
    src/dates.rs             # 4 формата дат, проверка и нормализация
    src/codes.rs             # CSV → коды, проверка структуры, дубликаты
  crates/dctools-pdf/        # PDF
    src/recognize.rs         # рендер pdfium + распознавание rxing
    src/merge.rs             # сборка PDF из страниц: поворот, закладки
    src/main.rs              # CLI: dctools-pdf <файл.pdf> [--dpi 300]
  README.md                  # кратко о workspace и этапах
```

## 5. Правила и ограничения (не нарушать)

- **Без AGPL**: PyMuPDF/mupdf не переносим. PDF — только pdfium (BSD-3) и/или
  `lopdf`/`printpdf`.
- **zint остаётся внешним exe** (GPL): вызываем процессом, не линкуем.
- **Совместимость конфига**: `DCTools_config.json` читается и пишется так же,
  как Python-версией; ключи не переименовывать.
- **Поведение файлов**: по умолчанию «Загрузки», выбор папки запоминается,
  существующие файлы не перезаписываются (суффикс `_1` или ` (2)`).
- **Стиль**: `cargo fmt` + `cargo clippy -D warnings`; Prettier для HTML/JS/MD.
- **Секреты не в git**: `feedback_token.txt`, `feedback_user_id.txt`,
  `signing/`, `rust/vendor/pdfium/`.
- **Python-версию не трогаем**, пока Rust не достигнет паритета.
- **Журнал**: каждое сообщение пользователя фиксируется в
  `docs/chat-history.md` (кратко: запрос → результат).

## 6. Задачи по порядку

### T1. Распознавание на реальном PDF — готово

1. Взять PDF «Честного знака» (можно сгенерировать Python-версией:
   вкладка «Этикетки DataMatrix» → PDF).
2. `cargo run -p dctools-pdf -- .\тест.pdf --dpi 300`.
3. Сверить с Python: `converter.decode_pdf_codes` (мягкий декодер) — набор
   кодов должен совпасть.
4. Добавить фикстуру (маленький PDF, 1–2 страницы) в
   `rust/crates/dctools-pdf/tests/fixtures/` и интеграционный тест,
   который пропускается, если `pdfium.dll` не найден (не ломать CI).
5. Отполировать CLI: код возврата при пустом результате, вывод `--csv`.

**Готово, когда**: на реальном PDF коды совпали с Python, тест зелёный,
`clippy` чистый.

### T2. Объединение PDF (порт `merge_pdf_pages`)

- Вход: список `(файл, индекс страницы, поворот)`.
- Сохранять закладки по файлам, поворот страницы, уникальное имя результата.
- Реализация: pdfium (импорт страниц) или `lopdf`; выбрать по результату
  эксперимента, зафиксировать в rust/README.
- Тест: собрать 2 PDF по 2 страницы → 3 страницы в нужном порядке и повороте.

### T3. Этикетки и XLSX

- `zint` внешним процессом (DataMatrix из `[01]…` строк).
- Вёрстка листа: pdfium/printpdf, размеры из `label_specs.py`.
- XLSX — `rust_xlsxwriter`.

### T4. Обратная связь и обновление

- `dctools-feedback`: отчёт в MAX напрямую (встроенный токен) и через
  `feedback_server`; ZIP/EML как в Python.
- `dctools-update`: `update.json`, скачивание, подмена EXE через helper.

### T5. UI

- Tauri 2 или iced — решить по итогам T1–T3; экраны повторяют Qt-версию:
  Этикетки DataMatrix, Быстрый DataMatrix, Сканер, PDF → CSV, Конвертер,
  Объединение PDF, Этикетка, Журнал.
- Единая папка вывода (`output_dir`), кнопка выбора папки в шапке.

## 7. Критерии паритета (когда можно думать о замене поставки)

- PDF → CSV: те же коды на тех же файлах, скорость не хуже.
- Объединение PDF: страницы/поворот/закладки совпадают.
- Этикетки: 1:1 по размерам и содержимому DataMatrix (сверить сканером).
- Конфиг читается без миграции; автообновление работает.

## 8. Грабли (уже наступали)

- `link.exe not found` → нет Build Tools с C++ или Windows SDK; поставить оба
  (раздел 2), перезапустить терминал.
- `kernel32.lib` не найден → отсутствует Windows SDK.
- `pdfium.dll` не рядом с exe → `--pdfium` или `DCTOOLS_PDFIUM`.
- Первая сборка `rxing` долгая (10+ минут) — это нормально.
- В GS1 AI: `00` — 18 цифр, `01`/`02` — 14. Ошибка здесь ломает разбор кода.
- Разделитель GS — `\u{1D}`, в CSV встречается как `\x1d`.
- PowerShell не поддерживает heredoc; файлы писать через инструменты записи.
- gh-токен без scope `workflow` не пушит `.github/workflows/*`.

## 9. Блокеры

Открытых нет: scope `workflow` выдан, CI-файл в репозитории и зелёный.

## 10. Быстрые команды

```powershell
cargo test --manifest-path rust\Cargo.toml
cargo fmt --manifest-path rust\Cargo.toml --all
cargo clippy --manifest-path rust\Cargo.toml --all-targets -- -D warnings
cargo run --manifest-path rust\Cargo.toml -p dctools-pdf -- .\тест.pdf
.\.venv-build\Scripts\python.exe -m unittest discover -s tests
```
