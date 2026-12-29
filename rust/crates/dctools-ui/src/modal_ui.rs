//! Переиспользуемые компоненты модальных окон DC Tools 3.0.
//!
//! Все размеры заданы в логических px до глобального масштаба 1.4×.
//! Компоненты используются в модалке обновления и в общем прогрессе
//! («Добавление файлов»), чтобы визуальный язык был единым.

use eframe::egui;

use crate::progress::ButtonKind;
use crate::theme;

const BG_WINDOW: u32 = 0x0d1015;
const BG_PANEL: u32 = 0x13171f;
const BG_CARD: u32 = 0x181d27;
const BG_INPUT: u32 = 0x10141c;
const BORDER: u32 = 0x262d3b;
const BORDER_STRONG: u32 = 0x344055;
const TEXT_MAIN: u32 = 0xeef2f9;
const TEXT_SECONDARY: u32 = 0xa8b3c7;
const TEXT_MUTED: u32 = 0x6f7b91;
const SUCCESS: u32 = 0x22c55e;
const WARNING: u32 = 0xf59e0b;
const WARNING_TEXT: u32 = 0xfcd34d;
const DANGER: u32 = 0xe11d48;

fn col(rgb: u32) -> egui::Color32 {
    egui::Color32::from_rgb(
        ((rgb >> 16) & 0xff) as u8,
        ((rgb >> 8) & 0xff) as u8,
        (rgb & 0xff) as u8,
    )
}

fn rgba(rgb: u32, alpha: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(
        ((rgb >> 16) & 0xff) as u8,
        ((rgb >> 8) & 0xff) as u8,
        (rgb & 0xff) as u8,
        alpha,
    )
}

/// Акцент текущего скина для модалок: палитра берётся из `ui.ctx()`.
fn accent(ui: &egui::Ui) -> egui::Color32 {
    theme::current(ui.ctx()).accent
}

fn accent_with_alpha(ui: &egui::Ui, alpha: u8) -> egui::Color32 {
    let color = accent(ui);
    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn accent_light(ui: &egui::Ui) -> egui::Color32 {
    mix(accent(ui), egui::Color32::WHITE, 0.25)
}

/// Ширина модалки: min(552, 92% ширины окна), логические px.
pub fn auto_modal_width(ctx: &egui::Context) -> f32 {
    552.0_f32.min(ctx.screen_rect().width() * 0.92)
}

/// Максимальная высота модалки: 90% высоты окна.
pub fn auto_modal_max_height(ctx: &egui::Context) -> f32 {
    (ctx.screen_rect().height() * 0.90).max(160.0)
}

/// Высота шапки и подвала для расчёта максимальной высоты прокручиваемого тела.
pub const AUTO_CHROME_HEIGHT: f32 = 42.0 + 44.0 + 24.0;

/// Причина окраски баннера результата.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerKind {
    Success,
    Error,
    Warning,
    Info,
}

/// ResultBanner: цветной баннер с квадратной иконкой 22×22, заголовком и подписью.
pub fn result_banner(ui: &mut egui::Ui, kind: BannerKind, icon: &str, title: &str, subtitle: &str) {
    let (bg, border, icon_bg, icon_fg, title_color) = match kind {
        BannerKind::Success => (
            rgba(SUCCESS, 36),
            rgba(SUCCESS, 89),
            rgba(SUCCESS, 51),
            col(0x86efac),
            col(0xbbf7d0),
        ),
        BannerKind::Error => (
            rgba(DANGER, 31),
            rgba(DANGER, 102),
            rgba(DANGER, 64),
            col(0xfda4af),
            col(0xfecdd3),
        ),
        BannerKind::Warning => (
            rgba(WARNING, 20),
            rgba(WARNING, 97),
            rgba(WARNING, 51),
            col(WARNING_TEXT),
            col(0xfde68a),
        ),
        BannerKind::Info => (
            accent_with_alpha(ui, 41),
            accent_with_alpha(ui, 115),
            accent_with_alpha(ui, 64),
            accent_light(ui),
            col(TEXT_MAIN),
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
                ui.spacing_mut().item_spacing.x = 10.0;
                let (icon_rect, _) =
                    ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(icon_rect, egui::CornerRadius::same(6), icon_bg);
                if let Some(image) = theme::icon(icon, icon_fg, 14.0) {
                    ui.allocate_new_ui(
                        egui::UiBuilder::new().max_rect(icon_rect).layout(
                            egui::Layout::centered_and_justified(egui::Direction::TopDown),
                        ),
                        |ui| {
                            ui.add(image);
                        },
                    );
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(title)
                                .size(12.5)
                                .strong()
                                .color(title_color),
                        )
                        .wrap(),
                    );
                    if !subtitle.is_empty() {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(subtitle)
                                    .size(10.5)
                                    .color(col(TEXT_SECONDARY)),
                            )
                            .wrap(),
                        );
                    }
                });
            });
        });
}

