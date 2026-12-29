# AGENTS.md — память директора проекта DCTools

Это файл-память для ИИ-агентов проекта. Цель — чтобы каждый агент (и сам
директор) начинал сессию уже «в курсе» и с каждым разом работал лучше.
Обновляй его при обнаружении несоответствий или новых норм.

## Кодовая карта (устарело? — обнови)

| Файл | Назначение |
|------|-----------|
| `main.py` | Точка входа GUI-приложения |
| `gui.py` | Tkinter-интерфейс: страницы-разделы, меню, обработка событий (~10000 строк, стараться НЕ раздувать) |
| `converter.py` | Чтение PDF→CSV, генерация этикеток, GS1/GTIN-валидация, XLSX |
| `converter_utils.py` | **Чистая логика конвертации файлов** (30 пар), хелперы кириллицы в PDF, `CONV_SUPPORTED`, `gs1_check_digit` (единая контрольная цифра GS1 mod 10) |
| `label_dates.py` | Чистая логика дат этикеток: валидация и нормализация |
| `label_specs.py` | Размеры этикеток и масштаб DataMatrix |
| `installer.iss` | Установщик Inno Setup: версия, иконка, запись в «Удаление программ». В `[Code]`: `InitializeSetup` (проверка версии через реестр), `SafeCloseDCTools`/`PrepareToInstall` (мягкое+жёсткое завершение процесса), `RefreshShortcuts` (ярлыки в т.ч. OneDrive), `InitializeUninstall`/`CurUninstallStepChanged` (удаление настроек по выбору) |
| `DCTools.spec` | PyInstaller-спецификация основного EXE (`DCTools.exe`) |
| `icons.py` | Реестр иконок навигации и кэш PhotoImage |
| `icons/` | PNG-ассеты логотипа и превью (`dc-tools-256.png` и др.) |
| `centrdelfin.ico` | Мультиразмерный ICO (16–256 px) из `DC-Tools-logo-grid.svg`; лежит в корне, копируется установщиком в `{app}`, используется для иконки EXE и ярлыков |
| `scanner.py` | Приём объединённого сканера (клавиатура / COM) |
| `scanner_devices.py` | Обнаружение COM-портов и HID-устройств |
| `scanner_diag.py` | Диагностика сканера |
| `feedback.py` | Отправка отчётов в MAX / на сервер отчётности (чистая логика, без Tk) |
| `feedback_server/` | Сервер отчётности: принимает отчёт, пересылает в MAX (токен MAX хранится на сервере). Запуск: `MAX_TOKEN=... MAX_USER_ID=... FEEDBACK_KEY=... python server.py` |
| `max_bridge.py`, `tools/max_poller.py`, `tools/max_reply.py`, `tools/max_deliver.py`, `tools/max_commands.py` | Приём заданий из MAX: поллер long-polling пишет сообщения владельца в `inbox/max-tasks.md` (в git не идёт), команды меню бота /task /status /help регистрирует `max_commands.py`, ответ в MAX — `python tools\max_reply.py "текст"`, доставка в MultiTool — `max_deliver.py` |
| `rust_release.py` | Ссылка на установщик Rust-версии из `update-rust.json` |
| `updater.py` / `updater_helper.py` | Самообновление через `update.json` на GitHub |
| `version.py` / `version_info.txt` | Единый источник версии `APP_VERSION` |
| `build_exe.ps1` | Сборка EXE (PyInstaller); подписывает `DCTools.exe` и `updater_helper.exe`, встроенный смоук-тест обновления; поддерживает `-FeedbackTokenFile`/`-FeedbackIdFile` для встраивания токена MAX и ID получателя |
| `.github/workflows/ci.yml` | CI: автотесты на push, автосборка при теге |
| `tests/` | Юнит-тесты (unittest): `test_gui.py` (в т.ч. `SelectTabTests` — переключение вкладок, стартовая страница), `test_converter_utils.py`, `test_converter.py`, `test_label_dates.py`, `test_label_specs.py`, `test_updater.py`, `test_feedback.py`, `test_feedback_advanced.py`, `test_feedback_server.py`, `test_scanner.py`, `test_config_files.py`, `test_max_setup.py` |
| `tools/update_smoke_test.py` | Смоук-тест обновления: helper реально заменяет EXE и запускает его |
| `rust/` | Rust-workspace: `crates/dctools-core` (GS1, даты, коды ЧЗ), `dctools-ui` (интерфейс, обновления; единые метрики UI — `dctools-ui/src/metrics.rs`), `dctools-jasper` (PDF по Jasper-шаблонам через Java-мост), CI `.github/workflows/rust.yml` |
| `jasper/` | Java-мост JasperReports 6.20 (`dctools-jasper.jar`, `JasperRunner`): рандерит `templates/jasperreports/*.jrxml`; сборка `mvn -f jasper/pom.xml package`; шрифты — font extension `fonts/jetbrains.xml` (объединяется в jar AppendingTransformer) |
| `rust/publish_binary.ps1` | Сборка и публикация бинарной (не релизной) версии `DCTools-rust.exe` + `update-binary.json` в ветку `rust-binary` без установщика и GitHub Release |
| `docs/chat-history.md` | Журнал запросов и результатов: дополнять каждое сообщение |
| `.prettierrc.json`, `rustfmt.toml`, `.editorconfig` | Единый стиль: Prettier + rustfmt |

