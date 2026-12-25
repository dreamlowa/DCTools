//! Единые метрики интерфейса: все важные высоты, отступы и размеры элементов.
//!
//! Любая правка вида «сделать всё на один пункт меньше» выполняется только
//! здесь, в одном месте. Потребители (тема, модалки, сайдбар, шапка, списки)
//! ссылаются на эти константы и не используют «магические» числа.
//!
//! Именование семантическое: константа называется по назначению элемента,
//! а не по месту объявления. Связанные величины (например, высота рамки списка
//! и высота её прокрутки) выражаются друг через друга, чтобы они не расходились.

//! Не ссылается на типы egui — только числа.

/// Глобальный масштаб всего интерфейса: 1.4× (окно 800×560 → 1120×784).
/// Применяется к окну и через `egui::Context::set_zoom_factor`, поэтому все
/// модули (шрифты, поля, отступы, сайдбар, панели, модалки) увеличиваются
/// пропорционально.
pub const UI_SCALE: f32 = 1.4;

/// Базовый (логический) размер окна до масштабирования, в points.
pub const BASE_WINDOW_WIDTH: f32 = 800.0;
pub const BASE_WINDOW_HEIGHT: f32 = 560.0;

/// Размер окна, запрашиваемый у ОС, с учётом [`UI_SCALE`] (в points).
pub const WINDOW_WIDTH: f32 = BASE_WINDOW_WIDTH * UI_SCALE;
pub const WINDOW_HEIGHT: f32 = BASE_WINDOW_HEIGHT * UI_SCALE;

/// Базовая высота интерактивных элементов: кнопки, комбо-поля, поля выбора.
///
/// Это `style.spacing.interact_size.y` в теме, высота кнопок модалок
/// (`style_button`, `icon_toggle`), рамок полей (`icon_combo`, `path_frame`,
/// поле «Источник») и кнопки смены скина в шапке. Все эти элементы лежат на
/// одной базовой линии, поэтому имеют единую высоту.
pub const CONTROLS_HEIGHT: f32 = 25.0;

/// Горизонтальный шаг между интерактивными элементами (`item_spacing.x`).
pub const ITEM_SPACING_X: f32 = 6.0;

/// Вертикальный шаг между интерактивными элементами (`item_spacing.y`).
pub const ITEM_SPACING_Y: f32 = 3.0;

/// Горизонтальный внутренний отступ кнопок (`button_padding.x`).
pub const BUTTON_PADDING_X: f32 = 10.0;

/// Вертикальный внутренний отступ кнопок (`button_padding.y`).
pub const BUTTON_PADDING_Y: f32 = 1.0;

/// Модалки: фиксированная высота футера с кнопками (линия + кнопки + отступы).
pub const MODAL_FOOTER_HEIGHT: f32 = 48.0;

/// Модалки: боковой внутренний отступ тела окна.
pub const MODAL_BODY_SIDE_PADDING: f32 = 14.0;

/// Поля форм: зазор между подписью сверху и управлением под ней.
pub const FIELD_LABEL_GAP: f32 = 2.0;

/// Сайдбар: ширина иконной колонки (по HTML-эталону).
pub const SIDEBAR_WIDTH: f32 = 44.0;

/// Правая панель предпросмотра и действий (по HTML-эталону).
pub const RIGHT_PANEL_WIDTH: f32 = 232.0;

/// Статус-бар: высота полосы.
pub const STATUS_BAR_HEIGHT: f32 = 20.0;

/// Сайдбар: высота пункта навигации (`nav_item`).
#[allow(dead_code)]
pub const NAV_ITEM_HEIGHT: f32 = 32.0;

/// Шапка: боковые отступы `inner_margin(symmetric(HEADER_PADDING_X, ...))`.
#[allow(dead_code)]
pub const HEADER_PADDING_X: i8 = 8;

/// Шапка: вертикальные отступы `inner_margin(symmetric(..., HEADER_PADDING_Y))`.
#[allow(dead_code)]
pub const HEADER_PADDING_Y: i8 = 2;

/// Шапка: размер логотипа в углу (квадрат).
#[allow(dead_code)]
pub const HEADER_LOGO_SIZE: f32 = 24.0;

/// Кнопка-переключатель «Ж» (и другие иконки-тумблеры): компактный квадрат
/// 24×24 внутри строки высотой CONTROLS_HEIGHT — рамка не такая «объёмная»,
/// как у полноразмерных полей, но стоит на той же базовой линии.
pub const ICON_TOGGLE_SIZE: f32 = 24.0;

/// Списки файлов: высота одной строки (`show_rows`).
pub const ROW_HEIGHT: f32 = 15.0;

/// Списки файлов: внутренний отступ рамки списка.
pub const FILE_LIST_INNER_MARGIN: f32 = 4.0;

/// Список файлов в модалке прогресса: высота рамки (≈5 строк + отступы).
pub const FILE_PROGRESS_LIST_HEIGHT: f32 = 90.0;

/// Список файлов в модалке прогресса: высота области прокрутки — рамка за
/// вычетом двух внутренних отступов.
pub const FILE_PROGRESS_SCROLL_HEIGHT: f32 =
    FILE_PROGRESS_LIST_HEIGHT - 2.0 * FILE_LIST_INNER_MARGIN;

/// Краткий свиток использования метрик — guard от забытых «магических» чисел.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_scroll_height_follows_list_and_margin() {
        assert_eq!(
            FILE_PROGRESS_SCROLL_HEIGHT,
            FILE_PROGRESS_LIST_HEIGHT - 2.0 * FILE_LIST_INNER_MARGIN
        );
    }

    #[test]
    fn controls_height_matches_interact_size() {
        assert_eq!(CONTROLS_HEIGHT, 25.0);
    }
}
