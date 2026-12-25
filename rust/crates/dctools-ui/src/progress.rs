//! Модальное окно длительных операций: статистика, ошибки, пауза и отмена.
//!
//! Размер окна жёстко зафиксирован — одинаковый для установки/скачивания,
//! добавления файлов и объединения PDF.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::metrics::{
    CONTROLS_HEIGHT, FIELD_LABEL_GAP, FILE_LIST_INNER_MARGIN, FILE_PROGRESS_LIST_HEIGHT,
    FILE_PROGRESS_SCROLL_HEIGHT, ICON_TOGGLE_SIZE, MODAL_BODY_SIDE_PADDING, MODAL_FOOTER_HEIGHT,
    ROW_HEIGHT,
};
use crate::theme::Palette;

/// Единый фиксированный размер всех модальных окон операций в физических
/// пикселях (как окно 7-Zip на скрине — 570 × 427).
pub const MODAL_SIZE: [f32; 2] = [552.0, 480.0];

const MODAL_FULL_WIDTH_KEY: &str = "modal_full_content_width";

/// Типографика варианта 1 «Мягкая иерархия».
pub const TEXT_TITLE_SIZE: f32 = 16.0;
pub const TEXT_BODY_SIZE: f32 = 14.0;
pub const TEXT_SMALL_SIZE: f32 = 12.5;
pub const TEXT_NOTE_SIZE: f32 = 13.0;
pub const TEXT_TOTAL_SIZE: f32 = 17.0;

pub fn title_text(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).size(TEXT_TITLE_SIZE).strong()
}

pub fn subtitle_text(text: impl Into<String>, palette: &Palette) -> egui::RichText {
    egui::RichText::new(text)
        .size(TEXT_SMALL_SIZE)
        .color(palette.muted)
}

pub fn section_label_text(text: impl Into<String>, palette: &Palette) -> egui::RichText {
    egui::RichText::new(text)
        .size(TEXT_SMALL_SIZE)
        .strong()
        .color(palette.muted)
}

pub fn field_label_text(text: impl Into<String>, palette: &Palette) -> egui::RichText {
    section_label_text(text, palette)
}

/// Поле формы по единому правилу проекта: подпись всегда сверху, без двоеточия,
/// управление — сразу под ней. Все новые поля оформлять только через этот хелпер.
pub fn labeled_field<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    label: &str,
    width: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = FIELD_LABEL_GAP;
        ui.label(field_label_text(label, palette));
        add_contents(ui)
    })
    .inner
}

pub fn hint_text(text: impl Into<String>, palette: &Palette) -> egui::RichText {
    egui::RichText::new(text)
        .size(TEXT_SMALL_SIZE)
        .color(palette.muted)
}

pub fn value_text(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).size(TEXT_BODY_SIZE).strong()
}

pub fn note_text(text: impl Into<String>, palette: &Palette) -> egui::RichText {
    egui::RichText::new(text)
        .size(TEXT_NOTE_SIZE)
        .color(palette.text)
}

pub fn mono_hint_text(text: impl Into<String>, palette: &Palette) -> egui::RichText {
    egui::RichText::new(text)
        .size(TEXT_SMALL_SIZE)
        .monospace()
        .color(palette.muted)
}

pub fn total_text(text: impl Into<String>, palette: &Palette) -> egui::RichText {
    egui::RichText::new(text)
        .size(TEXT_TOTAL_SIZE)
        .strong()
        .color(palette.accent)
}

fn alpha_color(color: egui::Color32, alpha: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn error_bg(palette: &Palette) -> egui::Color32 {
    alpha_color(palette.danger, 30)
}

pub fn error_box(ui: &mut egui::Ui, palette: &Palette, text: &str) {
    egui::Frame::new()
        .fill(error_bg(palette))
        .stroke(egui::Stroke::new(1.0_f32, alpha_color(palette.danger, 90)))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(text)
                        .size(TEXT_NOTE_SIZE)
                        .strong()
                        .color(palette.danger),
                )
                .wrap(),
            );
        });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
}

fn contrast_ink(background: egui::Color32) -> egui::Color32 {
    let luminance = (f32::from(background.r()) * 0.2126
        + f32::from(background.g()) * 0.7152
        + f32::from(background.b()) * 0.0722)
        / 255.0;
    if luminance > 0.62 {
        egui::Color32::from_rgb(0x11, 0x13, 0x18)
    } else {
        egui::Color32::WHITE
    }
}

#[derive(Clone, Copy)]
struct ButtonColors {
    fill: egui::Color32,
    fill_hover: egui::Color32,
    fill_active: egui::Color32,
    stroke: egui::Stroke,
    stroke_hover: egui::Stroke,
    stroke_active: egui::Stroke,
    text: egui::Color32,
    text_hover: egui::Color32,
    text_active: egui::Color32,
}

fn button_colors(palette: &Palette, kind: ButtonKind) -> ButtonColors {
    match kind {
        ButtonKind::Primary => {
            let hover = if palette.dark {
                mix_color(palette.accent, egui::Color32::WHITE, 0.14)
            } else {
                mix_color(palette.accent, egui::Color32::BLACK, 0.08)
            };
            let active = if palette.dark {
                mix_color(palette.accent, egui::Color32::BLACK, 0.12)
            } else {
                mix_color(palette.accent, egui::Color32::BLACK, 0.16)
            };
            ButtonColors {
                fill: palette.accent,
                fill_hover: hover,
                fill_active: active,
                stroke: egui::Stroke::new(1.0_f32, palette.accent),
                stroke_hover: egui::Stroke::new(1.0_f32, hover),
                stroke_active: egui::Stroke::new(1.0_f32, active),
                text: contrast_ink(palette.accent),
                text_hover: contrast_ink(hover),
                text_active: contrast_ink(active),
            }
        }
        ButtonKind::Secondary => ButtonColors {
            fill: palette.card_alt,
            fill_hover: palette.accent_soft,
            fill_active: mix_color(palette.accent_soft, palette.accent, 0.18),
            stroke: egui::Stroke::new(1.0_f32, palette.border),
            stroke_hover: egui::Stroke::new(1.0_f32, palette.accent),
            stroke_active: egui::Stroke::new(1.0_f32, palette.accent),
            text: palette.text,
            text_hover: palette.text,
            text_active: palette.text,
        },
        ButtonKind::Ghost => ButtonColors {
            fill: egui::Color32::TRANSPARENT,
            fill_hover: palette.card_alt,
            fill_active: palette.accent_soft,
            stroke: egui::Stroke::NONE,
            stroke_hover: egui::Stroke::new(1.0_f32, palette.accent),
            stroke_active: egui::Stroke::new(1.0_f32, palette.accent),
            text: palette.muted,
            text_hover: palette.text,
            text_active: palette.text,
        },
    }
}

fn apply_button_state(
    widget: &mut egui::style::WidgetVisuals,
    fill: egui::Color32,
    stroke: egui::Stroke,
    text: egui::Color32,
) {
    widget.weak_bg_fill = fill;
    widget.bg_fill = fill;
    widget.bg_stroke = stroke;
    widget.fg_stroke = egui::Stroke::new(1.0_f32, text);
}

/// Размеры центрированной кнопки.
#[derive(Clone, Copy)]
pub struct CenteredButtonDims {
    pub width: f32,
    pub height: f32,
    pub primary: bool,
}

/// Кнопка с центрированным текстом и иконкой — жирный Segoe UI.
/// Возвращает Response (щелкнутый).
pub fn centered_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    label: &str,
    dims: CenteredButtonDims,
    icon: Option<&str>,
    enabled: bool,
) -> egui::Response {
    let (width, height, primary) = (dims.width, dims.height, dims.primary);
    let (fill, fill_hover, stroke, text_color) = if primary {
        (
            palette.accent,
            palette.accent.linear_multiply(1.12),
            palette.accent,
            egui::Color32::WHITE,
        )
    } else {
        (
            palette.card_alt,
            palette.card_alt.linear_multiply(1.12),
            palette.border,
            palette.text,
        )
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let hovered = response.hovered() && enabled;
    let pressed = response.is_pointer_button_down_on() && enabled;
    let bg = if enabled {
        if pressed {
            fill.linear_multiply(0.85)
        } else if hovered {
            fill_hover
        } else {
            fill
        }
    } else {
        fill.linear_multiply(0.65)
    };
    ui.painter().rect_filled(rect, 5.0, bg);
    ui.painter().rect_stroke(
        rect,
        5.0,
        egui::Stroke::new(1.0_f32, stroke),
        egui::StrokeKind::Inside,
    );
    let actual_text = if enabled {
        text_color
    } else {
        text_color.linear_multiply(0.62)
    };
    let icon_size = 13.0_f32;
    let button_size = if primary { 11.5_f32 } else { 10.5_f32 };
    let painter = ui.painter().with_clip_rect(rect);
    let font_id = egui::FontId::new(button_size, egui::FontFamily::Name("ui-bold".into()));
    let galley = painter.layout_no_wrap(label.to_owned(), font_id, actual_text);
    let icon_image = icon.and_then(|name| crate::theme::icon(name, actual_text, icon_size));
    let gap = if icon_image.is_some() { 6.0 } else { 0.0 };
    let icon_width = if icon_image.is_some() { icon_size } else { 0.0 };
    let total_width = icon_width + gap + galley.size().x;
    let start_x = rect.center().x - total_width / 2.0;
    if let Some(image) = icon_image {
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(start_x + icon_size / 2.0, rect.center().y),
            egui::vec2(icon_size, icon_size),
        );
        // Дочерний Ui без продвижения курсора родителя: иначе кнопки в строке
        // накладываются друг на друга, как только содержимое уже нарисовано.
        let mut icon_ui = ui.new_child(egui::UiBuilder::new().max_rect(icon_rect).layout(
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
        ));
        icon_ui.set_clip_rect(rect);
        icon_ui.add(image);
    }
    painter.galley(
        egui::pos2(
            start_x + icon_width + gap,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        actual_text,
    );

    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Кнопка единого стиля для модалок и разделов.
pub fn style_button_response(
    ui: &mut egui::Ui,
    palette: &Palette,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
) -> egui::Response {
    let colors = button_colors(palette, kind);
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        apply_button_state(
            &mut visuals.widgets.inactive,
            colors.fill,
            colors.stroke,
            colors.text,
        );
        apply_button_state(
            &mut visuals.widgets.hovered,
            colors.fill_hover,
            colors.stroke_hover,
            colors.text_hover,
        );
        apply_button_state(
            &mut visuals.widgets.active,
            colors.fill_active,
            colors.stroke_active,
            colors.text_active,
        );
        apply_button_state(
            &mut visuals.widgets.open,
            colors.fill_active,
            colors.stroke_active,
            colors.text_active,
        );
        let height = CONTROLS_HEIGHT;
        let button = egui::Button::new(
            egui::RichText::new(label)
                .size(12.0)
                .strong()
                .color(egui::Color32::PLACEHOLDER),
        )
        .min_size(egui::vec2(0.0, height))
        .corner_radius(egui::CornerRadius::same(5));
        ui.add_enabled(enabled, button)
    })
    .inner
}

