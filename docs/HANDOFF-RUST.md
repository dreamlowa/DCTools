# Передача: продолжение дома

Обновлено 2026-12-25. Текущая ветка работы — **`rust-3.0`**. Прочитай файл целиком
перед первой командой.

## 0. Что сделать первым делом дома

```powershell
git pull --ff-only
git branch --show-current     # ожидается rust-3.0
git log -1 --oneline          # ожидается 2591e66 или новее
cargo test --manifest-path rust\Cargo.toml
```

Ожидается: ветка `rust-3.0`, последний известный коммит —
`2591e66` («3.0.0: масштаб 1.4x, шрифты Inter и JetBrains Mono, новая
иконка и каркас модалок»). Если ветка другая: `git switch rust-3.0`.

**Текущий план по модалкам и бинарнику:** `docs/PLAN-3.0-MODALS.md`
(обновлён 2026-12-25; читать перед продолжением).

## 1. Ветки проекта

| Ветка | Назначение |
|-------|------------|
| `main` | Python/Qt-поставка, из неё собираются EXE и релизы (актуально 1.9.95) |
| `rust-2.0` | Rust-версия приложения (стабильная, актуально 2.0.9) |
| `rust-3.0` | **Текущая работа**: компактный редизайн 3.0.0 |
| `python-1.9.95` | Снимок релиза 1.9.95 (`e8a097f`) для отката/пересборки |

Правило: Rust-код — в `rust-2.0` / `rust-3.0`; Python и релизы — только в `main`.
Краткая версия — в `BRANCHES.md`.

## 2. Состояние Rust-версии

Крейты (`rust/crates/`):

| Крейт | Что умеет |
|-------|-----------|
| `dctools-core` | GS1 (контрольная цифра), даты этикеток, разбор кодов ЧЗ, CSV |
| `dctools-pdf` | Распознавание DataMatrix (pdfium + rxing), объединение PDF |
| `dctools-labels` | zint sidecar, PDF «код на страницу», сетка на A4, XLSX (10 листов) |
| `dctools-jasper` | PDF по Jasper-шаблонам `templates/jasperreports/*.jrxml` через Java-мост `jasper/target/dctools-jasper.jar` (JRE 17+; без Java — fallback на встроенную вёрстку) |
| `dctools-feedback` | Отчёт в MAX: текст, вложения, отправка |
| `dctools-update` | `update.json`, версии, скачивание, подмена EXE |
| `dctools-scan` | COM-порт сканера, построчное чтение кодов |
| `dctools-ui` | Приложение eframe: экраны и настройки; единые метрики UI — `dctools-ui/src/metrics.rs` |

Все высоты/отступы интерфейса (кнопки `CONTROLS_HEIGHT=30`, сайдбар
`NAV_ITEM_HEIGHT=29`, строки списков `ROW_HEIGHT=15`, подвал модалок
`MODAL_FOOTER_HEIGHT=48` и др.) заданы только в `metrics.rs` — правки
«сжать на пункт» делаются там, в одном месте.

Экраны приложения: Этикетки DataMatrix, Этикетка (одна), Быстрый DataMatrix,
Сканер, PDF → CSV, Объединение PDF, Конвертер, Журнал.

Этикетки (2026-12-28): экран «Этикетки DataMatrix» умеет рендерить 12
Jasper-шаблонов (переключатель «Движок рендера: Встроенный / Jasper»,
`AppPrefs.labels_jasper`): Java-мост `jasper/src/main/java/dctools/jasper/JasperRunner.java`
(`mvn -f jasper/pom.xml package` → `jasper/target/dctools-jasper.jar`,
шрифт JetBrains Mono через `fonts/jetbrains.xml`), поиск Java/JAR/шаблонов —
`dctools-jasper::{find_java,find_bridge,find_templates}` (env `DCTOOLS_JAVA`,
`DCTOOLS_JASPER_JAR`, `DCTOOLS_JASPER_TEMPLATES`). Превью 1:1 — реальный PDF
через pdfium, фоновый рендер с дебаунсом 350 мс. `rust/pack.ps1` кладёт
`dctools-jasper.jar` и `jasperreports\*.jrxml` в `output\rust-dctools`.

Конвертер: текстовые пары TXT → HTML, HTML → TXT, Markdown → TXT
(`dctools-core::convert`, без AGPL-зависимостей).

Настройки: `%APPDATA%\DCTools\rust-settings.json` (путь для сохранения, размер, DPI),
сохраняются при штатном закрытии окна. Недостающие значения дополняются из
общего `DCTools_config.json` Python-версии (`last_output_dir`,
`dm_label_size`); этот файл только читается и не перезаписывается.

