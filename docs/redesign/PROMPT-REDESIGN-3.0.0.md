РОЛЬ
Ты — senior fullstack-разработчик и UI-инженер. Твоя задача — переработать
дизайн существующего десктопного приложения «DC Tools 3.0.0» (Rust, ветка rust-3.0.0), сохранив весь функционал, но приведя интерфейс к компактному
плавающему окну размером 800×560 px (≈ четверть FullHD).

НЕ МЕНЯЙ бизнес-логику. Меняется только представление (layout, стили,
иерархия, состояния). Все существующие функции, обработчики, вызовы
бэкенда, форматы файлов, хоткеи и настройки должны продолжать работать
один-в-один.

═══════════════════════════════════════════════════════════════════
1. КОНТЕКСТ
═══════════════════════════════════════════════════════════════════

Существующее приложение: DC Tools 3.0.0 (Rust).
Назначение: генерация PDF-этикеток DataMatrix (маркировка товаров).
Экраны в сайдбаре:
  • Этикетки DataMatrix  (основной экран)
  • Этикетка
  • Быстрый DataMatrix
  • Сканер
  • PDF → CSV
  • Объединение PDF
  • Конвертер
  • Журнал

Основной экран «Этикетки DataMatrix» содержит:
  • выбор источника (файлы/папка, CSV/PDF/изображения)
  • размер этикетки (15×15, 20×15, 30×20 …)
  • расположение DataMatrix (по центру / слева / сверху)
  • дата производства, годен до, партия
  • код идентификации (авто/вручную)
  • настройки шрифта: начертание (обычный/жирный), формат даты, шрифт
  • путь сохранения
  • предпросмотр DataMatrix-этикетки
  • кнопки: Сгенерировать PDF (главная), Проверить коды, Журнал с КМ,
    Печать, Открыть папку, Сохранить шаблон, Загрузить шаблон
  • статус-бар

ПРОБЛЕМЫ текущего дизайна, которые нужно устранить:
  1. Окно развёрнуто на весь экран — нужно компактное плавающее окно.
  2. Форма растянута в пустоту: справа ~60% экрана пусто.
  3. Дублирование: версия показывается в 3 местах, путь сохранения — в 2.
  4. Тройная шапка: системный title bar + меню + внутренний хедер.
  5. В каждой строке данных повторяются «AA авто» и «B» — непонятно,
     к чему они относятся.
  6. Кнопки разного размера, «Печать» выглядит как неактивный текст,
     главный CTA спрятан внизу слева.
  7. Низкий контраст подписей и плоские поверхности (всё сливается).
  8. Предпросмотр маленький и стоит под формой, не WYSIWYG.

═══════════════════════════════════════════════════════════════════
2. ЦЕЛЬ РЕДИЗАЙНА
═══════════════════════════════════════════════════════════════════

Сделать компактное десктопное окно 800×560 px, которое:

  • выглядит как настоящая плавающая программа (рамка, title bar,
    кнопки свернуть / развернуть / закрыть);
  • целиком размещает форму + предпросмотр + действия без горизонтального
    скролла;
  • использует двухколоночную раскладку: слева форма, справа предпросмотр
    и блок действий;
  • имеет иконный сайдбар 44 px вместо текстового 224 px;
  • убирает все дубли (версия, путь сохранения, шапки);
  • поднимает контраст и вводит 3 уровня тёмной поверхности;
  • делает предпросмотр WYSIWYG (белая этикетка с DataMatrix по центру
    и подписью партии);
  • выстраивает иерархию кнопок: 1 главный CTA, 2 второстепенных,
    2 утилитарных.

═══════════════════════════════════════════════════════════════════
3. ДИЗАЙН-СПЕКА
═══════════════════════════════════════════════════════════════════

3.1. ЦВЕТА (CSS-переменные, использовать во всём проекте)

  --bg-window:      #0d1015   (фон окна)
  --bg-panel:       #13171f   (сайдбар, правая панель, статус-бар)
  --bg-card:        #181d27   (карточки формы)
  --bg-input:       #10141c   (инпуты, селекты, сегмент-контролы)
  --bg-input-hover: #161b26
  --border:         #262d3b   (обычные границы)
  --border-strong:  #344055   (границы кнопок, hover)
  --text-main:      #eef2f9
  --text-secondary: #a8b3c7   (подписи полей, вторичные)
  --text-muted:     #6f7b91   (хинты, placeholder)
  --accent:         #3b82f6
  --accent-hover:   #2563eb
  --accent-soft:    rgba(59,130,246,0.14)
  --success:        #22c55e
  --danger:         #ef4444

3.2. ТИПОГРАФИКА

  font-family: Inter, -apple-system, BlinkMacSystemFont, "Segoe UI",
               Roboto, sans-serif
  base:    12px / 1.35
  page-title:   12.5px / weight 650
  card-title:   10px   / uppercase / letter-spacing 0.07em / weight 650
  card-hint:    9.5px  / text-muted
  field-label:  10px   / text-secondary / weight 500
  input text:   11px
  helper:       9.5px  / text-muted
  statusbar:    9.5px  / text-muted
  tabular-nums для дат

3.3. РАЗМЕРЫ ОКНА И КОМПОНЕНТОВ (КРИТИЧНО)

  Окно:                старт 800 × 560, min 720 × 500, max 1100 × 720; grid тянется пропорционально, сайдбар фиксирован 44 px, правая колонка фиксирована 236 px
  Title bar:           30 px высота
  Кнопки окна:         38 × 30 px
  Сайдбар:             44 px ширина (только иконки 15×15 px)
  Навигационная иконка:32 × 32 px, radius 6px
  Контент-сетка:       grid-template-columns: 1fr 236px
  Карточка padding:    7px 9px 9px
  Gap между карточками:6px
  Input / select:      25 px высота, padding 0 7px, radius 5px
  Кнопка обычная:      25 px высота, padding 0 8px, radius 5px
  Кнопка-icon-only:    25 × 25 px
  Primary CTA:         30 px высота, width 100%
  Preview-stage:       132 px высота
  Label-preview 15×15: 104 × 104 px (белая)
  Label-preview landscape: 124 × 76 px
  DataMatrix SVG:      68 × 68 px (54 × 54 в landscape)
  Статус-бар:          20 px высота

