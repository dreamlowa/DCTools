//! Настольное приложение DCTools на Rust (eframe).

#![windows_subsystem = "windows"]

mod app;
mod paths;
mod settings;
mod theme;

pub(crate) const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Манифест обновлений (тот же, что в Python-версии).
const UPDATE_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/dreamlowa/DCTools/main/update.json";

/// Проверяет наличие новой версии через update.json.
/// Возвращает Ok(Some(remote_version)), если есть более новая; Ok(None) — актуальная.
pub(crate) fn update_check() -> Result<Option<String>, String> {
    let body = ureq::get(UPDATE_MANIFEST_URL)
        .header("User-Agent", "dctools-updater")
        .call()
        .map_err(|err| match err {
            ureq::Error::StatusCode(code) => format!("HTTP {code}"),
            other => other.to_string(),
        })?
        .into_body()
        .read_to_string()
        .map_err(|err| err.to_string())?;
    let check =
        dctools_update::parse_update_json(APP_VERSION, &body).map_err(|err| err.to_string())?;
    if check.is_newer() {
        Ok(Some(check.remote.to_string()))
    } else {
        Ok(None)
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