pub fn style_button_enabled(
    ui: &mut egui::Ui,
    palette: &Palette,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
) -> bool {
    style_button_response(ui, palette, label, kind, enabled).clicked()
}

pub fn style_button(ui: &mut egui::Ui, palette: &Palette, label: &str, kind: ButtonKind) -> bool {
    style_button_enabled(ui, palette, label, kind, true)
}

/// Единое поле-выбор с иконкой внутри общей рамки: иконка слева, выпадающий
/// список справа. Итоговая ширина поля равна `width`.
/// Кнопка единого стиля с иконкой слева от подписи (жирная, по центру).
/// `enabled=false` делает кнопку затемнённой и некликабельной.
pub fn style_button_with_icon(
    ui: &mut egui::Ui,
    palette: &Palette,
    label: &str,
    kind: ButtonKind,
    icon: Option<&str>,
    enabled: bool,
) -> egui::Response {
    let primary = matches!(kind, ButtonKind::Primary);
    let button_width = ui.available_width();
    centered_button(
        ui,
        palette,
        label,
        CenteredButtonDims {
            width: button_width,
            height: CONTROLS_HEIGHT,
            primary,
        },
        icon,
        enabled,
    )
}

pub fn icon_combo<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: &str,
    width: f32,
    add_combo: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    icon_combo_impl(ui, palette, icon, width, true, add_combo)
}

/// То же поле-выбор, но неактивное: список виден и затемнён, раскрыть нельзя.
pub fn icon_combo_disabled<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: &str,
    width: f32,
    add_combo: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    icon_combo_impl(ui, palette, icon, width, false, add_combo)
}

fn icon_combo_impl<R>(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: &str,
    width: f32,
    enabled: bool,
    add_combo: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let frame_width = width.max(80.0);
    let inner_width = (frame_width - 12.0).max(60.0);
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(frame_width, CONTROLS_HEIGHT),
        egui::Sense::hover(),
    );
    // Общий ховер на всю плашку (иконка + текст + стрелка): считаем по позиции
    // курсора внутри прямоугольника, а не по отдельному виджету, чтобы дети
    // (комбобокс) не «отбирали» ховер у рамки.
    let hovered = enabled && ui.rect_contains_pointer(rect);
    let fill = if enabled && !hovered {
        palette.field
    } else {
        palette.card_alt
    };
    // При ховере плашка подсвечивается заливкой и обводится акцентной рамкой
    // выделения (как стандартное ховер-состояние egui), чтобы было видно,
    // на какой элемент наведён курсор.
    let stroke_color = if hovered {
        palette.accent
    } else {
        palette.border
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(8), fill);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(8),
        egui::Stroke::new(1.0_f32, stroke_color),
        egui::StrokeKind::Inside,
    );
    let icon_color = palette.muted;
    let dim_text = palette.muted;
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(8.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.set_min_height(CONTROLS_HEIGHT);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if let Some(image) = crate::theme::icon(icon, icon_color, 16.0) {
                    ui.add(image);
                }
                ui.allocate_ui_with_layout(
                    egui::vec2(inner_width - 20.0, CONTROLS_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().button_padding = egui::vec2(6.0, 0.0);
                        // Текст выбранного значения не переносим: «авто» и форматы
                        // дат должны быть в одну строку при любой доступной ширине.
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                        let visuals = ui.visuals_mut();
                        for widget in [
                            &mut visuals.widgets.inactive,
                            &mut visuals.widgets.active,
                            &mut visuals.widgets.hovered,
                            &mut visuals.widgets.open,
                            &mut visuals.widgets.noninteractive,
                        ] {
                            widget.weak_bg_fill = egui::Color32::TRANSPARENT;
                            widget.bg_fill = egui::Color32::TRANSPARENT;
                            widget.bg_stroke = egui::Stroke::NONE;
                            widget.expansion = 0.0;
                            if !enabled {
                                widget.fg_stroke = egui::Stroke::new(1.0_f32, dim_text);
                            }
                        }
                        if !enabled {
                            // При выключении egui «затухает» цвета к
                            // noninteractive.weak_bg_fill: прозрачный фон делал
                            // текст и стрелку невидимыми, поэтому красим в фон.
                            visuals.widgets.noninteractive.weak_bg_fill = fill;
                        }
                        if enabled {
                            add_combo(ui)
                        } else {
                            ui.add_enabled_ui(false, |ui| add_combo(ui)).inner
                        }
                    },
                )
                .inner
            })
            .inner
        },
    )
    .inner
}

/// Кнопка-переключатель с иконкой (например, жирное начертание): выбранное
/// состояние подсвечивается акцентом.
pub fn icon_toggle(
    ui: &mut egui::Ui,
    palette: &Palette,
    value: &mut bool,
    icon: &str,
    fallback: &str,
    hover_text: &str,
) -> bool {
    toggle_button(
        ui,
        palette,
        value,
        icon,
        fallback,
        ICON_TOGGLE_SIZE,
        16.0,
        hover_text,
    )
}

/// Переключатель «показать/скрыть» с иконкой глаза: открытый глаз — включено,
/// перечёркнутый — выключено. Размер — в высоту строки, как у плашек форм.
#[allow(dead_code)]
pub fn eye_toggle(
    ui: &mut egui::Ui,
    palette: &Palette,
    value: &mut bool,
    hover_text: &str,
) -> bool {
    let icon = if *value { "eye" } else { "eye-off" };
    toggle_button(
        ui,
        palette,
        value,
        icon,
        "◉",
        CONTROLS_HEIGHT,
        18.0,
        hover_text,
    )
}

#[allow(clippy::too_many_arguments)]
fn toggle_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    value: &mut bool,
    icon: &str,
    fallback: &str,
    size: f32,
    icon_size: f32,
    hover_text: &str,
) -> bool {
    let selected = *value;
    let color = if selected {
        palette.accent
    } else {
        palette.muted
    };
    let colors = if selected {
        ButtonColors {
            fill: palette.accent_soft,
            fill_hover: mix_color(palette.accent_soft, palette.accent, 0.18),
            fill_active: mix_color(palette.accent_soft, palette.accent, 0.30),
            stroke: egui::Stroke::new(1.0_f32, palette.accent),
            stroke_hover: egui::Stroke::new(1.0_f32, palette.accent),
            stroke_active: egui::Stroke::new(1.0_f32, palette.accent),
            text: palette.accent,
            text_hover: palette.accent,
            text_active: palette.accent,
        }
    } else {
        ButtonColors {
            fill: palette.card_alt,
            fill_hover: mix_color(palette.card_alt, palette.accent, 0.16),
            fill_active: palette.accent_soft,
            stroke: egui::Stroke::new(1.0_f32, palette.border),
            stroke_hover: egui::Stroke::new(1.0_f32, palette.accent),
            stroke_active: egui::Stroke::new(1.0_f32, palette.accent),
            text: palette.muted,
            text_hover: palette.text,
            text_active: palette.text,
        }
    };
    let response = ui
        .scope(|ui| {
            let visuals = ui.visuals_mut();
            apply_button_state(
                &mut visuals.widgets.inactive,
                colors.fill,
                colors.stroke,
                colors.text,
            );
            apply_button_state(
                &mut visuals.widgets.hovered,
                colors.fill_hover,
                colors.stroke_hover,
                colors.text_hover,
            );
            apply_button_state(
                &mut visuals.widgets.active,
                colors.fill_active,
                colors.stroke_active,
                colors.text_active,
            );
            apply_button_state(
                &mut visuals.widgets.open,
                colors.fill_active,
                colors.stroke_active,
                colors.text_active,
            );
            if let Some(image) = crate::theme::icon(icon, color, icon_size) {
                ui.add(
                    egui::Button::image(image)
                        .min_size(egui::vec2(size, size))
                        .corner_radius(egui::CornerRadius::same(8)),
                )
            } else {
                let mut text = egui::RichText::new(fallback).color(color);
                if selected {
                    text = text.strong();
                }
                ui.add(
                    egui::Button::new(text)
                        .min_size(egui::vec2(size, size))
                        .corner_radius(egui::CornerRadius::same(8)),
                )
            }
        })
        .inner;
    let clicked = response.on_hover_text(hover_text).clicked();
    if clicked {
        *value = !*value;
        true
    } else {
        false
    }
}

/// Фиксированный футер модалки (вариант B): линия сверху, все кнопки слева,
/// основная кнопка первой, высота 52 px, отступы 16/9 px, зазор 8 px.
/// Фон и разделительная линия — как у шапки, от края до края окна.
pub fn modal_footer<R>(
    ui: &mut egui::Ui,
    _palette: &Palette,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let remaining = (ui.available_height() - MODAL_FOOTER_HEIGHT).max(0.0);
    if remaining > 0.0 {
        ui.add_space(remaining);
    }
    let width = ui.available_width();
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(width, MODAL_FOOTER_HEIGHT), egui::Sense::hover());
    let full_width = ui
        .ctx()
        .data(|data| data.get_temp::<f32>(egui::Id::new(MODAL_FULL_WIDTH_KEY)))
        .unwrap_or(width);
    let paint_rect = footer_paint_rect(rect, full_width);
    let fill = ui.visuals().faint_bg_color;
    let line = ui.visuals().window_stroke.color;
    let window_radius = ui.visuals().window_corner_radius;
    let bottom_radius = egui::CornerRadius {
        nw: 0,
        ne: 0,
        sw: window_radius.sw.saturating_sub(1),
        se: window_radius.se.saturating_sub(1),
    };
    ui.painter().rect_filled(paint_rect, bottom_radius, fill);
    ui.painter().hline(
        paint_rect.x_range(),
        paint_rect.top(),
        egui::Stroke::new(1.0_f32, line),
    );
    let content_rect = paint_rect.shrink2(egui::vec2(16.0, 9.0));
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(content_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
            ui.spacing_mut().button_padding = egui::vec2(16.0, 0.0);
            add_contents(ui)
        },
    )
    .inner
}

