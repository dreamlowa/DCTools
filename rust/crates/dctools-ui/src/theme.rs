//! Оформление приложения: скины Sapphire, шрифт, скругления и иконки Lucide.

use eframe::egui;

use crate::metrics;

fn c(rgb: u32) -> egui::Color32 {
    egui::Color32::from_rgb(
        ((rgb >> 16) & 0xff) as u8,
        ((rgb >> 8) & 0xff) as u8,
        (rgb & 0xff) as u8,
    )
}

/// Скин приложения — те же четыре варианта, что у Python-версии.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Skin {
    #[default]
    Sapphire,
    SapphireLight,
    Graphite,
    Dolphin,
}

impl Skin {
    pub const ALL: [Self; 4] = [
        Self::Sapphire,
        Self::SapphireLight,
        Self::Graphite,
        Self::Dolphin,
    ];

    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Sapphire => "sapphire",
            Self::SapphireLight => "sapphire-light",
            Self::Graphite => "graphite",
            Self::Dolphin => "dolphin",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Self {
        match key {
            "sapphire-light" | "light" => Self::SapphireLight,
            "graphite" => Self::Graphite,
            "dolphin" | "aurora" => Self::Dolphin,
            _ => Self::Sapphire,
        }
    }

    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Sapphire => "Сапфир (тёмный)",
            Self::SapphireLight => "Сапфир (светлый)",
            Self::Graphite => "Графит",
            Self::Dolphin => "Дельфин",
        }
    }

    #[must_use]
    pub fn icon(self) -> &'static str {
        match self {
            Self::Sapphire => "moon",
            Self::SapphireLight => "sun",
            Self::Graphite => "contrast",
            Self::Dolphin => "sparkles",
        }
    }

    #[must_use]
    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|skin| *skin == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    #[must_use]
    pub fn palette(self) -> Palette {
        match self {
            Self::Sapphire => Palette {
                dark: true,
                bg: c(0x0d1015),
                panel: c(0x13171f),
                card: c(0x181d27),
                card_alt: c(0x1d2330),
                field: c(0x10141c),
                accent: c(0x3b82f6),
                accent_soft: c(0x18263d),
                text: c(0xeef2f9),
                muted: c(0x8b96ab),
                border: c(0x262d3b),
                success: c(0x22c55e),
                danger: c(0xef4444),
            },
            Self::SapphireLight => Palette {
                dark: false,
                bg: c(0xeef1f6),
                panel: c(0xf7f9fc),
                card: c(0xffffff),
                card_alt: c(0xeef1f6),
                field: c(0xffffff),
                accent: c(0x7c3aed),
                accent_soft: c(0xe9defd),
                text: c(0x0f172a),
                muted: c(0x64748b),
                border: c(0xd7dde8),
                success: c(0x16a34a),
                danger: c(0xdc2626),
            },
            Self::Graphite => Palette {
                dark: true,
                bg: c(0x15171a),
                panel: c(0x191c20),
                card: c(0x1e2126),
                card_alt: c(0x24282e),
                field: c(0x16181c),
                accent: c(0x94a3b8),
                accent_soft: c(0x2a2f37),
                text: c(0xe5e7eb),
                muted: c(0x9ca3af),
                border: c(0x2e333a),
                success: c(0x4ade80),
                danger: c(0xf87171),
            },
            Self::Dolphin => Palette {
                dark: true,
                bg: c(0x121319),
                panel: c(0x161822),
                card: c(0x1a1c26),
                card_alt: c(0x222533),
                field: c(0x14161d),
                accent: c(0x8b5cf6),
                accent_soft: c(0x2a2340),
                text: c(0xe9e7f2),
                muted: c(0xa39fb8),
                border: c(0x2f2b45),
                success: c(0x34d399),
                danger: c(0xfb7185),
            },
        }
    }
}

/// Актуальная палитра текущего скина, чтобы модалки и отдельные элементы
/// брали акцент из выбранной темы, а не из зашитых констант.
static ACTIVE_SKIN: std::sync::OnceLock<std::sync::Mutex<Palette>> = std::sync::OnceLock::new();

fn push_active_skin(palette: Palette) {
    let _ = ACTIVE_SKIN
        .get_or_init(|| std::sync::Mutex::new(Skin::Sapphire.palette()))
        .lock()
        .map(|mut slot| *slot = palette);
}

/// Текущая палитра скина (последняя применённая через [`apply`]).
#[must_use]
pub fn current(_ctx: &egui::Context) -> Palette {
    ACTIVE_SKIN
        .get_or_init(|| std::sync::Mutex::new(Skin::Sapphire.palette()))
        .lock()
        .map(|slot| slot.clone())
        .unwrap_or_else(|_| Skin::Sapphire.palette())
}

