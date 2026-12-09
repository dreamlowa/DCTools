# История чата DCTools

Краткая запись запросов и результатов — по одной записи на сообщение.

## 2026-12-08

- **Переименование DMTools → DCTools.** Переименована спецификация сборки
  (`DMTools.spec` → `DCTools.spec`), обновлены `build_exe.ps1`, README,
  AGENTS.md, подпись в `gui.py`, docstring `secret_obfuscator.py`; исторические
  записи CHANGELOG и детект старых ярлыков оставлены намеренно.
  Выпущена **1.9.94** (EXE + установщик, smoke-тест обновления пройден).
- **Подключение инструментов ровного кода.** Установлены Rust 1.100.1,
  rustfmt/clippy/rust-analyzer, Prettier 3 (глобально), расширения VS Code
  `rust-lang.rust-analyzer` и `esbenp.prettier-vscode`. Добавлены
  `.prettierrc.json`, `.prettierignore`, `.editorconfig`, `rustfmt.toml`.
- **Старт Rust-миграции, этап 0.** Создан workspace `rust/` с `dctools-core`:
  контрольная цифра GS1 и проверка/нормализация дат этикеток, юнит-тесты;
  CI `.github/workflows/rust.yml` (fmt, clippy, test).
- **Инструменты.** Rust 1.100.1 (MSVC), Visual Studio Build Tools 2022 с C++,
  Windows SDK 10.0.26100, rustfmt/clippy/rust-analyzer, Prettier 3 и расширения
  VS Code; конфиги стиля в корне.
- **Этап 0 Rust готов.** cargo test — 25 тестов OK, clippy без предупреждений,
  fmt чистый. Коммит 478eb4e отправлен в origin.
- **Ограничение push.** CI-файл .github/workflows/rust.yml не уходит: у токена
  gh нет scope workflow — нужен gh auth refresh -s workflow.
- **Pause по просьбе пользователя** (рабочий ПК, конец дня): зафиксирован
  этап 1 — crate dctools-pdf (pdfium + rxing, CLI), pdfium.dll скачивается
  локально; передача и следующие шаги — в docs/HANDOFF-RUST.md.
- **Полная передача для дома** оформлена в `docs/HANDOFF-RUST.md`:
  состояние, установка окружения с нуля, задачи T1–T5 с критериями приёмки,
  грабли и открытый блокер со scope `workflow`.

- **Этап 1 (дом):** установлено окружение с нуля (Rust 1.100.1, Build Tools 2022 C++, rustfmt/clippy), скачан pdfium.dll. T1 выполнен: CLI dctools-pdf распознал те же 3 DataMatrix-кода, что Python-декодер; добавлены фикстура и интеграционный тест (пропуск без dll); CLI получил --csv и коды возврата (0/1/2/3); clippy/fmt чистые; CI rust.yml запушен (блокер со scope workflow закрыт — scope уже был).
- **Этап 2 T2 (дом):** в dctools-pdf добавлен модуль merge_pdf_pages — сборка PDF из
  страниц через pdfium (поворот 0/90/180/270, закладки по файлам, уникальное
  имя результата  (2)), юнит-тесты (2) и интеграционные (2, пропуск без dll);
  фикстуры merge-a-2p/merge-b-2p. clippy/fmt чистые, запушено (cdf55f8).
- **Проверка после пулла.** fmt и clippy (`-D warnings`) чистые, `cargo test`
  — 30 тестов OK (25 core, 5 pdf), Python-набор — OK; последние прогоны CI
  (CI и Rust) в GitHub — success.
- **T3a/T3b (Rust).** Крейт `dctools-labels`: обёртка `zint.exe`
  (`-b DATAMATRIX --gs1 --gssep --square`), генерация PDF «один код — страница A4»
  на printpdf; замкнутый тест «код → zint → PDF → распознавание pdfium+rxing»
  проходит. Всего 34 теста Rust, clippy/fmt чистые.
