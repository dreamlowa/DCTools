//! Экраны приложения: этикетки DataMatrix и PDF → CSV.

use std::collections::HashSet;
use std::path::PathBuf;

use dctools_core::{Separator, parse_csv_codes, write_codes_csv};
use dctools_labels::{LabelItem, SheetOptions, Zint, generate_sheet_pdf};
use dctools_pdf::merge::merge_pdf_files;
use dctools_pdf::recognize::{bind_pdfium, decode_pdf_codes};
use eframe::egui;

use crate::paths::{downloads_dir, pdfium_library, unique_path, zint_exe};
use crate::settings::{Settings, settings_path, shared_config_path};
use crate::theme::{self, Skin};

const SIZES: &[&str] = &["30 × 20", "25 × 25", "20 × 20", "15 × 15"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Labels,
    Single,
    Quick,
    Scanner,
    PdfToCsv,
    Merge,
    Converter,
    Journal,
}

struct LabelsState {
    csv: Option<PathBuf>,
    codes: Vec<String>,
    last_pdf: Option<PathBuf>,
    size: String,
    heading: String,
    price: String,
    production_date: String,
    expiry: String,
    batch: String,
    output_dir: PathBuf,
    show_code: bool,
}

impl Default for LabelsState {
    fn default() -> Self {
        Self {
            csv: None,
            codes: Vec::new(),
            last_pdf: None,
            size: "30 × 20".to_string(),
            heading: String::new(),
            price: String::new(),
            production_date: String::new(),
            expiry: String::new(),
            batch: String::new(),
            output_dir: downloads_dir(),
            show_code: true,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct LabelTemplate {
    size: String,
    heading: String,
    price: String,
    production_date: String,
    expiry: String,
    batch: String,
    show_code: bool,
}

struct QuickState {
    text: String,
    size: String,
    heading: String,
    production_date: String,
    expiry: String,
    batch: String,
    output_dir: PathBuf,
    show_code: bool,
}

struct SingleState {
    code: String,
    size: String,
    heading: String,
    price: String,
    production_date: String,
    expiry: String,
    batch: String,
    output_dir: PathBuf,
    show_code: bool,
}

impl Default for SingleState {
    fn default() -> Self {
        Self {
            code: String::new(),
            size: "30 × 20".to_string(),
            heading: String::new(),
            price: String::new(),
            production_date: String::new(),
            expiry: String::new(),
            batch: String::new(),
            output_dir: downloads_dir(),
            show_code: true,
        }
    }
}

impl Default for QuickState {
    fn default() -> Self {
        Self {
            text: String::new(),
            size: "30 × 20".to_string(),
            heading: String::new(),
            production_date: String::new(),
            expiry: String::new(),
            batch: String::new(),
            output_dir: downloads_dir(),
            show_code: true,
        }
    }
}

struct ScannerState {
    ports: Vec<String>,
    port: Option<String>,
    baud: u32,
    scanner: Option<dctools_scan::SerialScanner>,
    receiver: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    codes: Vec<String>,
}

impl Default for ScannerState {
    fn default() -> Self {
        let ports: Vec<String> = dctools_scan::available_ports()
            .into_iter()
            .map(|port| port.port_name)
            .collect();
        let port = ports.first().cloned();
        Self {
            ports,
            port,
            baud: dctools_scan::DEFAULT_BAUD,
            scanner: None,
            receiver: None,
            codes: Vec::new(),
        }
    }
}

struct PdfState {
    pdf: Option<PathBuf>,
    dpi: u32,
    output_dir: PathBuf,
}

struct MergeState {
    files: Vec<PathBuf>,
    output_dir: PathBuf,
}

impl Default for MergeState {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            output_dir: downloads_dir(),
        }
    }
}

struct ConverterState {
    input: Option<PathBuf>,
    pair: dctools_convert::Pair,
    output_dir: PathBuf,
}

impl Default for ConverterState {
    fn default() -> Self {
        Self {
            input: None,
            pair: dctools_convert::PAIRS[1],
            output_dir: downloads_dir(),
        }
    }
}

impl Default for PdfState {
    fn default() -> Self {
        Self {
            pdf: None,
            dpi: 300,
            output_dir: downloads_dir(),
        }
    }
}

pub struct DctoolsApp {
    tab: Tab,
    labels: LabelsState,
    single: SingleState,
    quick: QuickState,
    converter: ConverterState,
    scanner: ScannerState,
    pdf: PdfState,
    merge: MergeState,
    journal: Vec<String>,
    status: String,
    is_error: bool,
    skin: Skin,
}

impl DctoolsApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let saved = Settings::load_merged(&settings_path(), shared_config_path().as_deref());
        let skin = saved
            .skin
            .as_deref()
            .map(Skin::from_key)
            .unwrap_or_default();
        theme::apply(&cc.egui_ctx, skin);
        let mut labels = LabelsState::default();
        let mut single = SingleState::default();
        let mut quick = QuickState::default();
        let mut converter = ConverterState::default();
        let mut pdf = PdfState::default();
        let mut merge = MergeState::default();
        if let Some(dir) = saved.output_dir.as_ref() {
            let dir = PathBuf::from(dir);
            labels.output_dir = dir.clone();
            single.output_dir = dir.clone();
            quick.output_dir = dir.clone();
            converter.output_dir = dir.clone();
            pdf.output_dir = dir.clone();
            merge.output_dir = dir;
        }
        if let Some(size) = saved.label_size {
            labels.size = size.clone();
            single.size = size.clone();
            quick.size = size;
        }
        if let Some(dpi) = saved.dpi {
            pdf.dpi = dpi;
        }
        Self {
            tab: Tab::Labels,
            labels,
            single,
            quick,
            converter,
            scanner: ScannerState::default(),
            pdf,
            merge,
            journal: Vec::new(),
            status: "Готово к работе".to_string(),
            is_error: false,
            skin,
        }
    }

    fn current_settings(&self) -> Settings {
        Settings {
            output_dir: Some(self.labels.output_dir.display().to_string()),
            label_size: Some(self.labels.size.clone()),
            dpi: Some(self.pdf.dpi),
            skin: Some(self.skin.key().to_string()),
        }
    }

    fn set_status(&mut self, text: impl Into<String>, is_error: bool) {
        let text = text.into();
        self.journal.push(text.clone());
        if self.journal.len() > 200 {
            self.journal.remove(0);
        }
        self.status = text;
        self.is_error = is_error;
    }

    fn generate_labels(&mut self) {
        let Some(csv) = self.labels.csv.clone() else {
            self.set_status("Выберите CSV-файл с кодами", true);
            return;
        };
        let text = match std::fs::read_to_string(&csv) {
            Ok(text) => text,
            Err(err) => {
                self.set_status(format!("Не удалось прочитать CSV: {err}"), true);
                return;
            }
        };
        let codes = parse_csv_codes(&text);
        if codes.is_empty() {
            self.set_status("В CSV не найдено ни одного кода", true);
            return;
        }
        self.labels.codes = codes.clone();

        let Some(zint_path) = zint_exe() else {
            self.set_status("Не найден zint.exe — положите его рядом с программой", true);
            return;
        };
        let zint = Zint::new(zint_path);

        let label = match dctools_labels::LabelSize::parse(&self.labels.size) {
            Ok(size) => size,
            Err(err) => {
                self.set_status(format!("Неверный размер этикетки: {err}"), true);
                return;
            }
        };
        let options = SheetOptions {
            label_w_mm: label.width_mm,
            label_h_mm: label.height_mm,
            scale: dctools_labels::dm_scale_for(label.width_mm),
            show_code: self.labels.show_code,
            ..Default::default()
        };

        let items: Vec<LabelItem> = codes
            .iter()
            .map(|code| LabelItem {
                code: code.clone(),
                heading: non_empty(&self.labels.heading),
                price: non_empty(&self.labels.price),
                production_date: non_empty(&self.labels.production_date),
                expiry: non_empty(&self.labels.expiry),
                batch: non_empty(&self.labels.batch),
            })
            .collect();

        let target = unique_path(&self.labels.output_dir.join("этикетки.pdf"));
        match generate_sheet_pdf(&zint, &items, &target, &options) {
            Ok(pages) => {
                self.labels.last_pdf = Some(target.clone());
                self.set_status(
                    format!(
                        "Готово: {} этикеток на {} стр. — {}",
                        items.len(),
                        pages,
                        target.display()
                    ),
                    false,
                );
            }
            Err(err) => self.set_status(format!("Ошибка генерации: {err}"), true),
        }
    }

    fn check_codes(&mut self) {
        let Some(csv) = self.labels.csv.clone() else {
            self.set_status("Выберите CSV-файл с кодами", true);
            return;
        };
        let text = match std::fs::read_to_string(&csv) {
            Ok(text) => text,
            Err(err) => {
                self.set_status(format!("Не удалось прочитать CSV: {err}"), true);
                return;
            }
        };
        let codes = parse_csv_codes(&text);
        if codes.is_empty() {
            self.set_status("В CSV не найдено ни одного кода", true);
            return;
        }
        self.labels.codes = codes.clone();
        let mut seen = HashSet::new();
        let mut duplicates = 0;
        for code in &codes {
            if !seen.insert(code) {
                duplicates += 1;
            }
        }
        let min_len = codes.iter().map(String::len).min().unwrap_or(0);
        let max_len = codes.iter().map(String::len).max().unwrap_or(0);
        let message = format!(
            "Проверка кодов: {} шт., повторов {}, длина {min_len}–{max_len}",
            codes.len(),
            duplicates
        );
        self.set_status(message, duplicates > 0);
    }

    fn batch_report(&mut self) {
        if self.labels.codes.is_empty() {
            self.set_status("Сначала выберите CSV с кодами", true);
            return;
        }
        let mut lines = vec![
            "Отчёт о партии".to_string(),
            format!(
                "Файл CSV: {}",
                self.labels
                    .csv
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default()
            ),
            format!("Кодов: {}", self.labels.codes.len()),
            format!("Размер этикетки: {}", self.labels.size),
            format!("Наименование: {}", self.labels.heading),
            format!("Цена/EAN: {}", self.labels.price),
            format!("Дата производства: {}", self.labels.production_date),
            format!("Годен до: {}", self.labels.expiry),
            format!("Партия: {}", self.labels.batch),
            format!(
                "PDF: {}",
                self.labels
                    .last_pdf
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "ещё не генерировался".to_string())
            ),
        ];
        if self.labels.codes.len() > 1 {
            let mut unique = HashSet::new();
            for code in &self.labels.codes {
                unique.insert(code);
            }
            lines.push(format!("Уникальных кодов: {}", unique.len()));
        }
        let target = unique_path(&self.labels.output_dir.join("отчёт-о-партии.txt"));
        match std::fs::write(&target, lines.join("\n")) {
            Ok(()) => self.set_status(format!("Отчёт сохранён: {}", target.display()), false),
            Err(err) => self.set_status(format!("Не удалось записать отчёт: {err}"), true),
        }
    }

    fn save_template(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Шаблон этикетки", &["json"])
            .set_file_name("этикетка.json")
            .save_file()
        else {
            return;
        };
        let template = LabelTemplate {
            size: self.labels.size.clone(),
            heading: self.labels.heading.clone(),
            price: self.labels.price.clone(),
            production_date: self.labels.production_date.clone(),
            expiry: self.labels.expiry.clone(),
            batch: self.labels.batch.clone(),
            show_code: self.labels.show_code,
        };
        let text = match serde_json::to_string_pretty(&template) {
            Ok(text) => text,
            Err(err) => {
                self.set_status(format!("Не удалось собрать шаблон: {err}"), true);
                return;
            }
        };
        match std::fs::write(&path, text) {
            Ok(()) => self.set_status(format!("Шаблон сохранён: {}", path.display()), false),
            Err(err) => self.set_status(format!("Не удалось сохранить шаблон: {err}"), true),
        }
    }

    fn load_template(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Шаблон этикетки", &["json"])
            .pick_file()
        else {
            return;
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) => {
                self.set_status(format!("Не удалось прочитать шаблон: {err}"), true);
                return;
            }
        };
        let template: LabelTemplate = match serde_json::from_str(&text) {
            Ok(template) => template,
            Err(err) => {
                self.set_status(format!("Шаблон повреждён: {err}"), true);
                return;
            }
        };
        self.labels.size = template.size;
        self.labels.heading = template.heading;
        self.labels.price = template.price;
        self.labels.production_date = template.production_date;
        self.labels.expiry = template.expiry;
        self.labels.batch = template.batch;
        self.labels.show_code = template.show_code;
        self.set_status(format!("Шаблон загружен: {}", path.display()), false);
    }

    fn open_output_dir(&mut self) {
        let dir = self.labels.output_dir.clone();
        match std::process::Command::new("explorer").arg(&dir).spawn() {
            Ok(_) => self.set_status(format!("Открываю {}", dir.display()), false),
            Err(err) => self.set_status(format!("Не удалось открыть папку: {err}"), true),
        }
    }

    fn print_last_pdf(&mut self) {
        let Some(path) = self.labels.last_pdf.clone() else {
            self.set_status("Сначала сгенерируйте PDF", true);
            return;
        };
        let script = format!("Start-Process -FilePath '{}' -Verb Print", path.display());
        match std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .spawn()
        {
            Ok(_) => self.set_status(format!("Отправлено на печать: {}", path.display()), false),
            Err(err) => self.set_status(format!("Не удалось напечатать: {err}"), true),
        }
    }

    fn poll_scanner(&mut self, ctx: &egui::Context) {
        let mut received: Vec<Result<String, String>> = Vec::new();
        if let Some(receiver) = self.scanner.receiver.as_ref() {
            while let Ok(message) = receiver.try_recv() {
                received.push(message);
            }
        }
        for message in received {
            match message {
                Ok(code) => {
                    self.scanner.codes.push(code.clone());
                    self.set_status(
                        format!("Сканер: получен код ({})", self.scanner.codes.len()),
                        false,
                    );
                }
                Err(err) => {
                    self.set_status(format!("Ошибка сканера: {err}"), true);
                    if let Some(scanner) = self.scanner.scanner.take() {
                        scanner.stop();
                    }
                    self.scanner.receiver = None;
                }
            }
        }
        if self.scanner.receiver.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    fn scanner_connect(&mut self) {
        let Some(port) = self.scanner.port.clone() else {
            self.set_status("Выберите COM-порт", true);
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        match dctools_scan::SerialScanner::start(&port, self.scanner.baud, tx) {
            Ok(scanner) => {
                self.scanner.scanner = Some(scanner);
                self.scanner.receiver = Some(rx);
                self.set_status(format!("Сканер подключён: {port}"), false);
            }
            Err(err) => self.set_status(format!("Не удалось открыть порт: {err}"), true),
        }
    }

    fn scanner_disconnect(&mut self) {
        if let Some(scanner) = self.scanner.scanner.take() {
            scanner.stop();
        }
        self.scanner.receiver = None;
        self.set_status("Сканер отключён", false);
    }

    fn single_generate(&mut self) {
        let code = self.single.code.trim();
        if code.is_empty() {
            self.set_status("Введите код маркировки", true);
            return;
        }
        let Some(zint_path) = zint_exe() else {
            self.set_status("Не найден zint.exe — положите его рядом с программой", true);
            return;
        };
        let zint = Zint::new(zint_path);
        let label = match dctools_labels::LabelSize::parse(&self.single.size) {
            Ok(size) => size,
            Err(err) => {
                self.set_status(format!("Неверный размер этикетки: {err}"), true);
                return;
            }
        };
        let options = SheetOptions {
            label_w_mm: label.width_mm,
            label_h_mm: label.height_mm,
            scale: dctools_labels::dm_scale_for(label.width_mm),
            show_code: self.single.show_code,
            ..Default::default()
        };
        let item = LabelItem {
            code: code.to_string(),
            heading: non_empty(&self.single.heading),
            price: non_empty(&self.single.price),
            production_date: non_empty(&self.single.production_date),
            expiry: non_empty(&self.single.expiry),
            batch: non_empty(&self.single.batch),
        };
        let target = unique_path(&self.single.output_dir.join("этикетка.pdf"));
        match generate_sheet_pdf(&zint, &[item], &target, &options) {
            Ok(_) => self.set_status(format!("Готово: этикетка — {}", target.display()), false),
            Err(err) => self.set_status(format!("Ошибка генерации: {err}"), true),
        }
    }

    fn quick_generate(&mut self) {
        let codes = parse_csv_codes(&self.quick.text);
        if codes.is_empty() {
            self.set_status("Вставьте хотя бы один код", true);
            return;
        }
        let Some(zint_path) = zint_exe() else {
            self.set_status("Не найден zint.exe — положите его рядом с программой", true);
            return;
        };
        let zint = Zint::new(zint_path);
        let label = match dctools_labels::LabelSize::parse(&self.quick.size) {
            Ok(size) => size,
            Err(err) => {
                self.set_status(format!("Неверный размер этикетки: {err}"), true);
                return;
            }
        };
        let options = SheetOptions {
            label_w_mm: label.width_mm,
            label_h_mm: label.height_mm,
            scale: dctools_labels::dm_scale_for(label.width_mm),
            show_code: self.quick.show_code,
            ..Default::default()
        };
        let items: Vec<LabelItem> = codes
            .iter()
            .map(|code| LabelItem {
                code: code.clone(),
                heading: non_empty(&self.quick.heading),
                price: None,
                production_date: non_empty(&self.quick.production_date),
                expiry: non_empty(&self.quick.expiry),
                batch: non_empty(&self.quick.batch),
            })
            .collect();
        let target = unique_path(&self.quick.output_dir.join("этикетки.pdf"));
        match generate_sheet_pdf(&zint, &items, &target, &options) {
            Ok(pages) => self.set_status(
                format!(
                    "Готово: {} этикеток на {} стр. — {}",
                    items.len(),
                    pages,
                    target.display()
                ),
                false,
            ),
            Err(err) => self.set_status(format!("Ошибка генерации: {err}"), true),
        }
    }

    fn convert_pdf(&mut self) {
        let Some(pdf) = self.pdf.pdf.clone() else {
            self.set_status("Выберите PDF-файл", true);
            return;
        };
        let Some(library) = pdfium_library() else {
            self.set_status(
                "Не найден pdfium.dll — положите его рядом с программой",
                true,
            );
            return;
        };
        let pdfium = match bind_pdfium(&library) {
            Ok(pdfium) => pdfium,
            Err(err) => {
                self.set_status(format!("Ошибка pdfium: {err}"), true);
                return;
            }
        };
        let pages = match decode_pdf_codes(&pdfium, &pdf, self.pdf.dpi) {
            Ok(pages) => pages,
            Err(err) => {
                self.set_status(format!("Ошибка чтения PDF: {err}"), true);
                return;
            }
        };
        let codes: Vec<String> = pages.into_iter().flat_map(|page| page.codes).collect();
        if codes.is_empty() {
            self.set_status("DataMatrix в PDF не найдены", true);
            return;
        }
        let stem = pdf
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| "коды".to_string());
        let target = unique_path(&self.pdf.output_dir.join(format!("{stem}.csv")));
        match write_codes_csv(&target, &codes, Separator::Raw) {
            Ok(count) => self.set_status(
                format!("Готово: {count} кодов — {}", target.display()),
                false,
            ),
            Err(err) => self.set_status(format!("Ошибка записи CSV: {err}"), true),
        }
    }

    fn convert_file(&mut self) {
        let Some(input) = self.converter.input.clone() else {
            self.set_status("Выберите файл для конвертации", true);
            return;
        };
        let pair = self.converter.pair;

        let pdfium = if pair.from == dctools_convert::Format::Pdf {
            let Some(library) = pdfium_library() else {
                self.set_status(
                    "Не найден pdfium.dll — положите его рядом с программой",
                    true,
                );
                return;
            };
            match bind_pdfium(&library) {
                Ok(pdfium) => Some(pdfium),
                Err(err) => {
                    self.set_status(format!("Ошибка pdfium: {err}"), true);
                    return;
                }
            }
        } else {
            None
        };

        let stem = input
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| "конвертация".to_string());
        let target = unique_path(
            &self
                .converter
                .output_dir
                .join(format!("{stem}.{}", pair.output_extension())),
        );
        match dctools_convert::convert(pair, &input, &target, pdfium.as_ref()) {
            Ok(()) => self.set_status(format!("Готово: {}", target.display()), false),
            Err(err) => self.set_status(format!("Ошибка конвертации: {err}"), true),
        }
    }

    fn merge_pdfs(&mut self) {
        if self.merge.files.is_empty() {
            self.set_status("Добавьте хотя бы один PDF", true);
            return;
        }
        let Some(library) = pdfium_library() else {
            self.set_status(
                "Не найден pdfium.dll — положите его рядом с программой",
                true,
            );
            return;
        };
        let pdfium = match bind_pdfium(&library) {
            Ok(pdfium) => pdfium,
            Err(err) => {
                self.set_status(format!("Ошибка pdfium: {err}"), true);
                return;
            }
        };
        let target = unique_path(&self.merge.output_dir.join("объединение.pdf"));
        match merge_pdf_files(&pdfium, &self.merge.files, &target, true) {
            Ok(result) => match result.path {
                Some(path) => self.set_status(
                    format!("Готово: {} стр. — {}", result.pages, path.display()),
                    false,
                ),
                None => self.set_status("Не удалось создать PDF", true),
            },
            Err(err) => self.set_status(format!("Ошибка объединения: {err}"), true),
        }
    }
}