/// Прямоугольник фона и разделительной линии подвала: расширяется от
/// внутреннего тела модалки до полной ширины окна (как шапка).
fn footer_paint_rect(rect: egui::Rect, full_width: f32) -> egui::Rect {
    let bleed = ((full_width - rect.width()) * 0.5).max(0.0);
    egui::Rect::from_min_size(
        egui::pos2(rect.min.x - bleed, rect.min.y),
        egui::vec2(rect.width() + bleed * 2.0, rect.height()),
    )
}

/// Логический размер модального окна: min(552, 90% ширины окна) ×
/// min(480, 90% высоты окна). Глобальный zoom и DPI масштабируют его вместе
/// со всем интерфейсом, сохраняя пропорции.
#[must_use]
pub fn modal_logical_size(ctx: &egui::Context) -> egui::Vec2 {
    let screen = ctx.screen_rect();
    egui::vec2(
        MODAL_SIZE[0].min(screen.width() * 0.9),
        MODAL_SIZE[1].min(screen.height() * 0.9),
    )
}

/// Размер содержимого модалки: 570×427 минус рамка и (если есть) стандартный
/// заголовок окна.
///
/// egui 0.31 при `resizable(false)` берёт наружный размер окна из размера
/// содержимого, поэтому `fixed_size` сам по себе окно не распирает. Размер
/// содержимого вычисляется один раз из целевого размера, без итерационной
/// подгонки: иначе контент шире окна (например, широкая строка кнопок)
/// заставлял бы цикл бесконечно уменьшать содержимое до отрицательных величин.
fn modal_content_size(ctx: &egui::Context, title: &str, has_title_bar: bool) -> egui::Vec2 {
    let target = modal_logical_size(ctx);
    let style = ctx.style();
    let frame = modal_frame(ctx, has_title_bar);
    let inner_margin = frame.inner_margin.sum();
    let total_margin = frame.total_margin().sum();
    let chrome_y = if has_title_bar {
        let title_text = egui::RichText::new(title);
        let title_height = ctx
            .fonts(|fonts| title_text.font_height(fonts, &style))
            .max(style.spacing.interact_size.y)
            + inner_margin.y;
        total_margin.y + title_height + frame.stroke.width
    } else {
        total_margin.y
    };
    let chrome = egui::vec2(total_margin.x, chrome_y);
    (target - chrome).max(egui::vec2(120.0, 80.0))
}

/// Рамка окна модалки: у окон со своим заголовком нет внешнего отступа, чтобы
/// цветная шапка и разделительная линия шли от края до края.
fn modal_frame(ctx: &egui::Context, has_title_bar: bool) -> egui::Frame {
    let frame = egui::Frame::window(&ctx.style());
    if has_title_bar {
        frame
    } else {
        frame.inner_margin(egui::Margin::same(0))
    }
}

/// Единая модалка проекта: 570×427 физ. px, по центру, фиксированный размер.
///
/// egui 0.31 при `resizable(false)` берёт наружный размер окна из размера
/// содержимого, поэтому содержимое должно ровно заполнять 570×427 за вычетом
/// рамки и заголовка. Широкие элементы (кнопки) внутри модалки нужно
/// располагать так, чтобы они помещались в эту ширину.
#[allow(dead_code)]
fn show_modal_legacy<R>(
    ctx: &egui::Context,
    id: &'static str,
    title: &str,
    mut open: Option<&mut bool>,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let target = modal_logical_size(ctx);
    let has_open = open.is_some();
    // Свой заголовок: цветная шапка с отступами и видимым крестиком закрытия
    // (стандартный близ-крестик egui не имеет видимого hover-эффекта).
    let has_title_bar = !has_open;
    let content = modal_content_size(ctx, title, has_title_bar);

    let mut window = egui::Window::new(title.to_owned())
        .id(egui::Id::new(id))
        .collapsible(false)
        .resizable(false)
        .fixed_size(target)
        .frame(modal_frame(ctx, has_title_bar))
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]);
    if let Some(flag) = open.as_deref_mut() {
        window = window.open(flag);
    }
    if has_open {
        window = window.title_bar(false);
    }
    let mut close_clicked = false;
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::new(MODAL_FULL_WIDTH_KEY), content.x);
    });
    let response = window.show(ctx, |ui| {
        ui.set_min_size(content);
        ui.set_max_width(content.x);
        let content_top = ui.cursor().min.y;
        if has_open {
            let header_fill = ui.visuals().faint_bg_color;
            let header_line = ui.visuals().window_stroke.color;
            let window_radius = ui.visuals().window_corner_radius;
            let top_radius = egui::CornerRadius {
                nw: window_radius.nw.saturating_sub(1),
                ne: window_radius.ne.saturating_sub(1),
                sw: 0,
                se: 0,
            };
            let header = egui::Frame::new()
                .fill(header_fill)
                .corner_radius(top_radius)
                .inner_margin(egui::Margin::symmetric(16, 8))
                .show(ui, |ui| {
                    let inner_width = ui.available_width();
                    ui.set_min_width(inner_width);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(title).strong().size(15.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if close_x_button(ui) {
                                close_clicked = true;
                            }
                        });
                    });
                });
            let header_rect = header.response.rect;
            ui.painter().hline(
                header_rect.x_range(),
                header_rect.max.y,
                egui::Stroke::new(1.0_f32, header_line),
            );
            ui.add_space(10.0);
        }
        let used = (ui.cursor().min.y - content_top).max(0.0);
        let body_height = (content.y - used).max(80.0);
        let body_width = (content.x - 2.0 * MODAL_BODY_SIDE_PADDING).max(80.0);
        let result = ui.vertical_centered(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(body_width, body_height),
                egui::Layout::top_down(egui::Align::Center),
                |ui| add_contents(ui),
            )
        });
        result.inner.inner
    });
    ctx.data_mut(|data| {
        data.remove::<f32>(egui::Id::new(MODAL_FULL_WIDTH_KEY));
    });
    if close_clicked {
        if let Some(flag) = open {
            *flag = false;
        }
    }
    response.and_then(|inner| inner.inner)
}

fn mcol(rgb: u32) -> egui::Color32 {
    egui::Color32::from_rgb(
        ((rgb >> 16) & 0xff) as u8,
        ((rgb >> 8) & 0xff) as u8,
        (rgb & 0xff) as u8,
    )
}

/// Единый каркас модальных окон проекта: затемнение фона, шапка с логотипом,
/// заголовком, опциональным бейджем операции и крестиком закрытия; тело
/// прокручивается, размер адаптивный (552×480 логических px, ≤90% окна).
pub fn show_modal<R>(
    ctx: &egui::Context,
    id: &'static str,
    title: &str,
    open: Option<&mut bool>,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    show_modal_badge(ctx, id, title, None, open, add_contents)
}

/// То же, что [`show_modal`], но с бейджем операции в шапке (например «PDF · 1 файл»).
pub fn show_modal_badge<R>(
    ctx: &egui::Context,
    id: &'static str,
    title: &str,
    badge: Option<&str>,
    open: Option<&mut bool>,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let target = modal_logical_size(ctx);
    let screen = ctx.screen_rect();
    let overlay = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::new((id, "modal_overlay")),
    ));
    overlay.rect_filled(
        screen,
        0.0,
        egui::Color32::from_rgba_unmultiplied(5, 7, 10, 184),
    );
    let frame = egui::Frame::new()
        .fill(mcol(0x0d1015))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::same(0));
    let window = egui::Window::new(title.to_owned())
        .id(egui::Id::new(id))
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .fixed_size(target)
        .frame(frame)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]);
    let mut close_clicked = false;
    ctx.data_mut(|data| {
        data.insert_temp(egui::Id::new(MODAL_FULL_WIDTH_KEY), target.x);
    });
    let response = window.show(ctx, |ui| {
        ui.set_min_size(target);
        ui.set_max_size(target);
        let header = egui::Frame::new()
            .fill(mcol(0x13171f))
            .corner_radius(egui::CornerRadius {
                nw: 9,
                ne: 9,
                sw: 0,
                se: 0,
            })
            .inner_margin(egui::Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_min_width(target.x - 24.0);
                ui.set_max_width(target.x - 24.0);
                ui.horizontal(|ui| {
                    ui.add(crate::theme::logo(18.0));
                    ui.add(egui::Label::new(
                        egui::RichText::new(title)
                            .size(13.0)
                            .strong()
                            .color(mcol(0xeef2f9)),
                    ));
                    if let Some(badge) = badge {
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgba_unmultiplied(0x8b, 0x5c, 0xf6, 41))
                            .stroke(egui::Stroke::new(
                                1.0_f32,
                                egui::Color32::from_rgba_unmultiplied(0x8b, 0x5c, 0xf6, 115),
                            ))
                            .corner_radius(egui::CornerRadius::same(5))
                            .inner_margin(egui::Margin::symmetric(6, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(badge).size(9.5).color(mcol(0xc4b5fd)),
                                );
                            });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if close_x_button(ui) {
                            close_clicked = true;
                        }
                    });
                });
            });
        let header_rect = header.response.rect;
        ui.painter().hline(
            header_rect.x_range(),
            header_rect.max.y,
            egui::Stroke::new(1.0_f32, mcol(0x262d3b)),
        );
        let body_rect = ui
            .available_rect_before_wrap()
            .shrink2(egui::vec2(12.0, 10.0));
        ui.allocate_new_ui(
            egui::UiBuilder::new()
                .max_rect(body_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_min_width(body_rect.width());
                ui.set_max_width(body_rect.width());
                ui.set_min_height(body_rect.height());
                add_contents(ui)
            },
        )
        .inner
    });
    ctx.data_mut(|data| {
        data.remove::<f32>(egui::Id::new(MODAL_FULL_WIDTH_KEY));
    });
    if close_clicked {
        if let Some(flag) = open {
            *flag = false;
        }
    }
    response.and_then(|inner| inner.inner)
}