/// Янтарная плашка предупреждения.
pub fn warning_strip(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(rgba(WARNING, 20))
        .stroke(egui::Stroke::new(1.0_f32, rgba(WARNING, 97)))
        .corner_radius(egui::CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some(icon) = theme::icon("triangle-alert", col(WARNING_TEXT), 12.0) {
                    ui.add(icon);
                }
                ui.add(
                    egui::Label::new(egui::RichText::new(text).size(9.5).color(col(WARNING_TEXT)))
                        .wrap(),
                );
            });
        });
}

/// Чип в карточке файла.
#[derive(Clone, Debug)]
pub struct FileChip {
    pub text: String,
    pub ok: bool,
}

impl FileChip {
    pub fn new(text: impl Into<String>, ok: bool) -> Self {
        Self {
            text: text.into(),
            ok,
        }
    }
}

/// FileCard: имя файла, чипы и путь с кнопкой копирования.
pub struct FileCard<'a> {
    pub name: &'a str,
    pub path: &'a str,
    pub chips: &'a [FileChip],
}

impl FileCard<'_> {
    /// Рисует карточку; возвращает `true`, если нажата кнопка копирования пути.
    pub fn show(&self, ui: &mut egui::Ui) -> bool {
        let mut copied = false;
        egui::Frame::new()
            .fill(col(BG_CARD))
            .stroke(egui::Stroke::new(1.0_f32, col(BORDER)))
            .corner_radius(egui::CornerRadius::same(5))
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;

                let chip_font = egui::FontId::proportional(9.0);
                let chips_width: f32 = self
                    .chips
                    .iter()
                    .map(|chip| {
                        let width = ui
                            .painter()
                            .layout_no_wrap(chip.text.clone(), chip_font.clone(), col(TEXT_MUTED))
                            .size()
                            .x
                            + 12.0;
                        width + 6.0
                    })
                    .sum::<f32>();
                let name_width = (ui.available_width() - chips_width - 4.0).max(60.0);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.allocate_ui_with_layout(
                        egui::vec2(name_width, 18.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(self.name)
                                        .size(11.0)
                                        .strong()
                                        .monospace()
                                        .color(col(TEXT_MAIN)),
                                )
                                .truncate(),
                            )
                            .on_hover_text(self.name);
                        },
                    );
                    for chip in self.chips {
                        chip_widget(ui, chip);
                    }
                });

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let path_width = (ui.available_width() - 27.0).max(40.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(path_width, 22.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(self.path)
                                        .size(9.5)
                                        .monospace()
                                        .color(col(TEXT_MUTED)),
                                )
                                .truncate(),
                            )
                            .on_hover_text(self.path);
                        },
                    );
                    copied = mini_button(ui, "⧉", "Копировать путь");
                    if copied {
                        ui.ctx().copy_text(self.path.to_string());
                    }
                });
            });
        copied
    }
}

fn chip_widget(ui: &mut egui::Ui, chip: &FileChip) {
    let (fill, stroke, text) = if chip.ok {
        (rgba(SUCCESS, 36), rgba(SUCCESS, 89), col(0x86efac))
    } else {
        (col(BG_INPUT), col(BORDER_STRONG), col(TEXT_MUTED))
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, stroke))
        .corner_radius(egui::CornerRadius::same(3))
        .inner_margin(egui::Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(&chip.text).size(9.0).color(text));
        });
}

fn mini_button(ui: &mut egui::Ui, glyph: &str, hover: &str) -> bool {
    ui.add(
        egui::Button::new(egui::RichText::new(glyph).size(11.0).color(col(TEXT_MUTED)))
            .fill(egui::Color32::TRANSPARENT)
            .stroke(egui::Stroke::new(1.0_f32, col(BORDER)))
            .corner_radius(egui::CornerRadius::same(4))
            .min_size(egui::vec2(22.0, 22.0)),
    )
    .on_hover_text(hover)
    .clicked()
}

