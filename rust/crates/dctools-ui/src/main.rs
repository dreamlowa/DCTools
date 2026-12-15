//! Настольное приложение DCTools на Rust (eframe).

#![windows_subsystem = "windows"]

mod app;
mod paths;
mod progress;
mod settings;
mod theme;
mod update;

pub(crate) const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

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
    let title = format!("DCTools {APP_VERSION} · Rust · ветка rust");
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