/// Крестик закрытия в едином стиле: без красной иконки, при наведении —
/// закруглённая рамка с акцентным цветом, как у обычных кнопок окна.
fn close_x_button(ui: &mut egui::Ui) -> bool {
    let size = egui::vec2(28.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let hovered = response.hovered() || response.is_pointer_button_down_on();
    let visuals = ui.style().interact(&response);
    if hovered {
        ui.painter().rect(
            rect,
            egui::CornerRadius::same(7),
            visuals.weak_bg_fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
    }
    let color = if hovered {
        visuals.bg_stroke.color
    } else {
        ui.visuals().text_color()
    };
    if let Some(image) = crate::theme::icon("x", color, 15.0) {
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.centered_and_justified(|ui| {
                ui.add(image);
            });
        });
    } else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "×",
            egui::FontId::proportional(17.0),
            color,
        );
    }
    let clicked = response.clicked();
    let response = response.on_hover_text("Закрыть");
    if hovered {
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    clicked
}

/// Флаги паузы и отмены, общие для фоновой задачи и окна прогресса.
#[derive(Clone, Default)]
pub struct OperationControl {
    paused: Arc<AtomicBool>,
    canceled: Arc<AtomicBool>,
}

impl OperationControl {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::SeqCst);
    }

    pub fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::SeqCst)
    }

    /// Ждёт окончания паузы; возвращает `false`, если операция отменена.
    pub fn wait_if_paused(&self) -> bool {
        loop {
            if self.is_canceled() {
                return false;
            }
            if !self.is_paused() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}

/// Файл, который не удалось обработать, и причина.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationError {
    pub file: String,
    pub reason: String,
}