Сборка и упаковка:

```powershell
rust\pack.ps1                     # release + pdfium.dll + zint.exe → output\rust-dctools
rust\pack.ps1 -BuildInstaller     # плюс установщик Inno (installer-rust.iss)
```

Упакованное приложение: `output\rust-dctools\DCTools-rust.exe`
(в заголовке окна — версия workspace, сейчас 3.0.0; иконка из
`icons/dc-tools-3-256.png`). Шрифты 3.0.0 — Inter и JetBrains Mono в
`ui/assets/fonts/`.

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

Сделано 2026-12-09: экран «Этикетка», экран «Конвертер» (текстовые пары),
чтение `DCTools_config.json`, упаковка (иконка, версия в заголовке,
`installer-rust.iss`, `pack.ps1 -BuildInstaller`), CI на actions v5.

Дальше:

1. **Остальные пары конвертации** — PDF → TXT (pdfium уже умеет текст),
   CSV/XLSX → HTML/TXT, изображения PNG ↔ JPG. Порядок: сначала без внешних
   крейтов, затем `rust_xlsxwriter` (уже в зависимостях `dctools-labels`).
2. **Проверить установщик** — `ISCC.exe installer-rust.iss`, установка,
   запуск `DCTools-rust.exe`, удаление; убедиться, что pdfium.dll и zint.exe
   попадают в `{app}`.
3. **Обновление из приложения** — ✅ сделано (единая кнопка «Обновить»,
   пропуск версии, перезапуск; через `update-rust.json`).
4. **Отчёт в MAX из UI** — ✅ сделано (экран `dctools-feedback`, токен не
   хранится в репозитории).
5. **Релиз Rust-версии** — ✅ сделано: 2.0.7, 2.0.8, 2.0.9 (тег ставить на
   коммит ветки `rust-2.0`, не `main` — см. §8).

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
- Shaded-jar `dctools-jasper`: нельзя класть собственный
  `jasperreports_extension.properties` без объединения — shade затирает штатный
  файл JasperReports (пропадают font extension, кириллица уходит в Helvetica).
  В `jasper/pom.xml` есть AppendingTransformer; тест
  `renders_real_pdf_when_java_is_available` проверяет `JetBrainsMono` в PDF.
- `pdfium.dll` не рядом с exe → `--pdfium`, `DCTOOLS_PDFIUM` или папка
  `rust/vendor/pdfium/bin`.
- `pack.ps1` должен быть с BOM (UTF-8), иначе PowerShell 5.1 не парсит кириллицу.
- PowerShell 5.1 показывает `cargo : ...` в stderr как ошибку — смотреть
  на `Finished`, а не на код возврата обёртки.
- eframe зафиксирован на 0.31: `rxing` требует `image = 0.25.8`, более новый
  eframe тянет 0.25.10 и ломает сборку.
- pdfium инициализируется в процессе один раз: два теста с `bind_pdfium`
  в одном бинарнике падают со `AlreadyInitialized` — сценарии объединять.

## 8. Обновление Rust-версии

- Манифест — `update-rust.json` в корне **ветки `rust-3.0`**:
  `https://raw.githubusercontent.com/dreamlowa/DCTools/rust-3.0/update-rust.json`.
  Поля: `version`, `url` (прямая ссылка на `dctools-rust_setup.exe`), `notes`.
  После слияния в `main` URL надо переключить на `main`.
- В приложении: «Справка → Проверить обновления…» (проверка при открытии),
  кнопки «Скачать и установить» (тихая установка, приложение закрывается) и
  «Скачать установщик в «Загрузки»»; «Справка → Скачать установщик…» делает
  то же без окна проверки.
- Для отладки манифест можно подменить переменной
  `DCTOOLS_UPDATE_MANIFEST=<url>` (например, локальный `http.server`).
- Установщик: `installer-rust.iss` + `rust\pack.ps1 -BuildInstaller`,
  Inno Setup 6 ищется в `%LOCALAPPDATA%\Programs\Inno` и стандартных путях;
  результат — `output\dctools-rust_setup.exe`.
- Выпуск: поднять версию в `rust/Cargo.toml` и `installer-rust.iss`, собрать
  `pack.ps1 -BuildInstaller`, тег `vX.Y.Z-rust` **на коммите ветки `rust-2.0`**
  (gh по умолчанию ставит тег на `main` — создавать тег вручную), релиз с
  `DCTools-rust.exe`, `dctools-rust_setup.exe`, `DCTools-rust-X.Y.Z.zip`.

