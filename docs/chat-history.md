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