/// Что показывает основной прогресс: файлы или байты.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ProgressUnit {
    #[default]
    Files,
    Bytes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileEntryStatus {
    Done,
    Current,
    Error,
    Canceled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileEntry {
    file: String,
    status: FileEntryStatus,
    reason: Option<String>,
}

pub struct ProgressModal {
    pub title: String,
    pub operation: String,
    pub unit: ProgressUnit,
    pub done: u64,
    pub total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub files_done: usize,
    pub files_total: usize,
    pub errors: Vec<OperationError>,
    files: Vec<FileEntry>,
    pub current_file: String,
    pub summary: String,
    pub visible: bool,
    pub finished: bool,
    pub canceled: bool,
    pub cancel_requested: bool,
    pub close_requested: bool,
    pub open_journal_requested: bool,
    pub details_open: bool,
    pub files_filter: u8,
    control: Option<OperationControl>,
    started: Option<Instant>,
    finished_elapsed: Option<Duration>,
    paused: bool,
    paused_at: Option<Instant>,
    paused_total: Duration,
}

impl ProgressModal {
    pub fn start(
        title: impl Into<String>,
        operation: impl Into<String>,
        unit: ProgressUnit,
        total: u64,
        control: OperationControl,
    ) -> Self {
        Self {
            title: title.into(),
            operation: operation.into(),
            unit,
            done: 0,
            total,
            bytes_done: 0,
            bytes_total: 0,
            files_done: 0,
            files_total: 0,
            errors: Vec::new(),
            files: Vec::new(),
            current_file: String::new(),
            summary: String::new(),
            visible: true,
            finished: false,
            canceled: false,
            cancel_requested: false,
            close_requested: false,
            open_journal_requested: false,
            details_open: false,
            files_filter: 0,
            control: Some(control),
            started: Some(Instant::now()),
            finished_elapsed: None,
            paused: false,
            paused_at: None,
            paused_total: Duration::ZERO,
        }
    }

    fn base_file_name(current: &str) -> &str {
        current
            .split(" — страница ")
            .next()
            .unwrap_or(current)
            .trim()
    }

    fn mark_current_done(&mut self) {
        if let Some(entry) = self.files.last_mut()
            && entry.status == FileEntryStatus::Current
        {
            entry.status = FileEntryStatus::Done;
        }
    }

    fn sync_file_entry(&mut self, current: &str) {
        let base = Self::base_file_name(current);
        if base.is_empty() {
            self.mark_current_done();
            return;
        }
        if let Some(last) = self.files.last_mut() {
            if last.status == FileEntryStatus::Current {
                if last.file == base {
                    return;
                }
                last.status = FileEntryStatus::Done;
            }
            if last.file == base && last.status == FileEntryStatus::Done {
                return;
            }
        }
        self.files.push(FileEntry {
            file: base.to_string(),
            status: FileEntryStatus::Current,
            reason: None,
        });
    }

    pub fn update_files(&mut self, done: usize, total: usize, current: impl Into<String>) {
        self.files_done = done;
        self.files_total = total;
        if self.unit == ProgressUnit::Files {
            self.done = done as u64;
            self.total = total as u64;
        }
        let current = current.into();
        self.current_file = current.clone();
        self.sync_file_entry(&current);
    }

    pub fn update_bytes(&mut self, received: u64, total: u64) {
        self.bytes_done = received;
        if total > 0 {
            self.bytes_total = total;
        }
        if self.unit == ProgressUnit::Bytes {
            self.done = received;
            self.total = total;
        }
    }

    pub fn add_error(&mut self, file: impl Into<String>, reason: impl Into<String>) {
        let file = file.into();
        let reason = reason.into();
        self.errors.push(OperationError {
            file: file.clone(),
            reason: reason.clone(),
        });
        let base = Self::base_file_name(&file).to_string();
        if let Some(entry) = self.files.iter_mut().rev().find(|entry| entry.file == base) {
            entry.status = FileEntryStatus::Error;
            entry.reason = Some(reason);
        } else {
            self.files.push(FileEntry {
                file: base,
                status: FileEntryStatus::Error,
                reason: Some(reason),
            });
        }
    }

    pub fn toggle_pause(&mut self) {
        if self.finished || self.cancel_requested {
            return;
        }
        self.paused = !self.paused;
        if let Some(control) = &self.control {
            control.set_paused(self.paused);
        }
        if self.paused {
            self.paused_at = Some(Instant::now());
        } else if let Some(paused_at) = self.paused_at.take() {
            self.paused_total += paused_at.elapsed();
        }
    }

    pub fn request_cancel(&mut self) {
        if self.finished || self.cancel_requested {
            return;
        }
        self.cancel_requested = true;
        if let Some(control) = &self.control {
            control.cancel();
        }
    }

    pub fn finish(&mut self, summary: impl Into<String>, canceled: bool) {
        if self.finished {
            return;
        }
        let elapsed = self.active_elapsed();
        self.finished = true;
        self.canceled = canceled;
        self.cancel_requested = false;
        self.summary = summary.into();
        self.finished_elapsed = Some(elapsed);
        if let Some(control) = &self.control {
            control.set_paused(false);
        }
        self.control = None;
        self.paused = false;
        self.paused_at = None;
        if self.total > 0 {
            self.done = self.done.min(self.total);
        }
        for entry in &mut self.files {
            if entry.status == FileEntryStatus::Current {
                entry.status = if canceled {
                    FileEntryStatus::Canceled
                } else {
                    FileEntryStatus::Done
                };
            }
        }
    }

    pub fn is_active(&self) -> bool {
        self.visible && !self.finished
    }

    fn active_elapsed(&self) -> Duration {
        if self.finished
            && let Some(elapsed) = self.finished_elapsed
        {
            return elapsed;
        }
        let Some(started) = self.started else {
            return Duration::ZERO;
        };
        let mut elapsed = started.elapsed();
        if self.paused
            && let Some(paused_at) = self.paused_at
        {
            elapsed = elapsed.saturating_sub(paused_at.elapsed());
        }
        elapsed.saturating_sub(self.paused_total)
    }

    pub fn elapsed(&self) -> Duration {
        self.active_elapsed()
    }

    pub fn remaining(&self) -> Option<Duration> {
        if self.finished {
            return if self.canceled {
                None
            } else {
                Some(Duration::ZERO)
            };
        }
        if self.total == 0 || self.done == 0 || self.done >= self.total {
            return if self.total > 0 && self.done >= self.total {
                Some(Duration::ZERO)
            } else {
                None
            };
        }
        let elapsed = self.active_elapsed().as_secs_f64();
        if elapsed < 0.05 {
            return None;
        }
        let remaining = elapsed * (self.total - self.done) as f64 / self.done as f64;
        if remaining.is_finite() && remaining >= 0.0 {
            Some(Duration::from_secs_f64(remaining))
        } else {
            None
        }
    }

    pub fn speed(&self) -> Option<f64> {
        let elapsed = self.active_elapsed().as_secs_f64();
        if self.bytes_done > 0 && elapsed > 0.05 {
            Some(self.bytes_done as f64 / elapsed)
        } else {
            None
        }
    }

    pub fn fraction(&self) -> f32 {
        if self.total > 0 {
            (self.done.min(self.total) as f64 / self.total as f64) as f32
        } else if self.finished {
            1.0
        } else {
            0.0
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, palette: &Palette) {
        if !self.visible {
            return;
        }
        if !self.finished {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let title = self.title.clone();
        let badge = self.modal_badge();
        let logical_size = modal_logical_size(ctx);
        let mut open = true;
        show_modal_badge(
            ctx,
            "operation_progress_modal",
            &title,
            Some(&badge),
            Some(&mut open),
            |ui| self.draw_contents_v3(ui, palette, logical_size),
        );
        if !open {
            if self.finished {
                self.visible = false;
                self.close_requested = true;
            } else {
                self.request_cancel();
            }
        }
    }

    fn modal_badge(&self) -> String {
        if self.title != "Добавление файлов" {
            return self.operation.clone();
        }
        let count = self.files_total.max(self.files.len()).max(1);
        let source = self
            .files
            .first()
            .map(|entry| entry.file.as_str())
            .unwrap_or(self.current_file.as_str());
        let ext = std::path::Path::new(source)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_lowercase();
        let kind = match ext.as_str() {
            "pdf" => "PDF",
            "csv" | "txt" => "CSV",
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" => "Изобр.",
            _ => "Файл",
        };
        let word = match count {
            1 => "файл",
            2..=4 => "файла",
            _ => "файлов",
        };
        format!("{kind} · {count} {word}")
    }

    #[allow(dead_code)]
    fn draw_contents(&mut self, ui: &mut egui::Ui, palette: &Palette, size: egui::Vec2) {
        ui.style_mut().spacing.item_spacing = egui::vec2(6.0, 4.0);
        ui.set_min_width(size.x - 14.0);
        ui.set_max_width(size.x - 14.0);
        // Крестик закрытия в правом верхнем углу: во время операции — отмена,
        // после завершения — закрыть окно.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            if close_x_button(ui) {
                if self.finished {
                    self.visible = false;
                    self.close_requested = true;
                } else {
                    self.request_cancel();
                }
            }
        });
        let elapsed = self.elapsed();
        let remaining = self.remaining();
        let speed = self.speed();
        let total_bytes = if self.bytes_total > 0 {
            format_bytes(self.bytes_total)
        } else {
            "—".to_string()
        };
        let done_bytes = if self.bytes_done > 0 {
            format_bytes(self.bytes_done)
        } else {
            "—".to_string()
        };
        let files_total = if self.files_total > 0 {
            self.files_total
        } else if self.unit == ProgressUnit::Bytes && self.total > 0 {
            1
        } else {
            0
        };
        let files_done = if self.unit == ProgressUnit::Bytes {
            usize::from(self.done > 0)
        } else {
            self.files_done
        };

        let stat_label = |text: &str| hint_text(text, palette);
        egui::Grid::new("operation_progress_stats")
            .num_columns(4)
            .spacing([10.0, 3.0])
            .show(ui, |ui| {
                ui.label(stat_label("Прошло:"));
                ui.label(value_text(format_duration(elapsed)));
                ui.label(stat_label("Всего:"));
                ui.label(value_text(total_bytes.clone()));
                ui.end_row();
                ui.label(stat_label("Осталось:"));
                ui.label(value_text(
                    remaining.map_or_else(|| "—".to_string(), format_duration),
                ));
                ui.label(stat_label("Скорость:"));
                ui.label(value_text(
                    speed.map_or_else(|| "—".to_string(), format_speed),
                ));
                ui.end_row();
                ui.label(stat_label("Файлов:"));
                ui.label(value_text(format!("{files_done} / {files_total}")));
                ui.label(stat_label("Размер:"));
                ui.label(value_text(format!("{done_bytes} / {total_bytes}")));
                ui.end_row();
                ui.label(stat_label("Ошибок:"));
                ui.label(value_text(self.errors.len().to_string()));
                ui.label(stat_label("Операция:"));
                ui.label(value_text(self.operation.clone()));
                ui.end_row();
            });

        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.label(hint_text("Текущий файл:", palette));
            let current = if self.current_file.is_empty() {
                "—"
            } else {
                self.current_file.as_str()
            };
            let current_response =
                ui.add(egui::Label::new(mono_hint_text(current, palette)).truncate());
            if !self.current_file.is_empty() {
                current_response.on_hover_text(&self.current_file);
            }
        });

        ui.add_space(2.0);
        let percent = (self.fraction() * 100.0).round() as i32;
        ui.label(
            egui::RichText::new(format!("Выполнено: {percent}%"))
                .size(TEXT_NOTE_SIZE)
                .strong(),
        );
        ui.add_space(1.0);
        draw_progress_bar(ui, self.fraction(), palette);
        if !self.summary.is_empty() {
            ui.add_space(1.0);
            let color = if self.canceled {
                palette.danger
            } else if self.errors.is_empty() {
                palette.success
            } else {
                palette.text
            };
            let summary_response = ui.add(
                egui::Label::new(
                    egui::RichText::new(&self.summary)
                        .size(TEXT_NOTE_SIZE)
                        .strong()
                        .color(color),
                )
                .truncate(),
            );
            summary_response.on_hover_text(&self.summary);
        }

        ui.add_space(2.0);
        let done_files = self
            .files
            .iter()
            .filter(|entry| entry.status == FileEntryStatus::Done)
            .count();
        ui.label(section_label_text(
            format!(
                "Ход обработки файлов (готово {done_files}, ошибок {}):",
                self.errors.len()
            ),
            palette,
        ));
        egui::Frame::new()
            .fill(palette.card_alt)
            .stroke(egui::Stroke::new(1.0_f32, palette.border))
            .corner_radius(6)
            .inner_margin(FILE_LIST_INNER_MARGIN as i8)
            .show(ui, |ui| {
                ui.set_min_height(FILE_PROGRESS_LIST_HEIGHT);
                ui.set_max_height(FILE_PROGRESS_LIST_HEIGHT);
                if self.files.is_empty() {
                    ui.label(hint_text("Файлов пока нет", palette));
                } else {
                    let total_rows = self.files.len();
                    egui::ScrollArea::vertical()
                        .id_salt("operation_progress_files")
                        .auto_shrink([false, false])
                        .max_height(FILE_PROGRESS_SCROLL_HEIGHT)
                        .stick_to_bottom(true)
                        .show_rows(ui, ROW_HEIGHT, total_rows, |ui, row_range| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for index in row_range {
                                let entry = &self.files[index];
                                let (prefix, color, strong) = match entry.status {
                                    FileEntryStatus::Done => ("Готово: ", palette.text, false),
                                    FileEntryStatus::Current => ("Сейчас: ", palette.accent, true),
                                    FileEntryStatus::Error => ("Ошибка: ", palette.danger, true),
                                    FileEntryStatus::Canceled => {
                                        ("Отменено: ", palette.muted, false)
                                    }
                                };
                                let line = if let Some(reason) = &entry.reason {
                                    format!("{prefix}{} — {reason}", entry.file)
                                } else {
                                    format!("{prefix}{}", entry.file)
                                };
                                let mut rich = egui::RichText::new(&line)
                                    .size(TEXT_SMALL_SIZE)
                                    .color(color);
                                if strong {
                                    rich = rich.strong();
                                }
                                let response = if entry.status == FileEntryStatus::Error {
                                    egui::Frame::new()
                                        .fill(error_bg(palette))
                                        .corner_radius(5)
                                        .inner_margin(egui::Margin::symmetric(4, 0))
                                        .show(ui, |ui| {
                                            ui.add_sized(
                                                [ui.available_width(), ROW_HEIGHT],
                                                egui::Label::new(rich).truncate(),
                                            )
                                        })
                                        .inner
                                } else {
                                    ui.add_sized(
                                        [ui.available_width(), ROW_HEIGHT],
                                        egui::Label::new(rich).truncate(),
                                    )
                                };
                                response.on_hover_text(line);
                            }
                        });
                }
            });

        modal_footer(ui, palette, |ui| {
            if self.finished {
                if style_button(ui, palette, "Продолжить", ButtonKind::Primary) {
                    self.visible = false;
                    self.close_requested = true;
                }
                if style_button(ui, palette, "Журнал с КМ", ButtonKind::Secondary) {
                    self.visible = false;
                    self.open_journal_requested = true;
                }
                if style_button(ui, palette, "Закрыть", ButtonKind::Secondary) {
                    self.visible = false;
                    self.close_requested = true;
                }
            } else if self.cancel_requested {
                let _ = style_button_enabled(ui, palette, "Пауза", ButtonKind::Primary, false);
                let _ = style_button_enabled(ui, palette, "Отмена…", ButtonKind::Secondary, false);
            } else {
                let pause_label = if self.paused {
                    "Продолжить"
                } else {
                    "Пауза"
                };
                if style_button(ui, palette, pause_label, ButtonKind::Primary) {
                    self.toggle_pause();
                }
                if style_button(ui, palette, "Отмена", ButtonKind::Secondary) {
                    self.request_cancel();
                }
            }
        });
    }

    fn draw_contents_v3(&mut self, ui: &mut egui::Ui, palette: &Palette, _size: egui::Vec2) {
        let _ = palette;
        let elapsed = self.elapsed();
        let remaining = self.remaining();
        let speed = self.speed();
        let errors_count = self.errors.len();
        let files_total = self.files_total.max(self.files.len());
        let files_done = self.files_done.min(files_total.max(self.files_done));
        let done_files = self
            .files
            .iter()
            .filter(|entry| entry.status == FileEntryStatus::Done)
            .count();
        let kind = if !self.finished {
            ModalResultKind::Active
        } else if self.canceled {
            ModalResultKind::Warning
        } else if errors_count == 0 {
            ModalResultKind::Success
        } else if done_files == 0 {
            ModalResultKind::Error
        } else {
            ModalResultKind::Warning
        };
        let total_width = ui.available_width().max(120.0);
        let body_h = (ui.available_height() - 56.0).max(90.0);
        let percent = (self.fraction() * 100.0).round() as i32;
        let is_files_modal = self.title == "Добавление файлов";

        egui::ScrollArea::vertical()
            .id_salt("progress_modal_body_v3")
            .max_height(body_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(total_width);
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                if kind != ModalResultKind::Active {
                    let (banner_title, banner_sub) = match kind {
                        ModalResultKind::Error if is_files_modal => (
                            "Коды не найдены".to_string(),
                            format!(
                                "Обработан {files_done} из {files_total} файлов · Ошибок: {errors_count} · Время: {}",
                                format_duration(elapsed)
                            ),
                        ),
                        ModalResultKind::Success if is_files_modal => (
                            "Все файлы обработаны".to_string(),
                            format!(
                                "Обработано {files_done} из {files_total} файлов · Время: {}",
                                format_duration(elapsed)
                            ),
                        ),
                        ModalResultKind::Warning if is_files_modal => (
                            "Обработано с ошибками".to_string(),
                            format!(
                                "Обработано {files_done} из {files_total} файлов · Ошибок: {errors_count} · Время: {}",
                                format_duration(elapsed)
                            ),
                        ),
                        ModalResultKind::Error => {
                            ("Завершено с ошибкой".to_string(), self.summary.clone())
                        }
                        ModalResultKind::Success => ("Готово".to_string(), self.summary.clone()),
                        ModalResultKind::Warning => (
                            "Завершено с предупреждениями".to_string(),
                            self.summary.clone(),
                        ),
                        ModalResultKind::Active => unreachable!(),
                    };
                    draw_result_banner(ui, kind, &banner_title, &banner_sub);
                }
                let status_text = match kind {
                    ModalResultKind::Error => "Завершено с ошибкой".to_string(),
                    ModalResultKind::Warning => "Завершено с предупреждениями".to_string(),
                    ModalResultKind::Success => "Успешно завершено".to_string(),
                    ModalResultKind::Active if self.paused => "Пауза".to_string(),
                    ModalResultKind::Active => format!("{}…", self.operation),
                };
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Выполнено: {percent}%"))
                            .size(10.5)
                            .color(mcol(0xeef2f9)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(status_text)
                                .size(10.5)
                                .color(mcol(0xa8b3c7)),
                        );
                    });
                });
                draw_modal_progress(ui, self.fraction(), kind);
                let gap = 8.0;
                let chip_w = ((ui.available_width() - gap * 2.0) / 3.0).max(70.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let size_text = format_bytes(if self.bytes_done > 0 {
                        self.bytes_done
                    } else {
                        self.bytes_total
                    });
                    kpi_chip(
                        ui,
                        chip_w,
                        "ФАЙЛОВ",
                        &format!("{files_done}/{files_total}"),
                        mcol(0xeef2f9),
                    );
                    kpi_chip(ui, chip_w, "РАЗМЕР", &size_text, mcol(0xeef2f9));
                    kpi_chip(
                        ui,
                        chip_w,
                        "ОШИБОК",
                        &errors_count.to_string(),
                        if errors_count > 0 {
                            mcol(0xe11d48)
                        } else {
                            mcol(0x22c55e)
                        },
                    );
                });
                let details_label = format!(
                    "{} Подробности операции",
                    if self.details_open { "▾" } else { "▸" }
                );
                let details_resp = ui.add(
                    egui::Label::new(
                        egui::RichText::new(details_label)
                            .size(10.0)
                            .color(mcol(0xa8b3c7)),
                    )
                    .sense(egui::Sense::click()),
                );
                if details_resp.clicked() {
                    self.details_open = !self.details_open;
                }
                if self.details_open {
                    egui::Grid::new("progress_details_grid_v3")
                        .num_columns(2)
                        .spacing([10.0, 3.0])
                        .show(ui, |ui| {
                            let mut row = |name: &str, value: String| {
                                ui.label(
                                    egui::RichText::new(name)
                                        .size(10.0)
                                        .color(mcol(0x6f7b91)),
                                );
                                ui.label(
                                    egui::RichText::new(value)
                                        .size(10.0)
                                        .color(mcol(0xeef2f9)),
                                );
                                ui.end_row();
                            };
                            row("Операция", self.operation.clone());
                            row("Прошло", format_duration(elapsed));
                            row(
                                "Осталось",
                                remaining.map_or_else(|| "—".to_string(), format_duration),
                            );
                            row(
                                "Скорость",
                                speed.map_or_else(|| "—".to_string(), format_speed),
                            );
                            row(
                                "Текущий файл",
                                if self.current_file.is_empty() {
                                    "—".to_string()
                                } else {
                                    self.current_file.clone()
                                },
                            );
                            row("Всего", format_bytes(self.bytes_total));
                        });
                }
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "ХОД ОБРАБОТКИ · ГОТОВО {done_files} · ОШИБОК {errors_count}"
                        ))
                        .size(10.0)
                        .strong()
                        .color(mcol(0x6f7b91)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if filter_chip(
                            ui,
                            &format!("Ошибки ({errors_count})"),
                            self.files_filter == 2,
                        ) {
                            self.files_filter = 2;
                        }
                        if filter_chip(
                            ui,
                            &format!("Готово ({done_files})"),
                            self.files_filter == 1,
                        ) {
                            self.files_filter = 1;
                        }
                        if filter_chip(
                            ui,
                            &format!("Все ({})", self.files.len()),
                            self.files_filter == 0,
                        ) {
                            self.files_filter = 0;
                        }
                    });
                });
                let filter = self.files_filter;
                let filtered: Vec<FileEntry> = self
                    .files
                    .iter()
                    .filter(|entry| match filter {
                        1 => entry.status == FileEntryStatus::Done,
                        2 => entry.status == FileEntryStatus::Error,
                        _ => true,
                    })
                    .cloned()
                    .collect();
                egui::Frame::new()
                    .fill(mcol(0x10141c))
                    .stroke(egui::Stroke::new(1.0_f32, mcol(0x262d3b)))
                    .corner_radius(egui::CornerRadius::same(5))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if filtered.is_empty() {
                            ui.label(
                                egui::RichText::new("Файлов пока нет")
                                    .size(10.0)
                                    .color(mcol(0x6f7b91)),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("progress_files_v3")
                                .max_height(110.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    for entry in &filtered {
                                        let dot_color = match entry.status {
                                            FileEntryStatus::Done => mcol(0x22c55e),
                                            FileEntryStatus::Error => mcol(0xe11d48),
                                            FileEntryStatus::Current => mcol(0x8b5cf6),
                                            FileEntryStatus::Canceled => mcol(0x6f7b91),
                                        };
                                        ui.horizontal(|ui| {
                                            let (dot_rect, _) = ui.allocate_exact_size(
                                                egui::vec2(8.0, 30.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().circle_filled(
                                                egui::pos2(
                                                    dot_rect.left() + 4.0,
                                                    dot_rect.center().y,
                                                ),
                                                3.0,
                                                dot_color,
                                            );
                                            ui.vertical(|ui| {
                                                let short = entry
                                                    .file
                                                    .rsplit(['\\', '/'])
                                                    .next()
                                                    .unwrap_or(&entry.file);
                                                let resp = ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(short)
                                                            .size(11.0)
                                                            .monospace()
                                                            .color(mcol(0xeef2f9)),
                                                    )
                                                    .truncate(),
                                                );
                                                resp.on_hover_text(&entry.file);
                                                if let Some(reason) = &entry.reason {
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(reason)
                                                                .size(9.5)
                                                                .color(
                                                                    if entry.status
                                                                        == FileEntryStatus::Error
                                                                    {
                                                                        mcol(0xfca5a5)
                                                                    } else {
                                                                        mcol(0x6f7b91)
                                                                    },
                                                                ),
                                                        )
                                                        .truncate(),
                                                    );
                                                }
                                            });
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if mini_icon_button(ui, "⧉") {
                                                        ui.ctx().copy_text(entry.file.clone());
                                                    }
                                                    if mini_icon_button(ui, "↗") {
                                                        open_path_in_explorer(&entry.file);
                                                    }
                                                },
                                            );
                                        });
                                    }
                                });
                        }
                    });
                if let Some(err) = self.errors.last() {
                    draw_error_detail_strip(ui, &err.reason, &err.file);
                }
            });
        ui.add_space(2.0);
        self.draw_footer_v3(ui);
    }

    fn draw_footer_v3(&mut self, ui: &mut egui::Ui) {
        let line_y = ui.cursor().min.y;
        ui.painter().hline(
            ui.max_rect().x_range(),
            line_y,
            egui::Stroke::new(1.0_f32, mcol(0x262d3b)),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if let Some(img) = crate::theme::icon("circle-question-mark", mcol(0x6f7b91), 12.0) {
                ui.add(img);
            }
            let hint = if self.finished {
                "Ошибка не остановит обработку остальных файлов"
            } else {
                "Идёт обработка — можно поставить на паузу или отменить"
            };
            ui.add(
                egui::Label::new(egui::RichText::new(hint).size(9.5).color(mcol(0x6f7b91)))
                    .truncate(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.finished {
                    if modal_button(ui, "Продолжить", ModalButtonKind::Primary) {
                        self.visible = false;
                        self.close_requested = true;
                    }
                    if modal_button(ui, "Закрыть", ModalButtonKind::Ghost) {
                        self.visible = false;
                        self.close_requested = true;
                    }
                    if modal_button(ui, "Журнал с КМ", ModalButtonKind::Ghost) {
                        self.visible = false;
                        self.open_journal_requested = true;
                    }
                } else if self.cancel_requested {
                    let _ = modal_button_disabled(ui, "Отмена…");
                    let _ = modal_button_disabled(ui, "Пауза");
                } else {
                    let pause_label = if self.paused {
                        "Продолжить"
                    } else {
                        "Пауза"
                    };
                    if modal_button(ui, pause_label, ModalButtonKind::Primary) {
                        self.toggle_pause();
                    }
                    if modal_button(ui, "Отмена", ModalButtonKind::Ghost) {
                        self.request_cancel();
                    }
                }
            });
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModalResultKind {
    Active,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModalButtonKind {
    Primary,
    Ghost,
}

fn draw_result_banner(ui: &mut egui::Ui, kind: ModalResultKind, title: &str, subtitle: &str) {
    let (bg, border, accent, glyph) = match kind {
        ModalResultKind::Error => (
            egui::Color32::from_rgba_unmultiplied(0xe1, 0x1d, 0x48, 30),
            egui::Color32::from_rgba_unmultiplied(0xe1, 0x1d, 0x48, 102),
            mcol(0xe11d48),
            "triangle-alert",
        ),
        ModalResultKind::Warning => (
            egui::Color32::from_rgba_unmultiplied(0xf5, 0x9e, 0x0b, 24),
            egui::Color32::from_rgba_unmultiplied(0xf5, 0x9e, 0x0b, 97),
            mcol(0xf59e0b),
            "triangle-alert",
        ),
        ModalResultKind::Success => (
            egui::Color32::from_rgba_unmultiplied(0x22, 0xc5, 0x5e, 30),
            egui::Color32::from_rgba_unmultiplied(0x22, 0xc5, 0x5e, 90),
            mcol(0x22c55e),
            "check",
        ),
        ModalResultKind::Active => (
            mcol(0x181d27),
            mcol(0x262d3b),
            mcol(0x8b5cf6),
            "circle-question-mark",
        ),
    };
    egui::Frame::new()
        .fill(bg)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, egui::CornerRadius::same(6), accent);
                if let Some(icon) = crate::theme::icon(glyph, egui::Color32::WHITE, 13.0) {
                    ui.put(rect, icon);
                }
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(title)
                            .size(12.5)
                            .strong()
                            .color(mcol(0xeef2f9)),
                    );
                    ui.label(
                        egui::RichText::new(subtitle)
                            .size(10.5)
                            .color(mcol(0xa8b3c7)),
                    );
                });
            });
        });
}