## Локальные нормы (что принято в этом репозитории)

- **Сначала превью — потом реализация:** перед изменениями интерфейса,
  вёрстки, макетов или интеграцией нового поведения сначала показать
  пользователю превью/макет и описать предлагаемое решение, затем дождаться
  его явного разрешения. Только после разрешения писать код, собирать и
  внедрять. Молчание или отсутствие возражений не считать согласием.
- **Завершил задачу — коммить и пушь сам:** после выполнения запроса и
  финальных проверок (fmt/clippy/test, живая проверка) закоммитить изменения
  в текущую ветку и отправить в `origin`, не дожидаясь отдельного напоминания
  пользователя. Исключение — пользователь явно попросил не коммитить/не пушить
  или работа ещё не завершена.
- Rust-работа: сначала прочитать `docs/HANDOFF-RUST.md` — там состояние,
  окружение, задачи с критериями и грабли.
- Rust-часть: `cargo test --manifest-path rust\Cargo.toml`, стиль —
  `cargo fmt --manifest-path rust\Cargo.toml --all`; CI гоняет fmt/clippy/test.
- UI-правило (Rust): подписи всех полей — **только сверху**, без двоеточия,
  через `crate::progress::labeled_field`; подписи слева не возвращать. У каждого
  поля/выпадающего списка должна быть подпись по смыслу: формат даты —
  `date_format_combo` с иконкой `calendar`, размер шрифта — `font_size_combo` с
  иконкой `font-size`, жирное начертание — `icon_toggle(..., "bold", ...)`.
  Иконки с полями — в одной рамке через `icon_combo`; пути — через `path_frame`.
  Шапка и подвал модалок оформляются одинаково: заливка и разделительная линия
  от края до края и до нижней границы окна (через `modal_footer`, без боковых
  отступов и без незакрашенной полоски снизу).
- Каждое сообщение пользователя фиксируется в `docs/chat-history.md`.
- Задания из MAX пишутся в `inbox/max-tasks.md` (поллер `tools\max_poller.py`,
  запускается при входе в систему) и дублируются в чат MultiTool через
  UI-автоматизацию `tools\max_deliver.py`. Вложения (скриншоты, файлы)
  скачиваются в `inbox/files/` и указываются в тексте задания. В начале сессии
  проверять `inbox/max-tasks.md`: задания со статусом «новое» выполнить, ответ
  отправить в MAX командой `python tools\max_reply.py "текст"` (или `--file`),
  статус поменять на «выполнено».
- Файлы MAX-моста (`max_bridge.py`, `tools\max_*.py`, `rust_release.py`) есть
  во всех рабочих ветках (`main`, `rust-2.0`, `rust-3.0`); при переносах/слияниях их не удалять.
  Рабочая копия по умолчанию — `rust-3.0` (см. `BRANCHES.md`).
- **Каждое изменение — новый релиз:** после любого завершённого исправления
  или изменения, прошедшего проверки, обязательно поднимать patch-версию,
  обновлять `update-rust.json` и публиковать новый GitHub Release с установщиком;
  не оставлять исправления только в ветке. Исключение — явный запрет
  пользователя.
- Бинарная (не релизная) сборка обновляется через приложение без установщика и
  GitHub Release: `rust\publish_binary.ps1` собирает EXE с `DCTOOLS_BUILD_ID`
  и публикует его с `update-binary.json` в ветку `rust-binary`; версия такой
  сборки показывается как `<версия>-binary.<id>` с пометкой «Бинарная сборка ·
  не релиз».
