//! Экраны приложения: этикетки DataMatrix и PDF → CSV.

use std::path::PathBuf;

use dctools_core::{Separator, parse_csv_codes, write_codes_csv};
use dctools_labels::{LabelItem, SheetOptions, Zint, generate_sheet_pdf};
use dctools_pdf::merge::merge_pdf_files;
use dctools_pdf::recognize::{bind_pdfium, decode_pdf_codes};
use eframe::egui;

use crate::paths::{downloads_dir, pdfium_library, unique_path, zint_exe};
use crate::settings::{Settings, settings_path, shared_config_path};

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
    size: String,
    heading: String,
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
    kind: ConverterKind,
    output_dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConverterKind {
    TxtToHtml,
    HtmlToTxt,
    MarkdownToTxt,
    CsvToText,
    CsvToHtml,
    PdfToTxt,
}

impl ConverterKind {
    const ALL: [Self; 6] = [
        Self::TxtToHtml,
        Self::HtmlToTxt,
        Self::MarkdownToTxt,
        Self::CsvToText,
        Self::CsvToHtml,
        Self::PdfToTxt,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::TxtToHtml => "TXT → HTML",
            Self::HtmlToTxt => "HTML → TXT",
            Self::MarkdownToTxt => "Markdown → TXT",
            Self::CsvToText => "CSV → TXT",
            Self::CsvToHtml => "CSV → HTML",
            Self::PdfToTxt => "PDF → TXT",
        }
    }

    fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::TxtToHtml => &["txt", "csv", "md"],
            Self::HtmlToTxt => &["html", "htm"],
            Self::MarkdownToTxt => &["md", "markdown", "txt"],
            Self::CsvToText | Self::CsvToHtml => &["csv"],
            Self::PdfToTxt => &["pdf"],
        }
    }
}