impl eframe::App for DctoolsApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.current_settings().save(&settings_path());
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_scanner(ctx);
        let palette = self.skin.palette();

        egui::TopBottomPanel::top("header")
            .exact_height(50.0)
            .frame(
                egui::Frame::new()
                    .fill(palette.panel)
                    .inner_margin(egui::Margin::symmetric(14, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add(theme::logo(26.0));
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new("DC Tools").size(16.0).strong());
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(format!("v{}", crate::APP_VERSION))
                            .small()
                            .color(palette.muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let button = match theme::icon(self.skin.icon(), palette.text, 17.0) {
                            Some(image) => egui::Button::image(image).frame(false),
                            None => egui::Button::new("◐"),
                        };
                        let response = ui
                            .add_sized([34.0, 34.0], button)
                            .on_hover_text(format!("Сменить скин: {}", self.skin.title()));
                        if response.clicked() {
                            self.skin = self.skin.next();
                            theme::apply(ctx, self.skin);
                            let _ = self.current_settings().save(&settings_path());
                        }
                    });
                });
            });

        egui::SidePanel::left("nav")
            .resizable(false)
            .exact_width(204.0)
            .frame(
                egui::Frame::new()
                    .fill(palette.panel)
                    .inner_margin(egui::Margin::symmetric(8, 10)),
            )
            .show(ctx, |ui| {
                ui.add_space(2.0);
                let items = [
                    (Tab::Labels, "barcode", "Этикетки DataMatrix"),
                    (Tab::Single, "tag", "Этикетка"),
                    (Tab::Quick, "zap", "Быстрый DataMatrix"),
                    (Tab::Scanner, "scan-line", "Сканер"),
                    (Tab::PdfToCsv, "file-spreadsheet", "PDF → CSV"),
                    (Tab::Merge, "files", "Объединение PDF"),
                    (Tab::Converter, "arrow-left-right", "Конвертер"),
                    (Tab::Journal, "scroll-text", "Журнал"),
                ];
                for (tab, icon, label) in items {
                    if nav_item(ui, &palette, icon, label, self.tab == tab).0 {
                        self.tab = tab;
                    }
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Rust-версия · ветка rust")
                        .small()
                        .color(palette.muted),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Папка вывода:")
                        .small()
                        .color(palette.muted),
                );
                ui.label(
                    egui::RichText::new(self.output_dir().display().to_string())
                        .small()
                        .color(palette.muted),
                );
            });

        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(palette.panel)
                    .inner_margin(egui::Margin::symmetric(14, 6)),
            )
            .show(ctx, |ui| {
                let color = if self.is_error {
                    palette.danger
                } else {
                    palette.success
                };
                ui.label(egui::RichText::new(&self.status).color(color).size(12.0));
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.bg)
                    .inner_margin(egui::Margin::symmetric(18, 14)),
            )
            .show(ctx, |ui| match self.tab {
                Tab::Labels => self.labels_ui(ui),
                Tab::Single => self.single_ui(ui),
                Tab::Quick => self.quick_ui(ui),
                Tab::Scanner => self.scanner_ui(ui),
                Tab::PdfToCsv => self.pdf_ui(ui),
                Tab::Merge => self.merge_ui(ui),
                Tab::Converter => self.converter_ui(ui),
                Tab::Journal => self.journal_ui(ui),
            });
    }
}

