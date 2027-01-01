//! Модальное окно «Подтверждение печати»: сводка, параметры задания,
//! предупреждения и запуск пробной/полной печати.
//!
//! Вся бизнес-логика печати и генерации PDF остаётся в `app.rs` и `printing.rs`:
//! окно только показывает параметры и возвращает выбранное действие.

use std::path::PathBuf;

use eframe::egui;

use crate::theme::{self, Palette};

const MODAL_WIDTH: f32 = 640.0;
const HEADER_HEIGHT: f32 = 44.0;
const FOOTER_HEIGHT: f32 = 52.0;
const BODY_PADDING: f32 = 12.0;

/// Вид статусной пилюли принтера.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusPill {
    Ok,
    Warn,
    Idle,
}

/// Способ печати в окне подтверждения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintMethod {
    SystemDialog,
    Silent,
}

impl PrintMethod {
    pub const ALL: [Self; 2] = [Self::SystemDialog, Self::Silent];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::SystemDialog => "Системный диалог Windows",
            Self::Silent => "Без диалога (silent print)",
        }
    }

    /// Значение для существующего ключа настроек `prefs.print_mode`.
    #[must_use]
    pub fn pref_value(self) -> &'static str {
        match self {
            Self::SystemDialog => "Системный диалог",
            Self::Silent => "Без диалога",
        }
    }

    #[must_use]
    pub fn from_pref(value: &str) -> Self {
        if value.trim() == "Без диалога" {
            Self::Silent
        } else {
            Self::SystemDialog
        }
    }
}

/// Предупреждение в warn-box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintWarning {
    pub title: String,
    pub text: String,
    /// Показать ссылку «Заполнить перед печатью».
    pub fill_link: bool,
}

/// Сводка для окна подтверждения.
#[derive(Debug, Clone)]
pub struct PrintConfirmData {
    pub pdf_path: PathBuf,
    pub label_count: usize,
    pub printer_name: String,
    pub printer_status: String,
    pub printer_status_kind: StatusPill,
    pub job_name: String,
    pub template: String,
    pub size_label: String,
    pub size_badge: String,
    pub warnings: Vec<PrintWarning>,
}

/// Состояние открытого окна подтверждения печати.
pub struct PrintConfirmState {
    pub data: PrintConfirmData,
    pub copies: u32,
    pub quality_dpi: u32,
    pub offset_x_mm: f32,
    pub offset_y_mm: f32,
    pub method: PrintMethod,
    pub open_folder_after: bool,
    pub thumbnail: Option<egui::TextureHandle>,
    pub thumbnail_loaded: bool,
}

/// Действие, выбранное пользователем в окне подтверждения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintConfirmAction {
    None,
    Cancel,
    Trial,
    PrintAll,
    FillBeforePrint,
}

/// Русское склонение после числа: «1 марка», «2 марки», «5 марок».
#[must_use]
pub fn plural_ru(n: usize, one: &str, few: &str, many: &str) -> String {
    let n100 = n % 100;
    let n10 = n % 10;
    let form = if (11..=14).contains(&n100) {
        many
    } else if n10 == 1 {
        one
    } else if (2..=4).contains(&n10) {
        few
    } else {
        many
    };
    format!("{n} {form}")
}

/// Короткая подпись количества марок для бейджа/кнопки.
#[must_use]
pub fn marks_phrase(n: usize) -> String {
    plural_ru(n.max(1), "марка", "марки", "марок")
}

/// Подпись количества отпечатков.
#[must_use]
pub fn prints_phrase(n: usize) -> String {
    plural_ru(n.max(1), "отпечаток", "отпечатка", "отпечатков")
}

/// Подпись количества копий.
#[must_use]
pub fn copies_phrase(n: u32) -> String {
    plural_ru((n as usize).max(1), "копия", "копии", "копий")
}

/// Всего отпечатков с учётом копий.
#[must_use]
pub fn total_prints_for(marks: usize, copies: u32) -> usize {
    marks.max(1) * copies.max(1) as usize
}

/// Строка сводки «К печати»: «N марок · M отпечатков».
#[must_use]
pub fn summary_to_print_label(marks: usize, copies: u32) -> String {
    let marks = marks.max(1);
    format!(
        "{} · {}",
        marks_phrase(marks),
        prints_phrase(total_prints_for(marks, copies))
    )
}

/// Подсказка в футере слева: «M отпечатков» и расшифровка копий.
#[must_use]
pub fn footer_prints_label(marks: usize, copies: u32) -> String {
    let marks = marks.max(1);
    let copies = copies.max(1);
    let prints = prints_phrase(total_prints_for(marks, copies));
    if copies > 1 {
        format!("{prints} ({marks} × {})", copies_phrase(copies))
    } else {
        prints
    }
}

/// Подпись основной кнопки «Печать …».
#[must_use]
pub fn print_all_button_label(marks: usize, copies: u32) -> String {
    let marks = marks.max(1);
    let copies = copies.max(1);
    if copies > 1 {
        format!("Печать {}", prints_phrase(total_prints_for(marks, copies)))
    } else if marks == 1 {
        "Печать 1 марки".to_string()
    } else {
        format!("Печать {}", marks_phrase(marks))
    }
}

