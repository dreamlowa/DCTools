//! Настольное приложение DCTools на Rust (eframe).

mod app;
mod paths;
mod settings;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([980.0, 680.0])
            .with_min_inner_size([760.0, 520.0])
            .with_title("DCTools"),
        ..Default::default()
    };
    eframe::run_native(
        "DCTools",
        options,
        Box::new(|cc| Ok(Box::new(app::DctoolsApp::new(cc)))),
    )
}