impl DctoolsApp {
    fn output_dir(&self) -> &PathBuf {
        match self.tab {
            Tab::Labels => &self.labels.output_dir,
            Tab::Single => &self.single.output_dir,
            Tab::Quick => &self.quick.output_dir,
            Tab::Scanner => &self.labels.output_dir,
            Tab::PdfToCsv => &self.pdf.output_dir,
            Tab::Merge => &self.merge.output_dir,
            Tab::Converter => &self.converter.output_dir,
            Tab::Journal => &self.labels.output_dir,
        }
    }

    fn single_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Этикетка");
        ui.add_space(6.0);
        ui.label("Одна этикетка: заполните поля и укажите код маркировки.");
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label("Размер, мм:");
            egui::ComboBox::from_id_salt("single_size")
                .selected_text(self.single.size.clone())
                .show_ui(ui, |ui| {
                    for size in SIZES {
                        ui.selectable_value(&mut self.single.size, (*size).to_string(), *size);
                    }
                });
        });

        ui.add_space(6.0);
        egui::Grid::new("single_fields")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("Код маркировки:");
                ui.text_edit_singleline(&mut self.single.code);
                ui.end_row();
                ui.label("Наименование:");
                ui.text_edit_singleline(&mut self.single.heading);
                ui.end_row();
                ui.label("Цена / EAN:");
                ui.text_edit_singleline(&mut self.single.price);
                ui.end_row();
                ui.label("Дата производства:");
                ui.text_edit_singleline(&mut self.single.production_date);
                ui.end_row();
                ui.label("Годен до:");
                ui.text_edit_singleline(&mut self.single.expiry);
                ui.end_row();
                ui.label("Партия:");
                ui.text_edit_singleline(&mut self.single.batch);
                ui.end_row();
            });
        ui.checkbox(&mut self.single.show_code, "Печатать код под меткой");

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Папка вывода:");
            if ui.button("Выбрать…").clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                self.single.output_dir = dir;
            }
            ui.label(self.single.output_dir.display().to_string());
        });

        ui.add_space(12.0);
        if ui.button("Сгенерировать PDF").clicked() {
            self.single_generate();
        }
    }

    fn labels_ui(&mut self, ui: &mut egui::Ui) {
        let palette = self.skin.palette();
        let available = ui.available_width();
        let preview_width = (available - 480.0).clamp(220.0, 320.0);
        let form_width = (available - preview_width - 24.0).max(320.0);
        ui.heading("Этикетки DataMatrix");
        ui.add_space(8.0);

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(form_width);
                    ui.horizontal(|ui| {
                        ui.label("CSV с кодами:");
                        if ui.button("Выбрать…").clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("CSV", &["csv", "txt"])
                                .pick_file()
                        {
                            self.labels.codes = std::fs::read_to_string(&path)
                                .map(|text| parse_csv_codes(&text))
                                .unwrap_or_default();
                            self.labels.csv = Some(path);
                        }
                        ui.label(
                            self.labels
                                .csv
                                .as_ref()
                                .map(|path| path.display().to_string())
                                .unwrap_or_else(|| "файл не выбран".to_string()),
                        );
                    });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Размер, мм:");
                        egui::ComboBox::from_id_salt("label_size")
                            .selected_text(self.labels.size.clone())
                            .show_ui(ui, |ui| {
                                for size in SIZES {
                                    ui.selectable_value(
                                        &mut self.labels.size,
                                        (*size).to_string(),
                                        *size,
                                    );
                                }
                            });
                    });

                    ui.add_space(6.0);
                    egui::Grid::new("label_fields")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            ui.label("Наименование:");
                            ui.text_edit_singleline(&mut self.labels.heading);
                            ui.end_row();
                            ui.label("Цена/EAN:");
                            ui.text_edit_singleline(&mut self.labels.price);
                            ui.end_row();
                            ui.label("Дата производства:");
                            ui.text_edit_singleline(&mut self.labels.production_date);
                            ui.end_row();
                            ui.label("Годен до:");
                            ui.text_edit_singleline(&mut self.labels.expiry);
                            ui.end_row();
                            ui.label("Партия:");
                            ui.text_edit_singleline(&mut self.labels.batch);
                            ui.end_row();
                        });
                    ui.checkbox(&mut self.labels.show_code, "Печатать код под меткой");

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Папка вывода:");
                        if ui.button("Выбрать…").clicked()
                            && let Some(dir) = rfd::FileDialog::new().pick_folder()
                        {
                            self.labels.output_dir = dir;
                        }
                        ui.label(self.labels.output_dir.display().to_string());
                    });

                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Сгенерировать PDF").clicked() {
                            self.generate_labels();
                        }
                        if ui.button("Проверить коды").clicked() {
                            self.check_codes();
                        }
                        if ui.button("Отчёт о партии").clicked() {
                            self.batch_report();
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Сохранить шаблон").clicked() {
                            self.save_template();
                        }
                        if ui.button("Загрузить шаблон").clicked() {
                            self.load_template();
                        }
                        if ui.button("Открыть папку").clicked() {
                            self.open_output_dir();
                        }
                        if ui.button("Печать").clicked() {
                            self.print_last_pdf();
                        }
                    });
                });

                ui.add_space(18.0);
                ui.vertical(|ui| {
                    label_preview(ui, &palette, &self.labels, preview_width);
                });
            });
        });
    }

    fn quick_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Быстрый DataMatrix");
        ui.add_space(6.0);
        ui.label("Коды маркировки — по одному в строке:");
        ui.add(
            egui::TextEdit::multiline(&mut self.quick.text)
                .desired_rows(8)
                .desired_width(f32::INFINITY)
                .hint_text("010880334803571821ABC123…"),
        );

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Размер, мм:");
            egui::ComboBox::from_id_salt("quick_size")
                .selected_text(self.quick.size.clone())
                .show_ui(ui, |ui| {
                    for size in SIZES {
                        ui.selectable_value(&mut self.quick.size, (*size).to_string(), *size);
                    }
                });
        });

        ui.add_space(6.0);
        egui::Grid::new("quick_fields")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("Наименование:");
                ui.text_edit_singleline(&mut self.quick.heading);
                ui.end_row();
                ui.label("Дата производства:");
                ui.text_edit_singleline(&mut self.quick.production_date);
                ui.end_row();
                ui.label("Годен до:");
                ui.text_edit_singleline(&mut self.quick.expiry);
                ui.end_row();
                ui.label("Партия:");
                ui.text_edit_singleline(&mut self.quick.batch);
                ui.end_row();
            });
        ui.checkbox(&mut self.quick.show_code, "Печатать код под меткой");

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Папка вывода:");
            if ui.button("Выбрать…").clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                self.quick.output_dir = dir;
            }
            ui.label(self.quick.output_dir.display().to_string());
        });

        ui.add_space(12.0);
        if ui.button("Сгенерировать PDF").clicked() {
            self.quick_generate();
        }
    }

    fn pdf_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("PDF → CSV");
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label("PDF:");
            if ui.button("Выбрать…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("PDF", &["pdf"])
                    .pick_file()
            {
                self.pdf.pdf = Some(path);
            }
            ui.label(
                self.pdf
                    .pdf
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "файл не выбран".to_string()),
            );
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Плотность, DPI:");
            egui::ComboBox::from_id_salt("dpi")
                .selected_text(self.pdf.dpi.to_string())
                .show_ui(ui, |ui| {
                    for dpi in [200u32, 300, 400, 600] {
                        ui.selectable_value(&mut self.pdf.dpi, dpi, dpi.to_string());
                    }
                });
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Папка вывода:");
            if ui.button("Выбрать…").clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                self.pdf.output_dir = dir;
            }
            ui.label(self.pdf.output_dir.display().to_string());
        });

        ui.add_space(12.0);
        if ui.button("Распознать и сохранить CSV").clicked() {
            self.convert_pdf();
        }
    }

    fn merge_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Объединение PDF");
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            if ui.button("Добавить PDF…").clicked()
                && let Some(paths) = rfd::FileDialog::new()
                    .add_filter("PDF", &["pdf"])
                    .pick_files()
            {
                self.merge.files.extend(paths);
            }
            if ui.button("Очистить список").clicked() {
                self.merge.files.clear();
            }
        });

        ui.add_space(6.0);
        if self.merge.files.is_empty() {
            ui.label("Файлы не добавлены — порядок в списке станет порядком страниц.");
        }
        let mut remove: Option<usize> = None;
        egui::ScrollArea::vertical()
            .max_height(280.0)
            .show(ui, |ui| {
                for (index, path) in self.merge.files.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{}. {}", index + 1, path.display()));
                        if ui.small_button("убрать").clicked() {
                            remove = Some(index);
                        }
                    });
                }
            });
        if let Some(index) = remove {
            self.merge.files.remove(index);
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Папка вывода:");
            if ui.button("Выбрать…").clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                self.merge.output_dir = dir;
            }
            ui.label(self.merge.output_dir.display().to_string());
        });

        ui.add_space(12.0);
        if ui.button("Объединить PDF").clicked() {
            self.merge_pdfs();
        }
    }

    fn scanner_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Сканер");
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label("COM-порт:");
            if ui.button("Обновить").clicked() {
                self.scanner.ports = dctools_scan::available_ports()
                    .into_iter()
                    .map(|port| port.port_name)
                    .collect();
                if self.scanner.port.is_none() {
                    self.scanner.port = self.scanner.ports.first().cloned();
                }
            }
            let current = self
                .scanner
                .port
                .clone()
                .unwrap_or_else(|| "нет портов".to_string());
            egui::ComboBox::from_id_salt("scanner_port")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for port in self.scanner.ports.clone() {
                        let selected = self.scanner.port.as_deref() == Some(port.as_str());
                        if ui.selectable_label(selected, &port).clicked() {
                            self.scanner.port = Some(port);
                        }
                    }
                });

            ui.label("Скорость:");
            egui::ComboBox::from_id_salt("scanner_baud")
                .selected_text(self.scanner.baud.to_string())
                .show_ui(ui, |ui| {
                    for baud in [9600u32, 19200, 38400, 57600, 115200] {
                        ui.selectable_value(&mut self.scanner.baud, baud, baud.to_string());
                    }
                });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let connected = self.scanner.scanner.is_some();
            if !connected && ui.button("Подключить").clicked() {
                self.scanner_connect();
            }
            if connected && ui.button("Отключить").clicked() {
                self.scanner_disconnect();
            }
            ui.label(format!("Получено кодов: {}", self.scanner.codes.len()));
        });

        ui.add_space(8.0);
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                for code in self.scanner.codes.iter().rev() {
                    ui.label(code.replace('\u{1d}', "/"));
                }
            });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Сохранить CSV…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .set_file_name("коды.csv")
                    .add_filter("CSV", &["csv"])
                    .save_file()
            {
                match write_codes_csv(&path, &self.scanner.codes, Separator::Raw) {
                    Ok(count) => self.set_status(
                        format!("Сохранено {count} кодов: {}", path.display()),
                        false,
                    ),
                    Err(err) => self.set_status(format!("Ошибка записи CSV: {err}"), true),
                }
            }
            if ui.button("Очистить").clicked() {
                self.scanner.codes.clear();
            }
        });
    }

    fn journal_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Журнал");
        ui.add_space(6.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            for line in self.journal.iter().rev() {
                ui.label(line);
            }
        });
    }

    fn converter_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Конвертер");
        ui.add_space(6.0);
        ui.label(
            "30 конверсий как в Python-версии: PDF, Word, Excel, HTML, Markdown, CSV, PNG и JPG.",
        );
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label("Конверсия:");
            egui::ComboBox::from_id_salt("conv_pair")
                .selected_text(self.converter.pair.label())
                .width(260.0)
                .show_ui(ui, |ui| {
                    for pair in dctools_convert::PAIRS {
                        ui.selectable_value(&mut self.converter.pair, pair, pair.label());
                    }
                });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Файл:");
            if ui.button("Выбрать…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Входной файл", &[self.converter.pair.input_extension()])
                    .pick_file()
            {
                self.converter.input = Some(path);
            }
            ui.label(
                self.converter
                    .input
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "файл не выбран".to_string()),
            );
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Папка вывода:");
            if ui.button("Выбрать…").clicked()
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                self.converter.output_dir = dir;
            }
            ui.label(self.converter.output_dir.display().to_string());
        });

        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(format!(
                "Результат: {}",
                self.converter.pair.output_extension()
            ))
            .small(),
        );

        ui.add_space(12.0);
        if ui.button("Конвертировать").clicked() {
            self.convert_file();
        }
    }
}