/// Показывать ли кнопку «Пробная 1 марки»: при 1 марке и 1 копии она
/// дублирует основную кнопку.
#[must_use]
pub fn trial_button_visible(marks: usize, copies: u32) -> bool {
    !(marks.max(1) == 1 && copies.max(1) == 1)
}

/// Предупреждение о незаполненной партии.
#[must_use]
pub fn missing_batch_warning(count: usize) -> PrintWarning {
    let count = count.max(1);
    let in_form = if count % 100 != 11 && count % 10 == 1 {
        "марке"
    } else {
        "марках"
    };
    PrintWarning {
        title: "Партия не заполнена.".to_string(),
        text: format!(
            "В {count} {in_form} отсутствует «Партия» — будет напечатано без строки LOT."
        ),
        fill_link: true,
    }
}

fn mix(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    egui::Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

fn with_alpha(color: egui::Color32, alpha: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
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

struct Colors {
    secondary: egui::Color32,
    muted: egui::Color32,
    border_strong: egui::Color32,
    accent_light: egui::Color32,
    accent_soft: egui::Color32,
    accent_border: egui::Color32,
    warn: egui::Color32,
    warn_soft: egui::Color32,
    warn_border: egui::Color32,
    warn_text: egui::Color32,
    success: egui::Color32,
    success_soft: egui::Color32,
    success_border: egui::Color32,
}

fn colors(palette: &Palette) -> Colors {
    let warn = if palette.dark {
        egui::Color32::from_rgb(0xf5, 0x9e, 0x0b)
    } else {
        egui::Color32::from_rgb(0xd9, 0x77, 0x06)
    };
    let warn_text = if palette.dark {
        egui::Color32::from_rgb(0xfc, 0xd3, 0x4d)
    } else {
        egui::Color32::from_rgb(0x92, 0x40, 0x0e)
    };
    Colors {
        secondary: mix(palette.text, palette.muted, 0.55),
        muted: palette.muted,
        border_strong: mix(palette.border, palette.text, 0.12),
        accent_light: mix(palette.accent, egui::Color32::WHITE, 0.16),
        accent_soft: palette.accent_soft,
        accent_border: with_alpha(palette.accent, 90),
        warn,
        warn_soft: with_alpha(warn, 26),
        warn_border: with_alpha(warn, 90),
        warn_text,
        success: palette.success,
        success_soft: with_alpha(palette.success, 28),
        success_border: with_alpha(palette.success, 90),
    }
}

/// Показывает окно подтверждения печати и возвращает выбранное действие.
pub fn show(ctx: &egui::Context, state: &mut PrintConfirmState) -> PrintConfirmAction {
    let palette = theme::current(ctx);
    let c = colors(&palette);
    let screen = ctx.screen_rect();
    let width = MODAL_WIDTH.min(screen.width() * 0.92).max(320.0);
    let height = (screen.height() * 0.90).clamp(340.0, 620.0);
    let body_height = (height - HEADER_HEIGHT - FOOTER_HEIGHT).max(120.0);

    let overlay = ctx.layer_painter(egui::LayerId::background());
    overlay.rect_filled(
        screen,
        0.0,
        egui::Color32::from_rgba_unmultiplied(15, 23, 42, 140),
    );

    let mut action = PrintConfirmAction::None;
    let session_key = egui::Id::new(("print_confirm_session", "pass"));
    let pass = ctx.cumulative_pass_nr();
    let last_seen = ctx.data(|data| data.get_temp::<u64>(session_key));
    let new_session = match last_seen {
        None => true,
        Some(seen) => pass.saturating_sub(seen) > 1,
    };
    ctx.data_mut(|data| data.insert_temp(session_key, pass));

    let frame = egui::Frame::new()
        .fill(palette.card)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::same(0));
    let window = egui::Window::new("Подтверждение печати")
        .id(egui::Id::new("modal_print_confirm"))
        .collapsible(false)
        .resizable(false)
        .title_bar(false)
        .fixed_size(egui::vec2(width, height))
        .frame(frame)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]);
    let window_rect = egui::Rect::from_center_size(screen.center(), egui::vec2(width, height));

    window.show(ctx, |ui| {
        ui.set_min_size(egui::vec2(width, height));
        ui.set_max_size(egui::vec2(width, height));
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);

        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            action = PrintConfirmAction::Cancel;
        }
        if !new_session {
            let click_pos = ui.input(|input| {
                input
                    .pointer
                    .primary_clicked()
                    .then(|| input.pointer.latest_pos().unwrap_or(egui::Pos2::ZERO))
            });
            if let Some(pos) = click_pos
                && !window_rect.contains(pos)
            {
                action = PrintConfirmAction::Cancel;
            }
        }

        // HEADER
        let header = egui::Frame::new()
            .fill(palette.card)
            .inner_margin(egui::Margin::symmetric(12, 0))
            .show(ui, |ui| {
                ui.set_width(width - 24.0);
                ui.set_min_height(HEADER_HEIGHT);
                ui.set_max_height(HEADER_HEIGHT);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    icon_square(
                        ui,
                        &palette,
                        "printer",
                        palette.accent,
                        c.accent_soft,
                        22.0,
                        13.0,
                    );
                    ui.label(
                        egui::RichText::new("Печать этикеток")
                            .size(13.0)
                            .strong()
                            .color(palette.text),
                    );
                    badge_pill(ui, &palette, &c, &marks_phrase(state.data.label_count));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if close_button(ui, &palette) {
                            action = PrintConfirmAction::Cancel;
                        }
                    });
                });
            });
        ui.painter().hline(
            header.response.rect.x_range(),
            header.response.rect.max.y,
            egui::Stroke::new(1.0_f32, palette.border),
        );

        // BODY
        ui.allocate_ui_with_layout(
            egui::vec2(width, body_height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_size(egui::vec2(width, body_height));
                ui.set_max_size(egui::vec2(width, body_height));
                egui::ScrollArea::vertical()
                    .id_salt("print_confirm_body")
                    .auto_shrink([false, false])
                    .max_height(body_height)
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::same(BODY_PADDING as i8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 12.0;
                                summary_section(ui, &palette, &c, state);
                                settings_section(ui, &palette, &c, state);
                                if !state.data.warnings.is_empty() {
                                    warnings_box(
                                        ui,
                                        &palette,
                                        &c,
                                        &state.data.warnings,
                                        &mut action,
                                    );
                                }
                            });
                    });
            },
        );

        // FOOTER
        let footer = egui::Frame::new()
            .fill(palette.panel)
            .inner_margin(egui::Margin::symmetric(12, 0))
            .show(ui, |ui| {
                ui.set_width(width - 24.0);
                ui.set_min_height(FOOTER_HEIGHT);
                ui.set_max_height(FOOTER_HEIGHT);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let footer_label = footer_prints_label(state.data.label_count, state.copies);
                    ui.label(
                        egui::RichText::new(footer_label)
                            .size(10.0)
                            .strong()
                            .color(palette.text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let print_label =
                            print_all_button_label(state.data.label_count, state.copies);
                        if action_button(
                            ui,
                            &palette,
                            &c,
                            &print_label,
                            ActionKind::Primary,
                            Some("printer"),
                        ) {
                            action = PrintConfirmAction::PrintAll;
                        }
                        if trial_button_visible(state.data.label_count, state.copies)
                            && action_button(
                                ui,
                                &palette,
                                &c,
                                "Пробная 1 марки",
                                ActionKind::Secondary,
                                Some("printer"),
                            )
                        {
                            action = PrintConfirmAction::Trial;
                        }
                        if action_button(ui, &palette, &c, "Отмена", ActionKind::Ghost, None)
                        {
                            action = PrintConfirmAction::Cancel;
                        }
                    });
                });
            });
        ui.painter().hline(
            footer.response.rect.x_range(),
            footer.response.rect.min.y,
            egui::Stroke::new(1.0_f32, palette.border),
        );
    });

    action
}