fn draw_modal_progress(ui: &mut egui::Ui, progress: f32, kind: ModalResultKind) {
    let width = ui.available_width().max(96.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 8.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(4), mcol(0x10141c));
    let progress = progress.clamp(0.0, 1.0);
    if progress <= 0.0 {
        return;
    }
    let filled = (rect.width() * progress).max(2.0).min(rect.width());
    let fill_rect = egui::Rect::from_min_size(rect.min, egui::vec2(filled, rect.height()));
    let (start, end) = match kind {
        ModalResultKind::Error => (mcol(0xe11d48), mcol(0xbe123c)),
        ModalResultKind::Warning => (mcol(0xf59e0b), mcol(0xd97706)),
        ModalResultKind::Success => (mcol(0x22c55e), mcol(0x16a34a)),
        ModalResultKind::Active => (mcol(0x9b6dff), mcol(0x7c3aed)),
    };
    paint_rounded_gradient(ui.painter(), fill_rect, 4.0, start, end);
}

fn kpi_chip(ui: &mut egui::Ui, width: f32, label: &str, value: &str, value_color: egui::Color32) {
    ui.allocate_ui(egui::vec2(width, 0.0), |ui| {
        ui.set_width(width);
        egui::Frame::new()
            .fill(mcol(0x181d27))
            .stroke(egui::Stroke::new(1.0_f32, mcol(0x262d3b)))
            .corner_radius(egui::CornerRadius::same(5))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_width((width - 16.0).max(20.0));
                ui.label(
                    egui::RichText::new(label)
                        .size(9.0)
                        .strong()
                        .color(mcol(0x6f7b91)),
                );
                ui.label(
                    egui::RichText::new(value)
                        .size(12.0)
                        .strong()
                        .color(value_color),
                );
            });
    });
}