/// CollapsibleDetails: кнопка-раскрытие с пунктирной рамкой и содержимое.
pub fn collapsible_details<R>(
    ui: &mut egui::Ui,
    open: &mut bool,
    label: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let mut result = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let arrow = if *open { "▾" } else { "▸" };
        let text = format!("{arrow} {label}");
        let button = egui::Button::new(
            egui::RichText::new(text)
                .size(9.5)
                .color(col(TEXT_SECONDARY)),
        )
        .fill(egui::Color32::TRANSPARENT)
        .stroke(egui::Stroke::new(1.0_f32, col(BORDER_STRONG)))
        .corner_radius(egui::CornerRadius::same(5))
        .min_size(egui::vec2(0.0, 22.0));
        let response = ui.add(button).on_hover_text(label);
        if response.clicked() {
            *open = !*open;
        }
        if *open {
            egui::Frame::new()
                .fill(rgba(0x10141c, 178))
                .stroke(egui::Stroke::new(1.0_f32, col(BORDER)))
                .corner_radius(egui::CornerRadius::same(5))
                .inner_margin(egui::Margin::symmetric(9, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    result = Some(add_contents(ui));
                });
        }
    });
    result
}

/// Кнопка действия в подвале модалки.
#[derive(Clone, Copy)]
pub struct ModalAction<'a> {
    pub label: &'a str,
    pub kind: ButtonKind,
    pub enabled: bool,
}

impl<'a> ModalAction<'a> {
    pub fn new(label: &'a str, kind: ButtonKind) -> Self {
        Self {
            label,
            kind,
            enabled: true,
        }
    }

    pub fn disabled(label: &'a str, kind: ButtonKind) -> Self {
        Self {
            label,
            kind,
            enabled: false,
        }
    }
}

/// ModalFooter: подсказка слева (иконка + текст) и кнопки справа.
/// `actions` перечислены в визуальном порядке слева направо; возвращает
/// индекс нажатой кнопки.
pub fn modal_footer(ui: &mut egui::Ui, hint: &str, actions: &[ModalAction<'_>]) -> Option<usize> {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 44.0), egui::Sense::hover());
    let fill = col(BG_PANEL);
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: 9,
            se: 9,
        },
        fill,
    );
    ui.painter().hline(
        rect.x_range(),
        rect.top(),
        egui::Stroke::new(1.0_f32, col(BORDER)),
    );
    let content = rect.shrink2(egui::vec2(12.0, 8.0));
    let mut clicked = None;
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(content)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
            let font = egui::FontId::new(10.5, egui::FontFamily::Name("ui-bold".into()));
            let actions_width: f32 = actions
                .iter()
                .map(|action| {
                    let text_width = ui
                        .painter()
                        .layout_no_wrap(action.label.to_owned(), font.clone(), col(TEXT_MAIN))
                        .size()
                        .x;
                    text_width + 26.0 + 6.0
                })
                .sum::<f32>();
            let hint_width = (ui.available_width() - actions_width - 10.0).max(40.0);
            ui.allocate_ui_with_layout(
                egui::vec2(hint_width, content.height()),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    if let Some(icon) = theme::icon("circle-question-mark", col(TEXT_MUTED), 11.0) {
                        ui.add(icon);
                    }
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(hint).size(9.5).color(col(TEXT_MUTED)),
                        )
                        .truncate(),
                    )
                    .on_hover_text(hint);
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (index, action) in actions.iter().enumerate().rev() {
                    if action_button(ui, action.label, action.kind, action.enabled) {
                        clicked = Some(index);
                    }
                }
            });
        },
    );
    clicked
}

fn apply_state(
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

fn mix(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let mix_channel =
        |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    egui::Color32::from_rgba_unmultiplied(
        mix_channel(a.r(), b.r()),
        mix_channel(a.g(), b.g()),
        mix_channel(a.b(), b.b()),
        mix_channel(a.a(), b.a()),
    )
}

fn action_button(ui: &mut egui::Ui, label: &str, kind: ButtonKind, enabled: bool) -> bool {
    let (fill, fill_hover, fill_active, stroke, stroke_hover, text, text_hover) = match kind {
        ButtonKind::Primary => {
            let base = accent(ui);
            (
                base,
                mix(base, egui::Color32::WHITE, 0.10),
                mix(base, egui::Color32::BLACK, 0.16),
                accent_light(ui),
                accent_light(ui),
                egui::Color32::WHITE,
                egui::Color32::WHITE,
            )
        }
        ButtonKind::Secondary => (
            col(0x1d2330),
            col(0x252d3d),
            col(0x2b3548),
            col(BORDER_STRONG),
            col(0x46546e),
            col(TEXT_MAIN),
            col(TEXT_MAIN),
        ),
        ButtonKind::Ghost => (
            egui::Color32::TRANSPARENT,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 10),
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            col(BORDER),
            col(0x46546e),
            col(TEXT_SECONDARY),
            col(TEXT_MAIN),
        ),
    };
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(10.0, 0.0);
        let visuals = ui.visuals_mut();
        apply_state(
            &mut visuals.widgets.inactive,
            fill,
            egui::Stroke::new(1.0_f32, stroke),
            text,
        );
        apply_state(
            &mut visuals.widgets.hovered,
            fill_hover,
            egui::Stroke::new(1.0_f32, stroke_hover),
            text_hover,
        );
        apply_state(
            &mut visuals.widgets.active,
            fill_active,
            egui::Stroke::new(1.0_f32, stroke_hover),
            text_hover,
        );
        apply_state(
            &mut visuals.widgets.open,
            fill_active,
            egui::Stroke::new(1.0_f32, stroke_hover),
            text_hover,
        );
        let button = egui::Button::new(
            egui::RichText::new(label)
                .size(10.5)
                .strong()
                .color(egui::Color32::PLACEHOLDER),
        )
        .min_size(egui::vec2(0.0, 28.0))
        .corner_radius(egui::CornerRadius::same(5));
        ui.add_enabled(enabled, button)
    })
    .inner
    .clicked()
}

