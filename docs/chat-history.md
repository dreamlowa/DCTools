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