fn summary_section(ui: &mut egui::Ui, palette: &Palette, c: &Colors, state: &PrintConfirmState) {
    let total_w = ui.available_width();
    let thumb_w = 140.0_f32.min((total_w * 0.42).max(110.0));
    let gap = 12.0_f32;
    let info_w = (total_w - thumb_w - gap).max(120.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.vertical(|ui| {
            ui.set_width(thumb_w);
            thumbnail(
                ui,
                palette,
                c,
                &state.data,
                state.thumbnail.as_ref(),
                thumb_w,
            );
        });
        ui.vertical(|ui| {
            ui.set_width(info_w);
            ui.spacing_mut().item_spacing.y = 4.0;

            summary_row(ui, palette, c, "Принтер", |ui| {
                status_pill(
                    ui,
                    palette,
                    c,
                    state.data.printer_status_kind,
                    &state.data.printer_status,
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&state.data.printer_name)
                            .size(11.0)
                            .strong()
                            .color(palette.text),
                    )
                    .truncate(),
                )
                .on_hover_text(&state.data.printer_name);
            });
            summary_row(ui, palette, c, "Задание", |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&state.data.job_name)
                            .monospace()
                            .size(10.5)
                            .strong()
                            .color(palette.text),
                    )
                    .truncate(),
                )
                .on_hover_text(&state.data.job_name);
            });
            summary_row(ui, palette, c, "Шаблон", |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&state.data.template)
                            .monospace()
                            .size(10.5)
                            .strong()
                            .color(palette.text),
                    )
                    .truncate(),
                )
                .on_hover_text(&state.data.template);
            });
            summary_row(ui, palette, c, "Размер", |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&state.data.size_label)
                            .size(11.0)
                            .strong()
                            .color(palette.text),
                    )
                    .truncate(),
                )
                .on_hover_text(&state.data.size_label);
            });
            summary_row(ui, palette, c, "К печати", |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(summary_to_print_label(
                            state.data.label_count,
                            state.copies,
                        ))
                        .size(11.0)
                        .strong()
                        .color(palette.text),
                    )
                    .truncate(),
                );
            });
        });
    });
}