/// Полоса прогресса загрузки в стиле HTML-эталона.
pub fn progress_track(ui: &mut egui::Ui, fraction: f32) {
    let width = ui.available_width().max(80.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 8.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(4), col(BG_INPUT));
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0_f32, col(BORDER)),
        egui::StrokeKind::Inside,
    );
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction <= 0.0 {
        return;
    }
    let fill_width = (rect.width() * fraction).max(2.0).min(rect.width());
    let fill_rect = egui::Rect::from_min_size(rect.min, egui::vec2(fill_width, rect.height()));
    let radius = 4.0_f32.min(fill_rect.height() / 2.0);
    let start = accent(ui);
    let end = accent_light(ui);
    let segments = 16_i32;
    let mut x = fill_rect.left();
    for index in 0..segments {
        let next_x = fill_rect.left() + fill_rect.width() * (index + 1) as f32 / segments as f32;
        let t = (index as f32 + 0.5) / segments as f32;
        let color = mix(start, end, t);
        let piece = egui::Rect::from_min_max(
            egui::pos2(x, fill_rect.top()),
            egui::pos2(next_x, fill_rect.bottom()),
        );
        ui.painter().rect_filled(piece, 0.0, color);
        x = next_x;
    }
    // Скругляем только внешние края заполненной части.
    if fill_width >= 2.0 * radius {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(fill_rect.min, egui::vec2(radius * 2.0, fill_rect.height())),
            radius,
            start,
        );
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(fill_rect.right() - radius * 2.0, fill_rect.top()),
                fill_rect.max,
            ),
            radius,
            end,
        );
    }
}