fn filter_chip(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    let fill = if active {
        egui::Color32::from_rgba_unmultiplied(0x8b, 0x5c, 0xf6, 41)
    } else {
        egui::Color32::TRANSPARENT
    };
    let stroke = if active {
        egui::Color32::from_rgba_unmultiplied(0x8b, 0x5c, 0xf6, 115)
    } else {
        mcol(0x262d3b)
    };
    let color = if active {
        mcol(0xc4b5fd)
    } else {
        mcol(0xa8b3c7)
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label).size(9.5).color(color))
            .fill(fill)
            .stroke(egui::Stroke::new(1.0_f32, stroke))
            .corner_radius(egui::CornerRadius::same(10))
            .min_size(egui::vec2(0.0, 20.0)),
    )
    .clicked()
}

fn modal_button(ui: &mut egui::Ui, label: &str, kind: ModalButtonKind) -> bool {
    let (fill, stroke, color) = match kind {
        ModalButtonKind::Primary => (mcol(0x7c3aed), mcol(0xa78bfa), egui::Color32::WHITE),
        ModalButtonKind::Ghost => (egui::Color32::TRANSPARENT, mcol(0x344055), mcol(0xeef2f9)),
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label).size(11.0).strong().color(color))
            .fill(fill)
            .stroke(egui::Stroke::new(1.0_f32, stroke))
            .corner_radius(egui::CornerRadius::same(5))
            .min_size(egui::vec2(0.0, 28.0)),
    )
    .clicked()
}

fn modal_button_disabled(ui: &mut egui::Ui, label: &str) -> bool {
    ui.add_enabled(
        false,
        egui::Button::new(egui::RichText::new(label).size(11.0).strong())
            .corner_radius(egui::CornerRadius::same(5))
            .min_size(egui::vec2(0.0, 28.0)),
    )
    .clicked()
}

fn mini_icon_button(ui: &mut egui::Ui, glyph: &str) -> bool {
    ui.add(
        egui::Button::new(egui::RichText::new(glyph).size(11.0).color(mcol(0xa8b3c7)))
            .fill(egui::Color32::TRANSPARENT)
            .stroke(egui::Stroke::new(1.0_f32, mcol(0x262d3b)))
            .corner_radius(egui::CornerRadius::same(4))
            .min_size(egui::vec2(22.0, 22.0)),
    )
    .on_hover_text(if glyph == "⧉" {
        "Копировать путь"
    } else {
        "Открыть файл"
    })
    .clicked()
}

fn open_path_in_explorer(path: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{path}"))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
    let _ = path;
}

fn draw_error_detail_strip(ui: &mut egui::Ui, reason: &str, path: &str) {
    egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(0xe1, 0x1d, 0x48, 20))
        .stroke(egui::Stroke::new(
            1.0_f32,
            egui::Color32::from_rgba_unmultiplied(0xe1, 0x1d, 0x48, 97),
        ))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if let Some(icon) = crate::theme::icon("triangle-alert", mcol(0xfca5a5), 13.0) {
                    ui.add(icon);
                }
                ui.vertical(|ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("Причина: {reason}"))
                                .size(10.5)
                                .color(mcol(0xeef2f9)),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("Путь: {path}"))
                                .size(9.5)
                                .color(mcol(0x6f7b91)),
                        )
                        .wrap(),
                    );
                });
            });
        });
}

/// Длительность в формате `ЧЧ:ММ:СС`.
pub fn format_duration(duration: Duration) -> String {
    let total = duration.as_secs();
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    format!("{hours:02}:{minutes:02}:{seconds:02}")
}

/// Размер в человекочитаемом виде.
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    let value = bytes as f64;
    if value >= KIB * KIB * KIB {
        format!("{:.2} ГБ", value / (KIB * KIB * KIB))
    } else if value >= KIB * KIB {
        format!("{:.1} МБ", value / (KIB * KIB))
    } else if value >= KIB {
        format!("{:.0} КБ", value / KIB)
    } else {
        format!("{bytes} Б")
    }
}

/// Тёмно-зелёный градиент заполненной части шкалы загрузки.
fn progress_gradient(palette: &Palette) -> (egui::Color32, egui::Color32) {
    if palette.dark {
        (
            egui::Color32::from_rgb(0x2a, 0x5d, 0x43),
            egui::Color32::from_rgb(0x3d, 0x7f, 0x5c),
        )
    } else {
        (
            egui::Color32::from_rgb(0x2f, 0x6e, 0x50),
            egui::Color32::from_rgb(0x47, 0x91, 0x6c),
        )
    }
}