/// Цвета одного скина.
#[derive(Debug, Clone)]
pub struct Palette {
    pub dark: bool,
    pub bg: egui::Color32,
    pub panel: egui::Color32,
    pub card: egui::Color32,
    pub card_alt: egui::Color32,
    pub field: egui::Color32,
    pub accent: egui::Color32,
    pub accent_soft: egui::Color32,
    pub text: egui::Color32,
    pub muted: egui::Color32,
    pub border: egui::Color32,
    pub success: egui::Color32,
    pub danger: egui::Color32,
}

/// Применяет скин к контексту egui.
pub fn apply(ctx: &egui::Context, skin: Skin) {
    // Иконки приложения — встроенные SVG через bytes://. Без загрузчика
    // egui рисует вместо них красные треугольники-заглушки, поэтому
    // регистрируем загрузчики централизованно при применении темы.
    // Повторный вызов безопасен: egui_extras не ставит дубликаты.
    egui_extras::install_image_loaders(ctx);
    install_fonts(ctx);
    let p = skin.palette();
    let mut style = (*ctx.style()).clone();

    style.visuals.dark_mode = p.dark;
    style.visuals.override_text_color = Some(p.text);
    style.visuals.panel_fill = p.bg;
    style.visuals.window_fill = p.card;
    push_active_skin(p.clone());
    style.visuals.window_stroke = egui::Stroke::new(1.0_f32, p.border);
    style.visuals.window_corner_radius = egui::CornerRadius::same(14);
    style.visuals.menu_corner_radius = egui::CornerRadius::same(10);
    style.visuals.faint_bg_color = p.card_alt;
    style.visuals.extreme_bg_color = p.field;
    style.visuals.selection.bg_fill = p.accent_soft;
    style.visuals.selection.stroke = egui::Stroke::new(1.0_f32, p.accent);
    style.visuals.hyperlink_color = p.accent;

    let radius = egui::CornerRadius::same(8);
    let widgets = &mut style.visuals.widgets;
    for widget in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        widget.corner_radius = radius;
        widget.expansion = 0.0;
    }
    widgets.noninteractive.bg_fill = p.card;
    widgets.noninteractive.weak_bg_fill = p.card;
    widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, p.border);
    widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, p.text);

    widgets.inactive.bg_fill = p.card_alt;
    widgets.inactive.weak_bg_fill = p.card_alt;
    widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, p.border);
    widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, p.text);

    widgets.hovered.bg_fill = p.card_alt;
    widgets.hovered.weak_bg_fill = p.card_alt;
    widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, p.accent);
    widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, p.text);

    widgets.active.bg_fill = p.accent_soft;
    widgets.active.weak_bg_fill = p.accent_soft;
    widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, p.accent);
    widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, p.text);

    widgets.open.bg_fill = p.accent_soft;
    widgets.open.weak_bg_fill = p.accent_soft;
    widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, p.accent);
    widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, p.text);

    style.spacing.item_spacing = egui::vec2(metrics::ITEM_SPACING_X, metrics::ITEM_SPACING_Y);
    style.spacing.button_padding = egui::vec2(metrics::BUTTON_PADDING_X, metrics::BUTTON_PADDING_Y);
    style.spacing.interact_size.y = metrics::CONTROLS_HEIGHT;
    style.text_styles = [
        (
            egui::TextStyle::Heading,
            egui::FontId::new(16.0, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Body,
            egui::FontId::new(14.0, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Button,
            egui::FontId::new(13.5, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Small,
            egui::FontId::new(12.5, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Monospace,
            egui::FontId::new(12.5, egui::FontFamily::Monospace),
        ),
    ]
    .into();

    ctx.set_theme(if p.dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

/// Единственные шрифты проекта (ветка rust-3.0), встроенные в бинарник:
/// Inter — весь интерфейс, JetBrains Mono — этикетки и коды.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.clear();
    fonts.families.clear();
    fonts.font_data.insert(
        "inter".to_owned(),
        egui::FontData::from_owned(
            include_bytes!("../../../../ui/assets/fonts/Inter-Regular.ttf").to_vec(),
        )
        .into(),
    );
    fonts.font_data.insert(
        "inter-semibold".to_owned(),
        egui::FontData::from_owned(
            include_bytes!("../../../../ui/assets/fonts/Inter-SemiBold.ttf").to_vec(),
        )
        .into(),
    );
    fonts.font_data.insert(
        "jetbrains-mono".to_owned(),
        egui::FontData::from_owned(
            include_bytes!("../../../../ui/assets/fonts/JetBrainsMono-Regular.ttf").to_vec(),
        )
        .into(),
    );
    fonts.font_data.insert(
        "jetbrains-mono-bold".to_owned(),
        egui::FontData::from_owned(
            include_bytes!("../../../../ui/assets/fonts/JetBrainsMono-Bold.ttf").to_vec(),
        )
        .into(),
    );
    fonts
        .families
        .insert(egui::FontFamily::Proportional, vec!["inter".to_owned()]);
    fonts.families.insert(
        egui::FontFamily::Monospace,
        vec!["jetbrains-mono".to_owned()],
    );
    fonts.families.insert(
        egui::FontFamily::Name("ui-bold".into()),
        vec!["inter-semibold".to_owned()],
    );
    fonts.families.insert(
        egui::FontFamily::Name("mono-bold".into()),
        vec!["jetbrains-mono-bold".to_owned()],
    );
    ctx.set_fonts(fonts);
}

/// SVG-источники Lucide (ISC), встроенные в бинарник.
fn svg_source(name: &str) -> Option<&'static str> {
    Some(match name {
        "arrow-left-right" => include_str!("../../../../ui/assets/lucide/arrow-left-right.svg"),
        "barcode" => include_str!("../../../../ui/assets/lucide/barcode.svg"),
        "bold" => include_str!("../../../../ui/assets/lucide/bold.svg"),
        "bug" => include_str!("../../../../ui/assets/lucide/bug.svg"),
        "calendar" => include_str!("../../../../ui/assets/lucide/calendar.svg"),
        "check" => include_str!("../../../../ui/assets/lucide/check.svg"),
        "chart-column" => include_str!("../../../../ui/assets/lucide/chart-column.svg"),
        "circle-question-mark" => {
            include_str!("../../../../ui/assets/lucide/circle-question-mark.svg")
        }
        "contrast" => include_str!("../../../../ui/assets/lucide/contrast.svg"),
        "clock" => include_str!("../../../../ui/assets/lucide/clock.svg"),
        "data-matrix-edit" => {
            include_str!("../../../../ui/assets/data-matrix-edit.svg")
        }
        "data-matrix-scan" => {
            include_str!("../../../../ui/assets/data-matrix-scan.svg")
        }
        "datamatrix" => include_str!("../../../../ui/assets/datamatrix.svg"),
        "download" => include_str!("../../../../ui/assets/lucide/download.svg"),
        "eye" => include_str!("../../../../ui/assets/lucide/eye.svg"),
        "eye-off" => include_str!("../../../../ui/assets/lucide/eye-off.svg"),
        "file-spreadsheet" => include_str!("../../../../ui/assets/lucide/file-spreadsheet.svg"),
        "file-text" => include_str!("../../../../ui/assets/lucide/file-text.svg"),
        "files" => include_str!("../../../../ui/assets/lucide/files.svg"),
        "folder" => include_str!("../../../../ui/assets/lucide/folder.svg"),
        "folder-open" => include_str!("../../../../ui/assets/lucide/folder-open.svg"),
        "font-size" => include_str!("../../../../ui/assets/font-size.svg"),
        "grid-2x2" => include_str!("../../../../ui/assets/lucide/grid-2x2.svg"),
        "libre-datamatrix" => include_str!("../../../../ui/assets/libre-datamatrix.svg"),
        "lightbulb" => include_str!("../../../../ui/assets/lucide/lightbulb.svg"),
        "list" => include_str!("../../../../ui/assets/lucide/list.svg"),
        "moon" => include_str!("../../../../ui/assets/lucide/moon.svg"),
        "pencil" => include_str!("../../../../ui/assets/lucide/pencil.svg"),
        "power" => include_str!("../../../../ui/assets/lucide/power.svg"),
        "printer" => include_str!("../../../../ui/assets/lucide/printer.svg"),
        "qr-code" => include_str!("../../../../ui/assets/qr-code.svg"),
        "refresh-cw" => include_str!("../../../../ui/assets/lucide/refresh-cw.svg"),
        "ruler" => include_str!("../../../../ui/assets/lucide/ruler.svg"),
        "save" => include_str!("../../../../ui/assets/lucide/save.svg"),
        "scan-line" => include_str!("../../../../ui/assets/lucide/scan-line.svg"),
        "scroll-text" => include_str!("../../../../ui/assets/lucide/scroll-text.svg"),
        "square" => include_str!("../../../../ui/assets/lucide/square.svg"),
        "panel-left" => include_str!("../../../../ui/assets/lucide/panel-left.svg"),
        "settings" => include_str!("../../../../ui/assets/lucide/settings.svg"),
        "settings-2" => include_str!("../../../../ui/assets/lucide/settings-2.svg"),
        "sparkles" => include_str!("../../../../ui/assets/lucide/sparkles.svg"),
        "sun" => include_str!("../../../../ui/assets/lucide/sun.svg"),
        "table" => include_str!("../../../../ui/assets/lucide/table.svg"),
        "tag" => include_str!("../../../../ui/assets/lucide/tag.svg"),
        "trash" => include_str!("../../../../ui/assets/lucide/trash.svg"),
        "triangle-alert" => include_str!("../../../../ui/assets/lucide/triangle-alert.svg"),
        "upload" => include_str!("../../../../ui/assets/lucide/upload.svg"),
        "x" => include_str!("../../../../ui/assets/lucide/x.svg"),
        "zap" => include_str!("../../../../ui/assets/lucide/zap.svg"),
        _ => return None,
    })
}

/// Иконка нужного цвета и размера.
pub fn icon(name: &str, color: egui::Color32, size: f32) -> Option<egui::Image<'static>> {
    let svg = svg_source(name)?;
    let hex = format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b());
    let svg = svg.replace("currentColor", &hex);
    let uri = format!("bytes://{name}-{}.svg", &hex[1..]);
    Some(
        egui::Image::new(egui::ImageSource::Bytes {
            uri: uri.into(),
            bytes: svg.into_bytes().into(),
        })
        .fit_to_exact_size(egui::vec2(size, size)),
    )
}

/// Логотип DC Tools из иконки приложения.
#[allow(dead_code)]
pub fn logo(size: f32) -> egui::Image<'static> {
    egui::Image::new(egui::ImageSource::Bytes {
        uri: "bytes://dc-tools-3-logo.png".into(),
        bytes: include_bytes!("../../../../icons/dc-tools-3-256.png")
            .to_vec()
            .into(),
    })
    .fit_to_exact_size(egui::vec2(size, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_installs_svg_image_loader() {
        let ctx = egui::Context::default();
        const SVG_LOADER_ID: &str = "egui_extras::loaders::svg_loader::SvgLoader";
        assert!(!ctx.is_loader_installed(SVG_LOADER_ID));
        apply(&ctx, Skin::Sapphire);
        assert!(ctx.is_loader_installed(SVG_LOADER_ID));
        // Повторное применение темы не должно ломать загрузчики.
        apply(&ctx, Skin::SapphireLight);
        assert!(ctx.is_loader_installed(SVG_LOADER_ID));
    }

    #[test]
    fn close_icon_is_registered() {
        assert!(svg_source("x").is_some());
        assert!(icon("x", egui::Color32::WHITE, 14.0).is_some());
    }

    #[test]
    fn edit_icon_is_registered() {
        assert!(svg_source("data-matrix-edit").is_some());
        assert!(icon("data-matrix-edit", egui::Color32::WHITE, 24.0).is_some());
    }

    #[test]
    fn field_icons_are_registered() {
        for name in ["calendar", "font-size", "bold"] {
            assert!(svg_source(name).is_some(), "нет иконки {name}");
            assert!(
                icon(name, egui::Color32::WHITE, 16.0).is_some(),
                "не создаётся иконка {name}"
            );
        }
    }

    #[test]
    fn new_logo_ico_has_all_sizes() {
        let ico = include_bytes!("../../../../icons/dc-tools-3.ico");
        assert!(ico.len() > 6);
        assert_eq!(&ico[..4], &[0, 0, 1, 0], "это не ICO-файл");
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]), 7);
    }

    #[test]
    fn sapphire_accents_are_blue_and_light_accent_is_brand_violet() {
        assert_eq!(
            Skin::Sapphire.palette().accent,
            egui::Color32::from_rgb(0x3b, 0x82, 0xf6)
        );
        assert_eq!(
            Skin::SapphireLight.palette().accent,
            egui::Color32::from_rgb(0x7c, 0x3a, 0xed)
        );
        assert_eq!(
            Skin::Graphite.palette().accent,
            egui::Color32::from_rgb(0x94, 0xa3, 0xb8)
        );
        assert_eq!(
            Skin::Dolphin.palette().accent,
            egui::Color32::from_rgb(0x8b, 0x5c, 0xf6)
        );
    }

    #[test]
    fn dolphin_skin_keeps_old_aurora_key() {
        assert_eq!(Skin::Dolphin.title(), "Дельфин");
        assert_eq!(Skin::Dolphin.key(), "dolphin");
        assert_eq!(Skin::from_key("dolphin"), Skin::Dolphin);
        assert_eq!(Skin::from_key("aurora"), Skin::Dolphin);
        assert_eq!(Skin::from_key("sapphire-light"), Skin::SapphireLight);
    }

    #[test]
    fn applies_style_to_both_theme_slots() {
        let ctx = egui::Context::default();
        for skin in Skin::ALL {
            apply(&ctx, skin);
            let palette = skin.palette();
            for theme in [egui::Theme::Dark, egui::Theme::Light] {
                let style = ctx.style_of(theme);
                assert_eq!(style.visuals.panel_fill, palette.bg);
                assert_eq!(style.visuals.override_text_color, Some(palette.text));
            }
        }
    }
}
