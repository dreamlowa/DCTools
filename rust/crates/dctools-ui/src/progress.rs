//! Модальное окно длительных операций: статистика, ошибки, пауза и отмена.
//!
//! Размер окна жёстко зафиксирован — одинаковый для установки/скачивания,
//! добавления файлов и объединения PDF.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::theme::Palette;

/// Единый фиксированный размер всех модальных окон операций в физических
/// пикселях (как окно 7-Zip на скрине — 570 × 427).
pub const MODAL_SIZE: [f32; 2] = [570.0, 427.0];

/// Логический размер модального окна под текущий DPI (570×427 физ. px).
#[must_use]
pub fn modal_logical_size(ctx: &egui::Context) -> egui::Vec2 {
    let pixels_per_point = ctx.pixels_per_point().max(0.5);
    egui::vec2(MODAL_SIZE[0], MODAL_SIZE[1]) / pixels_per_point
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
    let frame = egui::Frame::window(&style);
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

/// Единая модалка проекта: 570×427 физ. px, по центру, фиксированный размер.
///
/// egui 0.31 при `resizable(false)` берёт наружный размер окна из размера
/// содержимого, поэтому содержимое должно ровно заполнять 570×427 за вычетом
/// рамки и заголовка. Широкие элементы (кнопки) внутри модалки нужно
/// располагать так, чтобы они помещались в эту ширину.
pub fn show_modal<R>(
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
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]);
    if let Some(flag) = open.as_deref_mut() {
        window = window.open(flag);
    }
    if has_open {
        window = window.title_bar(false);
    }
    let mut close_clicked = false;
    let response = window.show(ctx, |ui| {
        ui.set_min_size(content);
        ui.set_max_width(content.x);
        let content_top = ui.cursor().min.y;
        if has_open {
            let header_fill = ui.visuals().faint_bg_color;
            let header_stroke = ui.visuals().window_stroke.color;
            egui::Frame::new()
                .fill(header_fill)
                .stroke(egui::Stroke::new(1.0_f32, header_stroke))
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    let inner_width = ui.available_width();
                    ui.set_min_width(inner_width);
                    ui.horizontal(|ui| {
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new(title).strong().size(15.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let x_size = egui::vec2(28.0, 26.0);
                            let (rect, _) = ui.allocate_exact_size(x_size, egui::Sense::click());
                            let hovered = ui.rect_contains_pointer(rect);
                            let p = ui.visuals();
                            if hovered {
                                ui.painter().rect_filled(
                                    rect,
                                    egui::CornerRadius::same(7),
                                    p.widgets.hovered.weak_bg_fill,
                                );
                            }
                            let color = if hovered {
                                egui::Color32::from_rgb(0xef, 0x44, 0x44)
                            } else {
                                p.text_color()
                            };
                            if let Some(image) = crate::theme::icon("x", color, 16.0) {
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
                                    egui::FontId::proportional(18.0),
                                    color,
                                );
                            }
                            let response = ui.interact(
                                rect,
                                ui.id().with("modal_close_x"),
                                egui::Sense::click(),
                            );
                            let clicked = response.clicked();
                            response.clone().on_hover_text("Закрыть");
                            if hovered {
                                response.on_hover_cursor(egui::CursorIcon::PointingHand);
                            }
                            if clicked {
                                close_clicked = true;
                            }
                        });
                    });
                });
            ui.add_space(10.0);
        }
        let used = (ui.cursor().min.y - content_top).max(0.0);
        let body_height = (content.y - used).max(80.0);
        let body_width = (content.x - 28.0).max(80.0);
        let result = ui.vertical_centered(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(body_width, body_height),
                egui::Layout::top_down(egui::Align::Center),
                |ui| add_contents(ui),
            )
        });
        result.inner.inner
    });
    if close_clicked {
        if let Some(flag) = open {
            *flag = false;
        }
    }
    response.and_then(|inner| inner.inner)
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
    pub current_file: String,
    pub summary: String,
    pub visible: bool,
    pub finished: bool,
    pub canceled: bool,
    pub cancel_requested: bool,
    pub close_requested: bool,
    pub open_journal_requested: bool,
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
            current_file: String::new(),
            summary: String::new(),
            visible: true,
            finished: false,
            canceled: false,
            cancel_requested: false,
            close_requested: false,
            open_journal_requested: false,
            control: Some(control),
            started: Some(Instant::now()),
            finished_elapsed: None,
            paused: false,
            paused_at: None,
            paused_total: Duration::ZERO,
        }
    }

    pub fn update_files(&mut self, done: usize, total: usize, current: impl Into<String>) {
        self.files_done = done;
        self.files_total = total;
        if self.unit == ProgressUnit::Files {
            self.done = done as u64;
            self.total = total as u64;
        }
        self.current_file = current.into();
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
        self.errors.push(OperationError {
            file: file.into(),
            reason: reason.into(),
        });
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
        let percent = (self.fraction() * 100.0).round() as i32;
        let window_title = if self.finished && self.canceled {
            format!("{} — отменено", self.title)
        } else if self.paused && !self.finished {
            format!("{}% {} — {} (пауза)", percent, self.operation, self.title)
        } else {
            format!("{}% {} — {}", percent, self.operation, self.title)
        };
        let logical_size = modal_logical_size(ctx);
        show_modal(ctx, "operation_progress_modal", &window_title, None, |ui| {
            self.draw_contents(ui, palette, logical_size)
        });
    }

    fn draw_contents(&mut self, ui: &mut egui::Ui, palette: &Palette, size: egui::Vec2) {
        ui.style_mut().spacing.item_spacing = egui::vec2(6.0, 4.0);
        ui.set_min_width(size.x - 14.0);
        ui.set_max_width(size.x - 14.0);
        // Крестик закрытия в правом верхнем углу: во время операции — отмена,
        // после завершения — закрыть окно.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            let x_size = egui::vec2(26.0, 26.0);
            let (rect, _) = ui.allocate_exact_size(x_size, egui::Sense::click());
            let hovered = ui.rect_contains_pointer(rect);
            if hovered {
                ui.painter()
                    .rect_filled(rect, egui::CornerRadius::same(7), palette.card_alt);
            }
            if let Some(image) = crate::theme::icon(
                "x",
                if hovered {
                    palette.danger
                } else {
                    palette.muted
                },
                14.0,
            ) {
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.add(image);
                    });
                });
            }
            let response =
                ui.interact(rect, ui.id().with("progress_close_x"), egui::Sense::click());
            let clicked = response.clicked();
            response.clone().on_hover_text("Закрыть");
            if hovered {
                response
                    .clone()
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            if clicked {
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

        let small = |text: String| egui::RichText::new(text).small().monospace();
        egui::Grid::new("operation_progress_stats")
            .num_columns(4)
            .spacing([10.0, 1.0])
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Прошло:").small());
                ui.label(small(format_duration(elapsed)));
                ui.label(egui::RichText::new("Всего:").small());
                ui.label(small(total_bytes.clone()));
                ui.end_row();
                ui.label(egui::RichText::new("Осталось:").small());
                ui.label(small(
                    remaining.map_or_else(|| "—".to_string(), format_duration),
                ));
                ui.label(egui::RichText::new("Скорость:").small());
                ui.label(small(speed.map_or_else(|| "—".to_string(), format_speed)));
                ui.end_row();
                ui.label(egui::RichText::new("Файлов:").small());
                ui.label(small(format!("{files_done} / {files_total}")));
                ui.label(egui::RichText::new("Размер:").small());
                ui.label(small(format!("{done_bytes} / {total_bytes}")));
                ui.end_row();
                ui.label(egui::RichText::new("Ошибок:").small());
                ui.label(small(self.errors.len().to_string()));
                ui.label(egui::RichText::new("Операция:").small());
                ui.label(small(self.operation.clone()));
                ui.end_row();
            });

        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Текущий файл:")
                    .small()
                    .color(palette.muted),
            );
            let current = if self.current_file.is_empty() {
                "—"
            } else {
                self.current_file.as_str()
            };
            let current_response = ui
                .add(egui::Label::new(egui::RichText::new(current).small().monospace()).truncate());
            if !self.current_file.is_empty() {
                current_response.on_hover_text(&self.current_file);
            }
        });

        ui.add_space(2.0);
        ui.add(
            egui::ProgressBar::new(self.fraction())
                .show_percentage()
                .animate(!self.paused && !self.finished),
        );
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
                        .small()
                        .strong()
                        .color(color),
                )
                .truncate(),
            );
            summary_response.on_hover_text(&self.summary);
        }

        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(format!("Файлы с ошибками ({}):", self.errors.len()))
                .small()
                .strong(),
        );
        egui::Frame::new()
            .fill(palette.card_alt)
            .stroke(egui::Stroke::new(1.0_f32, palette.border))
            .corner_radius(6)
            .inner_margin(4)
            .show(ui, |ui| {
                ui.set_min_height(90.0);
                ui.set_max_height(90.0);
                egui::ScrollArea::vertical()
                    .id_salt("operation_progress_errors")
                    .auto_shrink([false, false])
                    .max_height(82.0)
                    .show(ui, |ui| {
                        if self.errors.is_empty() {
                            ui.label(
                                egui::RichText::new("Ошибок нет")
                                    .small()
                                    .color(palette.muted),
                            );
                        } else {
                            for (index, error) in self.errors.iter().enumerate() {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{}. {} — {}",
                                        index + 1,
                                        error.file,
                                        error.reason
                                    ))
                                    .monospace()
                                    .small(),
                                );
                            }
                        }
                    });
            });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if self.finished {
                if ui.button("Открыть журнал").clicked() {
                    self.open_journal_requested = true;
                    self.visible = false;
                }
                if ui.button("Закрыть").clicked() {
                    self.visible = false;
                    self.close_requested = true;
                }
            } else if self.cancel_requested {
                ui.add_enabled(false, egui::Button::new("Отмена…"));
                ui.add_enabled(false, egui::Button::new("Пауза"));
            } else {
                let pause_label = if self.paused {
                    "Продолжить"
                } else {
                    "Пауза"
                };
                if ui.button(pause_label).clicked() {
                    self.toggle_pause();
                }
                if ui.button("Отмена").clicked() {
                    self.request_cancel();
                }
            }
        });
    }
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
        assert_eq!(modal_logical_size(&ctx), egui::vec2(570.0, 427.0));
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
            (rect.width() - 570.0).abs() < 0.6 && (rect.height() - 427.0).abs() < 0.6,
            "модалка должна быть 570×427, а не {}×{}",
            rect.width(),
            rect.height()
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
}