fn mix_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    egui::Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn paint_rounded_gradient(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    start: egui::Color32,
    end: egui::Color32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let radius = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let segments = 6;
    let corners = [
        (
            egui::pos2(rect.left() + radius, rect.top() + radius),
            180.0_f32,
        ),
        (
            egui::pos2(rect.right() - radius, rect.top() + radius),
            270.0_f32,
        ),
        (
            egui::pos2(rect.right() - radius, rect.bottom() - radius),
            0.0_f32,
        ),
        (
            egui::pos2(rect.left() + radius, rect.bottom() - radius),
            90.0_f32,
        ),
    ];
    let mut points = Vec::with_capacity(4 * (segments + 1));
    for (center, start_angle) in corners {
        for step in 0..=segments {
            let angle = (start_angle + 90.0 * step as f32 / segments as f32).to_radians();
            points.push(egui::pos2(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            ));
        }
    }
    let color_at = |x: f32| {
        let t = ((x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        mix_color(start, end, t)
    };
    let mut mesh = egui::epaint::Mesh::default();
    mesh.colored_vertex(rect.center(), mix_color(start, end, 0.5));
    for point in &points {
        mesh.colored_vertex(*point, color_at(point.x));
    }
    for index in 0..points.len() {
        let next = (index + 1) % points.len();
        mesh.add_triangle(0, index as u32 + 1, next as u32 + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn draw_progress_bar(ui: &mut egui::Ui, progress: f32, palette: &Palette) {
    let width = ui.available_size_before_wrap().x.max(96.0);
    let height = 16.0;
    let (outer_rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    if !ui.is_rect_visible(outer_rect) {
        return;
    }
    let radius = 8.0;
    ui.painter().rect_filled(
        outer_rect,
        egui::CornerRadius::same(radius as u8),
        palette.field,
    );
    let progress = progress.clamp(0.0, 1.0);
    if progress <= 0.0 {
        return;
    }
    let filled_width = (outer_rect.width() * progress)
        .max(2.0)
        .min(outer_rect.width());
    let fill_rect = egui::Rect::from_min_size(
        outer_rect.min,
        egui::vec2(filled_width, outer_rect.height()),
    );
    let (start, end) = progress_gradient(palette);
    paint_rounded_gradient(ui.painter(), fill_rect, radius, start, end);
}

/// Скорость в байтах в секунду.
pub fn format_speed(bytes_per_second: f64) -> String {
    if !bytes_per_second.is_finite() || bytes_per_second <= 0.0 {
        return "—".to_string();
    }
    format!("{}/с", format_bytes(bytes_per_second.round() as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_and_bytes_formatting() {
        assert_eq!(format_duration(Duration::from_secs(713)), "00:11:53");
        assert_eq!(format_duration(Duration::from_secs(3661)), "01:01:01");
        assert_eq!(format_bytes(512), "512 Б");
        assert_eq!(format_bytes(1536), "2 КБ");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 МБ");
        assert_eq!(format_speed(0.0), "—");
        assert!(format_speed(1024.0 * 1024.0).ends_with("/с"));
    }

    #[test]
    fn progress_fraction_and_finish() {
        let control = OperationControl::new();
        let mut modal = ProgressModal::start(
            "Добавление файлов",
            "Добавление",
            ProgressUnit::Files,
            4,
            control,
        );
        modal.update_files(1, 4, "a.pdf");
        assert!((modal.fraction() - 0.25).abs() < f32::EPSILON);
        modal.add_error("b.pdf", "повреждён");
        modal.finish("Готово: 1 из 4", false);
        assert!(modal.finished);
        assert!(!modal.canceled);
        assert_eq!(modal.errors.len(), 1);
        assert_eq!(modal.summary, "Готово: 1 из 4");
        assert_eq!(modal.remaining(), Some(Duration::ZERO));
    }

    #[test]
    fn progress_modal_tracks_file_list_and_error_color() {
        let mut modal = ProgressModal::start(
            "Добавление файлов",
            "Добавление",
            ProgressUnit::Files,
            2,
            OperationControl::new(),
        );
        modal.update_files(0, 2, r"D:\in\a.csv");
        modal.update_files(1, 2, r"D:\in\b.pdf");
        modal.update_files(1, 2, r"D:\in\b.pdf — страница 2/5");
        modal.add_error(r"D:\in\b.pdf", "повреждён");
        assert_eq!(modal.files.len(), 2);
        assert_eq!(modal.files[0].status, FileEntryStatus::Done);
        assert_eq!(modal.files[1].status, FileEntryStatus::Error);
        assert_eq!(modal.files[1].reason.as_deref(), Some("повреждён"));
        modal.finish("Готово с ошибкой", false);
        assert_eq!(modal.files[1].status, FileEntryStatus::Error);
    }

    #[test]
    fn progress_fill_is_dark_green_gradient() {
        for skin in crate::theme::Skin::ALL {
            let palette = skin.palette();
            let (start, end) = progress_gradient(&palette);
            for color in [start, end] {
                assert!(
                    color.g() > color.r() && color.g() > color.b() && color.g() < 180,
                    "цвет шкалы должен быть тёмно-зелёным: {color:?}"
                );
            }
            assert_ne!(start, end);
        }
    }

    #[test]
    fn pause_and_cancel_control_worker() {
        let control = OperationControl::new();
        let mut modal = ProgressModal::start(
            "Тест",
            "Добавление",
            ProgressUnit::Files,
            2,
            control.clone(),
        );
        modal.toggle_pause();
        assert!(modal.paused);
        assert!(control.is_paused());
        modal.toggle_pause();
        assert!(!control.is_paused());
        modal.request_cancel();
        assert!(modal.cancel_requested);
        assert!(control.is_canceled());
        assert!(!control.wait_if_paused());
    }

    #[test]
    fn progress_modal_renders_with_errors() {
        let ctx = egui::Context::default();
        let palette = crate::theme::Skin::default().palette();
        let mut modal = ProgressModal::start(
            "Добавление файлов",
            "Добавление",
            ProgressUnit::Files,
            3,
            OperationControl::new(),
        );
        modal.update_files(1, 3, "C:\\a\\b.pdf");
        modal.add_error("bad.pdf", "повреждён");
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 768.0));
        for _ in 0..3 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    modal.show(ctx, &palette);
                },
            );
        }
        assert!(modal.visible);
        assert_eq!(modal.errors.len(), 1);
    }

    #[test]
    fn modal_size_is_fixed_in_logical_units() {
        let ctx = egui::Context::default();
        assert_eq!(modal_logical_size(&ctx), egui::vec2(552.0, 480.0));
    }

    #[test]
    fn modal_window_keeps_fixed_size() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        let mut open = true;
        let mut rect = egui::Rect::NOTHING;
        for _ in 0..6 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    show_modal(
                        ctx,
                        "test_modal",
                        "Заголовок",
                        Some(&mut open),
                        |ui| {
                            ui.label("текст");
                        },
                    );
                },
            );
            rect = ctx.used_rect();
        }
        assert!(
            (rect.width() - 552.0).abs() < 0.6 && (rect.height() - 480.0).abs() < 0.6,
            "модалка должна быть 552×480, а не {}×{}",
            rect.width(),
            rect.height()
        );
    }

    #[test]
    fn modal_footer_places_buttons_left_with_same_height() {
        let ctx = egui::Context::default();
        let palette = crate::theme::Skin::default().palette();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(570.0, 427.0));
        let mut rects: Vec<egui::Rect> = Vec::new();
        for _ in 0..3 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        modal_footer(ui, &palette, |ui| {
                            let first =
                                style_button_response(ui, &palette, "A", ButtonKind::Primary, true);
                            let second = style_button_response(
                                ui,
                                &palette,
                                "B",
                                ButtonKind::Secondary,
                                true,
                            );
                            let third =
                                style_button_response(ui, &palette, "C", ButtonKind::Ghost, true);
                            rects = vec![first.rect, second.rect, third.rect];
                        });
                    });
                },
            );
        }
        assert_eq!(MODAL_FOOTER_HEIGHT, 48.0);
        assert_eq!(CONTROLS_HEIGHT, 25.0);
        assert_eq!(rects.len(), 3);
        for rect in &rects {
            assert!(
                (rect.height() - CONTROLS_HEIGHT).abs() < 0.6,
                "кнопка футера должна быть 34 px: {rect:?}"
            );
        }
        assert!((rects[0].top() - rects[1].top()).abs() < 0.6);
        assert!((rects[1].top() - rects[2].top()).abs() < 0.6);
        assert!(rects[0].min.x < rects[1].min.x && rects[1].min.x < rects[2].min.x);
        assert!(
            rects[2].max.x < screen.width() / 2.0,
            "кнопки должны быть прижаты влево: {rects:?}"
        );
        assert!(
            ((rects[1].min.x - rects[0].max.x) - 8.0).abs() < 1.0
                && ((rects[2].min.x - rects[1].max.x) - 8.0).abs() < 1.0,
            "зазор между кнопками должен быть 8 px: {rects:?}"
        );
    }

    #[test]
    fn footer_background_reaches_full_modal_width() {
        let body = egui::Rect::from_min_size(egui::pos2(14.0, 300.0), egui::vec2(542.0, 48.0));
        let painted = footer_paint_rect(body, 570.0);
        assert_eq!(painted.min.x, 0.0);
        assert_eq!(painted.max.x, 570.0);
        assert_eq!(painted.height(), 48.0);
        assert_eq!(painted.top(), body.top());
    }

    #[test]
    fn footer_reaches_bottom_of_panel() {
        let ctx = egui::Context::default();
        let palette = crate::theme::Skin::default().palette();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 500.0));
        let mut panel_bottom = 0.0;
        let mut footer_content_bottom = 0.0;
        for _ in 0..3 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        panel_bottom = ui.max_rect().bottom();
                        modal_footer(ui, &palette, |ui| {
                            footer_content_bottom = ui.max_rect().bottom();
                        });
                    });
                },
            );
        }
        assert!(
            (footer_content_bottom + 9.0 - panel_bottom).abs() < 0.6,
            "подвал не доходит до низа: низ подвала {}, низ панели {panel_bottom}",
            footer_content_bottom + 9.0
        );
    }

    #[test]
    fn labeled_field_places_label_above_control() {
        let ctx = egui::Context::default();
        let palette = crate::theme::Skin::default().palette();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 400.0));
        let mut control_rect = egui::Rect::NOTHING;
        let mut start_y = 0.0;
        let mut start_x = 0.0;
        for _ in 0..3 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        start_y = ui.cursor().min.y;
                        start_x = ui.cursor().min.x;
                        labeled_field(ui, &palette, "Размер, мм", 200.0, |ui| {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), CONTROLS_HEIGHT),
                                egui::Sense::hover(),
                            );
                            control_rect = rect;
                        });
                    });
                },
            );
        }
        assert!(
            control_rect.top() >= start_y + TEXT_SMALL_SIZE,
            "подпись должна быть над полем: {control_rect:?}"
        );
        assert!(
            (control_rect.left() - start_x).abs() < 0.6,
            "поле должно быть слева под подписью: поле {control_rect:?}, старт x={start_x}"
        );
        assert!((control_rect.width() - 200.0).abs() < 1.0);
    }

    #[test]
    fn centered_buttons_in_row_keep_full_width() {
        let ctx = egui::Context::default();
        let palette = crate::theme::Skin::default().palette();
        crate::theme::apply(&ctx, crate::theme::Skin::default());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 200.0));
        let mut rects: Vec<egui::Rect> = Vec::new();
        for _ in 0..3 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let dims = CenteredButtonDims {
                                width: 220.0,
                                height: 25.0,
                                primary: false,
                            };
                            let first =
                                centered_button(ui, &palette, "Обновить порты", dims, None, true);
                            let second =
                                centered_button(ui, &palette, "Подключить", dims, None, true);
                            rects = vec![first.rect, second.rect];
                        });
                    });
                },
            );
        }
        assert_eq!(rects.len(), 2);
        for rect in &rects {
            assert!(
                (rect.width() - 220.0).abs() < 0.6,
                "ширина кнопки: {rect:?}"
            );
        }
        let gap = rects[1].min.x - rects[0].max.x;
        assert!(
            (gap - 6.0).abs() < 0.6,
            "кнопки не должны накладываться, зазор {gap}: {rects:?}"
        );
    }

    #[test]
    fn wait_if_paused_blocks_and_resumes() {
        let control = OperationControl::new();
        control.set_paused(true);
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = control.clone();
        let handle = std::thread::spawn(move || {
            let _ = tx.send(worker.wait_if_paused());
        });
        assert!(
            rx.recv_timeout(Duration::from_millis(60)).is_err(),
            "wait_if_paused не должен возвращаться на паузе"
        );
        control.set_paused(false);
        assert!(rx.recv_timeout(Duration::from_secs(2)).expect("ответ"));
        handle.join().expect("поток");
    }

    #[test]
    fn button_hover_state_differs_from_normal_for_all_skins() {
        for skin in crate::theme::Skin::ALL {
            let palette = skin.palette();
            for kind in [
                ButtonKind::Primary,
                ButtonKind::Secondary,
                ButtonKind::Ghost,
            ] {
                let colors = button_colors(&palette, kind);
                assert!(
                    colors.fill_hover != colors.fill
                        || colors.stroke_hover != colors.stroke
                        || colors.text_hover != colors.text,
                    "у кнопки {kind:?} скина {skin:?} нет видимого hover-состояния"
                );
                assert!(
                    colors.fill_active != colors.fill
                        || colors.stroke_active != colors.stroke
                        || colors.text_active != colors.text,
                    "у кнопки {kind:?} скина {skin:?} нет видимого active-состояния"
                );
            }
        }
    }
}