3.4. СЕТКА И РАСКЛАДКА

  ┌──────────────────────────────────────────────────┐
  │ TITLE BAR (30px): DC Tools 2.0.9 — …    — □ ✕   │
  ├──────┬───────────────────────────────────────────┤
  │      │  ┌──── CARD: Источник ────┐  │  ПРАВАЯ  │
  │ SIDE │  │ [input][F][D][🗑]      │  │  ПАНЕЛЬ  │
  │ BAR  │  └────────────────────────┘  │  236px   │
  │ 44px │  ┌──── CARD: Параметры ───┐  │          │
  │      │  │ [Размер][Расположение] │  │ Preview  │
  │ 8    │  │ [Дата1][Дата2]         │  │ card     │
  │ ико- │  │ [Партия][Код идент.]   │  │ 132px    │
  │ нок  │  └────────────────────────┘  │          │
  │      │  ┌──── CARD: Оформление ──┐  │ Actions  │
  │      │  │ [Обычн][Жирн][Формат]  │  │ card     │
  │      │  │ [Путь сохранения][…]   │  │          │
  │      │  │ [Сохранить][Загрузить] │  │          │
  │      │  └────────────────────────┘  │          │
  ├──────┴───────────────────────────────────────────┤
  │ СТАТУС-БАР (20px): ● Готово к работе · v2.0.9  │
  └──────────────────────────────────────────────────┘

3.5. САЙДБАР (44 px, иконки 15×15, тултипы обязательны)

  Порядок сверху вниз:
    1. Этикетки DataMatrix (активен)
    2. Этикетка
    3. Быстрый DataMatrix
    4. [разделитель 1px]
    5. Сканер
    6. PDF → CSV
    7. Объединение PDF
    8. Конвертер
    9. Журнал
    [пружина]
    10. Настройки (внизу)

  Активный пункт: background accent-soft, color #93c5fd,
                 border 1px solid rgba(59,130,246,0.35).

3.6. КАРТОЧКИ ФОРМЫ (ровно 3 на основном экране)

  CARD 1 «Источник» (hint: CSV · PDF · изображения)
    row: input[flex:1] + btn[файл-иконка] + btn[папка-иконка]
         + btn-icon-only[корзина]
    helper под строкой с иконкой info (или success при загрузке)

  CARD 2 «Параметры и данные» (hint: Маска: ДД.ММ.ГГГГ)
    grid-2: [Размер, мм ▾] [Расположение DM ▾]
    grid-2: [Дата производства с иконкой календаря]
            [Годен до с иконкой календаря]
    grid-2: [Партия] [Код идентификации ▾]

  CARD 3 «Оформление и экспорт» (hint: Единые параметры)
    grid-3: [Начертание: сегмент-контрол Об./Жир.]
            [Формат даты ▾] [Шрифт ▾]
    Путь сохранения: input[monospace, flex:1] + btn[…]
    row: [Сохранить шаблон] [Загрузить шаблон] (flex:1 каждая)

3.7. ПРАВАЯ ПАНЕЛЬ (236 px)

  PREVIEW CARD
    card-header: [Предпросмотр] [15 × 15 мм]
    preview-stage (132px, сетка-точки на тёмном фоне)
      • dim-badge (top:5 right:5, 9px)
      • label-preview (белая этикетка, 104×104)
          – DataMatrix SVG строго по центру
          – label-text снизу: «LOT: …» (5.5px monospace)
    preview-meta: [1 этикетка / стр.] [Книжная]

  ACTIONS CARD
    btn-primary (30px, gradient, 100% ширина):
      Сгенерировать PDF
    actions-row (grid-2, gap 5px):
      Проверить | Журнал КМ
    actions-utility (border-top, 2 кнопки 23px):
      Печать | Папка

3.8. TITLE BAR

  height 30px, gradient #161b25 → #12161f,
  border-bottom 1px solid var(--border),
  слева: app-icon 16×16 (DC, синий градиент) + title
         «DC Tools 3.0.0 — Этикетки DataMatrix · ветка rust»
  справа: кнопки 38×30px: — □ ✕
          close при hover: bg #e11d48, color #fff

3.9. СТАТУС-БАР

  height 20px, padding 0 8px, font 9.5px.
  слева:  ● Готово к работе  (зелёная точка 5px)
  справа: v2.0.9 · rust