fn summary_row(
    ui: &mut egui::Ui,
    palette: &Palette,
    c: &Colors,
    key: &str,
    add_value: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(palette.panel)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(egui::CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add_sized(
                    egui::vec2(72.0, 16.0),
                    egui::Label::new(
                        egui::RichText::new(key.to_uppercase())
                            .size(9.5)
                            .strong()
                            .color(c.muted),
                    ),
                );
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_width(ui.available_width());
                    add_value(ui);
                });
            });
        });
}

fn thumbnail(
    ui: &mut egui::Ui,
    palette: &Palette,
    c: &Colors,
    data: &PrintConfirmData,
    texture: Option<&egui::TextureHandle>,
    size: f32,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter();
    let stage_fill = if palette.dark {
        egui::Color32::from_rgb(0x0e, 0x12, 0x18)
    } else {
        palette.card_alt
    };
    // Чистая тёмная сцена без пунктирной рамки и точечной сетки.
    painter.rect_filled(rect, egui::CornerRadius::same(5), stage_fill);

    let paper_side = 96.0_f32.min((size - 24.0).max(48.0));
    let paper = egui::Rect::from_center_size(rect.center(), egui::vec2(paper_side, paper_side));
    painter.rect_filled(
        paper.translate(egui::vec2(0.0, 3.0)),
        egui::CornerRadius::same(2),
        egui::Color32::from_rgba_unmultiplied(0, 0, 0, 90),
    );
    painter.rect_filled(paper, egui::CornerRadius::same(2), egui::Color32::WHITE);
    if let Some(texture) = texture {
        let tex_size = texture.size_vec2();
        let max_side = (paper_side - 14.0).max(16.0);
        let scale = (max_side / tex_size.x.max(1.0)).min(max_side / tex_size.y.max(1.0));
        let image_size = egui::vec2((tex_size.x * scale).max(1.0), (tex_size.y * scale).max(1.0));
        let image_rect = egui::Rect::from_center_size(paper.center(), image_size);
        painter.image(
            texture.id(),
            image_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    } else {
        painter.text(
            paper.center(),
            egui::Align2::CENTER_CENTER,
            "PDF",
            egui::FontId::proportional(16.0),
            palette.muted,
        );
    }

    // Бейдж размера — в правом верхнем углу сцены.
    let badge_galley = painter.layout_no_wrap(
        data.size_badge.clone(),
        egui::FontId::proportional(9.0),
        c.secondary,
    );
    let badge_size = egui::vec2(badge_galley.size().x + 12.0, badge_galley.size().y + 4.0);
    let badge_rect = egui::Rect::from_min_size(
        egui::pos2(rect.right() - 6.0 - badge_size.x, rect.top() + 6.0),
        badge_size,
    );
    painter.rect_filled(
        badge_rect,
        egui::CornerRadius::same(4),
        with_alpha(palette.card, 225),
    );
    painter.rect_stroke(
        badge_rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0_f32, c.border_strong),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        egui::pos2(
            badge_rect.left() + 6.0,
            badge_rect.center().y - badge_galley.size().y / 2.0,
        ),
        badge_galley,
        c.secondary,
    );
}

fn settings_section(
    ui: &mut egui::Ui,
    palette: &Palette,
    c: &Colors,
    state: &mut PrintConfirmState,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.label(
            egui::RichText::new("ПАРАМЕТРЫ ПЕЧАТИ")
                .size(10.0)
                .strong()
                .color(c.secondary),
        );
        let grid_w = ui.available_width();
        let cell_w = ((grid_w - 8.0) / 2.0).max(120.0);
        egui::Grid::new("print_confirm_params_grid")
            .num_columns(2)
            .spacing([8.0, 8.0])
            .show(ui, |ui| {
                field_cell(
                    ui,
                    palette,
                    c,
                    cell_w,
                    "Количество копий",
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            drag_u32(ui, palette, &mut state.copies, 1..=999, 1.0, 76.0);
                            ui.label(egui::RichText::new("шт.").size(10.0).color(c.muted));
                        });
                    },
                );
                field_cell(
                    ui,
                    palette,
                    c,
                    cell_w,
                    "Качество печати",
                    |ui| {
                        segmented_dpi(ui, palette, c, &mut state.quality_dpi);
                    },
                );
                ui.end_row();

                field_cell(
                    ui,
                    palette,
                    c,
                    cell_w,
                    "Смещение печати, мм",
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(egui::RichText::new("X").size(10.0).color(c.muted));
                            drag_f32(ui, palette, &mut state.offset_x_mm, -10.0..=10.0, 0.5, 64.0);
                            ui.label(egui::RichText::new("Y").size(10.0).color(c.muted));
                            drag_f32(ui, palette, &mut state.offset_y_mm, -10.0..=10.0, 0.5, 64.0);
                        });
                    },
                );
                field_cell(ui, palette, c, cell_w, "Способ печати", |ui| {
                    egui::ComboBox::from_id_salt("print_confirm_method")
                        .selected_text(state.method.label())
                        .width(cell_w)
                        .show_ui(ui, |ui| {
                            for method in PrintMethod::ALL {
                                ui.selectable_value(&mut state.method, method, method.label());
                            }
                        });
                });
                ui.end_row();
            });

        ui.add_space(2.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 7.0;
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                // PDF уже сохраняется рядом при генерации — чекбокс информационный.
                let _ = checkbox(
                    ui,
                    palette,
                    c,
                    "Сохранить PDF-файл рядом с этикетками",
                    true,
                    false,
                )
                .on_hover_text("PDF сохраняется рядом с этикетками при генерации");
                if let Some(dir) = state
                    .data
                    .pdf_path
                    .parent()
                    .filter(|path| !path.as_os_str().is_empty())
                {
                    let dir_text = dir.display().to_string();
                    ui.horizontal(|ui| {
                        ui.add_space(23.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!("→ {dir_text}"))
                                    .size(9.5)
                                    .color(c.muted),
                            )
                            .truncate(),
                        )
                        .on_hover_text(dir_text);
                    });
                }
            });
            if checkbox(
                ui,
                palette,
                c,
                "Открыть папку после печати",
                state.open_folder_after,
                true,
            )
            .clicked()
            {
                state.open_folder_after = !state.open_folder_after;
            }
        });
    });
}