- Проверочные команды для MultiTool (fmt/clippy/test) завершать явным кодом
  возврата: после каждого `cargo ...` сохранять `$LASTEXITCODE` и в конце
  `if (...) { exit 1 } else { exit 0 }`. Иначе Windows PowerShell 5.1 при
  `2>&1 | Select-String` со stderr cargo выдаёт код 1, и MultiTool ставит
  ходу статус «Проверка не пройдена».
- Запуск: `python main.py`. Тесты: `python -m unittest discover -s tests -v`.
- На приветствие пользователя («привет») — обязательный чек-ин: просмотреть
  память/AGENTS.md на незавершённые задачи, сделать `git fetch` + `git status`,
  при отставании от origin — `git pull --ff-only`, прогнать тесты и кратко
  доложить: текущая версия, что осталось доделать, состояние последнего релиза.
- Сборка EXE: `pwsh -ExecutionPolicy Bypass -File .\build_exe.ps1`.
- Подпись кода (для развёртывания в организации): сертификат создаёт
  `.\tools\make_signing_cert.ps1` (самоподписанный, `signing/` в .gitignore,
  PFX и пароль из репозитория не коммитить). Подписанная сборка:
  `.\build_exe.ps1 -PfxPath signing\dctools-codesign.pfx -BuildInstaller`
  (пароль берётся из `$env:DC_TOOLS_PFX_PASSWORD`). На ПК без установленного
  сертификата статус подписи — `UnknownError`, это нормально; предупреждение
  SmartScreen уходит только при раздаче файлов без метки «из интернета»
  (сетевая папка, GPO/Intune).
- После КАЖДОЙ сборки нового EXE обязательно прогнать тест обновления:
  `python tools/update_smoke_test.py` — он проверяет, что helper реально
  заменяет EXE, запускает его и пишет «ok». Релиз без зелёного теста
  обновления не публиковать (иначе пользователи получают «не обновилась»).
- Изменяя логику, ДОБАВЬ/ОБНОВИ юнит-тесты — тесты должны оставаться зелёными.
- НЕ подделывай тесты под код: если тест ломается, почини код или обнови тест по смыслу.
- Чистая логика — в модулях (converter_utils), а не в `gui.py`; UI-обёртки — в `gui.py`.
- Не коммить runtime-артефакты: `dist/`, `build/`, `*.log`, `.venv-build/`.
- Версия поднимается и согласуется во всех местах перед релизом.
- Кодировка исходников — UTF-8; комментарии на русском, где пишешь для себя/команды.
- Токен MAX и ID получателя не коммитить (в .gitignore: `feedback_token.txt`,
  `feedback_user_id.txt`); для сборки с ними используется
  `.\build_exe.ps1 -FeedbackTokenFile feedback_token.txt -FeedbackIdFile feedback_user_id.txt`.
- Секреты не попадают в репозиторий: `signing/` (PFX) и файлы токенов — в .gitignore.

## Самокоррекция

1. Если кодовая карта выше устарела — обнови её: добавь/поправь строки таблицы.
2. Если пользователь дал норму о том, как вести работу в этом проекте — запиши её
   в «Локальные нормы», чтобы будущие сессии её наследовали.
3. Если обнаружил повторяющуюся задачу — оформи её как скилл (skill-creator),
   чтобы агенты переставали каждый раз «переизобретать» решение.

## Система ежедневного обучения (директор обязан каждый раз)

1. В конце работы — сохрани в долговременную память (memory tool) 1-2 факта:
   что нового в DCTools, какие решения приняты, какие ошибки находены.
2. Проверь, не пора ли создать/обновить скилл под повторяющийся процесс.
3. Делегируй профильные задачи агентам из `agent/dctools-*.md` через Task-tool
   с чётким заданием, вместо того чтобы делать всё самому.
4. Подведи итог сессии кратко и предложи план дальше.

## Команда агентов (штат директора)

- `dctools-architect` — архитектура, выделение модулей, чистота кода.
- `dctools-tester` — юнит-тесты, регрессии, покрытие.
- `dctools-reviewer` — ревью перед коммитом/релизом, поиск багов/утечек.
- `dctools-researcher` — изучение лучших практик агентов и технологий.
- `dctools-docs` — README/CHANGELOG/лицензии.
- `dctools-release` — сборка EXE, релизы, обновление через приложение.