═══════════════════════════════════════════════════════════════════
4. ПОВЕДЕНИЕ И СОСТОЯНИЯ
═══════════════════════════════════════════════════════════════════

  • Input/select: hover → border-strong + bg-input-hover;
    focus → border accent + box-shadow 0 0 0 2px rgba(59,130,246,0.18).
  • Кнопки: hover → bg #252d3d, border #46546e.
  • btn-icon-only (корзина): hover → красный акцент (#fca5a5,
    border #5b2b2b, bg #2a1717).
  • Сегмент-контрол: активная половина bg #263042, color #fff.
  • При вводе партии → label-text в предпросмотре обновляется
    («LOT: —» → «LOT: <значение>»), жирность синхронизируется с
    переключателем.
  • Смена размера в dropdown → меняется dim-badge, card-hint
    предпросмотра и размеры label-preview
    (15×15 → 104×104; иначе → 124×76 landscape).
  • Загрузка файла → input источника заполняется, helper меняет
    иконку info → success (#22c55e), статус-бар → «Загружено N строк».
  • Очистка источника → всё возвращается в исходное состояние.
  • Свернуть/Развернуть: native поведение ОС.
  • Закрыть: запрос подтверждения, если есть несохранённые изменения.

═══════════════════════════════════════════════════════════════════
5. ЖЁСТКИЕ ОГРАНИЧЕНИЯ
═══════════════════════════════════════════════════════════════════

  1. Не менять API/структуры данных/формат PDF/CSV.
  2. Не удалять экраны из сайдбара, только сворачивать подписи до иконок
     (тултип обязателен).
  3. Не менять хоткеи и настройки пользователя.
  4. Сохранить текущую архитектуру (Rust: если egui/iced/druid —
     переверстать через нативные виджеты по этим размерам; если
     Tauri/WebView — применить этот CSS напрямую).
  5. Не вводить новых внешних зависимостей, если можно обойтись
     штатными средствами.
  6. Кросс-платформенность: Windows (основная), Linux/macOS — не сломать.
  7. Все размеры — в px (логических), не в em/rem, чтобы совпадало
     1:1 с дизайн-спекой.
  8. Никаких «улучшений» сверх спеки: если сомневаешься — спроси,
     не додумывай.
  9. Стек: egui 0.31.1 (eframe 0.31.1), Rust edition 2024. Верстать
     нативными виджетами egui, размеры в Vec2/f32, стили через
     Style/Visuals.

═══════════════════════════════════════════════════════════════════
6. КРИТЕРИИ ПРИЁМКИ (ACCEPTANCE)
═══════════════════════════════════════════════════════════════════

  [ ] Окно стартует в размере 800×560, центрировано на экране.
  [ ] Есть title bar с иконкой, названием и кнопками — □ ✕.
  [ ] Сайдбар 44 px, 8 иконок + разделитель + «Настройки» внизу,
      у всех тултипы, активный пункт подсвечен accent-soft.
  [ ] Форма состоит из 3 карточек, не больше; прокрутка (если есть)
      вертикальная и тонкая (6px), горизонтальной нет.
  [ ] Все инпуты/кнопки высотой 25 px; primary CTA — 30 px.
  [ ] Предпросмотр — белая этикетка с центрированным DataMatrix и
      подписью партии, реагирует на ввод партии и смену размера.
  [ ] Главный CTA «Сгенерировать PDF» — в правой колонке, синий градиент,
      width 100%.
  [ ] «Проверить коды» / «Журнал с КМ» — в ряд под CTA.
  [ ] «Печать» / «Открыть папку» — утилитарные, внизу, с border-top.
  [ ] Дубли устранены: версия — один раз (в title bar и/или статус-бар),
      путь сохранения — один раз (в карточке «Оформление и экспорт»).
  [ ] Нет тройной шапки: title bar → сразу контент.
  [ ] Контраст текста: --text-main на --bg-card ≥ 12:1; подписи
      --text-secondary — читаемы.
  [ ] Все hover/focus/active/disabled состояния работают.
  [ ] Функционал не регрессировал: сценарий «выбрать CSV → заполнить
      даты/партию → сгенерировать PDF» работает как раньше.
  [ ] Никаких изменений в API/форматах файлов/хоткеях.

═══════════════════════════════════════════════════════════════════
7. ФОРМАТ ОТВЕТА (DELIVERABLES)
═══════════════════════════════════════════════════════════════════

  Пришли результат в виде:

  1. КРАТКОЕ РЕЗЮМЕ (5–7 пунктов), что изменил.
  2. ПОЛНЫЙ КОД изменённых файлов (целиком, без «...» и сокращений):
     – структура окна (main window / app shell);
     – стили/CSS (если webview) или функции стилей (если egui/iced);
     – сайдбар;
     – 3 карточки формы;
     – правая панель предпросмотра и действий;
     – title bar и статус-бар;
     – обработчики состояний (hover/focus, обновление предпросмотра,
       размеры этикетки).
  3. СПИСОК ФАЙЛОВ, которые нужно заменить/добавить, с путями.
  4. ЧЕК-ЛИСТ по критериям приёмки (отметить, что выполнено).
  5. Известные ограничения / что не вошло в итерацию.

  Правила оформления кода:
    – без «// TODO» и заглушек;
    – комментарии только на неочевидных местах;
    – форматирование — стандартное для языка (rustfmt, prettier);
    – имена CSS-переменных/констант — как в дизайн-спеке.

═══════════════════════════════════════════════════════════════════
8. ЭТАЛОННЫЙ МАКЕТ
═══════════════════════════════════════════════════════════════════

  Считай приложенный HTML-файл (compact-window.html) эталоном
  пиксель-в-пиксель. Все размеры, цвета, отступы, радиусы,
  иерархия и состояния — брать оттуда. Если в ТЗ и в HTML есть
  расхождение — приоритет у HTML, но зафиксируй расхождение в
  разделе «Известные ограничения».

  Эталонный HTML (файл `docs/redesign/compact-window.html`, приведён полностью; в макете указано 2.0.9 — в приложении версия 3.0.0, версия выводится динамически):

```html
<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>DC Tools — компактное окно (≈ четверть экрана)</title>
<style>
  :root {
    --bg-window: #0d1015;
    --bg-panel: #13171f;
    --bg-card: #181d27;
    --bg-input: #10141c;
    --bg-input-hover: #161b26;
    --border: #262d3b;
    --border-strong: #344055;
    --text-main: #eef2f9;
    --text-secondary: #a8b3c7;
    --text-muted: #6f7b91;
    --accent: #3b82f6;
    --accent-soft: rgba(59, 130, 246, 0.14);
    --success: #22c55e;
    --radius-sm: 5px;
    --radius-md: 7px;
  }

  * { box-sizing: border-box; margin: 0; padding: 0; }

  html, body {
    height: 100%;
    font-family: Inter, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
    font-size: 12px;
    line-height: 1.35;
    -webkit-font-smoothing: antialiased;
    color: var(--text-main);
  }

  /* ===== РАБОЧИЙ СТОЛ (фон) ===== */
  body {
    background:
      radial-gradient(circle at 1px 1px, rgba(255,255,255,0.05) 1px, transparent 0) 0 0 / 22px 22px,
      radial-gradient(1200px 600px at 20% 10%, #1a2233 0%, transparent 60%),
      radial-gradient(900px 500px at 90% 90%, #16202e 0%, transparent 55%),
      #0a0d12;
    display: grid;
    place-items: center;
    overflow: hidden;
  }

  /* ===== ОКНО ПРИЛОЖЕНИЯ ===== */
  .window {
    width: 800px;
    height: 560px;
    background: var(--bg-window);
    border: 1px solid #2a3244;
    border-radius: 10px;
    box-shadow:
      0 30px 80px rgba(0, 0, 0, 0.65),
      0 8px 24px rgba(0, 0, 0, 0.5),
      0 0 0 1px rgba(255,255,255,0.03) inset;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    position: relative;
  }

  /* Рамка-подпись под окном */
  .window::after {
    content: "окно 800 × 560 px  ≈  четверть FullHD (1920 × 1080)";
    position: absolute;
    left: 50%;
    bottom: -26px;
    transform: translateX(-50%);
    font-size: 11px;
    color: #5b667a;
    white-space: nowrap;
    letter-spacing: 0.02em;
  }

  /* ===== TITLE BAR ===== */
  .titlebar {
    height: 30px;
    background: linear-gradient(180deg, #161b25, #12161f);
    border-bottom: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 0 0 8px;
    flex-shrink: 0;
    user-select: none;
  }

  .titlebar-left {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }

  .app-icon {
    width: 16px; height: 16px;
    border-radius: 4px;
    background: linear-gradient(135deg, #3b82f6, #1d4ed8);
    display: grid; place-items: center;
    font-size: 8px; font-weight: 800; color: #fff;
  }

  .title-text {
    font-size: 11.5px;
    font-weight: 550;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .title-text strong { color: var(--text-main); font-weight: 650; }

  .win-controls { display: flex; height: 30px; }

  .win-btn {
    width: 38px; height: 30px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: grid; place-items: center;
    cursor: pointer;
    transition: background 0.12s, color 0.12s;
  }

  .win-btn svg { width: 11px; height: 11px; }

  .win-btn:hover { background: rgba(255,255,255,0.06); color: var(--text-main); }
  .win-btn.close:hover { background: #e11d48; color: #fff; }

  /* ===== ТЕЛО ОКНА ===== */
  .body {
    flex: 1;
    display: grid;
    grid-template-columns: 44px 1fr;
    min-height: 0;
  }

  /* ===== САЙДБАР ===== */
  .sidebar {
    background: var(--bg-panel);
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 8px 0;
    gap: 3px;
    user-select: none;
  }

  .nav-icon {
    width: 32px; height: 32px;
    display: grid; place-items: center;
    border-radius: 6px;
    color: var(--text-secondary);
    cursor: pointer;
    transition: 0.12s;
    border: 1px solid transparent;
  }
  .nav-icon svg { width: 15px; height: 15px; }
  .nav-icon:hover { background: rgba(255,255,255,0.05); color: var(--text-main); }
  .nav-icon.active {
    background: var(--accent-soft);
    color: #93c5fd;
    border-color: rgba(59, 130, 246, 0.35);
  }

  .nav-sep { width: 22px; height: 1px; background: var(--border); margin: 4px 0; }
  .sidebar-spacer { flex: 1; }

  /* ===== КОНТЕНТ ===== */
  .content {
    display: grid;
    grid-template-columns: 1fr 236px;
    min-height: 0;
  }

  /* Левая колонка — форма */
  .form-pane {
    overflow-y: auto;
    padding: 8px 10px 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .form-pane::-webkit-scrollbar { width: 6px; }
  .form-pane::-webkit-scrollbar-thumb { background: #262d3b; border-radius: 3px; }

  .page-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 2px;
  }
  .page-title {
    font-size: 12.5px;
    font-weight: 650;
  }
  .badge-status {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 9.5px;
    padding: 2px 6px;
    border-radius: 999px;
    background: rgba(34, 197, 94, 0.12);
    color: #86efac;
    border: 1px solid rgba(34, 197, 94, 0.25);
  }
  .badge-status i {
    width: 5px; height: 5px; border-radius: 50%;
    background: var(--success); display: inline-block;
  }

  .card {
    background: var(--bg-card);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 7px 9px 9px;
  }

  .card-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 5px;
  }
  .card-title {
    font-size: 10px;
    font-weight: 650;
    text-transform: uppercase;
    letter-spacing: 0.07em;
    color: var(--text-secondary);
  }
  .card-hint { font-size: 9.5px; color: var(--text-muted); }

  .field-label {
    display: block;
    font-size: 10px;
    font-weight: 500;
    color: var(--text-secondary);
    margin-bottom: 3px;
  }

  .input, .select {
    width: 100%;
    height: 25px;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 0 7px;
    color: var(--text-main);
    outline: none;
    font-size: 11px;
    font-family: inherit;
    transition: border-color 0.12s, box-shadow 0.12s;
  }
  .input::placeholder { color: var(--text-muted); font-size: 10.5px; }
  .input:hover, .select:hover { border-color: var(--border-strong); background: var(--bg-input-hover); }
  .input:focus, .select:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px rgba(59, 130, 246, 0.18);
  }

  .grid-2 { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
  .grid-3 { display: grid; grid-template-columns: 1fr 1fr 1fr; gap: 6px; }
  .row { display: flex; gap: 5px; align-items: center; }
  .row .input { flex: 1; min-width: 0; }

  .btn {
    height: 25px;
    padding: 0 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-strong);
    background: #1d2330;
    color: var(--text-main);
    font-weight: 550;
    font-size: 10.5px;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
    transition: 0.12s;
  }
  .btn:hover { background: #252d3d; border-color: #46546e; }
  .btn svg { width: 12px; height: 12px; }

  .btn-icon-only {
    width: 25px; padding: 0; justify-content: center;
    color: var(--text-muted);
  }
  .btn-icon-only:hover { color: #fca5a5; border-color: #5b2b2b; background: #2a1717; }

  .helper {
    margin-top: 4px;
    font-size: 9.5px;
    color: var(--text-muted);
    display: flex; align-items: center; gap: 4px;
  }
  .helper svg { width: 10px; height: 10px; flex-shrink: 0; }

  .input-wrap { position: relative; display: flex; align-items: center; }
  .input-wrap svg {
    position: absolute; left: 6px; width: 11px; height: 11px;
    color: var(--text-muted); pointer-events: none;
  }
  .input-wrap .input { padding-left: 21px; font-variant-numeric: tabular-nums; }

  .segmented {
    display: inline-flex;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 1px;
    gap: 1px;
    height: 25px;
    width: 100%;
  }
  .segmented button {
    flex: 1; border: none; background: transparent;
    color: var(--text-secondary); border-radius: 3px;
    cursor: pointer; font-size: 10px; font-weight: 550;
    transition: 0.12s; font-family: inherit;
  }
  .segmented button.active { background: #263042; color: #fff; }

  .path-row { display: flex; }
  .path-row .input {
    border-top-right-radius: 0; border-bottom-right-radius: 0;
    border-right: none;
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: 10px; color: var(--text-secondary);
  }
  .path-row .btn { border-top-left-radius: 0; border-bottom-left-radius: 0; }

  .template-actions { display: flex; gap: 5px; margin-top: 5px; }
  .template-actions .btn { flex: 1; justify-content: center; }

  /* Правая колонка — превью и действия */
  .preview-pane {
    background: var(--bg-panel);
    border-left: 1px solid var(--border);
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    overflow-y: auto;
  }
  .preview-pane::-webkit-scrollbar { width: 6px; }
  .preview-pane::-webkit-scrollbar-thumb { background: #262d3b; border-radius: 3px; }

  .preview-card {
    background: var(--bg-card);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 7px 8px 8px;
  }
  .preview-card .card-header { margin-bottom: 5px; }

  .preview-stage {
    background:
      radial-gradient(circle at 1px 1px, #222834 1px, transparent 0) 0 0 / 11px 11px,
      #0e1218;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    height: 132px;
    display: grid;
    place-items: center;
    position: relative;
    overflow: hidden;
  }

  .label-preview {
    background: #ffffff;
    color: #0b0f14;
    width: 104px; height: 104px;
    border-radius: 2px;
    box-shadow: 0 5px 14px rgba(0, 0, 0, 0.55);
    display: flex; align-items: center; justify-content: center;
    position: relative;
    transition: width 0.2s, height 0.2s;
  }
  .label-preview.landscape { width: 124px; height: 76px; }

  .dm-svg { width: 68px; height: 68px; display: block; }
  .label-preview.landscape .dm-svg { width: 54px; height: 54px; }

  .label-text {
    position: absolute;
    bottom: 3px; left: 0; right: 0;
    text-align: center;
    font-size: 5.5px;
    font-weight: 600;
    letter-spacing: 0.02em;
    color: #1f2937;
    font-family: ui-monospace, monospace;
  }
  .label-text.bold { font-weight: 800; }

  .dim-badge {
    position: absolute;
    top: 5px; right: 5px;
    background: rgba(13, 16, 21, 0.85);
    border: 1px solid var(--border-strong);
    color: var(--text-secondary);
    font-size: 9px;
    padding: 1px 5px;
    border-radius: 3px;
  }

  .preview-meta {
    display: flex; justify-content: space-between;
    font-size: 9.5px; color: var(--text-muted);
    margin-top: 5px;
  }

  .actions-card {
    background: var(--bg-card);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 7px 8px 8px;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .btn-primary {
    height: 30px;
    width: 100%;
    border-radius: var(--radius-sm);
    border: 1px solid #60a5fa;
    background: linear-gradient(180deg, #3b82f6, #2563eb);
    color: #fff;
    font-size: 11.5px;
    font-weight: 650;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    box-shadow: 0 3px 10px rgba(37, 99, 235, 0.3);
    transition: 0.12s;
    font-family: inherit;
  }
  .btn-primary:hover { filter: brightness(1.08); }
  .btn-primary svg { width: 13px; height: 13px; }

  .actions-row { display: grid; grid-template-columns: 1fr 1fr; gap: 5px; }
  .actions-row .btn { justify-content: center; height: 25px; font-size: 10.5px; }

  .actions-utility {
    display: flex; gap: 5px;
    padding-top: 5px;
    border-top: 1px solid var(--border);
  }
  .actions-utility .btn {
    flex: 1; justify-content: center;
    height: 23px; font-size: 10px;
    background: transparent; border-color: var(--border);
    color: var(--text-secondary);
  }
  .actions-utility .btn:hover { color: var(--text-main); background: rgba(255,255,255,0.04); }

  /* ===== СТАТУС-БАР ===== */
  .statusbar {
    height: 20px;
    background: var(--bg-panel);
    border-top: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 8px;
    font-size: 9.5px;
    color: var(--text-muted);
    flex-shrink: 0;
  }
  .status-left { display: flex; align-items: center; gap: 5px; }
  .status-dot { width: 5px; height: 5px; border-radius: 50%; background: var(--success); }
</style>
</head>
<body>

  <!-- ===== ОКНО ===== -->
  <div class="window">

    <!-- TITLE BAR -->
    <div class="titlebar">
      <div class="titlebar-left">
        <div class="app-icon">DC</div>
        <div class="title-text"><strong>DC Tools 2.0.9</strong> — Этикетки DataMatrix · ветка rust</div>
      </div>
      <div class="win-controls">
        <button class="win-btn" title="Свернуть">
          <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.2"><line x1="2" y1="6" x2="10" y2="6"/></svg>
        </button>
        <button class="win-btn" title="Развернуть">
          <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.2"><rect x="2" y="2" width="8" height="8" rx="1"/></svg>
        </button>
        <button class="win-btn close" title="Закрыть">
          <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.2"><line x1="2.5" y1="2.5" x2="9.5" y2="9.5"/><line x1="9.5" y1="2.5" x2="2.5" y2="9.5"/></svg>
        </button>
      </div>
    </div>

    <!-- BODY -->
    <div class="body">

      <!-- SIDEBAR -->
      <aside class="sidebar">
        <div class="nav-icon active" title="Этикетки DataMatrix">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><path d="M14 14h3v3h-3zM19 14h2M14 19h2M19 19h2"/></svg>
        </div>
        <div class="nav-icon" title="Этикетка">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M4 6h16M4 12h16M4 18h10"/></svg>
        </div>
        <div class="nav-icon" title="Быстрый DataMatrix">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M13 2L3 14h7l-1 8 10-12h-7l1-8z"/></svg>
        </div>
        <div class="nav-sep"></div>
        <div class="nav-icon" title="Сканер">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M3 7V5a2 2 0 012-2h2M17 3h2a2 2 0 012 2v2M21 17v2a2 2 0 01-2 2h-2M7 21H5a2 2 0 01-2-2v-2"/><line x1="7" y1="12" x2="17" y2="12"/></svg>
        </div>
        <div class="nav-icon" title="PDF → CSV">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M14 2H6a2 2 0 00-2 2v16a2 2 0 002 2h12a2 2 0 002-2V8z"/><polyline points="14 2 14 8 20 8"/></svg>
        </div>
        <div class="nav-icon" title="Объединение PDF">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="8" y="2" width="8" height="4" rx="1"/><rect x="8" y="18" width="8" height="4" rx="1"/><path d="M12 6v12"/></svg>
        </div>
        <div class="nav-icon" title="Конвертер">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="17 1 21 5 17 9"/><path d="M3 11V9a4 4 0 014-4h14"/><polyline points="7 23 3 19 7 15"/><path d="M21 13v2a4 4 0 01-4 4H3"/></svg>
        </div>
        <div class="nav-icon" title="Журнал">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M4 4h16v16H4z"/><path d="M8 9h8M8 13h8M8 17h5"/></svg>
        </div>
        <div class="sidebar-spacer"></div>
        <div class="nav-icon" title="Настройки">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 00.33 1.82l.06.06a2 2 0 11-2.83 2.83l-.06-.06a1.65 1.65 0 00-1.82-.33 1.65 1.65 0 00-1 1.51V21a2 2 0 11-4 0v-.09a1.65 1.65 0 00-1-1.51 1.65 1.65 0 00-1.82.33l-.06.06a2 2 0 11-2.83-2.83l.06-.06a1.65 1.65 0 00.33-1.82 1.65 1.65 0 00-1.51-1H3a2 2 0 110-4h.09a1.65 1.65 0 001.51-1 1.65 1.65 0 00-.33-1.82l-.06-.06a2 2 0 112.83-2.83l.06.06a1.65 1.65 0 001.82.33h.09a1.65 1.65 0 001-1.51V3a2 2 0 114 0v.09a1.65 1.65 0 001 1.51 1.65 1.65 0 001.82-.33l.06-.06a2 2 0 112.83 2.83l-.06.06a1.65 1.65 0 00-.33 1.82v.09a1.65 1.65 0 001.51 1H21a2 2 0 110 4h-.09a1.65 1.65 0 00-1.51 1z"/></svg>
        </div>
      </aside>

      <!-- CONTENT -->
      <div class="content">

        <!-- ЛЕВАЯ КОЛОНКА -->
        <div class="form-pane">

          <div class="page-head">
            <div class="page-title">Этикетки DataMatrix</div>
            <span class="badge-status"><i></i> Готово</span>
          </div>

          <!-- Источник -->
          <section class="card">
            <div class="card-header">
              <span class="card-title">Источник</span>
              <span class="card-hint">CSV · PDF · изображения</span>
            </div>
            <div class="row">
              <input id="sourceInput" class="input" type="text" placeholder="Файл не выбран" readonly>
              <button class="btn" onclick="selectDemo()" title="Выбрать файлы">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M14 2H6a2 2 0 00-2 2v16a2 2 0 002 2h12a2 2 0 002-2V8z"/><polyline points="14 2 14 8 20 8"/></svg>
              </button>
              <button class="btn" onclick="selectDemo()" title="Выбрать папку">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M22 19a2 2 0 01-2 2H4a2 2 0 01-2-2V5a2 2 0 012-2h5l2 3h9a2 2 0 012 2z"/></svg>
              </button>
              <button class="btn btn-icon-only" title="Очистить" onclick="clearDemo()">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 01-2 2H8a2 2 0 01-2-2L5 6M10 11v6M14 11v6"/></svg>
              </button>
            </div>
            <div class="helper" id="sourceHelper">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="10"/><line x1="12" y1="16" x2="12" y2="12"/><line x1="12" y1="8" x2="12.01" y2="8"/></svg>
              Коды маркировки или таблицы: КМ / GTIN / Серия
            </div>
          </section>

          <!-- Параметры и данные -->
          <section class="card">
            <div class="card-header">
              <span class="card-title">Параметры и данные</span>
              <span class="card-hint">Маска: ДД.ММ.ГГГГ</span>
            </div>

            <div class="grid-2">
              <div>
                <label class="field-label">Размер, мм</label>
                <select id="sizeSelect" class="select" onchange="changeSize(this.value)">
                  <option value="15x15" selected>15 × 15 (квадрат)</option>
                  <option value="20x15">20 × 15</option>
                  <option value="30x20">30 × 20</option>
                </select>
              </div>
              <div>
                <label class="field-label">Расположение DM</label>
                <select class="select" title="Квадратная этикетка: DM строго по центру">
                  <option selected>По центру</option>
                  <option>Слева</option>
                  <option>Сверху</option>
                </select>
              </div>
            </div>

            <div class="grid-2" style="margin-top: 6px;">
              <div>
                <label class="field-label">Дата производства</label>
                <div class="input-wrap">
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="4" width="18" height="18" rx="2"/><line x1="16" y1="2" x2="16" y2="6"/><line x1="8" y1="2" x2="8" y2="6"/><line x1="3" y1="10" x2="21" y2="10"/></svg>
                  <input class="input" type="text" placeholder="ДД.ММ.ГГГГ">
                </div>
              </div>
              <div>
                <label class="field-label">Годен до</label>
                <div class="input-wrap">
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="4" width="18" height="18" rx="2"/><line x1="16" y1="2" x2="16" y2="6"/><line x1="8" y1="2" x2="8" y2="6"/><line x1="3" y1="10" x2="21" y2="10"/></svg>
                  <input class="input" type="text" placeholder="ДД.ММ.ГГГГ">
                </div>
              </div>
            </div>

            <div class="grid-2" style="margin-top: 6px;">
              <div>
                <label class="field-label">Партия</label>
                <input id="batchInput" class="input" type="text" placeholder="LOT-2026-01" oninput="updatePreviewText()">
              </div>
              <div>
                <label class="field-label">Код идентификации</label>
                <select class="select">
                  <option selected>Авто (из файла)</option>
                  <option>Вручную</option>
                </select>
              </div>
            </div>
          </section>

          <!-- Оформление и экспорт -->
          <section class="card">
            <div class="card-header">
              <span class="card-title">Оформление и экспорт</span>
              <span class="card-hint">Единые параметры</span>
            </div>

            <div class="grid-3">
              <div>
                <label class="field-label">Начертание</label>
                <div class="segmented">
                  <button class="active" id="btnRegular" onclick="setBold(false)">Об.</button>
                  <button id="btnBold" onclick="setBold(true)"><b>Жир.</b></button>
                </div>
              </div>
              <div>
                <label class="field-label">Формат даты</label>
                <select class="select">
                  <option selected>ДД.ММ.ГГГГ</option>
                  <option>ММ.ГГГГ</option>
                  <option>ГГММДД</option>
                </select>
              </div>
              <div>
                <label class="field-label">Шрифт</label>
                <select class="select">
                  <option selected>Авто</option>
                  <option>Моно</option>
                  <option>Condensed</option>
                </select>
              </div>
            </div>

            <div class="field-label" style="margin-top: 6px;">Путь сохранения</div>
            <div class="path-row">
              <input class="input" type="text" value="C:\Users\user\Downloads">
              <button class="btn">…</button>
            </div>

            <div class="template-actions">
              <button class="btn">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M19 21H5a2 2 0 01-2-2V5a2 2 0 012-2h11l5 5v11a2 2 0 01-2 2z"/><polyline points="17 21 17 13 7 13 7 21"/><polyline points="7 3 7 8 15 8"/></svg>
                Сохранить
              </button>
              <button class="btn">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M21 15v4a2 2 0 01-2 2H5a2 2 0 01-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>
                Загрузить
              </button>
            </div>
          </section>

        </div>

        <!-- ПРАВАЯ КОЛОНКА -->
        <aside class="preview-pane">
          <div class="preview-card">
            <div class="card-header">
              <span class="card-title">Предпросмотр</span>
              <span class="card-hint" id="previewSizeLabel">15 × 15 мм</span>
            </div>

            <div class="preview-stage">
              <span class="dim-badge" id="dimBadge">15 × 15 мм</span>
              <div class="label-preview" id="labelPreview">
                <svg class="dm-svg" viewBox="0 0 14 14" shape-rendering="crispEdges" aria-label="DataMatrix">
                  <path fill="#0b0f14" d="
                    M0 0h1v14H0z
                    M0 13h14v1H0z
                    M1 0h1v1H1z M3 0h1v1H3z M5 0h1v1H5z M7 0h1v1H7z M9 0h1v1H9z M11 0h1v1H11z M13 0h1v1H13z
                    M12 1h1v1h-1z
                    M2 1h1v1H2z M4 1h1v1H4z M6 1h1v1H6z M9 1h1v1H9z M11 1h1v1h-1z
                    M1 2h1v1H1z M3 2h1v1H3z M5 2h1v1H5z M8 2h1v1H8z M10 2h1v1h-1z M12 2h1v1h-1z
                    M2 3h1v1H2z M6 3h1v1H6z M7 3h1v1H7z M9 3h1v1H9z M11 3h1v1h-1z
                    M1 4h1v1H1z M3 4h1v1H3z M4 4h1v1H4z M8 4h1v1H8z M10 4h1v1h-1z M12 4h1v1h-1z
                    M2 5h1v1H2z M5 5h1v1H5z M6 5h1v1H6z M7 5h1v1H7z M9 5h1v1H9z M11 5h1v1h-1z
                    M1 6h1v1H1z M4 6h1v1H4z M8 6h1v1H8z M10 6h1v1h-1z M12 6h1v1h-1z
                    M3 7h1v1H3z M5 7h1v1H5z M6 7h1v1H6z M7 7h1v1H7z M9 7h1v1H9z M11 7h1v1h-1z
                    M1 8h1v1H1z M2 8h1v1H2z M4 8h1v1H4z M8 8h1v1H8z M10 8h1v1h-1z M12 8h1v1h-1z
                    M3 9h1v1H3z M5 9h1v1H5z M6 9h1v1H6z M7 9h1v1H7z M9 9h1v1H9z M11 9h1v1h-1z
                    M1 10h1v1H1z M2 10h1v1H2z M4 10h1v1H4z M8 10h1v1H8z M10 10h1v1h-1z M12 10h1v1h-1z
                    M3 11h1v1H3z M5 11h1v1H5z M7 11h1v1H7z M9 11h1v1H9z M11 11h1v1h-1z M13 11h1v1h-1z
                    M2 12h1v1H2z M4 12h1v1H4z M6 12h1v1H6z M8 12h1v1H8z M10 12h1v1h-1z M12 12h1v1h-1z
                  "/>
                </svg>
                <div class="label-text" id="labelText">LOT: —</div>
              </div>
            </div>

            <div class="preview-meta">
              <span>1 этикетка / стр.</span>
              <span>Книжная</span>
            </div>
          </div>

          <div class="actions-card">
            <button class="btn-primary" onclick="alert('Генерация PDF...')">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M21 15v4a2 2 0 01-2 2H5a2 2 0 01-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>
              Сгенерировать PDF
            </button>

            <div class="actions-row">
              <button class="btn">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="20 6 9 17 4 12"/></svg>
                Проверить
              </button>
              <button class="btn">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M4 4h16v16H4z"/><path d="M8 9h8M8 13h8M8 17h5"/></svg>
                Журнал КМ
              </button>
            </div>

            <div class="actions-utility">
              <button class="btn">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><polyline points="6 9 6 2 18 2 18 9"/><path d="M6 18H4a2 2 0 01-2-2v-5a2 2 0 012-2h16a2 2 0 012 2v5a2 2 0 01-2 2h-2"/><rect x="6" y="14" width="12" height="8"/></svg>
                Печать
              </button>
              <button class="btn">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M22 19a2 2 0 01-2 2H4a2 2 0 01-2-2V5a2 2 0 012-2h5l2 3h9a2 2 0 012 2z"/></svg>
                Папка
              </button>
            </div>
          </div>
        </aside>

      </div>
    </div>

    <!-- STATUS BAR -->
    <footer class="statusbar">
      <div class="status-left">
        <span class="status-dot"></span>
        <span id="statusText">Готово к работе</span>
      </div>
      <div>v2.0.9 · rust</div>
    </footer>
  </div>

<script>
  function selectDemo() {
    document.getElementById('sourceInput').value = 'codes_batch_2026.csv (1 248)';
    document.getElementById('sourceHelper').innerHTML =
      '<svg viewBox="0 0 24 24" fill="none" stroke="#22c55e" stroke-width="2"><polyline points="20 6 9 17 4 12"/></svg> 1 248 кодов, формат пройден';
    document.getElementById('statusText').textContent = 'Загружено 1 248 строк · валидация OK';
  }
  function clearDemo() {
    document.getElementById('sourceInput').value = '';
    document.getElementById('sourceHelper').innerHTML =
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="10"/><line x1="12" y1="16" x2="12" y2="12"/><line x1="12" y1="8" x2="12.01" y2="8"/></svg> Коды маркировки или таблицы: КМ / GTIN / Серия';
    document.getElementById('statusText').textContent = 'Готово к работе';
  }
  function changeSize(val) {
    const label = document.getElementById('labelPreview');
    const pretty = val.replace('x', ' × ') + ' мм';
    document.getElementById('dimBadge').textContent = pretty;
    document.getElementById('previewSizeLabel').textContent = pretty;
    if (val === '15x15') {
      label.classList.remove('landscape');
      label.style.width = '104px';
      label.style.height = '104px';
    } else {
      label.classList.add('landscape');
      label.style.width = '124px';
      label.style.height = '76px';
    }
  }
  function setBold(val) {
    document.getElementById('btnRegular').classList.toggle('active', !val);
    document.getElementById('btnBold').classList.toggle('active', val);
    document.getElementById('labelText').classList.toggle('bold', val);
  }
  function updatePreviewText() {
    const v = document.getElementById('batchInput').value.trim();
    document.getElementById('labelText').textContent = v ? 'LOT: ' + v : 'LOT: —';
  }
</script>
</body>
</html>```

═══════════════════════════════════════════════════════════════════
9. ИСХОДНИК ТЕКУЩЕГО main.rs
═══════════════════════════════════════════════════════════════════

Файл `rust/crates/dctools-ui/src/main.rs` (полностью; фактический UI
находится в `app.rs`, вспомогательные модули — `metrics.rs`,
`progress.rs`, `theme.rs`, `settings.rs`, `paths.rs`, `update.rs`):

```rust
//! Настольное приложение DCTools на Rust (eframe).

#![windows_subsystem = "windows"]

mod app;
mod metrics;
mod paths;
mod progress;
mod settings;
mod theme;
mod update;

pub(crate) const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Идентификатор бинарной сборки (пусто у релизной версии).
pub(crate) const BUILD_ID: &str = env!("DCTOOLS_BUILD_ID");

/// Версия для показа: у бинарной сборки добавляется суффикс `-binary.<id>`.
pub(crate) fn display_version() -> String {
    if BUILD_ID.is_empty() {
        APP_VERSION.to_string()
    } else {
        format!("{APP_VERSION}-binary.{BUILD_ID}")
    }
}

fn icon() -> Option<eframe::egui::IconData> {
    let bytes = include_bytes!("../../../../icons/dc-tools-2-256.png");
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Some(eframe::egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    let title = format!("DC Tools {} · Rust · ветка rust", display_version());
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size([980.0, 680.0])
        .with_min_inner_size([760.0, 520.0])
        .with_title(title.clone());
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        &title,
        options,
        Box::new(|cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(app::DctoolsApp::new(cc)))
        }),
    )
}
```

═══════════════════════════════════════════════════════════════════
10. СТРОГАЯ ПРИЁМКА
═══════════════════════════════════════════════════════════════════

Это задание на реализацию, а не на «примерную реализацию». Перед ответом
сверь каждый пункт раздела 6 с готовым кодом: все пункты должны быть
выполнены, а код — собираться (`cargo fmt`, `cargo clippy --all-targets`,
`cargo test`). Верни полный код изменённых файлов целиком, без сокращений
и «...», список путей, чек-лист по критериям приёмки и раздел «Известные
ограничения». Ответ без полного кода файлов или без чек-листа считается
невыполненным. При расхождении ТЗ и HTML-эталона приоритет у HTML.