impl Default for ConverterState {
    fn default() -> Self {
        Self {
            input: None,
            kind: ConverterKind::TxtToHtml,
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
}

impl DctoolsApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let saved = Settings::load_merged(&settings_path(), shared_config_path().as_deref());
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
        }
    }

    fn current_settings(&self) -> Settings {
        Settings {
            output_dir: Some(self.labels.output_dir.display().to_string()),
            label_size: Some(self.labels.size.clone()),
            dpi: Some(self.pdf.dpi),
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
                price: None,
                production_date: non_empty(&self.labels.production_date),
                expiry: non_empty(&self.labels.expiry),
                batch: non_empty(&self.labels.batch),
            })
            .collect();

        let target = unique_path(&self.labels.output_dir.join("этикетки.pdf"));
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
        let kind = self.converter.kind;

        if kind == ConverterKind::PdfToTxt {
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
            match dctools_pdf::text::extract_text(&pdfium, &input) {
                Ok(text) => self.save_converted(&input, "txt", text),
                Err(err) => self.set_status(format!("Ошибка чтения PDF: {err}"), true),
            }
            return;
        }

        let text = match std::fs::read_to_string(&input) {
            Ok(text) => text,
            Err(err) => {
                self.set_status(format!("Не удалось прочитать файл: {err}"), true);
                return;
            }
        };
        let (converted, dst_ext) = match kind {
            ConverterKind::TxtToHtml => (dctools_core::txt_to_html(&text), "html"),
            ConverterKind::HtmlToTxt => (dctools_core::html_to_text(&text), "txt"),
            ConverterKind::MarkdownToTxt => (dctools_core::markdown_to_text(&text), "txt"),
            ConverterKind::CsvToText => (dctools_core::csv_to_text(&text), "txt"),
            ConverterKind::CsvToHtml => (dctools_core::csv_to_html(&text), "html"),
            ConverterKind::PdfToTxt => unreachable!(),
        };
        self.save_converted(&input, dst_ext, converted);
    }

    fn save_converted(&mut self, input: &std::path::Path, dst_ext: &str, converted: String) {
        let stem = input
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| "конвертация".to_string());
        let target = unique_path(&self.converter.output_dir.join(format!("{stem}.{dst_ext}")));
        if let Err(err) = std::fs::write(&target, converted.as_bytes()) {
            self.set_status(format!("Ошибка записи результата: {err}"), true);
            return;
        }
        self.set_status(format!("Готово: {}", target.display()), false);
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
        egui::SidePanel::left("nav")
            .resizable(false)
            .exact_width(190.0)
            .show(ctx, |ui| {
                ui.add_space(12.0);
                ui.heading("DCTools");
                ui.add_space(10.0);
                if ui
                    .selectable_label(self.tab == Tab::Labels, "Этикетки DataMatrix")
                    .clicked()
                {
                    self.tab = Tab::Labels;
                }
                if ui
                    .selectable_label(self.tab == Tab::Single, "Этикетка")
                    .clicked()
                {
                    self.tab = Tab::Single;
                }
                if ui
                    .selectable_label(self.tab == Tab::Quick, "Быстрый DataMatrix")
                    .clicked()
                {
                    self.tab = Tab::Quick;
                }
                if ui
                    .selectable_label(self.tab == Tab::Scanner, "Сканер")
                    .clicked()
                {
                    self.tab = Tab::Scanner;
                }
                if ui
                    .selectable_label(self.tab == Tab::PdfToCsv, "PDF → CSV")
                    .clicked()
                {
                    self.tab = Tab::PdfToCsv;
                }
                if ui
                    .selectable_label(self.tab == Tab::Merge, "Объединение PDF")
                    .clicked()
                {
                    self.tab = Tab::Merge;
                }
                if ui
                    .selectable_label(self.tab == Tab::Converter, "Конвертер")
                    .clicked()
                {
                    self.tab = Tab::Converter;
                }
                if ui
                    .selectable_label(self.tab == Tab::Journal, "Журнал")
                    .clicked()
                {
                    self.tab = Tab::Journal;
                }
                ui.add_space(12.0);
                ui.separator();
                ui.label(
                    egui::RichText::new("Rust-версия · ветка rust")
                        .small()
                        .color(egui::Color32::GRAY),
                );
                ui.add_space(6.0);
                ui.label("Папка вывода:");
                ui.label(
                    egui::RichText::new(self.output_dir().display().to_string())
                        .small()
                        .color(egui::Color32::GRAY),
                );
            });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.add_space(4.0);
            let color = if self.is_error {
                egui::Color32::from_rgb(200, 60, 60)
            } else {
                egui::Color32::from_rgb(60, 140, 80)
            };
            ui.label(egui::RichText::new(&self.status).color(color));
            ui.add_space(4.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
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
        ui.heading("Этикетки DataMatrix");
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label("CSV с кодами:");
            if ui.button("Выбрать…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV", &["csv", "txt"])
                    .pick_file()
            {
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
                        ui.selectable_value(&mut self.labels.size, (*size).to_string(), *size);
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
        if ui.button("Сгенерировать PDF").clicked() {
            self.generate_labels();
        }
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
        ui.label("Конверсии: TXT → HTML, HTML → TXT, Markdown → TXT, CSV → TXT/HTML, PDF → TXT.");
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.label("Конверсия:");
            let current = self.converter.kind.label();
            egui::ComboBox::from_id_salt("conv_kind")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for kind in ConverterKind::ALL {
                        ui.selectable_value(&mut self.converter.kind, kind, kind.label());
                    }
                });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Файл:");
            if ui.button("Выбрать…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Входной файл", self.converter.kind.extensions())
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

fn install_fonts(ctx: &egui::Context) {
    let candidates = [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        r"C:\Windows\Fonts\DejaVuSans.ttf",
    ];
    for candidate in candidates {
        if let Ok(bytes) = std::fs::read(candidate) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "dctools".to_string(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                family.insert(0, "dctools".to_string());
            }
            ctx.set_fonts(fonts);
            return;
        }
    }
}