fn non_empty(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn label_preview(ui: &mut egui::Ui, palette: &theme::Palette, state: &LabelsState, width: f32) {
    ui.label(egui::RichText::new("Предпросмотр").strong());
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 190.0), egui::Sense::hover());
    let ink = egui::Color32::from_rgb(0x11, 0x13, 0x18);
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(10), egui::Color32::WHITE);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(10),
        egui::Stroke::new(1.0_f32, palette.border),
        egui::StrokeKind::Inside,
    );

    let inner = rect.shrink(14.0);
    let heading = state.heading.trim();
    let heading = if heading.is_empty() {
        "Наименование"
    } else {
        heading
    };
    let mut rows: Vec<String> = Vec::new();
    if !state.production_date.trim().is_empty() {
        rows.push(format!("Дата: {}", state.production_date.trim()));
    }
    if !state.expiry.trim().is_empty() {
        rows.push(format!("Годен до: {}", state.expiry.trim()));
    }
    if !state.batch.trim().is_empty() {
        rows.push(format!("Партия: {}", state.batch.trim()));
    }
    if !state.price.trim().is_empty() {
        rows.push(format!("Цена: {}", state.price.trim()));
    }
    if rows.is_empty() {
        rows.push("Дата · Партия · Цена".to_string());
    }

    let dmsize = 62.0;
    let dm_rect = egui::Rect::from_min_size(
        egui::pos2(inner.right() - dmsize, inner.bottom() - dmsize),
        egui::vec2(dmsize, dmsize),
    );
    let cell = dmsize / 8.0;
    for row in 0..8 {
        for col in 0..8 {
            if (row + col) % 3 != 0 {
                let cell_rect = egui::Rect::from_min_size(
                    egui::pos2(
                        dm_rect.left() + col as f32 * cell,
                        dm_rect.top() + row as f32 * cell,
                    ),
                    egui::vec2(cell, cell),
                );
                ui.painter()
                    .rect_filled(cell_rect, egui::CornerRadius::ZERO, ink);
            }
        }
    }

    let painter = ui.painter();
    painter.text(
        egui::pos2(inner.left(), inner.top()),
        egui::Align2::LEFT_TOP,
        heading,
        egui::FontId::proportional(13.0),
        ink,
    );
    let mut y = inner.top() + 22.0;
    for row in rows {
        painter.text(
            egui::pos2(inner.left(), y),
            egui::Align2::LEFT_TOP,
            row,
            egui::FontId::proportional(11.0),
            ink,
        );
        y += 16.0;
    }
    if state.show_code
        && let Some(code) = state.codes.first()
    {
        let short: String = code.chars().take(28).collect();
        painter.text(
            egui::pos2(inner.left(), inner.bottom() - 10.0),
            egui::Align2::LEFT_BOTTOM,
            short,
            egui::FontId::monospace(9.0),
            ink,
        );
    }

    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(format!("Кодов в файле: {}", state.codes.len()))
            .small()
            .color(palette.muted),
    );
}