fn field_cell(
    ui: &mut egui::Ui,
    _palette: &Palette,
    c: &Colors,
    width: f32,
    label: &str,
    add: impl FnOnce(&mut egui::Ui),
) {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.label(egui::RichText::new(label).size(10.0).color(c.secondary));
        add(ui);
    });
}

fn drag_u32(
    ui: &mut egui::Ui,
    palette: &Palette,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    speed: f64,
    width: f32,
) {
    egui::Frame::new()
        .fill(palette.field)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(egui::CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(4, 2))
        .show(ui, |ui| {
            ui.add_sized(
                egui::vec2(width, 22.0),
                egui::DragValue::new(value).range(range).speed(speed),
            );
        });
}

fn drag_f32(
    ui: &mut egui::Ui,
    palette: &Palette,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    speed: f64,
    width: f32,
) {
    egui::Frame::new()
        .fill(palette.field)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(egui::CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(4, 2))
        .show(ui, |ui| {
            ui.add_sized(
                egui::vec2(width, 22.0),
                egui::DragValue::new(value)
                    .range(range)
                    .speed(speed)
                    .max_decimals(1),
            );
        });
}

fn segmented_dpi(ui: &mut egui::Ui, palette: &Palette, c: &Colors, value: &mut u32) -> bool {
    let before = *value;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 28.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(5), palette.card_alt);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(5),
        egui::Stroke::new(1.0_f32, palette.border),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink2(egui::vec2(2.0, 2.0));
    let gap = 2.0_f32;
    let seg_w = ((inner.width() - gap * 2.0) / 3.0).max(1.0);
    for (index, dpi) in [203_u32, 300, 600].into_iter().enumerate() {
        let x = inner.left() + index as f32 * (seg_w + gap);
        let seg_rect = egui::Rect::from_min_size(
            egui::pos2(x, inner.top()),
            egui::vec2(seg_w, inner.height()),
        );
        let response = ui.interact(
            seg_rect,
            ui.id().with(("print_confirm_dpi", index)),
            egui::Sense::click(),
        );
        let active = *value == dpi;
        if active {
            ui.painter()
                .rect_filled(seg_rect, egui::CornerRadius::same(4), palette.card);
            ui.painter().rect_stroke(
                seg_rect,
                egui::CornerRadius::same(4),
                egui::Stroke::new(1.0_f32, c.accent_border),
                egui::StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter().rect_filled(
                seg_rect,
                egui::CornerRadius::same(4),
                with_alpha(palette.text, 8),
            );
        }
        let color = if active { palette.accent } else { c.secondary };
        ui.painter().text(
            seg_rect.center(),
            egui::Align2::CENTER_CENTER,
            format!("{dpi} DPI"),
            egui::FontId::proportional(10.0),
            color,
        );
        if response.clicked() {
            *value = dpi;
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    *value != before
}

fn checkbox(
    ui: &mut egui::Ui,
    palette: &Palette,
    c: &Colors,
    text: &str,
    checked: bool,
    enabled: bool,
) -> egui::Response {
    let text_color = if enabled { palette.text } else { c.muted };
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        egui::FontId::proportional(11.0),
        text_color,
    );
    let width = (15.0 + 7.0 + galley.size().x).max(ui.available_width());
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 18.0), sense);
    let box_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left(), rect.center().y - 7.5),
        egui::vec2(15.0, 15.0),
    );
    let accent_soft = if enabled {
        palette.accent
    } else {
        mix(palette.accent, palette.card, 0.45)
    };
    let bg = if checked { accent_soft } else { palette.field };
    let border = if checked {
        accent_soft
    } else if response.hovered() && enabled {
        palette.accent
    } else {
        c.border_strong
    };
    ui.painter()
        .rect_filled(box_rect, egui::CornerRadius::same(4), bg);
    ui.painter().rect_stroke(
        box_rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.5_f32, border),
        egui::StrokeKind::Inside,
    );
    if checked && let Some(icon) = theme::icon("check", contrast_ink(bg), 10.0) {
        ui.put(box_rect, icon);
    }
    ui.painter().galley(
        egui::pos2(
            box_rect.right() + 7.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        text_color,
    );
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

fn warnings_box(
    ui: &mut egui::Ui,
    palette: &Palette,
    c: &Colors,
    warnings: &[PrintWarning],
    action: &mut PrintConfirmAction,
) {
    egui::Frame::new()
        .fill(c.warn_soft)
        .stroke(egui::Stroke::new(1.0_f32, c.warn_border))
        .corner_radius(egui::CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(9, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                if let Some(icon) = theme::icon("triangle-alert", c.warn, 14.0) {
                    ui.add(icon);
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for warning in warnings {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(
                                egui::RichText::new(&warning.title)
                                    .size(10.5)
                                    .strong()
                                    .color(c.warn_text),
                            );
                            ui.label(
                                egui::RichText::new(&warning.text)
                                    .size(10.5)
                                    .color(c.warn_text),
                            );
                            if warning.fill_link {
                                let link = egui::Button::new(
                                    egui::RichText::new("Заполнить перед печатью")
                                        .size(10.5)
                                        .strong()
                                        .color(c.warn_text)
                                        .underline(),
                                )
                                .frame(false);
                                if ui
                                    .add(link)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    *action = PrintConfirmAction::FillBeforePrint;
                                }
                            }
                        });
                    }
                });
            });
        });
    let _ = palette;
}

