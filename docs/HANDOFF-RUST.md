# Передача: продолжение дома

Обновлено 2026-12-09. Текущая ветка работы — **`rust`**. Прочитай файл целиком
перед первой командой.

## 0. Что сделать первым делом дома

```powershell
git pull --ff-only
git branch --show-current     # ожидается rust
cargo test --manifest-path rust\Cargo.toml
```

Ожидается: ветка `rust`, последний коммит — про сканер/подпись веток,
**71 тест** зелёный. Если ветка другая: `git switch rust`.

## 1. Ветки проекта

| Ветка | Назначение |
|-------|------------|
| `main` | Python/Qt-поставка, из неё собираются EXE и релизы (актуально 1.9.95) |
| `rust` | **Текущая работа**: Rust-версия приложения |
| `python-1.9.95` | Снимок релиза 1.9.95 (`e8a097f`) для отката/пересборки |

Правило: Rust-код — только в `rust`; Python и релизы — только в `main`.
Краткая версия — в `BRANCHES.md`.

## 2. Состояние Rust-версии

Крейты (`rust/crates/`):

| Крейт | Что умеет |
|-------|-----------|
| `dctools-core` | GS1 (контрольная цифра), даты этикеток, разбор кодов ЧЗ, CSV |
| `dctools-pdf` | Распознавание DataMatrix (pdfium + rxing), объединение PDF |
| `dctools-labels` | zint sidecar, PDF «код на страницу», сетка на A4, XLSX (10 листов) |
| `dctools-feedback` | Отчёт в MAX: текст, вложения, отправка |
| `dctools-update` | `update.json`, версии, скачивание, подмена EXE |
| `dctools-scan` | COM-порт сканера, построчное чтение кодов |
| `dctools-ui` | Приложение eframe: экраны и настройки |

Экраны приложения: Этикетки DataMatrix, Быстрый DataMatrix, Сканер,
PDF → CSV, Объединение PDF, Журнал.

Настройки: `%APPDATA%\DCTools\rust-settings.json` (папка вывода, размер, DPI),
сохраняются при штатном закрытии окна.

Сборка и упаковка:

```powershell
rust\pack.ps1        # release + pdfium.dll + zint.exe → output\rust-dctools
```

Упакованное приложение: `output\rust-dctools\DCTools-rust.exe`.

## 3. Окружение (если новый ПК)

```powershell
winget install --id Rustlang.Rustup -e
winget install --id Microsoft.VisualStudio.2022.BuildTools -e `
  --override "--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
winget install --id Microsoft.WindowsSDK.10.0.26100 -e
rustup default stable
rustup component add rustfmt clippy rust-analyzer
```

`pdfium.dll` в git не хранится:

```powershell
New-Item -ItemType Directory -Force rust\vendor\pdfium | Out-Null
Invoke-WebRequest "https://github.com/bblanchon/pdfium-binaries/releases/latest/download/pdfium-win-x64.tgz" -OutFile "$env:TEMP\pdfium.tgz"
tar -xzf "$env:TEMP\pdfium.tgz" -C rust\vendor\pdfium
```

`zint.exe` лежит в корне репозитория.

## 4. Следующие задачи по порядку

1. **Экран «Этикетка»** — одна этикетка с полями (наименование, цена/EAN,
   дата, партия) без списка кодов; использует `dctools-labels`.
2. **Экран «Конвертер»** — перенос основных пар конвертации из Python
   (`converter.convert`): PDF → TXT/DOCX, XLSX → CSV и т.п.; начать с текстовых.
3. **Настройки ближе к Python** — прочитать `DCTools_config.json` (не перезаписывая
   чужие ключи), взять оттуда `output_dir` и `dm_label_size`.
4. **Упаковка** — иконка приложения, версия в заголовке окна, установщик Inno
   для `DCTools-rust.exe` (отдельно от Python-версии).
5. **CI** — обновить `actions/checkout` и `actions/cache` до v5 (убрать
   предупреждение о Node 20).

## 5. Правила

- Без AGPL: только pdfium (BSD-3) и/или `lopdf`/`printpdf`; PyMuPDF не переносим.
- `zint` — внешний процесс (GPL), не линкуем.
- Поведение файлов: по умолчанию «Загрузки», существующие не перезаписываются.
- Стиль: `cargo fmt` + `cargo clippy -D warnings`; тесты обязательны.
- Секреты (`feedback_token.txt`, `signing/`, `rust/vendor/pdfium/`) в git не попадают.
- Журнал: каждое сообщение пользователя — в `docs/chat-history.md`.

## 6. Быстрые команды

```powershell
cargo test --manifest-path rust\Cargo.toml
cargo fmt --manifest-path rust\Cargo.toml --all
cargo clippy --manifest-path rust\Cargo.toml --all-targets -- -D warnings
cargo run --manifest-path rust\Cargo.toml -p dctools-ui
rust\pack.ps1
```

## 7. Грабли

- `link.exe`/`kernel32.lib` не найдены → нет Build Tools с C++ или Windows SDK.
- `pdfium.dll` не рядом с exe → `--pdfium`, `DCTOOLS_PDFIUM` или папка
  `rust/vendor/pdfium/bin`.
- `pack.ps1` должен быть с BOM (UTF-8), иначе PowerShell 5.1 не парсит кириллицу.
- PowerShell 5.1 показывает `cargo : ...` в stderr как ошибку — смотреть
  на `Finished`, а не на код возврата обёртки.
- eframe зафиксирован на 0.31: `rxing` требует `image = 0.25.8`, более новый
  eframe тянет 0.25.10 и ломает сборку.
- pdfium инициализируется в процессе один раз: два теста с `bind_pdfium`
  в одном бинарнике падают со `AlreadyInitialized` — сценарии объединять.
