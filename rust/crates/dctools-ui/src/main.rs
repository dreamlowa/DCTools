//! Настольное приложение DCTools на Rust (eframe).

#![windows_subsystem = "windows"]

mod app;
mod metrics;
mod modal_ui;
mod paths;
mod print_confirm;
mod printing;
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
    let bytes = include_bytes!("../../../../icons/dc-tools-3-256.png");
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Some(eframe::egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    let title = format!("DC Tools {} — Этикетки DataMatrix", display_version());
    let saved = settings::Settings::load_merged(
        &settings::settings_path(),
        settings::shared_config_path().as_deref(),
    );
    let ui_scale = metrics::normalize_scale(saved.prefs.interface_scale);
    let window_size = metrics::window_size_for_scale(ui_scale);
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size(window_size)
        .with_min_inner_size(window_size)
        .with_max_inner_size(window_size)
        .with_title(title.clone())
        .with_decorations(false)
        .with_transparent(true);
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