- **T3c/T3d (Rust).** `dctools-labels`: сетка этикеток на A4 (`grid.rs`,
  `sheet.rs`, 18 этикеток 58×40 на лист, подписи и обрезка по ячейке) и
  XLSX-выгрузка на 10 листов (`xlsx.rs`, `rust_xlsxwriter`, режимы `\x1d`
  и `\u001d`). Тест «20 этикеток → 2 страницы → все коды распознаны».
  Всего 45 тестов Rust, clippy/fmt чистые.
- **T4a (Rust).** Крейт `dctools-feedback`: текст отчёта, проверка вложений,
  multipart-загрузка и отправка сообщения ботом MAX (`ureq`). Сетевые вызовы
  не тестируются, чистая часть покрыта 6 тестами. Всего 51 тест, clippy/fmt
  чистые.
- **1.9.95.** В генерацию этикеток добавлены размеры 20×20 и 15×15 мм; проверено генерацией PNG и распознаванием DataMatrix.
- **T4b (Rust).** Крейт `dctools-update`: разбор `update.json`, номер версии
  `major.minor.patch` и сравнение (1.9.94 < 1.9.95 < 1.9.10), проверка
  обязательных полей. 5 тестов; всего 56 тестов Rust, clippy/fmt чистые.
- **T4b закрыт.** `dctools-update`: скачивание обновления (`ureq`), проверка
  сигнатуры `MZ`, замена EXE с повторами при занятости файла; 8 тестов.
  Всего 59 тестов Rust, clippy/fmt чистые.
- **T5 начат.** Крейт `dctools-ui` (eframe 0.31, чистый Rust): два экрана —
  «Этикетки DataMatrix» (CSV, размеры 30×20/25×25/20×20/15×15, даты, партия,
  папка вывода) и «PDF → CSV» (DPI, папка вывода). Приложение запускается,
  кириллица работает; данные — через `dctools-labels`/`dctools-pdf`. Добавлена
  запись CSV в `dctools-core`. Всего 64 теста Rust, clippy/fmt чистые.
- **T5: объединение PDF в Rust-приложении.** Экран «Объединение PDF»
  (список файлов, удаление, папка вывода), `merge_pdf_files` в `dctools-pdf`,
  тест «2 файла по 2 страницы → 4 страницы и 4 кода». Всего 64 теста,
  clippy/fmt чистые.
- **T5: журнал и упаковка Rust-приложения.** Экран «Журнал», скрипт
  `rust/pack.ps1` (release-сборка, pdfium.dll и zint.exe рядом), проверен
  запуск `output/rust-dctools/DCTools-rust.exe`. Исправлено: pack.ps1
  сохраняется с BOM — PowerShell 5.1 иначе не парсит кириллицу.
- **T5: быстрый DataMatrix и настройки.** Экран «Быстрый DataMatrix» (код
  вставляется текстом, без CSV) и сохранение настроек в
  `%APPDATA%\DCTools\rust-settings.json` (папка вывода, размер, DPI) при
  штатном закрытии. Всего 67 тестов, clippy/fmt чистые.

## 2026-12-09

- **Ветки.** Созданы `rust` и `python-1.9.95`; описаны в `BRANCHES.md` и
  README, в приложении подпись «Rust-версия · ветка rust». Текущая работа — в
  `rust`; коммиты `36f02dd` (сканер и подпись ветки) и `73a3b3d` (передача).
- **Сканер (Rust).** Крейт `dctools-scan` (COM-порт, построчное чтение,
  `extract_codes`) и экран «Сканер»: выбор порта/скорости, подключение, список
  кодов, сохранение CSV. Всего 71 тест.
- **Передача на дом.** Обновлён `docs/HANDOFF-RUST.md`: ветки, состояние
  71 теста, экраны, упаковка, задачи 1–5 по порядку, окружение и грабли.
  Дома: `git pull`, `git switch rust`, `cargo test`.
- **Коммит и план на дом (запрос «поехал домой»).** Текущая работа закоммичена
  и запушена в `rust` (`36f02dd` — сканер и подпись ветки, `73a3b3d` —
  передача); план задач 1–5 — в `docs/HANDOFF-RUST.md`, раздел 4. Журнал
  починен после порчи PowerShell-бэктиками в прошлых записях.