fn icon_square(
    ui: &mut egui::Ui,
    palette: &Palette,
    icon: &str,
    color: egui::Color32,
    bg: egui::Color32,
    size: f32,
    icon_size: f32,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(6), bg);
    if let Some(image) = theme::icon(icon, color, icon_size) {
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
    }
    let _ = palette;
}

fn badge_pill(ui: &mut egui::Ui, palette: &Palette, c: &Colors, text: &str) {
    egui::Frame::new()
        .fill(c.accent_soft)
        .stroke(egui::Stroke::new(1.0_f32, c.accent_border))
        .corner_radius(egui::CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .size(9.5)
                    .strong()
                    .color(palette.accent),
            );
        });
}

fn status_pill(ui: &mut egui::Ui, palette: &Palette, c: &Colors, kind: StatusPill, text: &str) {
    let (bg, border, color) = match kind {
        StatusPill::Ok => (c.success_soft, c.success_border, c.success),
        StatusPill::Warn => (c.warn_soft, c.warn_border, c.warn),
        StatusPill::Idle => (palette.field, palette.border, c.muted),
    };
    egui::Frame::new()
        .fill(bg)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .corner_radius(egui::CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (dot, _) = ui.allocate_exact_size(egui::vec2(5.0, 5.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 2.5, color);
                ui.label(egui::RichText::new(text).size(9.0).strong().color(color));
            });
        });
}

fn close_button(ui: &mut egui::Ui, palette: &Palette) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(5), palette.card_alt);
    }
    let color = if hovered { palette.text } else { palette.muted };
    if let Some(image) = theme::icon("x", color, 11.0) {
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
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Закрыть")
        .clicked()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActionKind {
    Primary,
    Secondary,
    Ghost,
}

/// Вертикальный градиент внутри прямоугольника со скруглёнными углами.
fn paint_vertical_gradient(
    painter: &egui::Painter,
    rect: egui::Rect,
    top: egui::Color32,
    bottom: egui::Color32,
    radius: u8,
) {
    let height = rect.height().max(1.0);
    let r = f32::from(radius);
    let rows = height.ceil().max(1.0) as i32;
    for row in 0..rows {
        let y0 = rect.top() + row as f32;
        let y1 = (y0 + 1.0).min(rect.bottom());
        if y1 <= y0 {
            continue;
        }
        let mid = (y0 + y1) * 0.5;
        let inset = if mid < rect.top() + r {
            let dy = rect.top() + r - mid;
            r - (r * r - dy * dy).max(0.0).sqrt()
        } else if mid > rect.bottom() - r {
            let dy = mid - (rect.bottom() - r);
            r - (r * r - dy * dy).max(0.0).sqrt()
        } else {
            0.0
        };
        let t = ((mid - rect.top()) / height).clamp(0.0, 1.0);
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left() + inset, y0),
                egui::pos2(rect.right() - inset, y1),
            ),
            0.0,
            mix(top, bottom, t),
        );
    }
}