fn nav_item(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    icon: &str,
    label: &str,
    active: bool,
) -> (bool, egui::Rect) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 36.0), egui::Sense::hover());
    let hovered = ui.rect_contains_pointer(rect);
    if active {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(9), palette.accent_soft);
        let bar = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 2.0, rect.center().y - 9.0),
            egui::vec2(3.0, 18.0),
        );
        ui.painter()
            .rect_filled(bar, egui::CornerRadius::same(2), palette.accent);
    } else if hovered {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(9), palette.card_alt);
    }
    let color = if active {
        palette.accent
    } else {
        palette.muted
    };
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(12.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            if let Some(image) = theme::icon(icon, color, 16.0) {
                ui.add(image);
                ui.add_space(8.0);
            }
            ui.label(egui::RichText::new(label).color(palette.text));
        },
    );
    let response = ui
        .interact(rect, ui.id().with(("nav", label)), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    (response.clicked(), rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_item_switches_on_click() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 768.0));
        let palette = theme::Skin::Sapphire.palette();

        let draw = |input: egui::RawInput| {
            let mut row = egui::Rect::NOTHING;
            let mut clicked = false;
            let _ = ctx.run(input, |ctx| {
                egui::SidePanel::left("nav")
                    .exact_width(204.0)
                    .show(ctx, |ui| {
                        ui.add_space(2.0);
                        let (hit, rect) =
                            nav_item(ui, &palette, "arrow-left-right", "Конвертер", false);
                        row = rect;
                        clicked = hit;
                    });
            });
            (row, clicked)
        };

        let (row, _) = draw(egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        });
        assert!(row.width() > 0.0, "строка меню не отрисовалась");

        let centre = row.center();
        let _ = draw(egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::PointerMoved(centre),
                egui::Event::PointerButton {
                    pos: centre,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                },
            ],
            ..Default::default()
        });
        let (_, clicked) = draw(egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::PointerMoved(centre),
                egui::Event::PointerButton {
                    pos: centre,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                },
            ],
            ..Default::default()
        });
        assert!(
            clicked,
            "клик по центру пункта меню не переключает страницу"
        );
    }

    #[test]
    fn plain_button_clicks_in_same_sequence() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 768.0));
        let draw = |input: egui::RawInput| {
            let mut rect = egui::Rect::NOTHING;
            let mut clicked = false;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let response = ui.button("Кнопка");
                    rect = response.rect;
                    clicked = response.clicked();
                });
            });
            (rect, clicked)
        };
        let (rect, _) = draw(egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        });
        let centre = rect.center();
        let _ = draw(egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::PointerMoved(centre),
                egui::Event::PointerButton {
                    pos: centre,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                },
            ],
            ..Default::default()
        });
        let (_, clicked) = draw(egui::RawInput {
            screen_rect: Some(screen),
            events: vec![
                egui::Event::PointerMoved(centre),
                egui::Event::PointerButton {
                    pos: centre,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::default(),
                },
            ],
            ..Default::default()
        });
        assert!(clicked, "обычная кнопка тоже не нажимается");
    }

    #[test]
    fn label_template_round_trip() {
        let template = LabelTemplate {
            size: "30 × 20".to_string(),
            heading: "Молоко 3,2%".to_string(),
            price: "89.90".to_string(),
            production_date: "01.12.2026".to_string(),
            expiry: "10.12.2026".to_string(),
            batch: "42".to_string(),
            show_code: true,
        };
        let text = serde_json::to_string(&template).expect("json");
        let parsed: LabelTemplate = serde_json::from_str(&text).expect("разбор");
        assert_eq!(parsed.size, template.size);
        assert_eq!(parsed.heading, template.heading);
        assert_eq!(parsed.price, template.price);
        assert_eq!(parsed.production_date, template.production_date);
        assert_eq!(parsed.expiry, template.expiry);
        assert_eq!(parsed.batch, template.batch);
        assert!(parsed.show_code);
    }
}