- **Синхронизация (запрос «гит-пулл и прочитай историю», «локальную сделай в
  соответствии с репозиторием»).** В origin появились ветки `main`, `rust`,
  `python-1.9.95`. Локальная `main` опережала на 2 домашних коммита T3
  (pdfium-реализация) и отставала на 13; эти коммиты в origin не входили —
  origin уже заменил их реализацией `dctools-labels`. Переключился на ветку
  `rust` (`git switch rust`, отслеживает origin/rust), домашние коммиты
  остались в reflog. На `rust` 71 тест зелёный.
- **Экран «Этикетка» (задача 1 передачи).** `SingleState` + вкладка «Этикетка»:
  код маркировки, наименование, цена/EAN, дата производства, годен до, партия,
  размер; генерация одной этикетки через `generate_sheet_pdf`. В
  `dctools-labels::LabelItem` добавлено поле `price` и строка «Цена/EAN: …»
  в вёрстке листа.
- **Экран «Конвертер» (задача 2).** Чистый модуль `dctools-core::convert`
  (`txt_to_html`, `html_to_text`, `markdown_to_text`, 6 тестов) и вкладка
  «Конвертер» с выбором пары TXT → HTML / HTML → TXT / Markdown → TXT,
  уникальным именем результата и папкой вывода.
- **Настройки из DCTools_config.json (задача 3).** `settings::shared_config_path`
  ищет файл рядом с exe и в текущей папке; `read_shared_config` только читает
  `last_output_dir` и `dm_label_size`, чужие ключи не трогает, файл не
  перезаписывается; `Settings::load_merged` дополняет пустые значения Rust.
  4 новых теста, включая проверку «файл не изменён».
- **Проверки (запрос «пройдём все проверки и править»).** `cargo fmt --check`
  чисто, `cargo clippy --all-targets -D warnings` — 0 замечаний, Rust-тесты:
  81 зелёный (34 core + 6 feedback + 13 labels + 1 render_decode + 2 pdf +
  1 decode_pdf + 1 labels_roundtrip + 2 merge + 4 scan + 9 ui + 8 update),
  Python: 212 тестов OK. Исправлять не потребовалось.
- **Упаковка (задача 4).** Версия workspace поднята до 1.9.95; заголовок окна —
  «DCTools 1.9.95 · Rust · ветка rust»; иконка приложения берётся из
  `icons/dc-tools-256.png` (`image` в зависимостях). Добавлен
  `installer-rust.iss` (отдельный AppId, `DCTools-rust.exe`, pdfium.dll и
  zint.exe из `output\rust-dctools`); в `rust\pack.ps1` — ключ
  `-BuildInstaller` (ищет ISCC.exe и собирает установщик).
- **CI (задача 5).** В `rust.yml` и `ci.yml` обновлены actions:
  `checkout@v5`, `cache@v5` — предупреждение о Node 20 уходит.
- **Новые пары конвертации.** `dctools-pdf::text::extract_text` — извлечение
  текста PDF через pdfium (`PdfPageText::all()`), ошибки `Open`/`Page`; тест
  `tests/text_extract.rs` генерирует PDF через printpdf и пропускается, если
  pdfium.dll не найден. В `dctools-core::convert` — `parse_csv_rows` (RFC 4180:
  кавычки, переносы внутри полей), `csv_to_text` (табы между ячейками) и
  `csv_to_html` (таблица с экранированием), 5 тестов. Экран «Конвертер»
  получил пары PDF → TXT, CSV → TXT и CSV → HTML: `ConverterKind` вырос до
  6 вариантов, `convert_file` обрабатывает PDF отдельной веткой через pdfium,
  а запись результата вынесена в `save_converted` с уникальным именем.
- **Проверки после новых пар.** `cargo fmt --check` и `clippy -D warnings` —
  чисто; все Rust-тесты: 87 зелёных (39 core + 6 feedback + 13 labels +
  1 render_decode + 2 pdf + 1 decode_pdf + 1 labels_roundtrip + 2 merge +
  4 scan + 9 ui + 8 update + 1 text_extract).