/// ModalShell с высотой по контенту: ширина min(552, 92% окна),
/// высота auto, не более 90% окна. Закрытие по ✕/Escape/клику по фону
/// отключается параметром `closable`.
pub fn show_modal_auto<R>(
    ctx: &egui::Context,
    id: &'static str,
    title: &str,
    badge: Option<&str>,
    open: Option<&mut bool>,
    closable: bool,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let screen = ctx.screen_rect();
    let width = auto_modal_width(ctx);
    // Рамка окна рисуется снаружи контента (1 px с каждой стороны), поэтому
    // внутренняя ширина на 2 px меньше итоговой.
    let content_width = (width - 2.0).max(1.0);
    let max_height = auto_modal_max_height(ctx);
    let overlay = ctx.layer_painter(egui::LayerId::background());
    overlay.rect_filled(
        screen,
        0.0,
        egui::Color32::from_rgba_unmultiplied(5, 7, 10, 184),
    );
    let frame = egui::Frame::new()
        .fill(col(BG_WINDOW))
        .stroke(egui::Stroke::new(1.0_f32, col(0x2a3244)))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::same(0));
    let window = egui::Window::new(title.to_owned())
        .id(egui::Id::new(id))
        .collapsible(false)
        .title_bar(false)
        .auto_sized()
        .min_width(content_width)
        .max_width(content_width)
        .max_height(max_height)
        .frame(frame)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]);
    let session_key = egui::Id::new((id, "auto_session_seen_pass"));
    let pass = ctx.cumulative_pass_nr();
    let last_seen = ctx.data(|d| d.get_temp::<u64>(session_key));
    let new_session = match last_seen {
        None => true,
        Some(t) => pass.saturating_sub(t) > 1,
    };
    ctx.data_mut(|d| d.insert_temp(session_key, pass));
    let click_pos = ctx.input(|i| {
        i.pointer
            .primary_clicked()
            .then(|| i.pointer.latest_pos().unwrap_or(egui::Pos2::ZERO))
    });
    let mut close_clicked = false;
    let response = window.show(ctx, |ui| {
        ui.set_width(content_width);
        let header = egui::Frame::new()
            .fill(col(BG_PANEL))
            .corner_radius(egui::CornerRadius {
                nw: 9,
                ne: 9,
                sw: 0,
                se: 0,
            })
            .inner_margin(egui::Margin {
                left: 12,
                right: 10,
                top: 7,
                bottom: 7,
            })
            .show(ui, |ui| {
                ui.set_width((content_width - 22.0).max(1.0));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.add(theme::logo(18.0));
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(title)
                                .size(13.0)
                                .strong()
                                .color(col(TEXT_MAIN)),
                        )
                        .truncate(),
                    );
                    if let Some(badge) = badge {
                        egui::Frame::new()
                            .fill(col(BG_CARD))
                            .stroke(egui::Stroke::new(1.0_f32, col(BORDER_STRONG)))
                            .corner_radius(egui::CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(badge)
                                        .size(9.5)
                                        .strong()
                                        .color(col(TEXT_SECONDARY)),
                                );
                            });
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if close_button(ui, closable) {
                            close_clicked = true;
                        }
                    });
                });
            });
        let header_rect = header.response.rect;
        ui.painter().hline(
            header_rect.x_range(),
            header_rect.max.y,
            egui::Stroke::new(1.0_f32, col(BORDER)),
        );
        add_contents(ui)
    });
    let window_rect = response.as_ref().map(|r| r.response.rect);
    let clicked_outside = closable
        && !new_session
        && click_pos.is_some_and(|pos| window_rect.is_some_and(|rect| !rect.contains(pos)));
    let escape = closable && ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if closable && (close_clicked || clicked_outside || escape) {
        if let Some(flag) = open {
            *flag = false;
        }
    }
    response.and_then(|inner| inner.inner)
}

fn close_button(ui: &mut egui::Ui, enabled: bool) -> bool {
    let size = egui::vec2(28.0, 28.0);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let hovered = enabled && (response.hovered() || response.is_pointer_button_down_on());
    if hovered {
        ui.painter().rect(
            rect,
            egui::CornerRadius::same(5),
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 15),
            egui::Stroke::new(1.0_f32, col(BORDER)),
            egui::StrokeKind::Inside,
        );
    }
    let color = if !enabled {
        col(TEXT_MUTED)
    } else if hovered {
        col(TEXT_MAIN)
    } else {
        col(TEXT_SECONDARY)
    };
    if let Some(image) = theme::icon("x", color, 12.0) {
        ui.allocate_new_ui(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::centered_and_justified(
                    egui::Direction::TopDown,
                )),
            |ui| {
                ui.add(image);
            },
        );
    } else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "×",
            egui::FontId::proportional(17.0),
            color,
        );
    }
    let clicked = enabled && response.clicked();
    let response = response.on_hover_text("Закрыть");
    if hovered {
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_modal_width_respects_92_percent_limit() {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(500.0, 400.0));
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                assert!((auto_modal_width(ctx) - 460.0).abs() < 0.1);
            },
        );
    }

    #[test]
    fn auto_modal_height_follows_content_and_is_bounded() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, theme::Skin::default());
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
                    show_modal_auto(
                        ctx,
                        "auto_modal_test",
                        "Обновление DC Tools",
                        Some("3.0.2 → 3.0.3"),
                        Some(&mut open),
                        true,
                        |ui| {
                            result_banner(
                                ui,
                                BannerKind::Success,
                                "check",
                                "Установщик сохранён",
                                "Обновление DC Tools 3.0.2 → 3.0.3 · 45.2 МБ",
                            );
                            warning_strip(
                                ui,
                                "Перед запуском установщика приложение будет закрыто.",
                            );
                            let actions = [ModalAction::new("Закрыть", ButtonKind::Ghost)];
                            let _ = modal_footer(ui, "Готово", &actions);
                        },
                    );
                },
            );
            rect = ctx.used_rect();
        }
        assert!(
            (rect.width() - 552.0).abs() < 0.6,
            "ширина должна быть 552, а не {}",
            rect.width()
        );
        assert!(
            rect.height() > 100.0 && rect.height() < 480.0,
            "высота должна следовать контенту, а не быть 480: {}",
            rect.height()
        );
    }
}