fn action_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    c: &Colors,
    label: &str,
    kind: ActionKind,
    icon: Option<&str>,
) -> bool {
    let text_color = match kind {
        ActionKind::Primary => contrast_ink(palette.accent),
        ActionKind::Secondary => palette.text,
        ActionKind::Ghost => c.secondary,
    };
    let font = egui::FontId::new(11.0, egui::FontFamily::Name("ui-bold".into()));
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), text_color);
    let icon_size = if icon.is_some() { 13.0 } else { 0.0 };
    let gap = if icon.is_some() { 6.0 } else { 0.0 };
    let width = (galley.size().x + icon_size + gap + 24.0).max(32.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), egui::Sense::click());
    let hovered = response.hovered();
    let pressed = response.is_pointer_button_down_on();
    let draw_rect = if pressed {
        rect.translate(egui::vec2(0.0, 1.0))
    } else {
        rect
    };
    let (fill, gradient_top, stroke, text) = match kind {
        ActionKind::Primary => {
            let brighten = |color: egui::Color32| {
                if hovered {
                    mix(color, egui::Color32::WHITE, 0.08)
                } else {
                    color
                }
            };
            let top = brighten(c.accent_light);
            let bottom = brighten(palette.accent);
            let (top, bottom) = if pressed {
                (
                    mix(top, egui::Color32::BLACK, 0.08),
                    mix(bottom, egui::Color32::BLACK, 0.12),
                )
            } else {
                (top, bottom)
            };
            (
                bottom,
                Some(top),
                egui::Stroke::new(1.0_f32, c.accent_light),
                contrast_ink(bottom),
            )
        }
        ActionKind::Secondary => (
            if hovered {
                palette.card_alt
            } else {
                if palette.dark {
                    palette.card
                } else {
                    egui::Color32::WHITE
                }
            },
            None,
            egui::Stroke::new(1.0_f32, c.border_strong),
            palette.text,
        ),
        ActionKind::Ghost => (
            if hovered {
                palette.card_alt
            } else {
                egui::Color32::TRANSPARENT
            },
            None,
            if hovered {
                egui::Stroke::new(1.0_f32, palette.border)
            } else {
                egui::Stroke::NONE
            },
            if hovered { palette.text } else { c.secondary },
        ),
    };
    if matches!(kind, ActionKind::Primary) {
        ui.painter().rect_filled(
            rect.translate(egui::vec2(0.0, 2.0)),
            egui::CornerRadius::same(5),
            with_alpha(palette.accent, 60),
        );
    }
    if let Some(top) = gradient_top {
        paint_vertical_gradient(ui.painter(), draw_rect, top, fill, 5);
    } else {
        ui.painter()
            .rect_filled(draw_rect, egui::CornerRadius::same(5), fill);
    }
    if stroke != egui::Stroke::NONE {
        ui.painter().rect_stroke(
            draw_rect,
            egui::CornerRadius::same(5),
            stroke,
            egui::StrokeKind::Inside,
        );
    }
    let total_width = icon_size + gap + galley.size().x;
    let start_x = draw_rect.center().x - total_width / 2.0;
    if let Some(icon_name) = icon
        && let Some(image) = theme::icon(icon_name, text, icon_size)
    {
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(start_x + icon_size / 2.0, draw_rect.center().y),
            egui::vec2(icon_size, icon_size),
        );
        ui.allocate_new_ui(
            egui::UiBuilder::new().max_rect(icon_rect).layout(
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
            ),
            |ui| {
                ui.add(image);
            },
        );
    }
    ui.painter().galley(
        egui::pos2(
            start_x + icon_size + gap,
            draw_rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        text,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plural_marks_and_prints() {
        assert_eq!(marks_phrase(1), "1 марка");
        assert_eq!(marks_phrase(2), "2 марки");
        assert_eq!(marks_phrase(5), "5 марок");
        assert_eq!(marks_phrase(11), "11 марок");
        assert_eq!(marks_phrase(21), "21 марка");
        assert_eq!(
            plural_ru(1, "отпечаток", "отпечатка", "отпечатков"),
            "1 отпечаток"
        );
        assert_eq!(
            plural_ru(2, "отпечаток", "отпечатка", "отпечатков"),
            "2 отпечатка"
        );
        assert_eq!(
            plural_ru(5, "отпечаток", "отпечатка", "отпечатков"),
            "5 отпечатков"
        );
    }

    #[test]
    fn print_all_button_label_handles_one_mark() {
        assert_eq!(print_all_button_label(1, 1), "Печать 1 марки");
        assert_eq!(print_all_button_label(45, 1), "Печать 45 марок");
        assert_eq!(print_all_button_label(1, 2), "Печать 2 отпечатка");
        assert_eq!(print_all_button_label(2, 5), "Печать 10 отпечатков");
    }

    #[test]
    fn summary_and_footer_recalculate_with_copies() {
        assert_eq!(summary_to_print_label(1, 1), "1 марка · 1 отпечаток");
        assert_eq!(summary_to_print_label(1, 2), "1 марка · 2 отпечатка");
        assert_eq!(summary_to_print_label(3, 5), "3 марки · 15 отпечатков");
        assert_eq!(footer_prints_label(1, 1), "1 отпечаток");
        assert_eq!(footer_prints_label(1, 2), "2 отпечатка (1 × 2 копии)");
        assert_eq!(footer_prints_label(2, 5), "10 отпечатков (2 × 5 копий)");
    }

    #[test]
    fn trial_button_is_hidden_only_for_single_mark_and_single_copy() {
        assert!(!trial_button_visible(1, 1));
        assert!(trial_button_visible(2, 1));
        assert!(trial_button_visible(1, 2));
    }

    #[test]
    fn missing_batch_warning_pluralizes() {
        let one = missing_batch_warning(1);
        assert_eq!(
            one.text,
            "В 1 марке отсутствует «Партия» — будет напечатано без строки LOT."
        );
        let two = missing_batch_warning(2);
        assert!(two.text.starts_with("В 2 марках отсутствует"));
        let many = missing_batch_warning(12);
        assert!(many.text.starts_with("В 12 марках отсутствует"));
        let twenty_one = missing_batch_warning(21);
        assert!(twenty_one.text.starts_with("В 21 марке отсутствует"));
        assert!(many.fill_link);
    }

    #[test]
    fn print_method_maps_to_existing_pref_values() {
        assert_eq!(PrintMethod::from_pref("Без диалога"), PrintMethod::Silent);
        assert_eq!(
            PrintMethod::from_pref("Системный диалог"),
            PrintMethod::SystemDialog
        );
        assert_eq!(PrintMethod::Silent.pref_value(), "Без диалога");
        assert_eq!(PrintMethod::SystemDialog.pref_value(), "Системный диалог");
    }

    fn sample_state(label_count: usize, copies: u32) -> PrintConfirmState {
        PrintConfirmState {
            data: PrintConfirmData {
                pdf_path: PathBuf::from("C:/Users/user/Downloads/labels.pdf"),
                label_count,
                printer_name: "ZDesigner GK420d".to_string(),
                printer_status: "Онлайн".to_string(),
                printer_status_kind: StatusPill::Ok,
                job_name: "order_5dbfcb2e_decoded_codes.csv".to_string(),
                template: "Jasper · label-25x25.jrxml".to_string(),
                size_label: "25 × 25 мм · книжная".to_string(),
                size_badge: "25 × 25 мм".to_string(),
                warnings: vec![missing_batch_warning(label_count)],
            },
            copies,
            quality_dpi: 300,
            offset_x_mm: 0.0,
            offset_y_mm: 0.0,
            method: PrintMethod::Silent,
            open_folder_after: false,
            thumbnail: None,
            thumbnail_loaded: true,
        }
    }

    #[test]
    fn total_prints_multiplies_copies() {
        let state = sample_state(45, 2);
        assert_eq!(total_prints_for(state.data.label_count, state.copies), 90);
        assert_eq!(state.data.label_count * state.copies as usize, 90);
    }

    #[test]
    fn modal_renders_on_headless_context() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, crate::theme::Skin::SapphireLight);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 760.0));
        let mut state = sample_state(45, 2);
        let mut action = PrintConfirmAction::None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                action = show(ctx, &mut state);
            },
        );
        assert_eq!(action, PrintConfirmAction::None);
        assert_eq!(total_prints_for(state.data.label_count, state.copies), 90);
        // Повторный кадр без событий также не должен паниковать.
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                action = show(ctx, &mut state);
            },
        );
        assert_eq!(action, PrintConfirmAction::None);
    }

    fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(text) => {
                    out.push((
                        text.galley.job.text.clone(),
                        text.galley.rect.translate(text.pos.to_vec2()),
                    ));
                }
                egui::Shape::Vec(items) => {
                    for item in items {
                        walk(item, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in shapes {
            walk(&clipped.shape, &mut out);
        }
        out
    }

    fn render_texts(state: &mut PrintConfirmState) -> Vec<(String, egui::Rect)> {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, crate::theme::Skin::SapphireLight);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 760.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let _ = ctx.run(input.clone(), |ctx| {
            let _ = show(ctx, state);
        });
        let output = ctx.run(input, |ctx| {
            let _ = show(ctx, state);
        });
        collect_texts(&output.shapes)
    }

    #[test]
    fn checkboxes_render_on_separate_rows_with_hint() {
        let mut state = sample_state(45, 2);
        let texts = render_texts(&mut state);
        let find = |needle: &str| {
            texts
                .iter()
                .find(|(text, _)| text == needle)
                .map(|(_, rect)| *rect)
                .unwrap_or_else(|| {
                    panic!(
                        "не найден текст {needle:?}; available: {:?}",
                        texts.iter().map(|(text, _)| text).collect::<Vec<_>>()
                    )
                })
        };
        let save = find("Сохранить PDF-файл рядом с этикетками");
        let open = find("Открыть папку после печати");
        assert!(
            save.max.y + 6.0 <= open.min.y,
            "чекбоксы должны стоять на разных строках с зазором ≥ 6: {save:?}, {open:?}"
        );
        find("→ C:/Users/user/Downloads");
        find("45 марок · 90 отпечатков");
        find("90 отпечатков (45 × 2 копии)");
        find("Печать 90 отпечатков");
        find("Пробная 1 марки");
    }

    #[test]
    fn single_mark_and_copy_hide_trial_and_recalculate_texts() {
        let mut state = sample_state(1, 1);
        let texts = render_texts(&mut state);
        let has = |needle: &str| texts.iter().any(|(text, _)| text == needle);
        assert!(has("1 марка · 1 отпечаток"));
        assert!(has("1 отпечаток"));
        assert!(has("Печать 1 марки"));
        assert!(!has("Пробная 1 марки"));
        assert!(!has("1 марка · 2 отпечатка"));
    }
}