- **Оформление как в Python-версии (запрос «как был оригинал»).** Модуль
  `theme.rs`: четыре скина Sapphire (тёмный, светлый, графит, аврора), палитры
  из `ui/assets`, шрифт Segoe UI из системы, скругления 8/14, стили полей и
  кнопок, иконки Lucide через `egui_extras` («svg» + «image»). Шапка с
  логотипом, «DC Tools», версией `v1.9.95` и кнопкой смены скина; сайдбар с
  иконками, синей полосой и подсветкой активного пункта; цветной статус-бар.
  Скин сохраняется в `rust-settings.json` (поле `skin`).
- **Экран «Этикетки DataMatrix» доделан.** Добавлены цена/EAN, предпросмотр
  макета (DataMatrix-заглушка, поля, код), «Проверить коды» (повторы, длины),
  «Отчёт о партии» (CSV, количество, поля, PDF), шаблоны этикетки JSON
  (сохранить/загрузить), «Открыть папку» и «Печать» (Start-Process -Verb Print);
  коды читаются при выборе CSV и показываются на предпросмотре.
- **Проверки оформления.** fmt/clippy чисто, Rust-тесты зелёные (добавлен тест
  шаблона этикетки), экран проверен визуально.
- **Конвертер: все 30 пар.** Полный набор Python-пар вынесен в отдельный крейт
  `dctools-convert`: `Format`, `Pair`, таблица `PAIRS` (30 пар), `convert()`.
  DOCX читается и пишется своим кодом на `zip` (`word/document.xml`), XLSX —
  `calamine` + `rust_xlsxwriter`, PDF из текста и изображений — `printpdf`
  (картинки отдаются как RGBA через `printpdf::image_crate`, потому что крейт
  тянет `image` 0.24, а у нас 0.25), PNG ↔ JPG — `image`. Экран «Конвертер»
  переведён на `ConverterState.pair: dctools_convert::Pair`: список показывает
  все 30 пар, рядом подсказка «Результат: …» с путём по умолчанию.
- **Проверки конвертера.** fmt и clippy (`-D warnings`) чисто; 94 Rust-теста
  зелёные (39 core + 6 convert + 6 feedback + 13 labels + 1 render_decode +
  2 pdf + 1 decode_pdf + 1 labels_roundtrip + 2 merge + 4 scan + 10 ui +
  8 update + 1 text_extract).
- **Релиз конвертера.** Коммит `fb99481` («крейт dctools-convert с 30 парами»),
  `v1.9.95-rust` перезалит: `DCTools-rust.exe` 22 511 104 б и архив
  `DCTools-rust-1.9.95.zip` 13 711 680 б. Важно: `pack.ps1` архив не собирает,
  ZIP делается вручную (`Compress-Archive` из `output\rust-dctools`), иначе в
  релиз уходит старый архив.
- **Проверка экрана «Конвертер».** Синтетические клики computer-use до окна
  egui не доходят (одиночный, двойной, после `bring_to_front` — экран не
  меняется), поэтому список пар проверен тестом
  `pair_labels_are_unique_and_non_empty`: 30 непустых уникальных подписей.
- **Левый сайдбар не переключался (жалоба «навожу на пункт — не срабатывает»).**
  Причина в `nav_item`: строка регистрировалась с `Sense::click()` ДО иконки и
  подписи, дочерние виджеты оказывались выше по слою, и строка не получала ни
  наведение, ни клик. Воспроизведено headless-тестом `nav_item_switches_on_click`
  (обычная `ui.button` в той же последовательности событий нажимается, строка —
  нет). Исправлено: место резервируется с `Sense::hover()`, подсветка берётся из
  `ui.rect_contains_pointer(rect)`, а `ui.interact(rect, id, Sense::click())`
  создаётся ПОСЛЕ содержимого — строка стала верхней в hit-testing. Версия 1.9.96.
