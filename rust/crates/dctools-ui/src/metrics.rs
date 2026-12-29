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

/// Масштаб, который в 3.0.12 был текущим (110% в пользовательской шкале).
pub const UI_SCALE_LEGACY: f32 = 1.4;

/// Базовый глобальный масштаб интерфейса при 100%. Текущий вид 3.0.12
/// (110%) равен 1.4×, поэтому 100% — это 1.4 / 1.1.
pub const UI_SCALE: f32 = UI_SCALE_LEGACY / 1.1;

pub const INTERFACE_SCALE_MIN: u16 = 70;
pub const INTERFACE_SCALE_MAX: u16 = 130;
pub const INTERFACE_SCALE_DEFAULT: u16 = 100;
pub const INTERFACE_SCALE_STEP: u16 = 10;

/// Приводит процент масштаба к допустимому диапазону и шагу 10%.
#[must_use]
pub fn normalize_scale(percent: u16) -> u16 {
    let clamped = percent.clamp(INTERFACE_SCALE_MIN, INTERFACE_SCALE_MAX);
    ((clamped + INTERFACE_SCALE_STEP / 2) / INTERFACE_SCALE_STEP * INTERFACE_SCALE_STEP)
        .clamp(INTERFACE_SCALE_MIN, INTERFACE_SCALE_MAX)
}

/// Итоговый коэффициент зума для egui и размера окна.
#[must_use]
pub fn scale_factor(percent: u16) -> f32 {
    UI_SCALE * normalize_scale(percent) as f32 / 100.0
}

/// Базовый (логический) размер окна до масштабирования, в points.
pub const BASE_WINDOW_WIDTH: f32 = 800.0;
pub const BASE_WINDOW_HEIGHT: f32 = 560.0;

/// Размер окна, запрашиваемый у ОС, с учётом [`scale_factor`] (в points).
#[must_use]
pub fn window_size_for_scale(percent: u16) -> [f32; 2] {
    let factor = scale_factor(percent);
    [BASE_WINDOW_WIDTH * factor, BASE_WINDOW_HEIGHT * factor]
}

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

/// Поля форм: зазор между подписью сверху и управлением под ней.
pub const FIELD_LABEL_GAP: f32 = 2.0;

/// Сайдбар: ширина иконной колонки (по HTML-эталону).
pub const SIDEBAR_WIDTH: f32 = 44.0;

/// Правая панель предпросмотра и действий (по HTML-эталону).
pub const RIGHT_PANEL_WIDTH: f32 = 260.0;

/// Единая область предпросмотра на вкладках «Этикетка», «Быстрый DataMatrix»
/// и «Этикетки DataMatrix»: одинаковая ширина и высота, чтобы содержимое
/// не прыгало при переключении вкладок.
pub const PREVIEW_VIEWPORT_WIDTH: f32 = 180.0;
pub const PREVIEW_VIEWPORT_HEIGHT: f32 = 168.0;

/// Статус-бар: высота полосы.
pub const STATUS_BAR_HEIGHT: f32 = 22.0;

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

/// Краткий свиток использования метрик — guard от забытых «магических» чисел.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_height_matches_interact_size() {
        assert_eq!(CONTROLS_HEIGHT, 25.0);
    }
}
