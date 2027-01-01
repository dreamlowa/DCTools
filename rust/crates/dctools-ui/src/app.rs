//! Экраны приложения: этикетки DataMatrix и PDF → CSV.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use dctools_core::{
    DateFormat, FULL_CODE_MIN_SIDE_MM, GS, Separator, check_digit, code_identification,
    describe_ais, normalize_date, normalize_separators, parse_csv_codes, parse_date,
    split_zint_compatible, validate_code_structure, validate_date_today, write_codes_csv,
    zint_data_for_label, zint_data_problem,
};
use dctools_jasper::{
    JASPER_SIZES, JasperEngine, JasperOptions, generate_jasper_pdf, size_key, template_file,
};
use dctools_labels::{
    CodePos, LabelItem, LabelSize, PageCode, SheetError, SheetOptions, Zint, generate_codes_pdf,
    generate_sheet_pdf,
};
use dctools_pdf::recognize::{
    PdfCodesError, bind_pdfium, decode_pdf_codes, decode_pdf_codes_range_with_control,
    decode_pdf_codes_with_control, pdf_page_sizes, render_pdf_page,
};
use eframe::egui;

use chrono::Datelike;

use crate::metrics;
use crate::metrics::MODAL_FOOTER_HEIGHT;
use crate::modal_ui::{
    BannerKind, FileCard, FileChip, ModalAction, collapsible_details,
    modal_footer as modal_footer_row, progress_track, result_banner, show_modal_auto,
    warning_strip,
};
use crate::paths::{downloads_dir, pdfium_library, unique_path, zint_exe};
use crate::print_confirm::{
    PrintConfirmAction, PrintConfirmData, PrintConfirmPhase, PrintConfirmState, PrintDoneInfo,
    PrintErrorInfo, PrintMethod, PrintWarning, StatusPill, filename_for, missing_batch_warning,
    unique_pdf_path,
};
use crate::printing;
use crate::progress::{
    ButtonKind, OperationControl, ProgressModal, ProgressUnit, error_box, field_label_text,
    format_bytes, format_duration, hint_text, icon_combo, icon_combo_disabled, icon_toggle,
    labeled_field, modal_footer, mono_hint_text, note_text, section_label_text, style_button,
    style_button_enabled, style_button_with_icon, subtitle_text, total_text, value_text,
};
use crate::settings::{AppPrefs, Settings, settings_path, shared_config_path};
use crate::theme::{self, Skin};

const SIZES: &[&str] = JASPER_SIZES;
/// Индекс категории «Автоматизация» в списке настроек (в конце списка).
const SETTINGS_TAB_AUTOMATION: usize = 10;
/// Индекс категории «Печать» в списке настроек (сразу после «Общих»).
const SETTINGS_TAB_PRINT: usize = 1;
/// Размеры одиночной этикетки по макету 3.0.0: 20 × 20 по умолчанию.
const SINGLE_SIZES: &[&str] = &["20 × 20", "15 × 15", "20 × 15", "30 × 20"];
const FONT_SIZE_FIELD_WIDTH: f32 = 116.0;
/// Правая панель вкладки «Сканер» по макету 3.0.0.
const SCANNER_RIGHT_PANEL_WIDTH: f32 = metrics::RIGHT_PANEL_WIDTH;
/// Предел длины записи журнала сканера (старые вытесняются).
const SCANNER_LOG_LIMIT: usize = 500;

/// Сколько секунд показывать красный алерт даты и зелёное «Исправлено!».
const DATE_ALERT_TTL: Duration = Duration::from_secs(8);
const DATE_FIXED_TTL: Duration = Duration::from_secs(4);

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

impl Tab {
    fn title(self) -> &'static str {
        match self {
            Self::Labels => "Этикетки DataMatrix",
            Self::Single => "Этикетка",
            Self::Quick => "Быстрый DataMatrix",
            Self::Scanner => "Сканер",
            Self::PdfToCsv => "PDF → CSV",
            Self::Merge => "Объединение PDF",
            Self::Converter => "Конвертер",
            Self::Journal => "Журнал",
        }
    }
}

/// Ключи расположения DataMatrix для конфига.
fn code_pos_key(pos: CodePos) -> &'static str {
    match pos {
        CodePos::Center => "center",
        CodePos::Left => "left",
        CodePos::Right => "right",
        CodePos::Top => "top",
        CodePos::Bottom => "bottom",
    }
}

fn code_pos_from_key(key: &str) -> Option<CodePos> {
    match key.trim() {
        "center" => Some(CodePos::Center),
        "left" => Some(CodePos::Left),
        "right" => Some(CodePos::Right),
        "top" => Some(CodePos::Top),
        "bottom" => Some(CodePos::Bottom),
        _ => None,
    }
}

fn parity_from_key(key: &str) -> Option<dctools_scan::Parity> {
    match key.trim() {
        "None" => Some(dctools_scan::Parity::None),
        "Even" => Some(dctools_scan::Parity::Even),
        "Odd" => Some(dctools_scan::Parity::Odd),
        _ => None,
    }
}

fn flow_from_key(key: &str) -> Option<dctools_scan::FlowControl> {
    match key.trim() {
        "None" => Some(dctools_scan::FlowControl::None),
        "RTS/CTS" => Some(dctools_scan::FlowControl::RtsCts),
        "XON/XOFF" => Some(dctools_scan::FlowControl::XonXoff),
        _ => None,
    }
}

/// Состояние интерфейса, которое сохраняется в личный конфиг при любом
/// изменении (не только при выходе).
#[derive(Clone, PartialEq, Eq)]
struct PersistedUiState {
    scanner_port: Option<String>,
    scanner_baud: u32,
    scanner_data_bits: u8,
    scanner_parity: dctools_scan::Parity,
    scanner_stop_bits: u8,
    scanner_flow: dctools_scan::FlowControl,
    watch_folder: Option<String>,
    output_dir: String,
    single_output_dir: String,
    quick_output_dir: String,
    pdf_output_dir: String,
    merge_output_dir: String,
    converter_output_dir: String,
    label_code_pos: CodePos,
    label_date_format: DateFormat,
    label_exp_date_format: DateFormat,
    labels_size: String,
    labels_show_code: bool,
    labels_show_date: bool,
    labels_show_expiry: bool,
    labels_show_batch: bool,
    labels_bold_date: bool,
    labels_bold_expiry: bool,
    labels_bold_batch: bool,
    labels_bold_code: bool,
    label_font_pt_milli: i32,
    label_font_date_milli: i32,
    label_font_expiry_milli: i32,
    label_font_batch_milli: i32,
    single_size: String,
    single_code_pos: CodePos,
    single_show_code: bool,
    quick_show_code: bool,
}

/// Действие из верхнего меню — применяется после отрисовки панелей.
#[allow(dead_code)]
#[derive(Clone, PartialEq, Eq)]
enum MenuAction {
    OpenCsv,
    OpenOutputFolder,
    GoTo(Tab),
    SetSkin(Skin),
    ToggleAutoTheme,
    MergeCsv,
    PrintReport,
    Dashboard,
    WatchStart,
    WatchStop,
    ExportSettings,
    ImportSettings,
    OpenRecent(String),
    ClearRecent,
    Feedback,
    FeedbackSuggestion,
    CheckUpdates,
    DownloadInstaller,
    About,
    Quit,
}

struct LabelsState {
    csv: Option<PathBuf>,
    codes: Vec<String>,
    source_name: String,
    source_files: Vec<PathBuf>,
    source_folder: Option<PathBuf>,
    last_pdf: Option<PathBuf>,
    size: String,
    production_date: String,
    expiry: String,
    batch: String,
    output_dir: PathBuf,
    show_code: bool,
    font_pt: f32,
    font_date: f32,
    font_expiry: f32,
    font_batch: f32,
    bold_date: bool,
    bold_expiry: bool,
    bold_batch: bool,
    bold_code: bool,
    show_date: bool,
    show_expiry: bool,
    show_batch: bool,
    prod_format: DateFormat,
    exp_format: DateFormat,
    prod_date_error: String,
    exp_date_error: String,
    manual_code: String,
    compact_status: String,
    /// Залипающий алерт даты: держится, пока поле не начали исправлять.
    date_alert_active: bool,
    /// Пользователь менял формат даты в комбо: зелёное «Исправлено!»
    /// показывается только после смены формата + корректной даты.
    date_format_changed: bool,
    /// Алерт даты скрыт до следующей правки поля (таймаут, переход вкладки,
    /// открытие модалки или клик в шапке).
    date_alert_suppressed: bool,
    date_alert_message: Option<String>,
    date_alert_deadline: Option<std::time::Instant>,
    code_pos: CodePos,
    dm_cache: HashMap<String, egui::TextureHandle>,
    /// Временный нотис (тост) на несколько секунд: текст и дедлайн.
    notice_message: Option<String>,
    notice_deadline: Option<std::time::Instant>,
    /// Асинхронное превью JasperReports: рендер идёт в фоне, UI не
    /// блокируется на старте JVM (~2 с).
    jasper_job: Option<Receiver<JasperPreviewResult>>,
    jasper_key: Option<String>,
    jasper_pending: Option<(String, std::time::Instant)>,
    /// Движок вкладки: JasperReports по шаблону (true) или встроенная вёрстка.
    use_jasper: bool,
}

impl Default for LabelsState {
    fn default() -> Self {
        Self {
            csv: None,
            codes: Vec::new(),
            source_name: String::new(),
            source_files: Vec::new(),
            source_folder: None,
            last_pdf: None,
            size: "15 × 15".to_string(),
            production_date: String::new(),
            expiry: String::new(),
            batch: String::new(),
            output_dir: downloads_dir(),
            show_code: true,
            font_pt: 0.0,
            font_date: 0.0,
            font_expiry: 0.0,
            font_batch: 0.0,
            bold_date: false,
            bold_expiry: false,
            bold_batch: false,
            bold_code: false,
            show_date: true,
            show_expiry: true,
            show_batch: true,
            prod_format: DateFormat::MonthYear,
            exp_format: DateFormat::MonthYear,
            prod_date_error: String::new(),
            exp_date_error: String::new(),
            manual_code: String::new(),
            compact_status: String::new(),
            date_alert_active: false,
            date_format_changed: false,
            date_alert_suppressed: false,
            date_alert_message: None,
            date_alert_deadline: None,
            code_pos: CodePos::Center,
            dm_cache: HashMap::new(),
            notice_message: None,
            notice_deadline: None,
            jasper_job: None,
            jasper_key: None,
            jasper_pending: None,
            use_jasper: true,
        }
    }
}

struct JasperPreviewResult {
    key: String,
    path: Result<PathBuf, String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct LabelTemplate {
    size: String,
    production_date: String,
    expiry: String,
    batch: String,
    show_code: bool,
}

struct QuickState {
    text: String,
    heading: String,
    production_date: String,
    expiry: String,
    batch: String,
    output_dir: PathBuf,
    show_code: bool,
    last_pdf: Option<PathBuf>,
}

struct SingleState {
    code: String,
    size: String,
    code_pos: CodePos,
    heading: String,
    price: String,
    production_date: String,
    expiry: String,
    batch: String,
    output_dir: PathBuf,
    show_code: bool,
    last_pdf: Option<PathBuf>,
}

impl Default for SingleState {
    fn default() -> Self {
        Self {
            code: String::new(),
            size: "20 × 20".to_string(),
            code_pos: CodePos::Center,
            heading: String::new(),
            price: String::new(),
            production_date: String::new(),
            expiry: String::new(),
            batch: String::new(),
            output_dir: downloads_dir(),
            show_code: true,
            last_pdf: None,
        }
    }
}

impl Default for QuickState {
    fn default() -> Self {
        Self {
            text: String::new(),
            heading: String::new(),
            production_date: String::new(),
            expiry: String::new(),
            batch: String::new(),
            output_dir: downloads_dir(),
            show_code: true,
            last_pdf: None,
        }
    }
}

/// Запись журнала потока данных сканера.
#[derive(Clone)]
struct ScanLogEntry {
    time: String,
    kind: ScanLogKind,
}

#[derive(Clone)]
enum ScanLogKind {
    /// Служебное сообщение (подключение, ожидание, ошибка).
    Info(String),
    /// Принятая строка из порта как есть (ASCII/HEX с подсветкой GS/FNC1).
    Data(Vec<u8>),
}

impl ScannerState {
    fn push_log(&mut self, kind: ScanLogKind) {
        let time = chrono::Local::now().format("%H:%M:%S").to_string();
        self.log.push(ScanLogEntry { time, kind });
        if self.log.len() > SCANNER_LOG_LIMIT {
            self.log.remove(0);
        }
    }

    fn push_info(&mut self, text: impl Into<String>) {
        self.push_log(ScanLogKind::Info(text.into()));
    }

    fn frame_config(&self) -> dctools_scan::FrameConfig {
        dctools_scan::FrameConfig {
            data_bits: self.data_bits,
            parity: self.parity,
            stop_bits: self.stop_bits,
            flow: self.flow,
        }
    }

    fn frame_label(&self) -> String {
        self.frame_config().label()
    }

    fn connected(&self) -> bool {
        self.scanner.is_some()
    }
}

struct ScannerState {
    ports: Vec<String>,
    port: Option<String>,
    baud: u32,
    data_bits: u8,
    parity: dctools_scan::Parity,
    stop_bits: u8,
    flow: dctools_scan::FlowControl,
    scanner: Option<dctools_scan::SerialScanner>,
    receiver: Option<std::sync::mpsc::Receiver<dctools_scan::ScanEvent>>,
    codes: Vec<String>,
    last_code: Option<String>,
    log: Vec<ScanLogEntry>,
    waiting: bool,
    connected_label: Option<String>,
    last_csv: Option<PathBuf>,
}

impl Default for ScannerState {
    fn default() -> Self {
        let ports: Vec<String> = dctools_scan::available_ports()
            .into_iter()
            .map(|port| port.port_name)
            .collect();
        let port = ports.first().cloned();
        let time = chrono::Local::now().format("%H:%M:%S").to_string();
        Self {
            ports,
            port,
            baud: dctools_scan::DEFAULT_BAUD,
            data_bits: 8,
            parity: dctools_scan::Parity::None,
            stop_bits: 1,
            flow: dctools_scan::FlowControl::None,
            scanner: None,
            receiver: None,
            codes: Vec::new(),
            last_code: None,
            log: vec![ScanLogEntry {
                time,
                kind: ScanLogKind::Info("Ожидание подключения…".to_string()),
            }],
            waiting: false,
            connected_label: None,
            last_csv: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PdfPreset {
    Custom,
    Standard,
    Scan300,
    BadScan600,
}

impl PdfPreset {
    const ALL: [(Self, &'static str); 4] = [
        (Self::Custom, "Пользовательский"),
        (Self::Standard, "Стандарт (векторный PDF)"),
        (Self::Scan300, "Скан 300 DPI"),
        (Self::BadScan600, "Плохой скан 600 DPI"),
    ];

    fn title(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(preset, _)| *preset == self)
            .map_or("Пользовательский", |(_, title)| title)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PdfPageMode {
    All,
    First,
    Range,
}

impl PdfPageMode {
    const ALL: [(Self, &'static str); 3] = [
        (Self::All, "Все"),
        (Self::First, "Первая"),
        (Self::Range, "Диапазон"),
    ];
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PdfExtractionKind {
    Auto,
    DataMatrix,
    CodeMark,
}

impl PdfExtractionKind {
    const ALL: [(Self, &'static str); 3] = [
        (Self::Auto, "Авто"),
        (Self::DataMatrix, "Только DataMatrix"),
        (Self::CodeMark, "Только КМ"),
    ];

    fn title(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(kind, _)| *kind == self)
            .map_or("Авто", |(_, title)| title)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PdfQueueStatus {
    Pending,
    Running,
    Done,
    Error,
}

#[derive(Clone)]
struct PdfQueueItem {
    path: PathBuf,
    status: PdfQueueStatus,
    codes: usize,
    error: Option<String>,
}

#[derive(Clone)]
struct PdfRunResult {
    file: PathBuf,
    csv: PathBuf,
    dpi: u32,
    found: usize,
    unique: usize,
    written: usize,
    duplicates: usize,
    gtin_invalid: usize,
    elapsed_ms: u128,
    per_page: Vec<(usize, usize)>,
    empty_pages: Vec<usize>,
    codes: Vec<String>,
    overlap_file: Option<PathBuf>,
    overlap_count: usize,
    overlap_excluded: bool,
}

#[derive(Clone)]
struct PdfProgress {
    index: usize,
    file: String,
    page: usize,
    pages: usize,
    started: std::time::Instant,
}

enum PdfMessage {
    Started {
        index: usize,
        path: PathBuf,
    },
    Progress {
        index: usize,
        page: usize,
        pages: usize,
    },
    Done {
        index: usize,
        result: Box<PdfRunResult>,
    },
    Failed {
        index: usize,
        error: String,
        canceled: bool,
    },
    Finished {
        canceled: bool,
    },
}

#[derive(Clone)]
struct PdfJobOptions {
    dpi: u32,
    page_range: Option<(usize, usize)>,
    extraction: PdfExtractionKind,
    deduplicate: bool,
    check_gtin: bool,
}

struct PdfState {
    pdf: Option<PathBuf>,
    dpi: u32,
    output_dir: PathBuf,
    queue: Vec<PdfQueueItem>,
    preset: PdfPreset,
    page_mode: PdfPageMode,
    page_from: i32,
    page_to: i32,
    extraction: PdfExtractionKind,
    deduplicate: bool,
    check_gtin: bool,
    open_folder_after: bool,
    open_csv_after: bool,
    advanced_open: bool,
    last_result: Option<PdfRunResult>,
    last_error: Option<String>,
    job: Option<Receiver<PdfMessage>>,
    progress: Option<PdfProgress>,
    control: Option<OperationControl>,
    preview_key: Option<PathBuf>,
    preview_texture: Option<egui::TextureHandle>,
    preview_pages: Option<usize>,
    preview_bytes: u64,
    preview_error: Option<String>,
}

/// Фоновый автомониторинг папки: новые PDF → CSV.
#[derive(Default)]
struct WatchState {
    /// Папка, выбранная в настройках для следующего запуска.
    selected_folder: Option<PathBuf>,
    /// Папка, которую мониторит запущенный поток.
    folder: Option<PathBuf>,
    stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    handle: Option<std::thread::JoinHandle<()>>,
    receiver: Option<std::sync::mpsc::Receiver<String>>,
}

struct MergeState {
    files: Vec<PathBuf>,
    output_dir: PathBuf,
    size: String,
    last_pdf: Option<PathBuf>,
}

impl Default for MergeState {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            output_dir: downloads_dir(),
            size: "15 × 15".to_string(),
            last_pdf: None,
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
            queue: Vec::new(),
            preset: PdfPreset::Custom,
            page_mode: PdfPageMode::All,
            page_from: 1,
            page_to: 1,
            extraction: PdfExtractionKind::Auto,
            deduplicate: true,
            check_gtin: true,
            open_folder_after: true,
            open_csv_after: true,
            advanced_open: false,
            last_result: None,
            last_error: None,
            job: None,
            progress: None,
            control: None,
            preview_key: None,
            preview_texture: None,
            preview_pages: None,
            preview_bytes: 0,
            preview_error: None,
        }
    }
}

/// Данные отчёта о печати за день.
struct PrintReportData {
    day: String,
    total_dm: usize,
    total_auto: usize,
    total_ean: usize,
    grand: usize,
    rows: Vec<(String, String)>,
}

/// Фаза работы с обновлением.
enum UpdatePhase {
    Idle,
    Checking,
    Available(Box<crate::update::Available>),
    UpToDate,
    Downloading {
        received: u64,
        total: u64,
        install: bool,
        binary: bool,
    },
    Ready {
        path: PathBuf,
        binary: bool,
        /// `true` — это часть автоматического обновления: после скачивания
        /// нужно спросить «обновить сейчас или позже» (а не сохранить файл
        /// вручную и показать в папке).
        install: bool,
    },
    Error(String),
}

/// Параметры текущей/последней загрузки обновления: нужны для имени файла,
/// заголовка «Загрузка обновления <версия>…», блока «Что нового» и повтора.
#[derive(Clone)]
struct UpdateDownloadContext {
    url: String,
    install: bool,
    binary: bool,
    version: String,
    notes: String,
}

/// Состояние окна «Проверить обновления».
struct UpdatesState {
    open: bool,
    want_installer: bool,
    phase: UpdatePhase,
    /// Заметки версии из манифеста — показываются и когда обновлений нет
    /// («что было в этой/предыдущей версии»).
    latest_notes: String,
    receiver: Option<std::sync::mpsc::Receiver<crate::update::Message>>,
    last_download: Option<UpdateDownloadContext>,
    download_control: Option<OperationControl>,
    download_started: Option<std::time::Instant>,
    download_cancel_requested: bool,
    notes_open: bool,
    error_details_open: bool,
}

impl Default for UpdatesState {
    fn default() -> Self {
        Self {
            open: false,
            want_installer: false,
            phase: UpdatePhase::Idle,
            latest_notes: String::new(),
            receiver: None,
            last_download: None,
            download_control: None,
            download_started: None,
            download_cancel_requested: false,
            notes_open: false,
            error_details_open: false,
        }
    }
}

/// Действия из окна обновления.
enum UpdateAction {
    Download {
        install: bool,
        binary: bool,
    },
    Skip,
    Recheck,
    Retry,
    Cancel,
    ToggleDetails,
    OpenFolder(PathBuf),
    /// Применить скачанное обновление сейчас и перезапустить программу.
    ApplyNow,
    /// Отложить установку скачанного обновления.
    ApplyLater,
    /// Закрыть окно обновления.
    Close,
}

/// Действия из модалки просмотра файлов источника.
enum SourceFilesAction {
    AddFiles,
    AddFolder,
    Clear,
    Close,
}

/// Сообщения фоновой загрузки кодов из файлов и папок.
enum LoadMessage {
    Progress {
        done: usize,
        total: usize,
        current: String,
        bytes_done: u64,
        bytes_total: u64,
    },
    Error {
        file: String,
        reason: String,
    },
    Finished(LoadResult),
}

struct LoadResult {
    canceled: bool,
    codes: Vec<String>,
    paths: Vec<PathBuf>,
    folder_hint: Option<PathBuf>,
    skipped: usize,
    csv_count: usize,
    pdf_count: usize,
    img_count: usize,
    with_codes: usize,
    processed_files: usize,
    failed_files: usize,
    total_files: usize,
}

/// Сообщения фонового объединения PDF.
enum MergeMessage {
    Progress {
        done: usize,
        total: usize,
        current: String,
        bytes_done: u64,
        bytes_total: u64,
    },
    Error {
        file: String,
        reason: String,
    },
    Finished(MergeOutcome),
}

struct MergeOutcome {
    canceled: bool,
    pages: usize,
    path: Option<PathBuf>,
    processed_files: usize,
    failed_files: usize,
    total_files: usize,
}

#[derive(Clone)]
struct DecodedCode {
    file: String,
    page: usize,
    code: String,
}

/// Тип фоновой генерации PDF.
#[derive(Clone, Copy)]
enum GenerateKind {
    Labels,
    Single,
    Quick,
}

struct GenerateSuccess {
    status: String,
}

/// Фоновая генерация PDF: результат и параметры для экрана «Готово».
struct GenerateJob {
    kind: GenerateKind,
    target: PathBuf,
    marks: usize,
    started: std::time::Instant,
    receiver: Receiver<Result<GenerateSuccess, String>>,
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
    show_about: bool,
    show_feedback: bool,
    feedback_topic: String,
    feedback_desc: String,
    feedback_contact: String,
    feedback_name: String,
    feedback_email: String,
    feedback_phone: String,
    feedback_attachments: Vec<PathBuf>,
    updates: UpdatesState,
    show_print_report: bool,
    print_report: Option<PrintReportData>,
    auto_theme: bool,
    last_auto_theme_check: std::time::Instant,
    show_scanner_diag: bool,
    scanner_diag_text: Option<String>,
    watch: WatchState,
    recent_files: Vec<String>,
    skipped_update: Option<String>,
    show_source_files: bool,
    show_recent_confirm: bool,
    show_code_journal: bool,
    code_journal: Option<CodeJournal>,
    /// Кэш предпросмотра 1:1: ключ входных данных и отрисованная страница
    /// реального PDF. По одному слоту на окно с превью.
    preview_pdf_cache: HashMap<&'static str, (String, Option<egui::TextureHandle>)>,
    /// Нативный HWND для обновления скруглённой области при смене масштаба.
    window_hwnd: Option<usize>,
    /// Последний размер окна, для которого применена скруглённая область.
    last_window_region: (i32, i32),
    /// Найденный при старте Java-мост JasperReports (Java + jar + шаблоны).
    jasper_engine: Option<JasperEngine>,
    progress: Option<ProgressModal>,
    load_job: Option<Receiver<LoadMessage>>,
    merge_job: Option<Receiver<MergeMessage>>,
    /// Фоновая генерация PDF (этикетки / одиночная / быстрая).
    generate_job: Option<GenerateJob>,
    /// Задание печати PDF, выполняемое в фоне: принтер и число страниц.
    print_job: Option<Receiver<Result<(String, usize), printing::PrintError>>>,
    /// Последний PDF, отправленный на печать (для действия «Открыть папку с PDF»).
    last_print_path: Option<PathBuf>,
    /// Подтверждение сброса настроек экрана «Печать».
    show_print_reset_confirm: bool,
    /// Окно «Подтверждение печати» перед отправкой задания на принтер.
    print_confirm: Option<PrintConfirmState>,
    /// Момент запуска задания для экрана «Готово» (только UI-состояние).
    print_confirm_started: Option<std::time::Instant>,
    /// Открыть папку после завершения текущего задания печати.
    print_open_folder_once: bool,
    /// Кэш списка принтеров для настроек (обновляется при открытии настроек).
    printers: Vec<String>,
    printers_loaded: bool,
    last_tab: Tab,
    show_settings: bool,
    settings_tab: usize,
    prefs: AppPrefs,
    sidebar_expanded: bool,
    labels_style_details: bool,
    /// Снимок сохраняемого состояния интерфейса: при изменении пишем конфиг.
    persisted_ui: Option<PersistedUiState>,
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
        let ui_scale = metrics::normalize_scale(saved.prefs.interface_scale);
        cc.egui_ctx.set_zoom_factor(metrics::scale_factor(ui_scale));
        let native_hwnd = window_hwnd(cc);
        let jasper_engine = JasperEngine::detect();
        let mut labels = LabelsState::default();
        let single = SingleState::default();
        let quick = QuickState::default();
        let converter = ConverterState::default();
        let pdf = PdfState::default();
        let merge = MergeState::default();
        labels.use_jasper = saved.prefs.labels_jasper && jasper_engine.is_some();
        let mut app = Self {
            tab: Tab::Labels,
            labels,
            single,
            quick,
            converter,
            scanner: ScannerState::default(),
            pdf,
            merge,
            journal: recent_log_lines(300),
            status: "Готово к работе".to_string(),
            is_error: false,
            skin,
            show_about: false,
            show_feedback: false,
            feedback_topic: "Ошибка".to_string(),
            feedback_desc: String::new(),
            feedback_contact: String::new(),
            feedback_name: String::new(),
            feedback_email: String::new(),
            feedback_phone: String::new(),
            feedback_attachments: Vec::new(),
            updates: UpdatesState::default(),
            show_print_report: false,
            print_report: None,
            auto_theme: saved.auto_theme,
            last_auto_theme_check: std::time::Instant::now(),
            show_scanner_diag: false,
            scanner_diag_text: None,
            watch: WatchState::default(),
            recent_files: saved.recent_files.clone(),
            skipped_update: saved.skipped_update.clone(),
            show_source_files: false,
            show_recent_confirm: false,
            show_code_journal: false,
            code_journal: None,
            preview_pdf_cache: HashMap::new(),
            window_hwnd: native_hwnd.map(|hwnd| hwnd as usize),
            last_window_region: (0, 0),
            jasper_engine,
            progress: None,
            load_job: None,
            merge_job: None,
            generate_job: None,
            print_job: None,
            last_print_path: None,
            show_print_reset_confirm: false,
            print_confirm: None,
            print_confirm_started: None,
            print_open_folder_once: false,
            printers: Vec::new(),
            printers_loaded: false,
            last_tab: Tab::Labels,
            show_settings: false,
            settings_tab: 0,
            sidebar_expanded: saved.prefs.sidebar_expanded,
            prefs: saved.prefs.clone(),
            labels_style_details: false,
            persisted_ui: None,
        };
        app.apply_saved_settings(&saved);
        // При первом запуске сразу создаём личный конфиг со всеми настройками,
        // чтобы он существовал и переживал обновления.
        let saved_path = settings_path();
        if !saved_path.exists() {
            let _ = app.current_settings().save(&saved_path);
        }
        if app.auto_theme {
            app.apply_auto_theme(&cc.egui_ctx);
        }
        if let Some(hwnd) = native_hwnd {
            apply_rounded_window(hwnd, 10);
        }
        app
    }

    /// Применяет сохранённые выборы пользователя к экранам и вкладкам.
    fn apply_saved_settings(&mut self, saved: &Settings) {
        if let Some(dir) = saved.output_dir.as_deref().filter(|p| !p.trim().is_empty()) {
            let dir = PathBuf::from(dir);
            self.labels.output_dir = dir.clone();
            self.single.output_dir = dir.clone();
            self.quick.output_dir = dir.clone();
            self.converter.output_dir = dir.clone();
            self.pdf.output_dir = dir.clone();
            self.merge.output_dir = dir;
        }
        for (saved_dir, target) in [
            (&saved.single_output_dir, &mut self.single.output_dir),
            (&saved.quick_output_dir, &mut self.quick.output_dir),
            (&saved.pdf_output_dir, &mut self.pdf.output_dir),
            (&saved.merge_output_dir, &mut self.merge.output_dir),
            (&saved.converter_output_dir, &mut self.converter.output_dir),
        ] {
            if let Some(dir) = saved_dir
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty())
            {
                *target = PathBuf::from(dir);
            }
        }
        if let Some(size) = saved.label_size.as_deref().filter(|s| !s.trim().is_empty()) {
            self.labels.size = size.to_string();
            self.merge.size = size.to_string();
            if saved.single_size.is_none() {
                self.single.size = size.to_string();
            }
        }
        if let Some(size) = saved
            .single_size
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            self.single.size = size.to_string();
        }
        if let Some(dpi) = saved.dpi {
            self.pdf.dpi = dpi;
        }
        self.labels.show_date = self.prefs.show_prod_date_default;
        self.labels.show_expiry = self.prefs.show_expiry_default;
        self.labels.show_batch = self.prefs.show_batch_default;
        self.labels.show_code = self.prefs.show_code_default;
        self.labels.bold_date = self.prefs.default_bold;
        self.labels.bold_expiry = self.prefs.default_bold;
        self.labels.bold_batch = self.prefs.default_bold;
        self.labels.bold_code = self.prefs.default_bold;
        self.labels.use_jasper = self.prefs.labels_jasper && self.jasper_engine.is_some();
        if let Some(pos) = saved.label_code_pos.as_deref().and_then(code_pos_from_key) {
            self.labels.code_pos = pos;
        }
        if let Some(fmt) = saved
            .label_date_format
            .as_deref()
            .and_then(DateFormat::from_label)
        {
            self.labels.prod_format = fmt;
            if saved.label_exp_date_format.is_none() {
                self.labels.exp_format = fmt;
            }
        }
        if let Some(fmt) = saved
            .label_exp_date_format
            .as_deref()
            .and_then(DateFormat::from_label)
        {
            self.labels.exp_format = fmt;
        }
        if let Some(v) = saved.label_bold_date {
            self.labels.bold_date = v;
        }
        if let Some(v) = saved.label_bold_expiry {
            self.labels.bold_expiry = v;
        }
        if let Some(v) = saved.label_bold_batch {
            self.labels.bold_batch = v;
        }
        if let Some(v) = saved.label_bold_code {
            self.labels.bold_code = v;
        }
        if let Some(v) = saved.label_font_pt {
            self.labels.font_pt = v;
        }
        if let Some(v) = saved.label_font_date {
            self.labels.font_date = v;
        }
        if let Some(v) = saved.label_font_expiry {
            self.labels.font_expiry = v;
        }
        if let Some(v) = saved.label_font_batch {
            self.labels.font_batch = v;
        }
        if let Some(pos) = saved.single_code_pos.as_deref().and_then(code_pos_from_key) {
            self.single.code_pos = pos;
        }
        if let Some(v) = saved.single_show_code {
            self.single.show_code = v;
        }
        if let Some(v) = saved.quick_show_code {
            self.quick.show_code = v;
        }
        if saved.scanner_baud > 0 {
            self.scanner.baud = saved.scanner_baud;
        }
        if let Some(port) = saved
            .scanner_port
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            self.scanner.port = Some(port.to_string());
        }
        if let Some(bits) = saved.scanner_data_bits.filter(|b| matches!(b, 7 | 8)) {
            self.scanner.data_bits = bits;
        }
        if let Some(parity) = saved.scanner_parity.as_deref().and_then(parity_from_key) {
            self.scanner.parity = parity;
        }
        if let Some(bits) = saved.scanner_stop_bits.filter(|b| matches!(b, 1 | 2)) {
            self.scanner.stop_bits = bits;
        }
        if let Some(flow) = saved.scanner_flow.as_deref().and_then(flow_from_key) {
            self.scanner.flow = flow;
        }
        self.watch.selected_folder = saved
            .watch_folder
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from);
        self.persisted_ui = Some(self.ui_state());
    }

    /// Текущий снимок сохраняемого состояния интерфейса.
    fn ui_state(&self) -> PersistedUiState {
        PersistedUiState {
            scanner_port: self.scanner.port.clone(),
            scanner_baud: self.scanner.baud,
            scanner_data_bits: self.scanner.data_bits,
            scanner_parity: self.scanner.parity,
            scanner_stop_bits: self.scanner.stop_bits,
            scanner_flow: self.scanner.flow,
            watch_folder: self
                .watch
                .selected_folder
                .as_ref()
                .map(|path| path.display().to_string()),
            output_dir: self.labels.output_dir.display().to_string(),
            single_output_dir: self.single.output_dir.display().to_string(),
            quick_output_dir: self.quick.output_dir.display().to_string(),
            pdf_output_dir: self.pdf.output_dir.display().to_string(),
            merge_output_dir: self.merge.output_dir.display().to_string(),
            converter_output_dir: self.converter.output_dir.display().to_string(),
            label_code_pos: self.labels.code_pos,
            label_date_format: self.labels.prod_format,
            label_exp_date_format: self.labels.exp_format,
            labels_size: self.labels.size.clone(),
            labels_show_code: self.labels.show_code,
            labels_show_date: self.labels.show_date,
            labels_show_expiry: self.labels.show_expiry,
            labels_show_batch: self.labels.show_batch,
            labels_bold_date: self.labels.bold_date,
            labels_bold_expiry: self.labels.bold_expiry,
            labels_bold_batch: self.labels.bold_batch,
            labels_bold_code: self.labels.bold_code,
            label_font_pt_milli: (self.labels.font_pt * 1000.0).round() as i32,
            label_font_date_milli: (self.labels.font_date * 1000.0).round() as i32,
            label_font_expiry_milli: (self.labels.font_expiry * 1000.0).round() as i32,
            label_font_batch_milli: (self.labels.font_batch * 1000.0).round() as i32,
            single_size: self.single.size.clone(),
            single_code_pos: self.single.code_pos,
            single_show_code: self.single.show_code,
            quick_show_code: self.quick.show_code,
        }
    }

    /// Применяет масштаб без проверки изменений и записи конфига.
    fn apply_interface_scale_now(&mut self, ctx: &egui::Context, percent: u16) {
        let percent = metrics::normalize_scale(percent);
        self.prefs.interface_scale = percent;
        ctx.set_zoom_factor(metrics::scale_factor(percent));
        let size = metrics::window_size_for_scale(percent);
        let size = egui::vec2(size[0], size[1]);
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(size));
        ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(size));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
    }

    /// Применяет выбранный пользователем масштаб ко всему интерфейсу и окну.
    fn set_interface_scale(&mut self, ctx: &egui::Context, percent: u16) {
        let percent = metrics::normalize_scale(percent);
        if self.prefs.interface_scale == percent {
            return;
        }
        self.apply_interface_scale_now(ctx, percent);
        let _ = self.current_settings().save(&settings_path());
        self.set_status(format!("Масштаб интерфейса: {percent}%"), false);
    }

    fn sync_rounded_region(&mut self, _ctx: &egui::Context) {
        let Some(hwnd) = self.window_hwnd else {
            return;
        };
        let size = window_pixel_size(hwnd as *mut std::ffi::c_void);
        if size.0 > 0 && size.1 > 0 && size != self.last_window_region {
            self.last_window_region = size;
            apply_rounded_window(hwnd as *mut std::ffi::c_void, 10);
        }
    }

    fn current_settings(&self) -> Settings {
        let mut prefs = self.prefs.clone();
        prefs.show_prod_date_default = self.labels.show_date;
        prefs.show_expiry_default = self.labels.show_expiry;
        prefs.show_batch_default = self.labels.show_batch;
        prefs.show_code_default = self.labels.show_code;
        prefs.sidebar_expanded = self.sidebar_expanded;
        Settings {
            output_dir: Some(self.labels.output_dir.display().to_string()),
            label_size: Some(self.labels.size.clone()),
            dpi: Some(self.pdf.dpi),
            skin: Some(self.skin.key().to_string()),
            auto_theme: self.auto_theme,
            recent_files: self.recent_files.clone(),
            skipped_update: self.skipped_update.clone(),
            prefs,
            scanner_baud: self.scanner.baud,
            scanner_port: self.scanner.port.clone(),
            scanner_data_bits: Some(self.scanner.data_bits),
            scanner_parity: Some(self.scanner.parity.label().to_string()),
            scanner_stop_bits: Some(self.scanner.stop_bits),
            scanner_flow: Some(self.scanner.flow.label().to_string()),
            watch_folder: self
                .watch
                .selected_folder
                .as_ref()
                .map(|path| path.display().to_string()),
            label_code_pos: Some(code_pos_key(self.labels.code_pos).to_string()),
            label_date_format: Some(self.labels.prod_format.label().to_string()),
            label_exp_date_format: Some(self.labels.exp_format.label().to_string()),
            label_bold_date: Some(self.labels.bold_date),
            label_bold_expiry: Some(self.labels.bold_expiry),
            label_bold_batch: Some(self.labels.bold_batch),
            label_bold_code: Some(self.labels.bold_code),
            label_font_pt: Some(self.labels.font_pt),
            label_font_date: Some(self.labels.font_date),
            label_font_expiry: Some(self.labels.font_expiry),
            label_font_batch: Some(self.labels.font_batch),
            single_size: Some(self.single.size.clone()),
            single_code_pos: Some(code_pos_key(self.single.code_pos).to_string()),
            single_show_code: Some(self.single.show_code),
            quick_show_code: Some(self.quick.show_code),
            single_output_dir: Some(self.single.output_dir.display().to_string()),
            quick_output_dir: Some(self.quick.output_dir.display().to_string()),
            pdf_output_dir: Some(self.pdf.output_dir.display().to_string()),
            merge_output_dir: Some(self.merge.output_dir.display().to_string()),
            converter_output_dir: Some(self.converter.output_dir.display().to_string()),
        }
    }

    /// Добавляет путь в начало списка недавних (без дублей), максимум 15.
    fn add_recent_file(&mut self, path: &std::path::Path) {
        let value = path.display().to_string();
        if value.is_empty() {
            return;
        }
        if let Some(pos) = self.recent_files.iter().position(|p| *p == value) {
            self.recent_files.remove(pos);
        }
        self.recent_files.insert(0, value);
        self.recent_files.truncate(15);
        let _ = self.current_settings().save(&settings_path());
    }

    /// Открывает недавний файл: CSV подставляется во вкладку этикеток, остальное — открывается.
    fn open_recent_file(&mut self, path: &str) {
        let path = std::path::Path::new(path);
        if !path.exists() {
            self.set_status(format!("Файл не найден: {path:?}"), true);
            self.recent_files
                .retain(|p| *p != path.display().to_string());
            let _ = self.current_settings().save(&settings_path());
            return;
        }
        let path = path.to_path_buf();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("csv") || ext.eq_ignore_ascii_case("txt"))
        {
            self.labels.csv = Some(path);
            self.tab = Tab::Labels;
            self.set_status("CSV загружен из недавних", false);
        } else if let Err(err) = std::process::Command::new("explorer.exe")
            .arg(path.display().to_string())
            .spawn()
        {
            self.set_status(format!("Не удалось открыть: {err}"), true);
        }
    }

    fn clear_recent_files(&mut self) {
        self.recent_files.clear();
        let _ = self.current_settings().save(&settings_path());
        self.set_status("Список недавних файлов очищен", false);
    }

    fn recent_clear_confirm_window(&mut self, ctx: &egui::Context, palette: &theme::Palette) {
        let mut open = self.show_recent_confirm;
        let mut clear = false;
        let mut cancel = false;
        crate::progress::show_modal(
            ctx,
            "modal_recent_clear",
            "Очистить список недавних",
            Some(&mut open),
            |ui| {
                ui.label(value_text("Очистить список недавних файлов?"));
                ui.add_space(4.0);
                ui.label(hint_text(
                    "Файлы на диске не удаляются — будет удалена только история открытий.",
                    palette,
                ));
                modal_footer(ui, palette, |ui| {
                    if style_button(ui, palette, "Очистить", ButtonKind::Primary) {
                        clear = true;
                    }
                    if style_button(ui, palette, "Отмена", ButtonKind::Ghost) {
                        cancel = true;
                    }
                });
            },
        );
        if clear || cancel {
            open = false;
        }
        if clear {
            self.clear_recent_files();
        }
        self.show_recent_confirm = open;
    }

    /// Экспорт настроек в JSON-файл (как «Экспорт настроек…» в Python-версии).
    fn export_settings(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .set_file_name("dc-tools-settings.json")
            .save_file()
        else {
            return;
        };
        match self.current_settings().save(&path) {
            Ok(()) => self.set_status(format!("Настройки сохранены: {}", path.display()), false),
            Err(err) => {
                self.set_status(format!("Не удалось экспортировать настройки: {err}"), true)
            }
        }
    }

    /// Импорт настроек из JSON-файла и применение к текущей сессии.
    fn import_settings(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("JSON", &["json"])
            .pick_file()
        else {
            return;
        };
        let settings = Settings::load(&path);
        self.prefs = settings.prefs.clone();
        self.auto_theme = settings.auto_theme;
        if let Some(skin) = settings.skin.as_deref().map(Skin::from_key) {
            self.skin = skin;
            theme::apply(ctx, skin);
        }
        if !settings.recent_files.is_empty() {
            self.recent_files = settings.recent_files.clone();
        }
        if settings.skipped_update.is_some() {
            self.skipped_update = settings.skipped_update.clone();
        }
        self.apply_saved_settings(&settings);
        let scale = metrics::normalize_scale(self.prefs.interface_scale);
        self.apply_interface_scale_now(ctx, scale);
        let _ = self.current_settings().save(&settings_path());
        self.set_status(
            format!("Настройки импортированы: {}", path.display()),
            false,
        );
    }

    fn log_event(&mut self, text: impl Into<String>) {
        let text = text.into();
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        self.journal.push(format!("[{now}] {text}"));
        if self.journal.len() > 400 {
            self.journal.remove(0);
        }
        append_event_log(&format!("[{now}] {text}"));
    }

    fn set_status(&mut self, text: impl Into<String>, is_error: bool) {
        let text = text.into();
        self.log_event(text.clone());
        self.status = text;
        self.is_error = is_error;
    }

    /// Краткая сводка для статус-бара вкладки «Этикетка»: сколько полей
    /// заполнено и готово ли к генерации (как в макете 3.0.0).
    fn single_status_summary(&self) -> String {
        let filled = [
            &self.single.code,
            &self.single.heading,
            &self.single.price,
            &self.single.production_date,
            &self.single.expiry,
            &self.single.batch,
        ]
        .iter()
        .filter(|value| !value.trim().is_empty())
        .count();
        if filled > 0 {
            format!("Заполнено полей: {filled} · готово к генерации")
        } else {
            "Готово к работе".to_string()
        }
    }

    /// Краткая сводка статус-бара вкладки «Быстрый DataMatrix»: число кодов
    /// и заполненных подписей.
    fn quick_status_summary(&self) -> String {
        let codes = parse_csv_codes(&self.quick.text).len();
        let fields = [
            &self.quick.heading,
            &self.quick.production_date,
            &self.quick.expiry,
            &self.quick.batch,
        ]
        .iter()
        .filter(|value| !value.trim().is_empty())
        .count();
        match (codes, fields) {
            (0, 0) => "Готово к работе".to_string(),
            (n, 0) => format!("Кодов: {n} · готово к генерации"),
            (0, f) => format!("Заполнено полей: {f} · готово к генерации"),
            (n, f) => format!("Кодов: {n} · заполнено полей: {f}"),
        }
    }

    fn operation_busy(&self) -> bool {
        self.progress.as_ref().is_some_and(ProgressModal::is_active)
            || matches!(self.updates.phase, UpdatePhase::Downloading { .. })
            || self.load_job.is_some()
            || self.merge_job.is_some()
            || self.generate_job.is_some()
            || self.pdf.job.is_some()
    }

    /// Завершает окно операции: пишет ошибки и итог в журнал и показывает итог.
    fn finish_progress(&mut self, summary: String, canceled: bool, is_error: bool) {
        let errors = self
            .progress
            .as_ref()
            .map(|modal| modal.errors.clone())
            .unwrap_or_default();
        for (index, error) in errors.iter().enumerate() {
            if index >= 50 {
                self.log_event(format!("… и ещё ошибок: {}", errors.len() - index));
                break;
            }
            self.log_event(format!(
                "Ошибка операции: {} — {}",
                error.file, error.reason
            ));
        }
        self.set_status(summary.clone(), is_error || canceled);
        if let Some(modal) = self.progress.as_mut() {
            modal.finish(summary, canceled);
        }
    }

    fn active_label_codes(&self) -> Vec<String> {
        if self.prefs.code_input_mode == "Вручную" {
            let code = self.labels.manual_code.trim();
            if code.is_empty() {
                Vec::new()
            } else {
                vec![code.to_string()]
            }
        } else {
            self.labels.codes.clone()
        }
    }

    fn labels_size_warning_active(&self) -> bool {
        full_code_size_warning(&self.labels.size, &self.active_label_codes())
    }

    fn generate_labels(&mut self) {
        let started = std::time::Instant::now();
        let codes = if self.prefs.code_input_mode == "Вручную" {
            let code = self.labels.manual_code.trim().to_string();
            if code.is_empty() {
                self.fail_generation("Введите код маркировки вручную".to_string());
                return;
            }
            vec![code]
        } else if self.labels.codes.is_empty() {
            let Some(csv) = self.labels.csv.clone() else {
                self.fail_generation("Загрузите CSV или PDF с кодами".to_string());
                return;
            };
            let text = match std::fs::read_to_string(&csv) {
                Ok(text) => text,
                Err(err) => {
                    self.fail_generation(format!("Не удалось прочитать файл: {err}"));
                    return;
                }
            };
            let (codes, skipped) = split_zint_compatible(parse_csv_codes(&text));
            if !skipped.is_empty() {
                let first: String = skipped[0].chars().take(24).collect();
                self.set_status(
                    format!(
                        "Пропущено {} строк(и) с не-ASCII символами, например «{first}»",
                        skipped.len()
                    ),
                    true,
                );
            }
            if codes.is_empty() {
                self.fail_generation("В файле не найдено ни одного кода".to_string());
                return;
            }
            self.labels.codes = codes.clone();
            codes
        } else {
            self.labels.codes.clone()
        };

        if !self.labels.production_date.trim().is_empty()
            && let Err(problem) =
                validate_date_today(&self.labels.production_date, self.labels.prod_format, false)
        {
            self.fail_generation(format!("Дата производства: {problem}"));
            return;
        }
        if !self.labels.expiry.trim().is_empty()
            && let Err(problem) =
                validate_date_today(&self.labels.expiry, self.labels.exp_format, true)
        {
            self.fail_generation(format!("Годен до: {problem}"));
            return;
        }
        if let Ok(value) = normalize_date(&self.labels.production_date, self.labels.prod_format) {
            self.labels.production_date = value;
        }
        if let Ok(value) = normalize_date(&self.labels.expiry, self.labels.exp_format) {
            self.labels.expiry = value;
        }
        if !self.labels.production_date.trim().is_empty()
            && !self.labels.expiry.trim().is_empty()
            && let (Some(prod), Some(exp)) = (
                parse_date(&self.labels.production_date, self.labels.prod_format),
                parse_date(&self.labels.expiry, self.labels.exp_format),
            )
            && exp < prod
        {
            self.fail_generation("Годен до раньше, чем дата производства".to_string());
            return;
        }

        let Some(zint_path) = zint_exe() else {
            self.fail_generation(
                "Не найден zint.exe — положите его рядом с программой".to_string(),
            );
            return;
        };

        let label = match dctools_labels::LabelSize::parse(&self.labels.size) {
            Ok(size) => size,
            Err(err) => {
                self.fail_generation(format!("Неверный размер этикетки: {err}"));
                return;
            }
        };
        let options = SheetOptions {
            label_w_mm: label.width_mm,
            label_h_mm: label.height_mm,
            scale: dctools_labels::dm_scale_for(label.width_mm),
            show_code: self.labels.show_code,
            font_pt: self.labels.font_pt,
            font_date: self.labels.font_date,
            font_expiry: self.labels.font_expiry,
            font_batch: self.labels.font_batch,
            bold_date: self.labels.bold_date,
            bold_expiry: self.labels.bold_expiry,
            bold_batch: self.labels.bold_batch,
            bold_code: self.labels.bold_code,
            code_pos: if is_square_size(&self.labels.size) {
                CodePos::Center
            } else {
                self.labels.code_pos
            },
            ..Default::default()
        };

        let items: Vec<LabelItem> = codes
            .iter()
            .map(|code| LabelItem {
                code: code.clone(),
                heading: None,
                price: None,
                production_date: non_empty(&self.labels.production_date),
                expiry: non_empty(&self.labels.expiry),
                batch: non_empty(&self.labels.batch),
            })
            .collect();

        let filename_template = if self.labels.use_jasper && self.jasper_engine.is_some() {
            template_file(&self.labels.size)
                .trim_end_matches(".jrxml")
                .to_string()
        } else {
            format!("label-{}", size_key(&self.labels.size))
        };
        if self.labels.use_jasper
            && let Some(engine) = self.jasper_engine.as_ref()
            && engine.template_for(&self.labels.size).is_none()
        {
            self.fail_generation(format!(
                "Нет Jasper-шаблона для размера {} ({}) — выберите другой размер или встроенную вёрстку",
                self.labels.size,
                template_file(&self.labels.size)
            ));
            return;
        }
        let marks = items.len();
        let target = unique_pdf_path(
            &self.labels.output_dir,
            &filename_template,
            marks,
            chrono::Local::now().naive_local(),
        );
        let (sender, receiver) = channel();
        let thread_target = target.clone();
        let thread_size = self.labels.size.clone();
        let jasper_engine = if self.labels.use_jasper {
            self.jasper_engine.clone()
        } else {
            None
        };
        let show_code = self.labels.show_code;
        std::thread::spawn(move || {
            let zint = Zint::new(zint_path);
            let result = if let Some(engine) = jasper_engine {
                match generate_jasper_pdf(
                    &zint,
                    &engine,
                    &items,
                    &thread_target,
                    &thread_size,
                    &JasperOptions { show_code },
                ) {
                    Ok(pages) => Ok(GenerateSuccess {
                        status: format!(
                            "Готово (JasperReports): {marks} этикеток на {pages} стр. — {}",
                            thread_target.display()
                        ),
                    }),
                    Err(err) => Err(format!("Ошибка генерации JasperReports: {err}")),
                }
            } else {
                match generate_sheet_pdf(&zint, &items, &thread_target, &options) {
                    Ok(pages) => Ok(GenerateSuccess {
                        status: format!(
                            "Готово: {marks} этикеток на {pages} стр. — {}",
                            thread_target.display()
                        ),
                    }),
                    Err(err) => Err(format!("Ошибка генерации: {err}")),
                }
            };
            let _ = sender.send(result);
        });
        self.start_generate_job(GenerateKind::Labels, target, marks, receiver, started);
    }

    /// Открывает диалог выбора любых файлов и извлекает DataMatrix-коды.
    fn add_codes_files(&mut self) {
        if self.operation_busy() {
            self.set_status("Дождитесь завершения текущей операции", true);
            return;
        }
        let paths = rfd::FileDialog::new()
            .add_filter(
                "CSV / PDF / изображения",
                &["csv", "txt", "pdf", "png", "jpg", "jpeg", "bmp", "webp"],
            )
            .pick_files();
        let Some(paths) = paths else {
            return;
        };
        self.start_load_codes(paths, None);
    }

    /// Открывает диалог выбора папки и собирает из неё (рекурсивно) все
    /// файлы с кодами: CSV/TXT, PDF и изображения. Как «Выбрать папку» в оригинале.
    fn add_codes_folder(&mut self) {
        if self.operation_busy() {
            self.set_status("Дождитесь завершения текущей операции", true);
            return;
        }
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let mut paths: Vec<PathBuf> = Vec::new();
        let mut stack: Vec<PathBuf> = vec![folder.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if let Some(ext) =
                    path.extension().map(|e| e.to_string_lossy().to_lowercase())
                {
                    if matches!(
                        ext.as_str(),
                        "csv" | "txt" | "pdf" | "png" | "jpg" | "jpeg" | "bmp" | "webp"
                    ) {
                        paths.push(path);
                    }
                }
            }
        }
        paths.sort();
        paths.dedup();
        if paths.is_empty() {
            self.set_status(
                "В папке не найдено файлов с кодами (CSV/TXT/PDF/изображения)",
                true,
            );
            return;
        }
        self.start_load_codes(paths, Some(folder));
    }

    /// Добавляет ещё файлы к уже выбранному источнику (без сброса списка).
    fn add_more_files(&mut self) {
        if self.operation_busy() {
            self.set_status("Дождитесь завершения текущей операции", true);
            return;
        }
        let paths = rfd::FileDialog::new()
            .add_filter(
                "CSV / PDF / изображения",
                &["csv", "txt", "pdf", "png", "jpg", "jpeg", "bmp", "webp"],
            )
            .pick_files();
        let Some(new_paths) = paths else {
            return;
        };
        let mut paths = self.labels.source_files.clone();
        for path in new_paths {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        if paths.is_empty() {
            return;
        }
        self.start_load_codes(paths, self.labels.source_folder.clone());
    }

    /// Добавляет ещё папку к уже выбранному источнику.
    fn add_more_folder(&mut self) {
        if self.operation_busy() {
            self.set_status("Дождитесь завершения текущей операции", true);
            return;
        }
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let mut new_paths: Vec<PathBuf> = Vec::new();
        let mut stack: Vec<PathBuf> = vec![folder.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if let Some(ext) =
                    path.extension().map(|e| e.to_string_lossy().to_lowercase())
                {
                    if matches!(
                        ext.as_str(),
                        "csv" | "txt" | "pdf" | "png" | "jpg" | "jpeg" | "bmp" | "webp"
                    ) {
                        new_paths.push(path);
                    }
                }
            }
        }
        new_paths.sort();
        let mut paths = self.labels.source_files.clone();
        for path in new_paths {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        if paths.is_empty() {
            self.set_status(
                "В папке не найдено файлов с кодами (CSV/TXT/PDF/изображения)",
                true,
            );
            return;
        }
        self.start_load_codes(paths, self.labels.source_folder.clone());
    }

    /// Полностью очищает выбранный источник.
    fn clear_source(&mut self) {
        self.labels.codes.clear();
        self.labels.source_files.clear();
        self.labels.source_folder = None;
        self.labels.source_name.clear();
        self.labels.dm_cache.clear();
        self.labels.compact_status.clear();
    }

    /// Запускает фоновую загрузку кодов из списка файлов с модальным окном
    /// прогресса, паузой и отменой.
    fn start_load_codes(&mut self, paths: Vec<PathBuf>, folder_hint: Option<PathBuf>) {
        if self.operation_busy() {
            self.set_status("Дождитесь завершения текущей операции", true);
            return;
        }
        if paths.is_empty() {
            self.set_status("Файлы не выбраны", true);
            return;
        }
        let total = paths.len();
        let bytes_total: u64 = paths
            .iter()
            .filter_map(|path| std::fs::metadata(path).ok())
            .map(|meta| meta.len())
            .sum();
        let control = OperationControl::new();
        let mut modal = ProgressModal::start(
            "Добавление файлов",
            "Добавление",
            ProgressUnit::Files,
            total as u64,
            control.clone(),
        );
        modal.files_total = total;
        modal.bytes_total = bytes_total;
        modal.current_file = paths
            .first()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        self.progress = Some(modal);
        self.set_status(
            format!("Добавление файлов: {total} шт. — чтение кодов…"),
            false,
        );
        let (sender, receiver) = channel();
        std::thread::spawn(move || load_codes_worker(paths, folder_hint, control, sender));
        self.load_job = Some(receiver);
    }

    fn apply_loaded_codes(&mut self, result: &LoadResult) {
        let total = result.codes.len();
        self.labels.codes = result.codes.clone();
        self.labels.dm_cache.clear();
        let kind = {
            let mut kinds = Vec::new();
            if result.csv_count > 0 {
                kinds.push(format!("CSV×{}", result.csv_count));
            }
            if result.pdf_count > 0 {
                kinds.push(format!("PDF×{}", result.pdf_count));
            }
            if result.img_count > 0 {
                kinds.push(format!("изобр.×{}", result.img_count));
            }
            kinds.join(", ")
        };
        let summary = if result.paths.len() == 1 {
            format!("{kind}, {total} кодов")
        } else {
            format!(
                "{} файлов ({kind}), всего {total} кодов",
                result.paths.len()
            )
        };
        if let Some(folder) = &result.folder_hint {
            self.labels.source_name = format!("{}\n(папка)", folder.display());
        } else if result.paths.len() == 1 {
            self.labels.source_name = format!("{}\n{summary}", result.paths[0].display());
        } else {
            // Если все файлы лежат в одной папке — показать её и имена файлов.
            let all_same_dir = result
                .paths
                .iter()
                .all(|path| path.parent() == result.paths[0].parent());
            if all_same_dir && let Some(dir) = result.paths[0].parent() {
                let names: Vec<String> = result
                    .paths
                    .iter()
                    .filter_map(|path| path.file_name())
                    .map(|name| name.to_string_lossy().to_string())
                    .collect();
                self.labels.source_name =
                    format!("{}\n{}\n{summary}", dir.display(), names.join(", "));
            } else {
                let listed: Vec<String> = result
                    .paths
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect();
                self.labels.source_name = format!("{}\n{summary}", listed.join("\n"));
            }
        }
        self.labels.source_files = result.paths.clone();
        self.labels.source_folder = result.folder_hint.clone();
        self.labels.csv = result.paths.first().cloned();
    }

    fn poll_load(&mut self, ctx: &egui::Context) {
        let Some(receiver) = self.load_job.take() else {
            return;
        };
        let mut keep = true;
        loop {
            match receiver.try_recv() {
                Ok(message) => self.handle_load_message(message),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    keep = false;
                    break;
                }
            }
        }
        if keep {
            self.load_job = Some(receiver);
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn handle_load_message(&mut self, message: LoadMessage) {
        match message {
            LoadMessage::Progress {
                done,
                total,
                current,
                bytes_done,
                bytes_total,
            } => {
                if let Some(modal) = self.progress.as_mut() {
                    modal.update_files(done, total, current);
                    modal.bytes_done = bytes_done;
                    modal.bytes_total = bytes_total;
                }
            }
            LoadMessage::Error { file, reason } => {
                if let Some(modal) = self.progress.as_mut() {
                    modal.add_error(file, reason);
                }
            }
            LoadMessage::Finished(result) => {
                let total = result.total_files;
                let processed = result.processed_files;
                let failed = result.failed_files;
                let codes_count = result.codes.len();
                let elapsed = self
                    .progress
                    .as_ref()
                    .map(ProgressModal::elapsed)
                    .unwrap_or_default();
                let errors_note = if failed > 0 {
                    format!(", ошибок: {failed}")
                } else {
                    String::new()
                };
                let skipped_note = if result.skipped > 0 {
                    format!(", не-ASCII строк пропущено: {}", result.skipped)
                } else {
                    String::new()
                };
                let summary = if result.canceled {
                    format!(
                        "Отменено: обработано {processed} из {total} файлов{errors_note}, время {}",
                        format_duration(elapsed)
                    )
                } else if codes_count == 0 {
                    format!(
                        "Коды не найдены: обработано {processed} из {total} файлов{errors_note}, время {}",
                        format_duration(elapsed)
                    )
                } else {
                    format!(
                        "Готово: обработано {processed} из {total} файлов (с кодами: {}), кодов {codes_count}{errors_note}{skipped_note}, время {}",
                        result.with_codes,
                        format_duration(elapsed)
                    )
                };
                if !result.canceled && codes_count > 0 {
                    self.apply_loaded_codes(&result);
                    self.labels.compact_status = format!(
                        "{processed}/{total} файлов · {codes_count} кодов · {}",
                        format_duration(elapsed)
                    );
                }
                let is_error =
                    result.canceled || codes_count == 0 || failed > 0 || result.skipped > 0;
                self.finish_progress(summary, result.canceled, is_error);
                self.load_job = None;
            }
        }
    }

    fn preview_dm(
        &mut self,
        ctx: &egui::Context,
        code: &str,
        size: &str,
    ) -> Option<egui::TextureHandle> {
        let cache_key = format!("{size}\u{1}{code}");
        if let Some(texture) = self.labels.dm_cache.get(&cache_key) {
            return Some(texture.clone());
        }
        let (width_mm, height_mm) = parse_label_size(size);
        let zint_path = zint_exe()?;
        let temp = std::env::temp_dir().join(format!(
            "dctools-preview-{}-{}.png",
            std::process::id(),
            self.labels.dm_cache.len()
        ));
        let zint = Zint::new(zint_path);
        let data = zint_data_for_label(code, width_mm, height_mm);
        zint.render_datamatrix(&data, &temp, dctools_labels::dm_scale_for(width_mm))
            .ok()?;
        let image = image::open(&temp).ok()?.to_rgba8();
        let pixels = egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        );
        let texture = ctx.load_texture("dm-preview", pixels, egui::TextureOptions::LINEAR);
        self.labels.dm_cache.insert(cache_key, texture.clone());
        Some(texture)
    }

    /// Возвращает текстуру предпросмотра 1:1: реальный PDF, собранный тем же
    /// кодом, что и печать, и отрисованный pdfium. Кэшируется по ключу
    /// входных данных — пересборка идёт только при их изменении.
    fn preview_pdf_texture(
        &mut self,
        ctx: &egui::Context,
        slot: &'static str,
        key: String,
        build: impl FnOnce(&Self) -> Option<PathBuf>,
    ) -> Option<egui::TextureHandle> {
        if let Some((cached_key, texture)) = self.preview_pdf_cache.get(slot)
            && *cached_key == key
        {
            return texture.clone();
        }
        let texture = build(self).and_then(|path| render_pdf_preview_texture(ctx, &path));
        self.preview_pdf_cache.insert(slot, (key, texture.clone()));
        texture
    }

    /// Реальный PDF одиночной этикетки (как при печати) для предпросмотра.
    fn single_preview_pdf(&self) -> Option<PathBuf> {
        let code = self.single.code.trim();
        if code.is_empty() {
            return None;
        }
        let zint = Zint::new(zint_exe()?);
        let label = dctools_labels::LabelSize::parse(&self.single.size).ok()?;
        let options = SheetOptions {
            label_w_mm: label.width_mm,
            label_h_mm: label.height_mm,
            scale: dctools_labels::dm_scale_for(label.width_mm),
            show_code: self.single.show_code,
            code_pos: self.single.code_pos,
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
        let target = preview_pdf_path("single");
        generate_sheet_pdf(&zint, &[item], &target, &options).ok()?;
        Some(target)
    }

    fn single_preview_key(&self) -> String {
        [
            self.single.size.clone(),
            self.single.heading.clone(),
            self.single.price.clone(),
            self.single.production_date.clone(),
            self.single.expiry.clone(),
            self.single.batch.clone(),
            self.single.code.clone(),
            format!("{:?}", self.single.code_pos),
            self.single.show_code.to_string(),
        ]
        .join("\u{1}")
    }

    fn labels_preview_code(&self) -> Option<String> {
        if self.prefs.code_input_mode == "Вручную" {
            let code = self.labels.manual_code.trim();
            if code.is_empty() {
                None
            } else {
                Some(code.to_string())
            }
        } else {
            self.labels.codes.first().cloned()
        }
    }

    /// Реальный PDF этикетки (как при печати) для предпросмотра — первая этикетка.
    fn labels_preview_pdf(&self) -> Option<PathBuf> {
        let code = self.labels_preview_code()?;
        let zint = Zint::new(zint_exe()?);
        let label = dctools_labels::LabelSize::parse(&self.labels.size).ok()?;
        let options = SheetOptions {
            label_w_mm: label.width_mm,
            label_h_mm: label.height_mm,
            scale: dctools_labels::dm_scale_for(label.width_mm),
            show_code: self.labels.show_code,
            font_pt: self.labels.font_pt,
            font_date: self.labels.font_date,
            font_expiry: self.labels.font_expiry,
            font_batch: self.labels.font_batch,
            bold_date: self.labels.bold_date,
            bold_expiry: self.labels.bold_expiry,
            bold_batch: self.labels.bold_batch,
            bold_code: self.labels.bold_code,
            code_pos: if is_square_size(&self.labels.size) {
                CodePos::Center
            } else {
                self.labels.code_pos
            },
            ..Default::default()
        };
        let item = LabelItem {
            code,
            heading: None,
            price: None,
            production_date: non_empty(&self.labels.production_date),
            expiry: non_empty(&self.labels.expiry),
            batch: non_empty(&self.labels.batch),
        };
        let target = preview_pdf_path("labels");
        generate_sheet_pdf(&zint, &[item], &target, &options).ok()?;
        Some(target)
    }

    fn labels_preview_key(&self) -> String {
        [
            self.labels.size.clone(),
            self.labels.production_date.clone(),
            self.labels.expiry.clone(),
            self.labels.batch.clone(),
            self.labels.manual_code.clone(),
            self.prefs.code_input_mode.clone(),
            format!("{:?}", self.labels.code_pos),
            self.labels.show_code.to_string(),
            self.labels.font_pt.to_string(),
            self.labels.font_date.to_string(),
            self.labels.font_expiry.to_string(),
            self.labels.font_batch.to_string(),
            self.labels.bold_date.to_string(),
            self.labels.bold_expiry.to_string(),
            self.labels.bold_batch.to_string(),
            self.labels.bold_code.to_string(),
            self.labels.use_jasper.to_string(),
            self.labels_preview_code().unwrap_or_default(),
        ]
        .join("\u{1}")
    }

    /// Готовит текстуру превью этикетки для вкладки «Этикетки DataMatrix»:
    /// при JasperReports рендер идёт в фоновом потоке (с дебаунсом), так что
    /// интерфейс не блокируется на старте JVM; пока рендера нет — возвращает
    /// `None`, и экран показывает встроенный макет.
    fn labels_preview_texture(
        &mut self,
        ctx: &egui::Context,
        size: &str,
        key: String,
    ) -> Option<egui::TextureHandle> {
        if self.labels.jasper_key.as_deref() == Some(key.as_str())
            && let Some((cached_key, texture)) = self.preview_pdf_cache.get("labels")
            && *cached_key == key
        {
            return texture.clone();
        }
        if !self.labels.use_jasper {
            let texture =
                self.preview_pdf_texture(ctx, "labels", key, |app| app.labels_preview_pdf());
            return texture;
        }
        let engine = self.jasper_engine.clone()?;
        // Новый ключ — старую работу сбрасываем и планируем новую с дебаунсом.
        // Повторные кадры с тем же ключом не должны перезапускать таймер.
        let pending_for_key = self
            .labels
            .jasper_pending
            .as_ref()
            .is_some_and(|(pending, _)| pending == &key);
        if self.labels.jasper_key.as_deref() != Some(key.as_str()) && !pending_for_key {
            self.labels.jasper_job = None;
            self.labels.jasper_key = None;
            self.labels.jasper_pending = Some((key.clone(), std::time::Instant::now()));
        }
        // Результат фоновой работы.
        if let Some(job) = &self.labels.jasper_job
            && let Ok(result) = job.try_recv()
        {
            self.labels.jasper_job = None;
            self.labels.jasper_key = Some(result.key.clone());
            match result.path {
                Ok(path) => {
                    let texture = render_pdf_preview_texture(ctx, &path);
                    let _ = std::fs::remove_file(&path);
                    self.preview_pdf_cache
                        .insert("labels", (result.key, texture.clone()));
                    return texture;
                }
                Err(_) => {
                    self.preview_pdf_cache.insert("labels", (result.key, None));
                    return None;
                }
            }
        }
        // Планируем фоновый рендер после короткой паузы: пока пользователь
        // печатает/переключает размер, лишние запуски JVM не стартуют.
        if let Some((pending_key, since)) = self.labels.jasper_pending.clone()
            && pending_key == key
            && since.elapsed() >= Duration::from_millis(350)
            && self.labels.jasper_job.is_none()
        {
            self.labels.jasper_pending = None;
            let code = self.labels_preview_code()?;
            let zint_path = zint_exe()?;
            static JASPER_PREVIEW_SEQ: std::sync::atomic::AtomicU64 =
                std::sync::atomic::AtomicU64::new(0);
            let target = std::env::temp_dir().join(format!(
                "dctools-preview-labels-jasper-{}-{}.pdf",
                std::process::id(),
                JASPER_PREVIEW_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            let item = LabelItem {
                code,
                heading: None,
                price: None,
                production_date: non_empty(&self.labels.production_date),
                expiry: non_empty(&self.labels.expiry),
                batch: non_empty(&self.labels.batch),
            };
            let show_code = self.labels.show_code;
            let size_owned = size.to_string();
            let key_owned = key.clone();
            let (sender, receiver) = channel();
            self.labels.jasper_job = Some(receiver);
            self.labels.jasper_key = Some(key.clone());
            let zint = Zint::new(zint_path);
            let repaint_ctx = ctx.clone();
            std::thread::spawn(move || {
                let path = generate_jasper_pdf(
                    &zint,
                    &engine,
                    &[item],
                    &target,
                    &size_owned,
                    &JasperOptions { show_code },
                )
                .map(|_| target)
                .map_err(|err| err.to_string());
                let _ = sender.send(JasperPreviewResult {
                    key: key_owned,
                    path,
                });
                repaint_ctx.request_repaint();
            });
        }
        if self.labels.jasper_pending.is_some() || self.labels.jasper_job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        None
    }

    /// Реальная страница A4 (как при печати) для предпросмотра — первый код.
    fn quick_preview_pdf(&self) -> Option<PathBuf> {
        let codes = parse_csv_codes(&self.quick.text);
        let code = codes.first()?;
        let zint = Zint::new(zint_exe()?);
        let mut lines: Vec<String> = Vec::new();
        if let Some(heading) = non_empty(&self.quick.heading) {
            lines.push(heading);
        }
        if let Some(date) = non_empty(&self.quick.production_date) {
            lines.push(format!("Дата изг.: {date}"));
        }
        if let Some(expiry) = non_empty(&self.quick.expiry) {
            lines.push(format!("Годен до: {expiry}"));
        }
        if let Some(batch) = non_empty(&self.quick.batch) {
            lines.push(format!("Партия: {batch}"));
        }
        if self.quick.show_code {
            lines.push(code.replace('\u{1d}', ""));
        }
        let page = PageCode {
            code: code.clone(),
            lines,
        };
        let target = preview_pdf_path("quick");
        generate_codes_pdf(&zint, &[page], &target).ok()?;
        Some(target)
    }

    fn quick_preview_key(&self) -> String {
        format!(
            "{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}",
            self.quick.text,
            self.quick.heading,
            self.quick.production_date,
            self.quick.expiry,
            self.quick.batch,
            self.quick.show_code
        )
    }

    /// Этикетка выбранного размера, как в объединённом PDF (без текста).
    /// Образец валидного GS1-кода — раскладка от кода не зависит.
    fn merge_preview_pdf(&self) -> Option<PathBuf> {
        let label = LabelSize::parse(&self.merge.size).ok()?;
        let zint = Zint::new(zint_exe()?);
        let options = SheetOptions {
            label_w_mm: label.width_mm,
            label_h_mm: label.height_mm,
            scale: dctools_labels::dm_scale_for(label.width_mm),
            show_code: false,
            code_pos: CodePos::Center,
            ..Default::default()
        };
        let item = LabelItem {
            code: "010880334803571821ABC123/91KEY/92SIG".to_string(),
            ..Default::default()
        };
        let target = preview_pdf_path("merge");
        generate_sheet_pdf(&zint, &[item], &target, &options).ok()?;
        Some(target)
    }

    fn check_codes(&mut self) {
        let codes = if self.labels.codes.is_empty() {
            let Some(csv) = self.labels.csv.clone() else {
                self.set_status("Загрузите файл с кодами", true);
                return;
            };
            let text = match std::fs::read_to_string(&csv) {
                Ok(text) => text,
                Err(err) => {
                    self.set_status(format!("Не удалось прочитать файл: {err}"), true);
                    return;
                }
            };
            let (codes, _skipped) = split_zint_compatible(parse_csv_codes(&text));
            if codes.is_empty() {
                self.set_status("В файле не найдено ни одного кода", true);
                return;
            }
            self.labels.codes = codes.clone();
            self.labels.dm_cache.clear();
            codes
        } else {
            self.labels.codes.clone()
        };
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

    fn open_code_journal(&mut self) {
        let files = if self.labels.source_files.is_empty() {
            usize::from(self.labels.csv.is_some())
        } else {
            self.labels.source_files.len()
        };
        self.code_journal = Some(build_code_journal(&self.labels.codes, files));
        self.show_code_journal = true;
    }

    fn save_code_journal(&mut self) {
        let journal = self.code_journal.clone().unwrap_or_else(|| {
            let files = if self.labels.source_files.is_empty() {
                usize::from(self.labels.csv.is_some())
            } else {
                self.labels.source_files.len()
            };
            build_code_journal(&self.labels.codes, files)
        });
        let source = self
            .labels
            .source_name
            .lines()
            .next()
            .unwrap_or("не выбран")
            .to_string();
        let text = build_code_journal_text(&journal, &source);
        let target = unique_path(&self.labels.output_dir.join("журнал-КМ.txt"));
        match std::fs::write(&target, text) {
            Ok(()) => self.set_status(format!("Журнал с КМ сохранён: {}", target.display()), false),
            Err(err) => self.set_status(format!("Не удалось сохранить журнал: {err}"), true),
        }
    }

    fn code_journal_window(&mut self, ctx: &egui::Context, palette: &theme::Palette) {
        let Some(journal) = self.code_journal.as_ref() else {
            self.show_code_journal = false;
            return;
        };
        let mut open = self.show_code_journal;
        let mut save_clicked = false;
        let mut close_clicked = false;
        crate::progress::show_modal(
            ctx,
            "modal_code_journal",
            "Журнал с КМ",
            Some(&mut open),
            |ui| {
                let body_size = egui::vec2(ui.available_width(), ui.available_height());
                ui.allocate_ui_with_layout(
                    body_size,
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        let summary_color = if journal.duplicates > 0 {
                            palette.danger
                        } else {
                            palette.text
                        };
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(code_journal_summary_line(journal))
                                    .size(14.0)
                                    .strong()
                                    .color(summary_color),
                            )
                            .wrap(),
                        );
                        ui.label(hint_text(
                            "[FNC1] — начало GS1-кода, [GS] — разделитель групп (0x1D).",
                            palette,
                        ));
                        ui.add_space(6.0);
                        let list_height =
                            (ui.available_height() - MODAL_FOOTER_HEIGHT - 8.0).max(120.0);
                        egui::Frame::new()
                            .fill(palette.card_alt)
                            .stroke(egui::Stroke::new(1.0_f32, palette.border))
                            .corner_radius(6)
                            .inner_margin(6)
                            .show(ui, |ui| {
                                ui.set_min_height(list_height);
                                ui.set_max_height(list_height);
                                if journal.entries.is_empty() {
                                    ui.label(hint_text("Коды не загружены.", palette));
                                } else {
                                    egui::ScrollArea::vertical()
                                        .id_salt("code_journal_list")
                                        .auto_shrink([false, false])
                                        .max_height((list_height - 12.0).max(80.0))
                                        .show(ui, |ui| {
                                            for entry in &journal.entries {
                                                let repeat = entry
                                                    .duplicate_of
                                                    .map(|number| format!("  [повтор №{number}]"))
                                                    .unwrap_or_default();
                                                let duplicate = entry.duplicate_of.is_some();
                                                let mut head = egui::RichText::new(format!(
                                                    "{}. {}{repeat}",
                                                    entry.index, entry.shown
                                                ))
                                                .size(12.5)
                                                .monospace();
                                                if duplicate {
                                                    head = head.color(palette.danger).strong();
                                                }
                                                ui.add(egui::Label::new(head).wrap());
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(format!(
                                                            "   {}",
                                                            entry.description
                                                        ))
                                                        .size(12.5)
                                                        .color(palette.muted),
                                                    )
                                                    .wrap(),
                                                );
                                                ui.add_space(2.0);
                                            }
                                        });
                                }
                            });
                        modal_footer(ui, palette, |ui| {
                            if style_button(ui, palette, "Сохранить журнал", ButtonKind::Primary)
                            {
                                save_clicked = true;
                            }
                            if style_button(ui, palette, "Закрыть", ButtonKind::Secondary) {
                                close_clicked = true;
                            }
                        });
                    },
                )
                .inner
            },
        );
        if close_clicked {
            open = false;
        }
        self.show_code_journal = open;
        if save_clicked {
            self.save_code_journal();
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
        self.labels.production_date = template.production_date;
        self.labels.expiry = template.expiry;
        self.labels.batch = template.batch;
        self.labels.show_code = template.show_code;
        self.set_status(format!("Шаблон загружен: {}", path.display()), false);
    }

    fn open_output_dir(&mut self) {
        let dir = self.output_dir().clone();
        match std::process::Command::new("explorer").arg(&dir).spawn() {
            Ok(_) => self.set_status(format!("Открываю {}", dir.display()), false),
            Err(err) => self.set_status(format!("Не удалось открыть папку: {err}"), true),
        }
    }

    fn open_merged_pdf(&mut self) {
        let Some(path) = self.merge.last_pdf.clone() else {
            self.set_status("Сначала объедините PDF", true);
            return;
        };
        if !path.is_file() {
            self.merge.last_pdf = None;
            self.set_status(format!("Файл не найден: {}", path.display()), true);
            return;
        }
        match open_file_with_default_app(&path) {
            Ok(()) => self.set_status(format!("Открываю {}", path.display()), false),
            Err(err) => self.set_status(format!("Не удалось открыть PDF: {err}"), true),
        }
    }

    /// Открывает окно «Подтверждение печати» для активной вкладки.
    fn open_print_confirm(&mut self) {
        let last = match self.tab {
            Tab::Single => self.single.last_pdf.clone(),
            Tab::Quick => self.quick.last_pdf.clone(),
            _ => self.labels.last_pdf.clone(),
        };
        let Some(path) = last else {
            self.set_status("Сначала сгенерируйте PDF", true);
            return;
        };
        if !path.is_file() {
            self.set_status(format!("Файл не найден: {}", path.display()), true);
            return;
        }
        if self.print_job.is_some() {
            self.set_status("Печать уже идёт — дождитесь завершения", true);
            return;
        }
        self.printers = printing::available_printers();
        self.printers_loaded = true;
        let filename_time = path
            .metadata()
            .and_then(|meta| meta.modified())
            .map(|time| chrono::DateTime::<chrono::Local>::from(time).naive_local())
            .unwrap_or_else(|_| chrono::Local::now().naive_local());
        let data = self.build_print_confirm_data(path);
        let state = PrintConfirmState {
            data,
            copies: self.prefs.print_copies.clamp(1, 999),
            quality_dpi: 300,
            offset_x_mm: self.prefs.print_offset_x_mm,
            offset_y_mm: self.prefs.print_offset_y_mm,
            method: PrintMethod::from_pref(&self.prefs.print_mode),
            open_folder_after: false,
            thumbnail: None,
            thumbnail_loaded: false,
            phase: PrintConfirmPhase::Form,
            filename_time,
        };
        self.print_confirm = Some(state);
        self.print_confirm_started = None;
    }

    /// Сводка для окна подтверждения печати по текущей вкладке.
    fn build_print_confirm_data(&self, pdf_path: PathBuf) -> PrintConfirmData {
        let saved = self.prefs.label_printer.trim().to_string();
        let default = printing::default_printer();
        let (printer_name, printer_status, printer_status_kind) =
            match printing::preferred_printer(&saved, &self.printers, default.as_deref()) {
                Some(name) => {
                    let status = if !saved.is_empty() && name.to_lowercase() == saved.to_lowercase()
                    {
                        "Онлайн"
                    } else {
                        "Онлайн · по умолчанию"
                    };
                    (name, status.to_string(), StatusPill::Ok)
                }
                None if !saved.is_empty() => {
                    (saved.clone(), "Не найден".to_string(), StatusPill::Warn)
                }
                None => (
                    "Не выбран".to_string(),
                    "Не выбран".to_string(),
                    StatusPill::Idle,
                ),
            };

        let pdf_name = pdf_path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "файл.pdf".to_string());
        let mut warnings = Vec::new();
        let (label_count, job_name, template, size_label, size_badge) = match self.tab {
            Tab::Single => {
                let size_with_mm = format!("{} мм", self.single.size.trim());
                let (width, height) = parse_label_size(&self.single.size);
                let orientation = if width > height + 0.01 {
                    "альбомная"
                } else {
                    "книжная"
                };
                let job_name = self
                    .single
                    .last_pdf
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| pdf_name.clone());
                if self.single.batch.trim().is_empty() {
                    warnings.push(missing_batch_warning(1));
                }
                (
                    1,
                    job_name,
                    "Встроенный движок".to_string(),
                    format!("{size_with_mm} · {orientation}"),
                    size_with_mm,
                )
            }
            Tab::Quick => {
                let count = parse_csv_codes(&self.quick.text).len().max(1);
                let job_name = self
                    .quick
                    .last_pdf
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| pdf_name.clone());
                if self.quick.batch.trim().is_empty() {
                    warnings.push(missing_batch_warning(count));
                }
                (
                    count,
                    job_name,
                    "Встроенный движок".to_string(),
                    "A4 · книжная".to_string(),
                    "A4".to_string(),
                )
            }
            _ => {
                let count = self.active_label_codes().len().max(1);
                let job_name = self
                    .labels
                    .csv
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .or_else(|| {
                        self.labels
                            .source_files
                            .first()
                            .and_then(|path| path.file_name())
                    })
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| pdf_name.clone());
                let template = if self.labels.use_jasper && self.jasper_engine.is_some() {
                    format!("Jasper · {}", template_file(&self.labels.size))
                } else {
                    "Встроенный движок".to_string()
                };
                let size_with_mm = format!("{} мм", self.labels.size.trim());
                let (width, height) = parse_label_size(&self.labels.size);
                let orientation = if width > height + 0.01 {
                    "альбомная"
                } else {
                    "книжная"
                };
                if self.labels.show_batch && self.labels.batch.trim().is_empty() {
                    warnings.push(missing_batch_warning(count));
                }
                if self.labels_size_warning_active() {
                    warnings.push(PrintWarning {
                        title: "Маленький размер этикетки.".to_string(),
                        text: format!(
                            "Для размера {} полный код может не считаться сканером — рекомендуем от 20 × 20 мм.",
                            self.labels.size
                        ),
                        fill_link: false,
                    });
                }
                (
                    count,
                    job_name,
                    template,
                    format!("{size_with_mm} · {orientation}"),
                    size_with_mm,
                )
            }
        };
        let filename_template = match self.tab {
            Tab::Single => format!("label-{}", size_key(&self.single.size)),
            Tab::Quick => "a4".to_string(),
            _ => {
                if self.labels.use_jasper && self.jasper_engine.is_some() {
                    template_file(&self.labels.size)
                        .trim_end_matches(".jrxml")
                        .to_string()
                } else {
                    format!("label-{}", size_key(&self.labels.size))
                }
            }
        };
        PrintConfirmData {
            pdf_path,
            label_count,
            printer_name,
            printer_status,
            printer_status_kind,
            job_name,
            template,
            filename_template,
            size_label,
            size_badge,
            warnings,
        }
    }

    fn print_confirm_modal(&mut self, ctx: &egui::Context) {
        let action = {
            let Some(state) = self.print_confirm.as_mut() else {
                return;
            };
            if !state.thumbnail_loaded {
                state.thumbnail_loaded = true;
                if state.data.pdf_path.is_file() {
                    state.thumbnail = render_pdf_preview_texture(ctx, &state.data.pdf_path);
                }
            }
            crate::print_confirm::show(ctx, state)
        };
        match action {
            PrintConfirmAction::None => {}
            PrintConfirmAction::Cancel => {
                self.print_confirm = None;
                self.print_confirm_started = None;
                self.set_status("Печать отменена", false);
            }
            PrintConfirmAction::Close => {
                self.print_confirm = None;
                self.print_confirm_started = None;
            }
            PrintConfirmAction::FillBeforePrint => {
                self.print_confirm = None;
                self.print_confirm_started = None;
                self.show_settings = false;
                if !matches!(self.tab, Tab::Labels | Tab::Single | Tab::Quick) {
                    self.tab = Tab::Labels;
                }
                ctx.data_mut(|data| {
                    data.insert_temp(egui::Id::new("print_confirm_focus_batch"), true);
                });
                self.set_status("Заполните поле «Партия» и повторите печать", false);
            }
            PrintConfirmAction::Trial => self.confirm_print_confirm(true),
            PrintConfirmAction::PrintAll => self.confirm_print_confirm(false),
            PrintConfirmAction::OpenPdf => {
                let path = self
                    .print_confirm
                    .as_ref()
                    .map(|state| match &state.phase {
                        PrintConfirmPhase::Done(info) => info.file_path.clone(),
                        PrintConfirmPhase::DoneError(info) => info.file_path.clone(),
                        _ => state.data.pdf_path.clone(),
                    })
                    .unwrap_or_default();
                if path.is_file() {
                    match open_file_with_default_app(&path) {
                        Ok(()) => {}
                        Err(err) => self.set_status(format!("Не удалось открыть PDF: {err}"), true),
                    }
                } else {
                    self.set_status("PDF-файл не найден", true);
                }
            }
            PrintConfirmAction::ShowInFolder => {
                let path = self
                    .print_confirm
                    .as_ref()
                    .map(|state| match &state.phase {
                        PrintConfirmPhase::Done(info) => info.file_path.clone(),
                        PrintConfirmPhase::DoneError(info) => info.file_path.clone(),
                        _ => state.data.pdf_path.clone(),
                    })
                    .unwrap_or_default();
                if path.is_file() {
                    let result = std::process::Command::new("explorer")
                        .arg(format!("/select,{}", path.display()))
                        .spawn();
                    if let Err(err) = result {
                        self.set_status(format!("Не удалось открыть папку: {err}"), true);
                    }
                } else {
                    self.set_status("PDF-файл не найден", true);
                }
            }
            PrintConfirmAction::Repeat => {
                if let Some(state) = self.print_confirm.as_mut() {
                    state.phase = PrintConfirmPhase::Form;
                    state.filename_time = chrono::Local::now().naive_local();
                }
                self.print_confirm_started = None;
            }
        }
    }

    fn fail_print_confirm(&mut self, reason: String) {
        if let Some(state) = self.print_confirm.as_mut() {
            let file_path = state.data.pdf_path.clone();
            let filename = file_path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            state.phase = PrintConfirmPhase::DoneError(PrintErrorInfo {
                file_path,
                filename,
                reason,
            });
        }
        self.print_confirm_started = None;
    }

    fn generation_filename_meta(&self) -> (String, usize) {
        match self.tab {
            Tab::Single => (format!("label-{}", size_key(&self.single.size)), 1),
            Tab::Quick => (
                "a4".to_string(),
                parse_csv_codes(&self.quick.text).len().max(1),
            ),
            _ => {
                let template = if self.labels.use_jasper && self.jasper_engine.is_some() {
                    template_file(&self.labels.size)
                        .trim_end_matches(".jrxml")
                        .to_string()
                } else {
                    format!("label-{}", size_key(&self.labels.size))
                };
                (template, self.active_label_codes().len().max(1))
            }
        }
    }

    /// Показывает экран DONE после «Сгенерировать PDF».
    fn show_generation_done(&mut self, path: PathBuf, marks: usize, elapsed: Duration) {
        let filename_time = path
            .metadata()
            .and_then(|meta| meta.modified())
            .map(|time| chrono::DateTime::<chrono::Local>::from(time).naive_local())
            .unwrap_or_else(|_| chrono::Local::now().naive_local());
        let filename = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let bytes = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let mut data = self.build_print_confirm_data(path.clone());
        data.label_count = marks;
        let quality_dpi = 300;
        let state = PrintConfirmState {
            data,
            copies: self.prefs.print_copies.clamp(1, 999),
            quality_dpi,
            offset_x_mm: self.prefs.print_offset_x_mm,
            offset_y_mm: self.prefs.print_offset_y_mm,
            method: PrintMethod::from_pref(&self.prefs.print_mode),
            open_folder_after: false,
            thumbnail: None,
            thumbnail_loaded: true,
            phase: PrintConfirmPhase::Done(PrintDoneInfo {
                file_path: path,
                filename,
                marks,
                bytes,
                elapsed,
                quality_dpi,
            }),
            filename_time,
        };
        self.print_confirm = Some(state);
        self.print_confirm_started = None;
    }

    /// Показывает экран DONE_ERROR после ошибки генерации.
    fn show_generation_error(&mut self, reason: String, path: PathBuf) {
        let filename_time = chrono::Local::now().naive_local();
        let filename = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut data = self.build_print_confirm_data(path.clone());
        if data.label_count == 0 {
            data.label_count = 1;
        }
        let state = PrintConfirmState {
            data,
            copies: self.prefs.print_copies.clamp(1, 999),
            quality_dpi: 300,
            offset_x_mm: self.prefs.print_offset_x_mm,
            offset_y_mm: self.prefs.print_offset_y_mm,
            method: PrintMethod::from_pref(&self.prefs.print_mode),
            open_folder_after: false,
            thumbnail: None,
            thumbnail_loaded: true,
            phase: PrintConfirmPhase::DoneError(PrintErrorInfo {
                file_path: path,
                filename,
                reason,
            }),
            filename_time,
        };
        self.print_confirm = Some(state);
        self.print_confirm_started = None;
    }

    fn fail_generation(&mut self, reason: String) {
        self.set_status(&reason, true);
        let (template, marks) = self.generation_filename_meta();
        let path = self.output_dir().join(filename_for(
            &template,
            marks,
            chrono::Local::now().naive_local(),
        ));
        self.show_generation_error(reason, path);
    }

    fn fail_generation_at(&mut self, reason: String, path: PathBuf) {
        self.set_status(&reason, true);
        self.show_generation_error(reason, path);
    }

    /// Сразу открывает модалку со спиннером, не дожидаясь фоновой генерации.
    fn begin_generation_modal(&mut self, target: &Path, marks: usize) {
        let filename_time = chrono::Local::now().naive_local();
        let mut data = self.build_print_confirm_data(target.to_path_buf());
        data.label_count = marks.max(1);
        let state = PrintConfirmState {
            data,
            copies: self.prefs.print_copies.clamp(1, 999),
            quality_dpi: 300,
            offset_x_mm: self.prefs.print_offset_x_mm,
            offset_y_mm: self.prefs.print_offset_y_mm,
            method: PrintMethod::from_pref(&self.prefs.print_mode),
            open_folder_after: false,
            thumbnail: None,
            thumbnail_loaded: true,
            phase: PrintConfirmPhase::Generating,
            filename_time,
        };
        self.print_confirm = Some(state);
        self.print_confirm_started = None;
    }

    fn start_generate_job(
        &mut self,
        kind: GenerateKind,
        target: PathBuf,
        marks: usize,
        receiver: Receiver<Result<GenerateSuccess, String>>,
        started: std::time::Instant,
    ) {
        self.begin_generation_modal(&target, marks);
        self.generate_job = Some(GenerateJob {
            kind,
            target,
            marks,
            started,
            receiver,
        });
    }

    fn poll_generate(&mut self, ctx: &egui::Context) {
        let Some(job) = self.generate_job.take() else {
            return;
        };
        match job.receiver.try_recv() {
            Ok(Ok(success)) => {
                match job.kind {
                    GenerateKind::Labels => self.labels.last_pdf = Some(job.target.clone()),
                    GenerateKind::Single => self.single.last_pdf = Some(job.target.clone()),
                    GenerateKind::Quick => self.quick.last_pdf = Some(job.target.clone()),
                }
                self.set_status(success.status, false);
                self.show_generation_done(job.target, job.marks, job.started.elapsed());
                ctx.request_repaint();
            }
            Ok(Err(reason)) => {
                self.fail_generation_at(reason, job.target);
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                self.generate_job = Some(job);
            }
            Err(TryRecvError::Disconnected) => {
                self.fail_generation_at("Генерация PDF прервана".to_string(), job.target);
            }
        }
    }

    fn confirm_print_confirm(&mut self, trial: bool) {
        let Some(state) = self.print_confirm.as_ref() else {
            return;
        };
        let path = state.data.pdf_path.clone();
        let copies = state.copies.clamp(1, 999);
        let quality_dpi = state.quality_dpi;
        let offset_x = state.offset_x_mm;
        let offset_y = state.offset_y_mm;
        let method = state.method;
        let open_folder = state.open_folder_after;
        if self.print_job.is_some() {
            let reason = "Печать уже идёт — дождитесь завершения".to_string();
            self.set_status(&reason, true);
            self.fail_print_confirm(reason);
            return;
        }
        if let Some(state) = self.print_confirm.as_mut() {
            state.phase = PrintConfirmPhase::Generating;
        }
        let Some(printer) = self.resolve_printer_for_method(method) else {
            if self.is_error {
                let reason = self.status.clone();
                self.fail_print_confirm(reason);
            } else if let Some(state) = self.print_confirm.as_mut() {
                state.phase = PrintConfirmPhase::Form;
            }
            return;
        };
        self.prefs.print_copies = copies;
        self.prefs.print_offset_x_mm = offset_x;
        self.prefs.print_offset_y_mm = offset_y;
        self.prefs.print_mode = method.pref_value().to_string();
        let _ = self.current_settings().save(&settings_path());
        let options = printing::PrintOptions {
            copies: if trial { 1 } else { copies },
            offset_x_mm: offset_x,
            offset_y_mm: offset_y,
            quality_dpi: Some(quality_dpi),
            first_page_only: trial,
        };
        self.print_confirm_started = Some(std::time::Instant::now());
        self.start_print_job_with(printer, path, options, open_folder);
    }

    /// Принтер с учётом выбранного в модалке способа печати.
    fn resolve_printer_for_method(&mut self, method: PrintMethod) -> Option<String> {
        match method {
            PrintMethod::Silent => self.resolve_label_printer(),
            PrintMethod::SystemDialog => {
                if printing::available_printers().is_empty() {
                    self.set_status(
                        "В системе не найдено ни одного принтера — подключите принтер и повторите печать",
                        true,
                    );
                    return None;
                }
                match printing::choose_printer() {
                    Ok(Some(name)) => {
                        self.prefs.label_printer = name.clone();
                        self.printers = printing::available_printers();
                        self.printers_loaded = true;
                        let _ = self.current_settings().save(&settings_path());
                        Some(name)
                    }
                    Ok(None) => {
                        self.set_status("Печать отменена", false);
                        None
                    }
                    Err(err) => {
                        self.set_status(format!("Не удалось выбрать принтер: {err}"), true);
                        None
                    }
                }
            }
        }
    }

    /// Принтер для печати этикеток: сохранённый в настройках, иначе принтер
    /// Windows по умолчанию, и только затем — системный диалог выбора.
    /// `None` — печать отменена.
    fn resolve_label_printer(&mut self) -> Option<String> {
        let saved = self.prefs.label_printer.trim().to_string();
        let printers = printing::available_printers();
        let default = printing::default_printer();
        if let Some(printer) = printing::preferred_printer(&saved, &printers, default.as_deref()) {
            return Some(printer);
        }
        if printers.is_empty() {
            self.set_status(
                "В системе не найдено ни одного принтера — подключите принтер и повторите печать",
                true,
            );
            return None;
        }
        match printing::choose_printer() {
            Ok(Some(name)) => {
                self.prefs.label_printer = name.clone();
                self.printers = printing::available_printers();
                self.printers_loaded = true;
                let _ = self.current_settings().save(&settings_path());
                Some(name)
            }
            Ok(None) => {
                self.set_status("Печать отменена", false);
                None
            }
            Err(err) => {
                self.set_status(
                    format!(
                        "Не удалось выбрать принтер: {err}. Откройте меню «Печать» и выберите принтер"
                    ),
                    true,
                );
                None
            }
        }
    }

    fn start_print_job(&mut self, printer: String, path: PathBuf) {
        self.start_print_job_with(printer, path, printing::PrintOptions::default(), false);
    }

    fn start_print_job_with(
        &mut self,
        printer: String,
        path: PathBuf,
        options: printing::PrintOptions,
        open_folder_after: bool,
    ) {
        let doc_name = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| "Этикетки DataMatrix".to_string());
        let (sender, receiver) = channel();
        let thread_printer = printer.clone();
        let thread_path = path.clone();
        self.last_print_path = Some(path);
        self.print_open_folder_once = open_folder_after;
        std::thread::spawn(move || {
            let result =
                printing::print_pdf_with(&thread_printer, &thread_path, &doc_name, &options)
                    .map(|pages| (thread_printer, pages));
            let _ = sender.send(result);
        });
        self.print_job = Some(receiver);
        self.set_status(format!("Печать на «{printer}»…"), false);
    }

    fn open_last_print_folder(&mut self) {
        let folder = self
            .last_print_path
            .as_ref()
            .and_then(|path| path.parent().map(Path::to_path_buf));
        if let Some(folder) = folder {
            if let Err(err) = std::process::Command::new("explorer").arg(&folder).spawn() {
                self.set_status(format!("Не удалось открыть папку: {err}"), true);
            }
        } else {
            self.open_output_dir();
        }
    }

    /// Действие после успешной отправки задания на печать («После печати»).
    fn run_after_print_action(&mut self, printer: &str) {
        match self.prefs.print_after.as_str() {
            "Открыть папку с PDF" => self.open_last_print_folder(),
            "Открыть очередь печати Windows" => {
                #[cfg(windows)]
                {
                    let result = std::process::Command::new("rundll32")
                        .args(["printui.dll,PrintUIEntry", "/o", "/n", printer])
                        .spawn();
                    if let Err(err) = result {
                        self.set_status(format!("Не удалось открыть очередь печати: {err}"), true);
                    }
                }
            }
            _ => {}
        }
    }

    fn poll_print(&mut self, ctx: &egui::Context) {
        let Some(receiver) = self.print_job.take() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok((printer, pages))) => {
                if let Some(state) = self.print_confirm.as_mut()
                    && matches!(state.phase, PrintConfirmPhase::Generating)
                {
                    let file_path = state.data.pdf_path.clone();
                    let filename = file_path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let bytes = std::fs::metadata(&file_path)
                        .map(|meta| meta.len())
                        .unwrap_or(0);
                    let elapsed = self
                        .print_confirm_started
                        .take()
                        .map(|started| started.elapsed())
                        .unwrap_or_else(|| Duration::from_secs(1));
                    state.phase = PrintConfirmPhase::Done(PrintDoneInfo {
                        file_path,
                        filename,
                        marks: state.data.label_count,
                        bytes,
                        elapsed,
                        quality_dpi: state.quality_dpi,
                    });
                }
                self.set_status(
                    format!("Напечатано страниц: {pages} · принтер «{printer}»"),
                    false,
                );
                if self.print_open_folder_once {
                    self.print_open_folder_once = false;
                    self.open_last_print_folder();
                }
                self.run_after_print_action(&printer);
            }
            Ok(Err(err)) => {
                self.print_open_folder_once = false;
                let reason = err.to_string();
                if self.print_confirm.is_some() {
                    self.fail_print_confirm(reason.clone());
                }
                self.set_status(format!("Не удалось напечатать: {reason}"), true);
            }
            Err(TryRecvError::Empty) => {
                self.print_job = Some(receiver);
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Err(TryRecvError::Disconnected) => {
                self.print_open_folder_once = false;
                if self.print_confirm.is_some() {
                    self.fail_print_confirm("задание печати прервано".to_string());
                }
                self.set_status("Не удалось напечатать: задание печати прервано", true);
            }
        }
    }

    fn poll_scanner(&mut self, ctx: &egui::Context) {
        let mut received: Vec<dctools_scan::ScanEvent> = Vec::new();
        if let Some(receiver) = self.scanner.receiver.as_ref() {
            while let Ok(message) = receiver.try_recv() {
                received.push(message);
            }
        }
        for message in received {
            match message {
                dctools_scan::ScanEvent::Line(raw) => {
                    let code = scan_code_from_raw(&raw);
                    if !code.is_empty() {
                        self.scanner.codes.push(code.clone());
                        self.scanner.last_code = Some(code);
                    }
                    self.scanner.waiting = false;
                    self.scanner.push_log(ScanLogKind::Data(raw));
                    if !self.is_error {
                        self.status = "Готово к работе".to_string();
                    }
                }
                dctools_scan::ScanEvent::Error(err) => {
                    self.set_status(format!("Ошибка сканера: {err}"), true);
                    if let Some(scanner) = self.scanner.scanner.take() {
                        scanner.stop();
                    }
                    self.scanner.receiver = None;
                    self.scanner.connected_label = None;
                    self.scanner.waiting = false;
                    self.scanner.push_info(format!("Ошибка чтения: {err}"));
                }
            }
        }
        if self.scanner.receiver.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn scanner_refresh_ports(&mut self, report: bool) {
        self.scanner.ports = dctools_scan::available_ports()
            .into_iter()
            .map(|port| port.port_name)
            .collect();
        let keep = self
            .scanner
            .port
            .as_ref()
            .is_some_and(|port| self.scanner.ports.contains(port));
        if !keep {
            self.scanner.port = self.scanner.ports.first().cloned();
        }
        if report {
            let count = self.scanner.ports.len();
            self.scanner
                .push_info(format!("Список COM-портов обновлён: {count}"));
        }
    }

    fn scanner_connect(&mut self) {
        let Some(port) = self.scanner.port.clone() else {
            self.set_status("Выберите COM-порт", true);
            return;
        };
        let baud = self.scanner.baud;
        let config = self.scanner.frame_config();
        let frame = config.label();
        let (tx, rx) = std::sync::mpsc::channel();
        match dctools_scan::SerialScanner::start_with_config(&port, baud, config, tx) {
            Ok(scanner) => {
                self.scanner.scanner = Some(scanner);
                self.scanner.receiver = Some(rx);
                self.scanner.waiting = false;
                self.scanner.connected_label =
                    Some(format!("Подключено к {port} @ {baud} {frame}"));
                self.scanner
                    .push_info(format!("Подключение установлено: {port} @ {baud} {frame}"));
                self.status = "Готово к работе".to_string();
                self.is_error = false;
                self.log_event(format!("Сканер подключён: {port} @ {baud} {frame}"));
            }
            Err(err) => {
                self.set_status(format!("Не удалось открыть порт: {err}"), true);
                self.scanner
                    .push_info(format!("Не удалось открыть порт: {err}"));
            }
        }
    }

    fn scanner_disconnect(&mut self) {
        if let Some(scanner) = self.scanner.scanner.take() {
            scanner.stop();
        }
        self.scanner.receiver = None;
        self.scanner.waiting = false;
        self.scanner.connected_label = None;
        self.scanner.push_info("Порт закрыт");
        self.status = "Готово к работе".to_string();
        self.is_error = false;
        self.log_event("Сканер отключён");
    }

    fn scanner_wait_for_scan(&mut self) {
        if !self.scanner.connected() {
            self.set_status("Сначала подключите COM-порт", true);
            return;
        }
        self.scanner.waiting = true;
        self.scanner.push_info("Ожидание сканирования…");
    }

    fn scanner_send_test_request(&mut self) {
        let result = match self.scanner.scanner.as_mut() {
            Some(scanner) => scanner.write(dctools_scan::TEST_REQUEST),
            None => {
                self.set_status("Сначала подключите COM-порт", true);
                return;
            }
        };
        match result {
            Ok(()) => {
                self.scanner.push_info(format!(
                    "Отправлен тестовый запрос: {}",
                    dctools_scan::TEST_REQUEST_LABEL
                ));
                self.status = "Готово к работе".to_string();
                self.is_error = false;
            }
            Err(err) => self.set_status(format!("Не удалось отправить запрос: {err}"), true),
        }
    }

    fn scanner_clear_log(&mut self) {
        self.scanner.log.clear();
    }

    fn scanner_clear_all(&mut self) {
        self.scanner.log.clear();
        self.scanner.codes.clear();
        self.scanner.last_code = None;
        self.scanner.waiting = false;
        self.status = "Готово к работе".to_string();
        self.is_error = false;
    }

    fn scanner_save_csv(&mut self) {
        if self.scanner.log.is_empty() {
            self.set_status("Журнал пуст — сохранять нечего", true);
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("журнал_сканера.csv")
            .add_filter("CSV", &["csv"])
            .save_file()
        else {
            return;
        };
        let text = scan_log_csv(&self.scanner.log);
        match std::fs::write(&path, text.as_bytes()) {
            Ok(()) => {
                self.scanner.last_csv = Some(path.clone());
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                self.set_status(format!("CSV сохранён: {name}"), false);
            }
            Err(err) => self.set_status(format!("Ошибка записи CSV: {err}"), true),
        }
    }

    fn scanner_print_log(&mut self) {
        let text = scan_log_plain(&self.scanner.log);
        if text.trim().is_empty() {
            self.set_status("Журнал пуст — нечего печатать", true);
            return;
        }
        let path =
            std::env::temp_dir().join(format!("dctools-scan-log-{}.txt", std::process::id()));
        if let Err(err) = std::fs::write(&path, text.as_bytes()) {
            self.set_status(format!("Не удалось подготовить печать: {err}"), true);
            return;
        }
        let script = format!("Start-Process -FilePath '{}' -Verb Print", path.display());
        let mut command = std::process::Command::new("powershell");
        command.args(["-NoProfile", "-Command", &script]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        match command.spawn() {
            Ok(_) => self.set_status("Отправлено на печать: журнал сканера", false),
            Err(err) => self.set_status(format!("Не удалось напечатать: {err}"), true),
        }
    }

    fn scanner_open_folder(&mut self) {
        let dir = self
            .scanner
            .last_csv
            .as_ref()
            .and_then(|path| path.parent().map(PathBuf::from))
            .unwrap_or_else(downloads_dir);
        #[cfg(windows)]
        let result = std::process::Command::new("explorer").arg(&dir).spawn();
        #[cfg(target_os = "macos")]
        let result = std::process::Command::new("open").arg(&dir).spawn();
        #[cfg(all(unix, not(target_os = "macos")))]
        let result = std::process::Command::new("xdg-open").arg(&dir).spawn();
        match result {
            Ok(_) => self.set_status(format!("Открываю {}", dir.display()), false),
            Err(err) => self.set_status(format!("Не удалось открыть папку: {err}"), true),
        }
    }

    fn scanner_status_summary(&self) -> String {
        if self.scanner.connected() {
            let port = self.scanner.port.as_deref().unwrap_or("—");
            format!("Порт {port} открыт · ожидание сканирования")
        } else {
            "Готово к работе · порт не открыт".to_string()
        }
    }

    fn single_generate(&mut self) {
        let started = std::time::Instant::now();
        let code = self.single.code.trim().to_string();
        if code.is_empty() {
            self.fail_generation("Введите код маркировки".to_string());
            return;
        }
        let Some(zint_path) = zint_exe() else {
            self.fail_generation(
                "Не найден zint.exe — положите его рядом с программой".to_string(),
            );
            return;
        };
        let label = match dctools_labels::LabelSize::parse(&self.single.size) {
            Ok(size) => size,
            Err(err) => {
                self.fail_generation(format!("Неверный размер этикетки: {err}"));
                return;
            }
        };
        let options = SheetOptions {
            label_w_mm: label.width_mm,
            label_h_mm: label.height_mm,
            scale: dctools_labels::dm_scale_for(label.width_mm),
            show_code: self.single.show_code,
            code_pos: self.single.code_pos,
            ..Default::default()
        };
        let item = LabelItem {
            code,
            heading: non_empty(&self.single.heading),
            price: non_empty(&self.single.price),
            production_date: non_empty(&self.single.production_date),
            expiry: non_empty(&self.single.expiry),
            batch: non_empty(&self.single.batch),
        };
        let target = unique_pdf_path(
            &self.single.output_dir,
            &format!("label-{}", size_key(&self.single.size)),
            1,
            chrono::Local::now().naive_local(),
        );
        let (sender, receiver) = channel();
        let thread_target = target.clone();
        std::thread::spawn(move || {
            let zint = Zint::new(zint_path);
            let result = match generate_sheet_pdf(&zint, &[item], &thread_target, &options) {
                Ok(_) => Ok(GenerateSuccess {
                    status: format!("Готово: этикетка — {}", thread_target.display()),
                }),
                Err(err) => Err(format!("Ошибка генерации: {err}")),
            };
            let _ = sender.send(result);
        });
        self.start_generate_job(GenerateKind::Single, target, 1, receiver, started);
    }

    fn quick_generate(&mut self) {
        let started = std::time::Instant::now();
        let codes = parse_csv_codes(&self.quick.text);
        if codes.is_empty() {
            self.fail_generation("Вставьте хотя бы один код".to_string());
            return;
        }
        let Some(zint_path) = zint_exe() else {
            self.fail_generation(
                "Не найден zint.exe — положите его рядом с программой".to_string(),
            );
            return;
        };
        let mut base: Vec<String> = Vec::new();
        if let Some(heading) = non_empty(&self.quick.heading) {
            base.push(heading);
        }
        if let Some(date) = non_empty(&self.quick.production_date) {
            base.push(format!("Дата изг.: {date}"));
        }
        if let Some(expiry) = non_empty(&self.quick.expiry) {
            base.push(format!("Годен до: {expiry}"));
        }
        if let Some(batch) = non_empty(&self.quick.batch) {
            base.push(format!("Партия: {batch}"));
        }
        let pages: Vec<PageCode> = codes
            .iter()
            .map(|code| {
                let mut lines = base.clone();
                if self.quick.show_code {
                    lines.push(code.replace('\u{1d}', ""));
                }
                PageCode {
                    code: code.clone(),
                    lines,
                }
            })
            .collect();
        let marks = codes.len();
        let target = unique_pdf_path(
            &self.quick.output_dir,
            "a4",
            marks,
            chrono::Local::now().naive_local(),
        );
        let (sender, receiver) = channel();
        let thread_target = target.clone();
        std::thread::spawn(move || {
            let zint = Zint::new(zint_path);
            let result = match generate_codes_pdf(&zint, &pages, &thread_target) {
                Ok(page_count) => Ok(GenerateSuccess {
                    status: format!(
                        "Готово: {page_count} стр., по одному коду на лист — {}",
                        thread_target.display()
                    ),
                }),
                Err(err) => Err(format!("Ошибка генерации: {err}")),
            };
            let _ = sender.send(result);
        });
        self.start_generate_job(GenerateKind::Quick, target, marks, receiver, started);
    }

    fn ensure_pdf_in_queue(&mut self, path: PathBuf) {
        if !self.pdf.queue.iter().any(|item| item.path == path) {
            self.pdf.queue.push(PdfQueueItem {
                path: path.clone(),
                status: PdfQueueStatus::Pending,
                codes: 0,
                error: None,
            });
        }
        self.pdf.pdf = Some(path);
        self.pdf.last_result = None;
        self.pdf.last_error = None;
        self.pdf.preview_key = None;
    }

    fn add_pdf_paths(&mut self, paths: Vec<PathBuf>) {
        let pdfs: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| {
                path.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            })
            .collect();
        if pdfs.is_empty() {
            return;
        }
        let first = pdfs[0].clone();
        for path in pdfs {
            if !self.pdf.queue.iter().any(|item| item.path == path) {
                self.pdf.queue.push(PdfQueueItem {
                    path,
                    status: PdfQueueStatus::Pending,
                    codes: 0,
                    error: None,
                });
            }
        }
        if self.pdf.pdf.is_none() {
            self.pdf.pdf = Some(first);
        }
    }

    fn apply_pdf_preset(&mut self, preset: PdfPreset) {
        self.pdf.preset = preset;
        match preset {
            PdfPreset::Custom => {}
            PdfPreset::Standard => {
                self.pdf.dpi = 300;
                self.pdf.page_mode = PdfPageMode::All;
                self.pdf.extraction = PdfExtractionKind::Auto;
                self.pdf.deduplicate = true;
                self.pdf.check_gtin = true;
            }
            PdfPreset::Scan300 => {
                self.pdf.dpi = 300;
                self.pdf.page_mode = PdfPageMode::All;
                self.pdf.extraction = PdfExtractionKind::Auto;
                self.pdf.deduplicate = true;
                self.pdf.check_gtin = true;
            }
            PdfPreset::BadScan600 => {
                self.pdf.dpi = 600;
                self.pdf.page_mode = PdfPageMode::All;
                self.pdf.extraction = PdfExtractionKind::Auto;
                self.pdf.deduplicate = true;
                self.pdf.check_gtin = true;
            }
        }
    }

    fn start_pdf_job(&mut self, all_queue: bool) {
        if self.pdf.job.is_some() {
            self.set_status("Дождитесь завершения распознавания", true);
            return;
        }
        if all_queue && self.pdf.queue.is_empty() {
            if let Some(path) = self.pdf.pdf.clone() {
                self.ensure_pdf_in_queue(path);
            }
        }
        let jobs: Vec<(usize, PathBuf)> = if all_queue {
            self.pdf
                .queue
                .iter()
                .enumerate()
                .map(|(index, item)| (index, item.path.clone()))
                .collect()
        } else {
            let Some(path) = self.pdf.pdf.clone() else {
                self.set_status("Выберите PDF-файл", true);
                return;
            };
            self.ensure_pdf_in_queue(path);
            self.pdf
                .queue
                .iter()
                .enumerate()
                .find(|(_, item)| item.path == self.pdf.pdf.clone().unwrap_or_default())
                .map(|(index, item)| vec![(index, item.path.clone())])
                .unwrap_or_default()
        };
        if jobs.is_empty() {
            self.set_status("Выберите PDF-файл", true);
            return;
        }
        let Some(library) = pdfium_library() else {
            self.set_status(
                "Не найден pdfium.dll — положите его рядом с программой",
                true,
            );
            return;
        };
        let page_range = match self.pdf.page_mode {
            PdfPageMode::All => None,
            PdfPageMode::First => Some((1, 1)),
            PdfPageMode::Range => Some((
                self.pdf.page_from.max(1) as usize,
                self.pdf.page_to.max(self.pdf.page_from.max(1)) as usize,
            )),
        };
        let options = PdfJobOptions {
            dpi: self.pdf.dpi,
            page_range,
            extraction: self.pdf.extraction,
            deduplicate: self.pdf.deduplicate,
            check_gtin: self.pdf.check_gtin,
        };
        for (index, _) in &jobs {
            self.pdf.queue[*index].status = PdfQueueStatus::Pending;
            self.pdf.queue[*index].error = None;
        }
        let control = OperationControl::new();
        self.pdf.control = Some(control.clone());
        self.pdf.last_error = None;
        self.pdf.last_result = None;
        self.pdf.progress = None;
        let (sender, receiver) = channel();
        let output_dir = self.pdf.output_dir.clone();
        std::thread::spawn(move || {
            pdf_worker(library, jobs, output_dir, options, control, sender);
        });
        self.pdf.job = Some(receiver);
        self.status = "Распознавание…".to_string();
        self.is_error = false;
    }

    fn cancel_pdf_job(&mut self) {
        if let Some(control) = &self.pdf.control {
            control.cancel();
            self.set_status("Отмена распознавания…", false);
        }
    }

    fn poll_pdf(&mut self, ctx: &egui::Context) {
        let Some(receiver) = self.pdf.job.take() else {
            return;
        };
        let mut keep = true;
        loop {
            match receiver.try_recv() {
                Ok(message) => {
                    let finished = matches!(message, PdfMessage::Finished { .. });
                    self.handle_pdf_message(message);
                    if finished {
                        keep = false;
                        break;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    keep = false;
                    break;
                }
            }
        }
        if keep {
            self.pdf.job = Some(receiver);
            ctx.request_repaint_after(Duration::from_millis(100));
        } else {
            self.pdf.job = None;
            self.pdf.progress = None;
            self.pdf.control = None;
        }
    }

    fn handle_pdf_message(&mut self, message: PdfMessage) {
        match message {
            PdfMessage::Started { index, path } => {
                if let Some(item) = self.pdf.queue.get_mut(index) {
                    item.status = PdfQueueStatus::Running;
                }
                let file = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                self.pdf.progress = Some(PdfProgress {
                    index,
                    file,
                    page: 0,
                    pages: 0,
                    started: std::time::Instant::now(),
                });
                self.status = "Распознавание…".to_string();
                self.is_error = false;
            }
            PdfMessage::Progress { index, page, pages } => {
                if let Some(progress) = self.pdf.progress.as_mut() {
                    progress.index = index;
                    progress.page = page;
                    progress.pages = pages;
                }
                self.status = format!("Распознавание… стр. {page} из {pages}");
                self.is_error = false;
            }
            PdfMessage::Done { index, result } => {
                let result = *result;
                if let Some(item) = self.pdf.queue.get_mut(index) {
                    item.status = PdfQueueStatus::Done;
                    item.codes = result.written;
                    item.error = None;
                }
                if self.pdf.pdf.as_ref() == Some(&result.file) || self.pdf.last_result.is_none() {
                    self.pdf.last_result = Some(result.clone());
                }
                self.set_status(
                    format!(
                        "Готово: {} кодов — {}",
                        result.written,
                        result.csv.display()
                    ),
                    false,
                );
            }
            PdfMessage::Failed {
                index,
                error,
                canceled,
            } => {
                if let Some(item) = self.pdf.queue.get_mut(index) {
                    item.status = if canceled {
                        PdfQueueStatus::Pending
                    } else {
                        PdfQueueStatus::Error
                    };
                    item.error = Some(error.clone());
                }
                self.pdf.last_error = Some(error.clone());
                self.set_status(error, !canceled);
            }
            PdfMessage::Finished { canceled } => {
                self.pdf.job = None;
                self.pdf.progress = None;
                self.pdf.control = None;
                if canceled {
                    self.set_status("Распознавание отменено", false);
                    return;
                }
                if let Some(result) = self.pdf.last_result.clone() {
                    if self.pdf.open_folder_after
                        && let Some(parent) = result.csv.parent()
                    {
                        open_folder_path(parent);
                    }
                    if self.pdf.open_csv_after {
                        let _ = open_file_with_default_app(&result.csv);
                    }
                }
            }
        }
    }

    fn update_pdf_preview(&mut self, ctx: &egui::Context) {
        if self.pdf.preview_key == self.pdf.pdf {
            return;
        }
        self.pdf.preview_key = self.pdf.pdf.clone();
        self.pdf.preview_texture = None;
        self.pdf.preview_pages = None;
        self.pdf.preview_bytes = 0;
        self.pdf.preview_error = None;
        let Some(path) = self.pdf.pdf.clone() else {
            return;
        };
        self.pdf.preview_bytes = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let Some(library) = pdfium_library() else {
            self.pdf.preview_error = Some("Не найден pdfium.dll".to_string());
            return;
        };
        let Ok(pdfium) = bind_pdfium(&library) else {
            self.pdf.preview_error = Some("Ошибка pdfium".to_string());
            return;
        };
        match pdf_page_sizes(pdfium, &path) {
            Ok(sizes) => self.pdf.preview_pages = Some(sizes.len()),
            Err(err) => self.pdf.preview_error = Some(err.to_string()),
        }
        match render_pdf_page(pdfium, &path, 0, 140) {
            Ok(page) => {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [page.width as usize, page.height as usize],
                    &page.rgba,
                );
                self.pdf.preview_texture = Some(ctx.load_texture(
                    "pdf-source-preview",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
            Err(err) => self.pdf.preview_error = Some(err.to_string()),
        }
    }

    fn apply_pdf_overlap_choice(&mut self, exclude: bool) {
        let Some(mut result) = self.pdf.last_result.clone() else {
            return;
        };
        if exclude && result.overlap_file.is_some() {
            let existing = result
                .overlap_file
                .as_ref()
                .and_then(|path| std::fs::read_to_string(path).ok())
                .map(|text| parse_csv_codes(&text))
                .unwrap_or_default();
            let existing: HashSet<String> = existing.into_iter().collect();
            let filtered: Vec<String> = result
                .codes
                .iter()
                .filter(|code| !existing.contains(*code))
                .cloned()
                .collect();
            if write_codes_csv(&result.csv, &filtered, Separator::Raw).is_ok() {
                result.codes = filtered;
                result.written = result.codes.len();
                result.unique = result.codes.len();
                result.overlap_excluded = true;
                self.set_status(
                    format!("Дубликаты исключены, в CSV: {} кодов", result.written),
                    false,
                );
            }
        } else {
            result.overlap_excluded = false;
        }
        self.pdf.last_result = Some(result);
    }

    fn transfer_pdf_result_to_labels(&mut self) {
        let Some(result) = self.pdf.last_result.clone() else {
            return;
        };
        self.labels.csv = Some(result.csv.clone());
        self.labels.codes = result.codes.clone();
        self.labels.source_files = vec![result.csv.clone()];
        self.labels.source_folder = result.csv.parent().map(PathBuf::from);
        self.labels.dm_cache.clear();
        self.tab = Tab::Labels;
        self.show_settings = false;
        self.set_status(
            format!(
                "Передано кодов в Этикетки DataMatrix: {}",
                result.codes.len()
            ),
            false,
        );
    }

    fn clear_pdf_result(&mut self) {
        if self.pdf.job.is_some() {
            return;
        }
        self.pdf.pdf = None;
        self.pdf.queue.clear();
        self.pdf.last_result = None;
        self.pdf.last_error = None;
        self.pdf.progress = None;
        self.pdf.preview_key = None;
        self.pdf.preview_texture = None;
        self.pdf.preview_pages = None;
        self.pdf.preview_bytes = 0;
        self.pdf.preview_error = None;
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
                    stage_error(
                        "Подготовка pdfium",
                        "не найден pdfium.dll — без него нельзя прочитать PDF",
                        "переустановите DCTools или положите pdfium.dll рядом с DCTools-rust.exe",
                    ),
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
        match dctools_convert::convert(pair, &input, &target, pdfium) {
            Ok(()) => self.set_status(format!("Готово: {}", target.display()), false),
            Err(err) => self.set_status(format!("Ошибка конвертации: {err}"), true),
        }
    }

    fn merge_pdfs(&mut self) {
        if self.operation_busy() {
            self.set_status("Дождитесь завершения текущей операции", true);
            return;
        }
        if self.merge.files.is_empty() {
            self.set_status("Добавьте хотя бы один PDF", true);
            return;
        }
        let Some(library) = pdfium_library() else {
            self.set_status(
                stage_error(
                    "Подготовка pdfium",
                    "не найден pdfium.dll — без него нельзя распознать коды DataMatrix",
                    "переустановите DCTools или положите pdfium.dll рядом с DCTools-rust.exe",
                ),
                true,
            );
            return;
        };
        let label_size = match LabelSize::parse(&self.merge.size) {
            Ok(size) => size,
            Err(err) => {
                self.set_status(format!("Неверный размер этикетки: {err}"), true);
                return;
            }
        };
        let paths = self.merge.files.clone();
        let total = paths.len();
        let filename = merged_pdf_filename(total, chrono::Local::now().naive_local());
        let target = unique_path(&self.merge.output_dir.join(filename));
        self.merge.last_pdf = None;
        let bytes_total: u64 = paths
            .iter()
            .filter_map(|path| std::fs::metadata(path).ok())
            .map(|meta| meta.len())
            .sum();
        let control = OperationControl::new();
        let mut modal = ProgressModal::start(
            "Объединение PDF",
            "Объединение",
            ProgressUnit::Files,
            total as u64,
            control.clone(),
        );
        modal.files_total = total;
        modal.bytes_total = bytes_total;
        modal.current_file = paths
            .first()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        self.progress = Some(modal);
        self.set_status(
            format!("Объединение PDF: {} файл(ов) — подготовка…", total),
            false,
        );
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            merge_worker(library, paths, target, label_size, control, sender)
        });
        self.merge_job = Some(receiver);
    }

    fn poll_merge(&mut self, ctx: &egui::Context) {
        let Some(receiver) = self.merge_job.take() else {
            return;
        };
        let mut keep = true;
        loop {
            match receiver.try_recv() {
                Ok(message) => self.handle_merge_message(message),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    keep = false;
                    break;
                }
            }
        }
        if keep {
            self.merge_job = Some(receiver);
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn handle_merge_message(&mut self, message: MergeMessage) {
        match message {
            MergeMessage::Progress {
                done,
                total,
                current,
                bytes_done,
                bytes_total,
            } => {
                if let Some(modal) = self.progress.as_mut() {
                    modal.update_files(done, total, current);
                    modal.bytes_done = bytes_done;
                    modal.bytes_total = bytes_total;
                }
            }
            MergeMessage::Error { file, reason } => {
                if let Some(modal) = self.progress.as_mut() {
                    modal.add_error(file, reason);
                }
            }
            MergeMessage::Finished(outcome) => {
                let elapsed = self
                    .progress
                    .as_ref()
                    .map(ProgressModal::elapsed)
                    .unwrap_or_default();
                let first_error = self
                    .progress
                    .as_ref()
                    .and_then(|modal| modal.errors.last())
                    .cloned();
                let problems_note = if outcome.failed_files > 0 {
                    format!(", проблем: {}", outcome.failed_files)
                } else {
                    String::new()
                };
                let summary = if outcome.canceled {
                    format!(
                        "Отменено: обработано {} из {} файлов{problems_note}, время {}",
                        outcome.processed_files,
                        outcome.total_files,
                        format_duration(elapsed)
                    )
                } else if let Some(path) = &outcome.path {
                    format!(
                        "Готово: {} стр. из {} файлов{problems_note}, время {} — {}",
                        outcome.pages,
                        outcome.processed_files,
                        format_duration(elapsed),
                        path.display()
                    )
                } else {
                    let reason = first_error
                        .as_ref()
                        .map(|error| {
                            let brief = error
                                .reason
                                .split(". Как исправить")
                                .next()
                                .unwrap_or(&error.reason);
                            let mut chars = brief.chars();
                            let short: String = chars.by_ref().take(140).collect();
                            if chars.next().is_some() {
                                format!("{short}…")
                            } else {
                                short.to_string()
                            }
                        })
                        .unwrap_or_else(|| "причина не записана".to_string());
                    format!(
                        "Не удалось объединить: обработано {} из {} файлов{problems_note}, время {}. {reason}. Подробности и как исправить — в «Журнале»",
                        outcome.processed_files,
                        outcome.total_files,
                        format_duration(elapsed)
                    )
                };
                let is_error =
                    outcome.canceled || outcome.path.is_none() || outcome.failed_files > 0;
                if let Some(path) = &outcome.path {
                    self.merge.last_pdf = Some(path.clone());
                }
                self.finish_progress(summary, outcome.canceled, is_error);
                self.merge_job = None;
            }
        }
    }

    /// Слияние нескольких CSV/TXT в один, убирая дубликаты кодов (как в Python-версии).
    fn merge_csv_dialog(&mut self) {
        let Some(files) = rfd::FileDialog::new()
            .add_filter("CSV или TXT", &["csv", "txt"])
            .pick_files()
        else {
            return;
        };
        if files.is_empty() {
            return;
        }
        let Some(out) = rfd::FileDialog::new()
            .add_filter("CSV", &["csv"])
            .set_file_name("объединённые_коды.csv")
            .save_file()
        else {
            return;
        };

        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut lines_out: Vec<String> = Vec::new();
        let mut total = 0usize;
        let mut dup = 0usize;
        for file in &files {
            let text = match std::fs::read_to_string(file) {
                Ok(text) => text,
                Err(err) => {
                    self.set_status(
                        format!("Не удалось прочитать {}: {err}", file.display()),
                        true,
                    );
                    return;
                }
            };
            for raw in text.lines() {
                let cell = raw.trim();
                if cell.is_empty() {
                    continue;
                }
                total += 1;
                if seen.contains(cell) {
                    dup += 1;
                    continue;
                }
                seen.insert(cell.to_string());
                lines_out.push(cell.to_string());
            }
        }
        let added = lines_out.len();
        let mut content = lines_out.join("\r\n");
        if !lines_out.is_empty() {
            content.push_str("\r\n");
        }
        if let Err(err) = std::fs::write(&out, content) {
            self.set_status(format!("Не удалось сохранить: {err}"), true);
            return;
        }
        self.set_status(
            format!(
                "Слияние CSV: {} файлов, всего строк {total}, уникальных {added}, дублей удалено {dup}",
                files.len()
            ),
            false,
        );
    }

    /// Применяет тему по текущему времени суток: ночь (21:00–07:00) — тёмная,
    /// день — светлая.
    fn apply_auto_theme(&mut self, ctx: &egui::Context) {
        use chrono::Timelike;
        let hour = chrono::Local::now().hour();
        let night = !(7..21).contains(&hour);
        let target = if night {
            Skin::Sapphire
        } else {
            Skin::SapphireLight
        };
        if self.skin != target {
            self.skin = target;
            theme::apply(ctx, target);
        }
    }

    /// Считает отчёт о печати за сегодня по файловому журналу.
    fn open_print_report(&mut self) {
        let day = chrono::Local::now().format("%Y-%m-%d").to_string();
        let lines = log_lines_for_day(&day);
        if lines.is_empty() {
            self.print_report = None;
            self.show_print_report = true;
            return;
        }
        let mut total_dm = 0usize;
        let mut total_auto = 0usize;
        let mut total_ean = 0usize;
        for (_stamp, text) in &lines {
            if let Some(rest) = text.strip_prefix("Отправлено на печать: ") {
                let _ = rest;
                total_dm += 1;
            } else if text.starts_with("[Авто] Напечатано") {
                total_auto += 1;
            } else if text.contains("Готово: этикетка —") {
                total_ean += 1;
            }
        }
        let grand = total_dm + total_auto + total_ean;
        self.print_report = Some(PrintReportData {
            day: day.clone(),
            total_dm,
            total_auto,
            total_ean,
            grand,
            rows: lines,
        });
        self.show_print_report = true;
    }

    /// Строит Excel-дашборд по партии: уникальные коды и статистика GTIN.
    fn dashboard_dialog(&mut self) {
        let Some(files) = rfd::FileDialog::new()
            .add_filter("CSV или TXT", &["csv", "txt"])
            .pick_files()
        else {
            return;
        };
        if files.is_empty() {
            return;
        }
        let Some(out) = rfd::FileDialog::new()
            .add_filter("Excel", &["xlsx"])
            .set_file_name("дашборд_партии.xlsx")
            .save_file()
        else {
            return;
        };

        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut codes: Vec<String> = Vec::new();
        for file in &files {
            let text = match std::fs::read_to_string(file) {
                Ok(text) => text,
                Err(err) => {
                    self.set_status(
                        format!("Не удалось прочитать {}: {err}", file.display()),
                        true,
                    );
                    return;
                }
            };
            for raw in text.lines() {
                let code = raw.trim();
                if code.is_empty() {
                    continue;
                }
                if seen.insert(code.to_string()) {
                    codes.push(code.to_string());
                }
            }
        }

        let mut gtin_counts: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        let mut gtin_total = 0usize;
        for code in &codes {
            let Some(rest) = code.strip_prefix("01") else {
                continue;
            };
            let gtin = if rest.len() >= 14 { &rest[..14] } else { rest };
            *gtin_counts.entry(gtin.to_string()).or_insert(0) += 1;
            gtin_total += 1;
        }
        let mut gtin_ranked: Vec<(String, usize)> = gtin_counts.into_iter().collect();
        gtin_ranked.sort_by_key(|a| std::cmp::Reverse(a.1));

        let stats = vec![
            vec!["Дашборд партии".to_string(), String::new()],
            vec![String::new(), String::new()],
            vec![
                "Всего уникальных кодов".to_string(),
                codes.len().to_string(),
            ],
            vec!["Всего строк в файлах".to_string(), gtin_total.to_string()],
            vec!["Количество GTIN".to_string(), gtin_ranked.len().to_string()],
        ];

        let mut by_gtin = vec![vec![
            "GTIN (01)".to_string(),
            "Кол-во".to_string(),
            "Доля".to_string(),
        ]];
        let total = gtin_ranked.iter().map(|(_, n)| n).sum::<usize>().max(1);
        for (gtin, count) in &gtin_ranked {
            by_gtin.push(vec![
                gtin.clone(),
                count.to_string(),
                format!("{:.2}", *count as f64 / total as f64 * 100.0),
            ]);
        }

        let mut codes_rows = vec![vec!["№".to_string(), "Код маркировки".to_string()]];
        for (index, code) in codes.iter().enumerate() {
            codes_rows.push(vec![(index + 1).to_string(), code.clone()]);
        }

        let sheets = vec![
            ("Статистика".to_string(), stats),
            ("По GTIN".to_string(), by_gtin),
            ("Коды".to_string(), codes_rows),
        ];
        match dctools_convert::write_sheets(&sheets) {
            Ok(bytes) => match std::fs::write(&out, bytes) {
                Ok(()) => self.set_status(
                    format!(
                        "Excel-дашборд: уникальных кодов {} из {} файлов → {}",
                        codes.len(),
                        files.len(),
                        out.display()
                    ),
                    false,
                ),
                Err(err) => self.set_status(format!("Не удалось сохранить: {err}"), true),
            },
            Err(err) => self.set_status(format!("Не удалось собрать XLSX: {err}"), true),
        }
    }

    /// Запускает автомониторинг папки: новые PDF конвертируются в CSV.
    fn start_watch_dialog(&mut self) {
        if let Some(handle) = &self.watch.handle
            && !handle.is_finished()
        {
            self.set_status("Автомониторинг уже запущен — сначала остановите его", true);
            return;
        }
        self.watch.handle = None;
        self.watch.receiver = None;
        self.watch.stop = None;

        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        self.start_watch_folder(folder);
    }

    /// Запуск мониторинга для уже выбранной папки (та же логика start_watch_dialog).
    fn start_watch_folder(&mut self, folder: PathBuf) {
        if let Some(handle) = &self.watch.handle
            && !handle.is_finished()
        {
            self.set_status("Автомониторинг уже запущен — сначала остановите его", true);
            return;
        }
        self.watch.handle = None;
        self.watch.receiver = None;
        self.watch.stop = None;

        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (sender, receiver) = std::sync::mpsc::channel::<String>();
        let handle = spawn_folder_watcher(folder.clone(), stop.clone(), sender);
        self.watch.selected_folder = Some(folder.clone());
        self.watch.folder = Some(folder.clone());
        self.watch.stop = Some(stop);
        self.watch.handle = Some(handle);
        self.watch.receiver = Some(receiver);
        self.set_status(
            format!(
                "Автомониторинг запущен: {} (новые PDF → CSV)",
                folder.display()
            ),
            false,
        );
    }

    /// Останавливает автомониторинг папки.
    fn stop_watch(&mut self) {
        if self.watch.handle.is_none() {
            self.set_status("Автомониторинг не запущен", true);
            return;
        }
        if let Some(stop) = self.watch.stop.take() {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.watch.handle = None;
        self.watch.receiver = None;
        self.watch.folder = None;
        self.set_status("Автомониторинг остановлен", false);
    }

    /// Показывает события фонового мониторинга в журнале.
    fn poll_watch(&mut self) {
        let messages: Vec<String> = self
            .watch
            .receiver
            .as_ref()
            .map(|receiver| receiver.try_iter().collect())
            .unwrap_or_default();
        for message in messages {
            self.set_status(message, false);
        }
    }
}

/// Рекурсивно собирает PDF-файлы в папке.
fn collect_pdfs(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            {
                out.push(path);
            }
        }
    }
    out
}

/// Фоновый обход папки: новые PDF конвертируются в CSV рядом с файлом.
fn spawn_folder_watcher(
    folder: PathBuf,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    sender: std::sync::mpsc::Sender<String>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        use std::sync::atomic::Ordering;
        let Some(library) = pdfium_library() else {
            let _ = sender.send("[Авто] Не найден pdfium.dll — мониторинг остановлен".to_string());
            return;
        };
        let pdfium = match bind_pdfium(&library) {
            Ok(pdfium) => pdfium,
            Err(err) => {
                let _ = sender.send(format!("[Авто] Ошибка pdfium: {err}"));
                return;
            }
        };
        let mut seen: std::collections::HashSet<(PathBuf, std::time::SystemTime)> =
            std::collections::HashSet::new();
        while !stop.load(Ordering::Relaxed) {
            for path in collect_pdfs(&folder) {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let modified = std::fs::metadata(&path)
                    .and_then(|meta| meta.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                if !seen.insert((path.clone(), modified)) {
                    continue;
                }
                // даём файлу дописаться
                std::thread::sleep(std::time::Duration::from_millis(500));
                let out = path.with_extension("csv");
                match decode_pdf_codes(pdfium, &path, 300) {
                    Ok(pages) => {
                        let codes: Vec<String> =
                            pages.into_iter().flat_map(|page| page.codes).collect();
                        if codes.is_empty() {
                            let _ = sender
                                .send(format!("[Авто] {}: DataMatrix не найдены", path.display()));
                            continue;
                        }
                        match write_codes_csv(&out, &codes, Separator::Raw) {
                            Ok(count) => {
                                let _ = sender.send(format!(
                                    "[Авто] PDF → CSV: {count} кодов — {}",
                                    out.display()
                                ));
                            }
                            Err(err) => {
                                let _ = sender
                                    .send(format!("[Авто] Ошибка записи {}: {err}", out.display()));
                            }
                        }
                    }
                    Err(err) => {
                        let _ = sender.send(format!("[Авто] Ошибка {}: {err}", path.display()));
                    }
                }
            }
            // пауза 3 секунды, но просыпаемся при остановке
            for _ in 0..30 {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    })
}

impl eframe::App for DctoolsApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.current_settings().save(&settings_path());
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_scanner(ctx);
        self.poll_watch();
        self.poll_updates(ctx);
        self.poll_load(ctx);
        self.poll_merge(ctx);
        self.poll_generate(ctx);
        self.poll_pdf(ctx);
        self.poll_print(ctx);
        self.sync_rounded_region(ctx);
        if self.auto_theme && self.last_auto_theme_check.elapsed().as_secs() >= 15 * 60 {
            self.apply_auto_theme(ctx);
            self.last_auto_theme_check = std::time::Instant::now();
        }
        if self.auto_theme {
            ctx.request_repaint_after(std::time::Duration::from_secs(60));
        }
        let palette = self.skin.palette();

        if self.last_tab != self.tab {
            self.dismiss_date_alert();
            self.last_tab = self.tab;
        }
        if self.modal_open() {
            self.dismiss_date_alert();
        }
        let header_alert = self.header_alert(ctx, &palette);
        self.render_title_bar(ctx, &palette);

        // Нижний подвал рисуется первым и на всю ширину окна: тогда полоса
        // идёт и под сайдбаром, и под рабочей областью до самого края.
        let status_fill = if palette.dark {
            palette.panel
        } else {
            palette.card
        };
        let mut requested_scale: Option<u16> = None;
        egui::TopBottomPanel::bottom("status")
            .exact_height(metrics::STATUS_BAR_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::TRANSPARENT)
                    .inner_margin(egui::Margin::ZERO),
            )
            .show(ctx, |ui| {
                let panel_rect = ui.max_rect();
                ui.painter().rect_filled(
                    panel_rect,
                    egui::CornerRadius {
                        nw: 0,
                        ne: 0,
                        sw: 10,
                        se: 10,
                    },
                    status_fill,
                );
                let mut status_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(panel_rect.shrink2(egui::vec2(8.0, 0.0)))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                status_ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let print_settings_active =
                        self.show_settings && self.settings_tab == SETTINGS_TAB_PRINT;
                    let status_is_error = self.is_error && !print_settings_active;
                    let color = if status_is_error {
                        palette.danger
                    } else {
                        palette.success
                    };
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.0, color);
                    let print_status = format!(
                        "Готово · Настройки печати · Принтер: {}",
                        if self.prefs.label_printer.trim().is_empty() {
                            "как в Windows".to_string()
                        } else {
                            self.prefs.label_printer.trim().to_string()
                        }
                    );
                    let single_summary = self.single_status_summary();
                    let quick_summary = self.quick_status_summary();
                    let scanner_summary = self.scanner_status_summary();
                    let labels_engine = if self.labels.use_jasper && self.jasper_engine.is_some() {
                        format!("Jasper · {}", template_file(&self.labels.size))
                    } else {
                        "Встроенный движок".to_string()
                    };
                    let labels_status = if !self.labels.compact_status.is_empty() {
                        format!("{} · {labels_engine}", self.labels.compact_status)
                    } else if self.labels.use_jasper && self.jasper_engine.is_some() {
                        format!("Jasper · {}", template_file(&self.labels.size))
                    } else {
                        format!("Готово к работе · {labels_engine}")
                    };
                    let status_text = if print_settings_active {
                        print_status.as_str()
                    } else if self.tab == Tab::Labels
                        && !status_is_error
                        && !labels_status.is_empty()
                    {
                        labels_status.as_str()
                    } else if self.tab == Tab::Single
                        && !status_is_error
                        && self.status == "Готово к работе"
                    {
                        single_summary.as_str()
                    } else if self.tab == Tab::Quick
                        && !status_is_error
                        && self.status == "Готово к работе"
                    {
                        quick_summary.as_str()
                    } else if self.tab == Tab::Scanner
                        && !status_is_error
                        && self.status == "Готово к работе"
                    {
                        scanner_summary.as_str()
                    } else {
                        self.status.as_str()
                    };
                    ui.label(
                        egui::RichText::new(status_text)
                            .size(9.5)
                            .color(palette.muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("v{} · rust", crate::display_version()))
                                .size(9.5)
                                .color(palette.muted),
                        );
                        ui.add_space(8.0);
                        let current_scale = metrics::normalize_scale(self.prefs.interface_scale);
                        if zoom_button(ui, &palette, "+", 18.0)
                            && current_scale < metrics::INTERFACE_SCALE_MAX
                        {
                            requested_scale = Some(metrics::normalize_scale(
                                current_scale + metrics::INTERFACE_SCALE_STEP,
                            ));
                        }
                        ui.label(
                            egui::RichText::new(format!("{current_scale}%"))
                                .size(9.5)
                                .color(palette.muted),
                        )
                        .on_hover_text("Масштаб интерфейса");
                        if zoom_button(ui, &palette, "−", 18.0)
                            && current_scale > metrics::INTERFACE_SCALE_MIN
                        {
                            requested_scale = Some(metrics::normalize_scale(
                                current_scale.saturating_sub(metrics::INTERFACE_SCALE_STEP),
                            ));
                        }
                    });
                });
            });
        if let Some(percent) = requested_scale {
            self.set_interface_scale(ctx, percent);
        }

        let action: Option<MenuAction> = None;

        let sidebar_width = if self.sidebar_expanded {
            204.0
        } else {
            metrics::SIDEBAR_WIDTH
        };
        let sidebar_margin = if self.sidebar_expanded {
            egui::Margin::symmetric(8, 10)
        } else {
            egui::Margin::symmetric(6, 8)
        };
        let expanded = self.sidebar_expanded;
        let mut merge_csv_clicked = false;
        egui::SidePanel::left("nav")
            .resizable(false)
            .exact_width(sidebar_width)
            .frame(
                egui::Frame::new()
                    .fill(palette.panel)
                    .inner_margin(sidebar_margin),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let top = [
                    (Tab::Labels, "qr-code", "Этикетки DataMatrix"),
                    (Tab::Single, "barcode", "Этикетка"),
                    (Tab::Quick, "table", "Быстрый DataMatrix"),
                ];
                let mid = [
                    (Tab::Scanner, "scan-line", "Сканер"),
                    (Tab::PdfToCsv, "file-spreadsheet", "PDF → CSV"),
                    (Tab::Merge, "files", "Объединение PDF"),
                    (Tab::Converter, "arrow-left-right", "Конвертер"),
                    (Tab::Journal, "scroll-text", "Журнал"),
                ];
                for (tab, icon, label) in top {
                    if nav_item(
                        ui,
                        &palette,
                        icon,
                        label,
                        self.tab == tab && !self.show_settings,
                        expanded,
                    )
                    .0
                    {
                        self.tab = tab;
                        self.show_settings = false;
                    }
                }
                ui.add_space(1.0);
                let (sep_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 1.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(sep_rect, 0, palette.border);
                ui.add_space(1.0);
                for (tab, icon, label) in mid {
                    if nav_item(
                        ui,
                        &palette,
                        icon,
                        label,
                        self.tab == tab && !self.show_settings,
                        expanded,
                    )
                    .0
                    {
                        self.tab = tab;
                        self.show_settings = false;
                    }
                }
                if nav_item(ui, &palette, "printer", "Печать", false, expanded).0 {
                    self.show_settings = true;
                    self.settings_tab = SETTINGS_TAB_PRINT;
                    self.printers_loaded = false;
                }
                if nav_item(ui, &palette, "list", "Слияние CSV", false, expanded).0 {
                    merge_csv_clicked = true;
                }
                // Нижняя группа: строка перед ней прижата к подвалу, а
                // «Свернуть/Развернуть меню», смена скина и «Настройки»
                // стоят друг под другом; переключатель меню — первым.
                ui.add_space((ui.available_height() - 106.0).max(0.0));
                let toggle_label = if expanded {
                    "Свернуть меню"
                } else {
                    "Развернуть меню"
                };
                if nav_item(ui, &palette, "panel-left", toggle_label, false, expanded).0 {
                    self.sidebar_expanded = !self.sidebar_expanded;
                    self.prefs.sidebar_expanded = self.sidebar_expanded;
                    let _ = self.current_settings().save(&settings_path());
                }
                let skin_label = format!("Сменить скин: {}", self.skin.title());
                if nav_item(ui, &palette, self.skin.icon(), &skin_label, false, expanded).0 {
                    self.skin = self.skin.next();
                    self.auto_theme = false;
                    theme::apply(ui.ctx(), self.skin);
                    let _ = self.current_settings().save(&settings_path());
                }
                if nav_item(
                    ui,
                    &palette,
                    "settings",
                    "Настройки",
                    self.show_settings,
                    expanded,
                )
                .0
                {
                    self.show_settings = !self.show_settings;
                    if self.show_settings {
                        self.printers_loaded = false;
                    }
                }
            });
        if merge_csv_clicked {
            self.merge_csv_dialog();
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.bg)
                    .inner_margin(egui::Margin::symmetric(10, 8)),
            )
            .show(ctx, |ui| {
                if self.show_settings {
                    self.settings_ui(ui);
                } else if matches!(
                    self.tab,
                    Tab::Labels | Tab::Single | Tab::Quick | Tab::Scanner | Tab::PdfToCsv
                ) {
                    // Экраны с правой колонкой прокручивают колонки раздельно:
                    // правая не «уезжает» вместе с длинной левой.
                    match self.tab {
                        Tab::Labels => self.labels_ui(ui),
                        Tab::Single => self.single_ui(ui),
                        Tab::Quick => self.quick_ui(ui),
                        Tab::Scanner => self.scanner_ui(ui),
                        Tab::PdfToCsv => self.pdf_ui(ui),
                        _ => {}
                    }
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("main_scroll")
                        .auto_shrink([false, false])
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .show(ui, |ui| match self.tab {
                            Tab::Merge => self.merge_ui(ui),
                            Tab::Converter => self.converter_ui(ui),
                            Tab::Journal => self.journal_ui(ui),
                            _ => {}
                        });
                }
            });

        // Тонкий контур окна по скруглённому периметру (1 px, как в макете).
        let outline_painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("window_outline"),
        ));
        outline_painter.rect_stroke(
            ctx.screen_rect(),
            egui::CornerRadius::same(10),
            egui::Stroke::new(1.0_f32, palette.border),
            egui::StrokeKind::Inside,
        );

        if !self.modal_open() {
            if let Some((message, color, opacity)) = header_alert.as_ref() {
                // Один нотис/алерт: в правом верхнем углу, сразу под шапкой
                // (под крестиком закрытия окна), плашка поверх всех форм — она
                // не должна сдвигать формы и не должна дублироваться.
                let anchor_y = 6.0;
                let width = 460.0;
                egui::Area::new(egui::Id::new("header_alert_overlay"))
                    .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-18.0 - 12.0, anchor_y))
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        ui.scope(|ui| {
                            ui.set_max_width(width);
                            let _ = date_alert_badge(ui, &palette, message, *color, *opacity);
                        });
                    });
            }
        }

        let had_action = action.is_some();
        match action {
            Some(MenuAction::OpenCsv) => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV", &["csv", "txt"])
                    .pick_file()
                {
                    self.add_recent_file(&path);
                    self.labels.csv = Some(path);
                    self.tab = Tab::Labels;
                }
            }
            Some(MenuAction::OpenOutputFolder) => self.open_output_dir(),
            Some(MenuAction::GoTo(tab)) => self.tab = tab,
            Some(MenuAction::SetSkin(skin)) => {
                self.skin = skin;
                self.auto_theme = false;
                theme::apply(ctx, skin);
                let _ = self.current_settings().save(&settings_path());
            }
            Some(MenuAction::ToggleAutoTheme) => {
                self.auto_theme = !self.auto_theme;
                if self.auto_theme {
                    self.apply_auto_theme(ctx);
                }
                self.last_auto_theme_check = std::time::Instant::now();
                let _ = self.current_settings().save(&settings_path());
            }
            Some(MenuAction::MergeCsv) => self.merge_csv_dialog(),
            Some(MenuAction::PrintReport) => self.open_print_report(),
            Some(MenuAction::Dashboard) => self.dashboard_dialog(),
            Some(MenuAction::WatchStart) => self.start_watch_dialog(),
            Some(MenuAction::WatchStop) => self.stop_watch(),
            Some(MenuAction::ExportSettings) => self.export_settings(),
            Some(MenuAction::ImportSettings) => self.import_settings(ctx),
            Some(MenuAction::OpenRecent(path)) => self.open_recent_file(&path),
            Some(MenuAction::ClearRecent) => self.clear_recent_files(),
            Some(MenuAction::Feedback) | Some(MenuAction::FeedbackSuggestion) => {
                self.feedback_topic = if matches!(action, Some(MenuAction::FeedbackSuggestion)) {
                    "Предложение".to_string()
                } else {
                    "Ошибка".to_string()
                };
                self.show_feedback = true;
            }
            Some(MenuAction::CheckUpdates) => self.open_updates(false),
            Some(MenuAction::DownloadInstaller) => self.open_updates(true),
            Some(MenuAction::About) => self.show_about = true,
            Some(MenuAction::Quit) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            None => {}
        }
        if had_action {
            self.dismiss_date_alert();
        }

        if self.show_source_files {
            self.source_files_window(ctx, &palette);
        }
        if self.show_recent_confirm {
            self.recent_clear_confirm_window(ctx, &palette);
        }
        if self.show_print_reset_confirm {
            self.print_reset_confirm_window(ctx, &palette);
        }
        if self.print_confirm.is_some() {
            self.print_confirm_modal(ctx);
        }

        if self.show_about {
            let mut open_flag = self.show_about;
            let mut close_clicked = false;
            crate::progress::show_modal(
                ctx,
                "modal_about",
                "О программе",
                Some(&mut open_flag),
                |ui| {
                    ui.label(value_text(format!("DC Tools {}", crate::display_version())));
                    ui.add_space(4.0);
                    ui.label(value_text(
                        "Rust-версия: этикетки DataMatrix, PDF → CSV, конвертер, сканер и журнал.",
                    ));
                    ui.add_space(4.0);
                    ui.label(subtitle_text(
                        "Ветка rust-3.0 · сборка без Python-зависимостей",
                        &palette,
                    ));
                    modal_footer(ui, &palette, |ui| {
                        if style_button(ui, &palette, "Закрыть", ButtonKind::Primary) {
                            close_clicked = true;
                        }
                    });
                },
            );
            if close_clicked {
                open_flag = false;
            }
            self.show_about = open_flag;
        }

        if self.show_feedback {
            let title = if self.feedback_topic == "Предложение" {
                "Предложить улучшение"
            } else {
                "Сообщить об ошибке"
            };
            let mut open_flag = self.show_feedback;
            let mut sent_ok = false;
            let mut cancel_clicked = false;
            crate::progress::show_modal(ctx, "modal_feedback", title, Some(&mut open_flag), |ui| {
                let body_size = egui::vec2(ui.available_width(), ui.available_height());
                ui.allocate_ui_with_layout(
                        body_size,
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            let scroll_height =
                                (ui.available_height() - MODAL_FOOTER_HEIGHT - 40.0).max(120.0);
                            egui::ScrollArea::vertical()
                                .id_salt("feedback_scroll")
                                .auto_shrink([false, false])
                                .max_height(scroll_height)
                                .show(ui, |ui| {
                let field_width = ui.available_width();
                labeled_field(ui, &palette, "Тема", field_width, |ui| {
                    egui::ComboBox::from_id_salt("feedback_topic")
                        .selected_text(&self.feedback_topic)
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for topic in ["Ошибка", "Предложение", "Вопрос"] {
                                ui.selectable_value(
                                    &mut self.feedback_topic,
                                    topic.to_string(),
                                    topic,
                                );
                            }
                        });
                });
                labeled_field(ui, &palette, "Описание", field_width, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.feedback_desc)
                            .desired_rows(5)
                            .desired_width(ui.available_width())
                            .hint_text("Опишите проблему или предложение…"),
                    );
                });
                let gap = ui.spacing().item_spacing.x;
                let half = ((field_width - gap) / 2.0).max(100.0);
                ui.horizontal_top(|ui| {
                    labeled_field(ui, &palette, "Имя", half, |ui| {
                        text_field(ui, &mut self.feedback_name, ui.available_width());
                    });
                    labeled_field(ui, &palette, "Почта", half, |ui| {
                        text_field(ui, &mut self.feedback_email, ui.available_width());
                    });
                });
                labeled_field(ui, &palette, "Телефон", half, |ui| {
                    text_field(ui, &mut self.feedback_phone, ui.available_width());
                });
                ui.label(hint_text("Связаться со мной (необязательно)", &palette));
                if style_button(ui, &palette, "Прикрепить файл…", ButtonKind::Secondary)
                    && let Some(path) = rfd::FileDialog::new().pick_file()
                    && !self.feedback_attachments.contains(&path)
                {
                    self.feedback_attachments.push(path);
                }
                if !self.feedback_attachments.is_empty() {
                    let paths = self
                        .feedback_attachments
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.add(egui::Label::new(mono_hint_text(paths, &palette)).wrap());
                }
                if !self.feedback_attachments.is_empty()
                    && style_button(ui, &palette, "Убрать последний", ButtonKind::Secondary)
                {
                    self.feedback_attachments.pop();
                }
                                });
                            let problems =
                                dctools_feedback::validate_attachments(&self.feedback_attachments);
                            if !problems.is_empty() {
                                error_box(ui, &palette, &problems.join("\n"));
                            }
                            let can_send =
                                !self.feedback_desc.trim().is_empty() && problems.is_empty();
                            modal_footer(ui, &palette, |ui| {
                    if style_button_enabled(ui, &palette, "Отправить", ButtonKind::Primary, can_send)
                    {
                        let contact = [
                            self.feedback_contact.trim(),
                            self.feedback_name.trim(),
                            self.feedback_email.trim(),
                            self.feedback_phone.trim(),
                        ]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(", ");
                        let report = dctools_feedback::build_report(
                            &self.feedback_topic,
                            &self.feedback_desc,
                            &contact,
                            crate::APP_VERSION,
                        );
                        // Токен и получатель берутся из окружения/файлов рядом с exe.
                        let token = std::env::var("DCTOOLS_FEEDBACK_TOKEN")
                            .ok()
                            .filter(|s| !s.trim().is_empty())
                            .or_else(|| {
                                std::fs::read_to_string(feedback_token_path())
                                    .ok()
                                    .map(|s| s.trim().to_string())
                                    .filter(|s| !s.is_empty())
                            });
                        let user_id = std::env::var("DCTOOLS_FEEDBACK_USER_ID")
                            .ok()
                            .filter(|s| !s.trim().is_empty())
                            .or_else(|| {
                                std::fs::read_to_string(feedback_user_id_path())
                                    .ok()
                                    .map(|s| s.trim().to_string())
                                    .filter(|s| !s.is_empty())
                            });
                        match (token, user_id) {
                            (Some(token), Some(user_id)) => {
                                let client = dctools_feedback::MaxClient::new(&token, &user_id);
                                match client.and_then(|client| {
                                    client.send_feedback(
                                        &report,
                                        &self.feedback_attachments,
                                        |_progress| {},
                                    )
                                }) {
                                    Ok(sent) => {
                                        self.set_status(
                                            format!("Отчёт отправлен в MAX ({sent} сообщений)"),
                                            false,
                                        );
                                        sent_ok = true;
                                        self.feedback_desc.clear();
                                        self.feedback_contact.clear();
                                        self.feedback_attachments.clear();
                                    }
                                    Err(err) => {
                                        self.set_status(format!("Не удалось отправить: {err}"), true);
                                    }
                                }
                            }
                            _ => {
                                self.set_status(
                                    "Отправка не настроена: задайте DCTOOLS_FEEDBACK_TOKEN и DCTOOLS_FEEDBACK_USER_ID",
                                    true,
                                );
                            }
                        }
                    }
                    if style_button(ui, &palette, "Отмена", ButtonKind::Secondary) {
                        cancel_clicked = true;
                    }
                            });
                        },
                    )
                    .inner
            });
            if sent_ok || cancel_clicked {
                open_flag = false;
                if cancel_clicked {
                    self.feedback_desc.clear();
                    self.feedback_contact.clear();
                    self.feedback_attachments.clear();
                }
            }
            self.show_feedback = open_flag;
        }

        if self.updates.open {
            self.updates_window(ctx, &palette);
        }

        if self.show_print_report {
            let report = self.print_report.as_ref();
            print_report_window(&mut self.show_print_report, ctx, &palette, report);
        }

        if self.show_scanner_diag {
            let text = self.scanner_diag_text.as_deref();
            scanner_diag_window(&mut self.show_scanner_diag, ctx, &palette, text);
        }

        if self.show_code_journal {
            self.code_journal_window(ctx, &palette);
        }

        let mut open_journal = false;
        let mut close_modal = false;
        if let Some(modal) = self.progress.as_mut() {
            modal.show(ctx, &palette);
            open_journal = modal.open_journal_requested;
            close_modal = modal.close_requested;
            modal.open_journal_requested = false;
            modal.close_requested = false;
        }
        if open_journal {
            if self.labels.codes.is_empty() {
                self.set_status("Сначала загрузите файл с кодами", true);
            } else {
                self.open_code_journal();
            }
            close_modal = true;
        }
        if close_modal {
            self.progress = None;
        }

        // Любое изменение запоминаемого состояния интерфейса сразу пишем в
        // личный конфиг: после перезапуска и обновления всё останется как было.
        let snapshot = self.ui_state();
        if self.persisted_ui.as_ref() != Some(&snapshot) {
            self.persisted_ui = Some(snapshot);
            let _ = self.current_settings().save(&settings_path());
        }
    }
}

/// Путь к файлу с токеном бота MAX рядом с exe/в рабочей папке.
fn feedback_token_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("feedback_token.txt")))
        .unwrap_or_else(|| PathBuf::from("feedback_token.txt"))
}

fn feedback_user_id_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("feedback_user_id.txt")))
        .unwrap_or_else(|| PathBuf::from("feedback_user_id.txt"))
}

impl DctoolsApp {
    fn open_updates(&mut self, want_installer: bool) {
        self.updates.open = true;
        self.updates.want_installer = want_installer;
        let need_recheck = matches!(
            self.updates.phase,
            UpdatePhase::Idle | UpdatePhase::Error(_)
        ) || (want_installer
            && !matches!(self.updates.phase, UpdatePhase::Downloading { .. }));
        if need_recheck {
            self.start_update_check();
        }
    }

    fn start_update_check(&mut self) {
        self.updates.phase = UpdatePhase::Checking;
        self.updates.last_download = None;
        self.updates.download_control = None;
        self.updates.download_started = None;
        self.updates.download_cancel_requested = false;
        self.updates.notes_open = false;
        self.updates.error_details_open = false;
        self.updates.receiver = Some(crate::update::start_check());
    }

    fn start_update_download(
        &mut self,
        url: &str,
        install: bool,
        binary: bool,
        version: String,
        notes: String,
    ) {
        if self.operation_busy() {
            self.set_status("Дождитесь завершения текущей операции", true);
            return;
        }
        let control = OperationControl::new();
        self.updates.open = true;
        self.updates.phase = UpdatePhase::Downloading {
            received: 0,
            total: 0,
            install,
            binary,
        };
        self.updates.last_download = Some(UpdateDownloadContext {
            url: url.to_string(),
            install,
            binary,
            version: version.clone(),
            notes,
        });
        self.updates.download_control = Some(control.clone());
        self.updates.download_started = Some(std::time::Instant::now());
        self.updates.download_cancel_requested = false;
        self.updates.notes_open = false;
        self.updates.error_details_open = false;
        self.set_status(
            if binary {
                "Скачивание бинарной версии…"
            } else if install {
                "Скачивание обновления…"
            } else {
                "Скачивание установщика…"
            },
            false,
        );
        self.updates.receiver = Some(crate::update::start_download(
            url.to_string(),
            install,
            binary,
            version,
            control,
        ));
    }

    fn poll_updates(&mut self, ctx: &egui::Context) {
        let Some(receiver) = self.updates.receiver.take() else {
            return;
        };
        let mut keep = true;
        loop {
            match receiver.try_recv() {
                Ok(message) => self.handle_update_message(message, ctx),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    keep = false;
                    break;
                }
            }
        }
        if keep {
            self.updates.receiver = Some(receiver);
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    fn handle_update_message(&mut self, message: crate::update::Message, _ctx: &egui::Context) {
        use crate::update::Message;
        match message {
            Message::Checked(Ok(result)) => {
                let result = *result;
                self.updates.latest_notes = result.latest_notes.clone();
                if self.updates.want_installer {
                    self.updates.want_installer = false;
                    self.updates.phase = UpdatePhase::UpToDate;
                    if let Some(installer) = result.release_installer.clone() {
                        self.start_update_download(
                            &installer.url,
                            false,
                            false,
                            installer.version.clone(),
                            installer.notes.clone(),
                        );
                    }
                } else if let Some(available) =
                    crate::update::offered_update(&result, self.skipped_update.as_deref())
                {
                    self.updates.phase = UpdatePhase::Available(Box::new(available));
                } else {
                    self.updates.phase = UpdatePhase::UpToDate;
                }
            }
            Message::Checked(Err(err)) => {
                self.updates.phase = UpdatePhase::Error(err);
                self.updates.open = true;
                self.updates.download_control = None;
                self.updates.download_started = None;
                self.updates.download_cancel_requested = false;
            }
            Message::Progress { received, total } => {
                if let UpdatePhase::Downloading {
                    received: current,
                    total: current_total,
                    ..
                } = &mut self.updates.phase
                {
                    *current = received;
                    if total > 0 {
                        *current_total = total;
                    }
                }
            }
            Message::Downloaded {
                path,
                install,
                binary,
            } => {
                self.updates.phase = UpdatePhase::Ready {
                    path,
                    binary,
                    install,
                };
                self.updates.open = true;
                self.updates.download_control = None;
                self.updates.download_started = None;
                self.updates.download_cancel_requested = false;
                if !install {
                    self.set_status(
                        if binary {
                            "Бинарник сохранён"
                        } else {
                            "Установщик сохранён"
                        },
                        false,
                    );
                } else {
                    self.set_status("Скачивание завершено — подтвердите обновление", false);
                }
            }
            Message::Canceled => {
                self.updates.phase = UpdatePhase::Error("Скачивание отменено".to_string());
                self.updates.open = true;
                self.updates.download_control = None;
                self.updates.download_started = None;
                self.updates.download_cancel_requested = false;
                self.set_status("Скачивание отменено", true);
            }
            Message::Failed(err) => {
                self.updates.phase = UpdatePhase::Error(err.clone());
                self.updates.open = true;
                self.updates.download_control = None;
                self.updates.download_started = None;
                self.updates.download_cancel_requested = false;
                let message = format!("Ошибка загрузки: {err}");
                self.log_event(message.clone());
                self.set_status(message, true);
            }
        }
    }

    fn updates_window(&mut self, ctx: &egui::Context, palette: &theme::Palette) {
        let mut open = self.updates.open;
        let mut action: Option<UpdateAction> = None;
        let mut notes_open = self.updates.notes_open;
        let details_open = self.updates.error_details_open;
        let badge = update_modal_badge(&self.updates);
        let closable = !matches!(self.updates.phase, UpdatePhase::Downloading { .. });
        show_modal_auto(
            ctx,
            "modal_updates",
            "Обновление DC Tools",
            Some(&badge),
            Some(&mut open),
            closable,
            |ui| {
                let max_body_h = (ui.ctx().screen_rect().height() * 0.90
                    - crate::modal_ui::AUTO_CHROME_HEIGHT)
                    .max(120.0);
                let mut footer_hint = String::new();
                let mut footer_actions: Vec<ModalAction<'_>> = Vec::new();
                egui::ScrollArea::vertical()
                    .id_salt("modal_updates_body")
                    .max_height(max_body_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 10.0;
                                match &self.updates.phase {
                                    UpdatePhase::Idle | UpdatePhase::Checking => {
                                        result_banner(
                                            ui,
                                            BannerKind::Info,
                                            "refresh-cw",
                                            "Проверяю обновления…",
                                            "Проверяю манифест обновлений",
                                        );
                                        footer_hint = "Проверяю обновления…".to_string();
                                        footer_actions = vec![ModalAction::new(
                                            "Закрыть",
                                            ButtonKind::Ghost,
                                        )];
                                    }
                                    UpdatePhase::Available(available) => {
                                        let binary = available.is_binary();
                                        let new_version = available.display_version();
                                        let current = crate::display_version();
                                        let title = if binary {
                                            format!("Доступна тестовая сборка {new_version}.")
                                        } else {
                                            format!("Доступна версия {new_version}.")
                                        };
                                        result_banner(
                                            ui,
                                            BannerKind::Info,
                                            "download",
                                            &title,
                                            &format!(
                                                "Обновление DC Tools {current} → {new_version}"
                                            ),
                                        );
                                        if binary {
                                            ui.label(
                                                egui::RichText::new("Тестовая сборка · не релиз")
                                                    .size(10.5)
                                                    .color(palette.accent),
                                            );
                                        }
                                        if !available.notes.trim().is_empty() {
                                            let items = update_note_items(&available.notes);
                                            let label =
                                                format!("Что нового ({})", items.len());
                                            collapsible_details(
                                                ui,
                                                &mut notes_open,
                                                &label,
                                                |ui| draw_update_note_list(ui, &items),
                                            );
                                        }
                                        warning_strip(
                                            ui,
                                            if binary {
                                                "После запуска приложение DC Tools будет закрыто и заменено новой версией."
                                            } else {
                                                "Перед запуском установщика приложение DC Tools будет закрыто."
                                            },
                                        );
                                        footer_hint =
                                            "После запуска установщика текущая версия будет закрыта"
                                                .to_string();
                                        footer_actions = vec![
                                            ModalAction::new(
                                                "Пропустить эту версию",
                                                ButtonKind::Ghost,
                                            ),
                                            ModalAction::new("Закрыть", ButtonKind::Ghost),
                                            ModalAction::new("Обновить", ButtonKind::Primary),
                                        ];
                                    }
                                    UpdatePhase::UpToDate => {
                                        let version = crate::display_version();
                                        let sub = if crate::BUILD_ID.is_empty() {
                                            format!("DC Tools {version} · всё актуально")
                                        } else {
                                            format!("Тестовая сборка {version} · всё актуально")
                                        };
                                        result_banner(
                                            ui,
                                            BannerKind::Success,
                                            "check",
                                            "Установлена последняя версия",
                                            &sub,
                                        );
                                        if !self.updates.latest_notes.trim().is_empty() {
                                            let items =
                                                update_note_items(&self.updates.latest_notes);
                                            let label =
                                                format!("Что нового ({})", items.len());
                                            collapsible_details(
                                                ui,
                                                &mut notes_open,
                                                &label,
                                                |ui| draw_update_note_list(ui, &items),
                                            );
                                        }
                                        footer_hint = "Проверка выполнена".to_string();
                                        footer_actions = vec![
                                            ModalAction::new("Закрыть", ButtonKind::Ghost),
                                            ModalAction::new(
                                                "Проверить снова",
                                                ButtonKind::Primary,
                                            ),
                                        ];
                                    }
                                    UpdatePhase::Downloading {
                                        received,
                                        total,
                                        install: _,
                                        binary,
                                    } => {
                                        let version = self
                                            .updates
                                            .last_download
                                            .as_ref()
                                            .map(|ctx| ctx.version.clone())
                                            .unwrap_or_default();
                                        let title = if *binary {
                                            "Загрузка тестовой сборки…".to_string()
                                        } else if version.is_empty() {
                                            "Загрузка обновления…".to_string()
                                        } else {
                                            format!("Загрузка обновления {version}…")
                                        };
                                        let elapsed = self
                                            .updates
                                            .download_started
                                            .map(|started| started.elapsed())
                                            .unwrap_or_default();
                                        let speed = if elapsed.as_secs_f64() > 0.05
                                            && *received > 0
                                        {
                                            Some(*received as f64 / elapsed.as_secs_f64())
                                        } else {
                                            None
                                        };
                                        let mut sub_parts = Vec::new();
                                        if *total > *received {
                                            sub_parts.push(format!(
                                                "Осталось ~{}",
                                                format_bytes(*total - *received)
                                            ));
                                        }
                                        if let Some(speed) = speed {
                                            sub_parts.push(format!(
                                                "скорость {}",
                                                crate::progress::format_speed(speed)
                                            ));
                                        }
                                        if sub_parts.is_empty() {
                                            sub_parts.push(format!(
                                                "Получено {}",
                                                format_bytes(*received)
                                            ));
                                        }
                                        result_banner(
                                            ui,
                                            BannerKind::Warning,
                                            "download",
                                            &title,
                                            &sub_parts.join(" · "),
                                        );
                                        let fraction = if *total > 0 {
                                            (*received as f32 / *total as f32).clamp(0.0, 1.0)
                                        } else {
                                            0.0
                                        };
                                        ui.horizontal(|ui| {
                                            let percent = if *total > 0 {
                                                format!(
                                                    "Загружено: {}%",
                                                    (fraction * 100.0).round() as i32
                                                )
                                            } else {
                                                "Загружено: …".to_string()
                                            };
                                            ui.label(
                                                egui::RichText::new(percent)
                                                    .size(10.0)
                                                    .strong()
                                                    .color(palette.text),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let sizes = if *total > 0 {
                                                        format!(
                                                            "{} / {}",
                                                            format_bytes(*received),
                                                            format_bytes(*total)
                                                        )
                                                    } else {
                                                        format_bytes(*received)
                                                    };
                                                    ui.label(
                                                        egui::RichText::new(sizes)
                                                            .size(10.0)
                                                            .color(palette.muted),
                                                    );
                                                },
                                            );
                                        });
                                        progress_track(ui, fraction);
                                        footer_hint =
                                            "Не закрывайте окно во время загрузки".to_string();
                                        footer_actions = if self.updates.download_cancel_requested {
                                            vec![ModalAction::disabled(
                                                "Отмена…",
                                                ButtonKind::Ghost,
                                            )]
                                        } else {
                                            vec![ModalAction::new("Отмена", ButtonKind::Ghost)]
                                        };
                                    }
                                    UpdatePhase::Ready {
                                        path,
                                        binary,
                                        install,
                                    } => {
                                        let current = crate::display_version();
                                        let version = self
                                            .updates
                                            .last_download
                                            .as_ref()
                                            .map(|ctx| ctx.version.clone())
                                            .unwrap_or_else(|| "?".to_string());
                                        let file_name = path
                                            .file_name()
                                            .map(|name| name.to_string_lossy().to_string())
                                            .unwrap_or_else(|| path.display().to_string());
                                        let bytes = std::fs::metadata(path)
                                            .map(|meta| meta.len())
                                            .unwrap_or(0);
                                        let mut sub = format!(
                                            "Обновление DC Tools {current} → {version}"
                                        );
                                        if bytes > 0 {
                                            sub.push_str(" · ");
                                            sub.push_str(&format_bytes(bytes));
                                        }
                                        if let Some(date) = update_file_date_label(path) {
                                            sub.push_str(" · ");
                                            sub.push_str(&date);
                                        }
                                        let title = if *binary {
                                            "Бинарник сохранён"
                                        } else {
                                            "Установщик сохранён"
                                        };
                                        result_banner(
                                            ui,
                                            BannerKind::Success,
                                            "check",
                                            title,
                                            &sub,
                                        );
                                        let chips = if bytes > 0 {
                                            vec![FileChip::new(format_bytes(bytes), false)]
                                        } else {
                                            Vec::new()
                                        };
                                        let path_text = path.display().to_string();
                                        FileCard {
                                            name: &file_name,
                                            path: &path_text,
                                            chips: &chips,
                                        }
                                        .show(ui);
                                        let notes = self
                                            .updates
                                            .last_download
                                            .as_ref()
                                            .map(|ctx| ctx.notes.as_str())
                                            .unwrap_or("");
                                        if !notes.trim().is_empty() {
                                            let items = update_note_items(notes);
                                            let label =
                                                format!("Что нового ({})", items.len());
                                            collapsible_details(
                                                ui,
                                                &mut notes_open,
                                                &label,
                                                |ui| draw_update_note_list(ui, &items),
                                            );
                                        }
                                        warning_strip(
                                            ui,
                                            if *binary {
                                                "После запуска приложение DC Tools будет закрыто и заменено новой версией."
                                            } else {
                                                "Перед запуском установщика приложение DC Tools будет закрыто."
                                            },
                                        );
                                        footer_hint =
                                            "После запуска установщика текущая версия будет закрыта"
                                                .to_string();
                                        let primary_label = if *binary {
                                            "Запустить обновление"
                                        } else {
                                            "Запустить установщик"
                                        };
                                        footer_actions = vec![
                                            ModalAction::new(
                                                "Показать в папке",
                                                ButtonKind::Ghost,
                                            ),
                                            ModalAction::new("Закрыть", ButtonKind::Ghost),
                                            ModalAction::new(
                                                primary_label,
                                                ButtonKind::Primary,
                                            ),
                                        ];
                                        let _ = install;
                                    }
                                    UpdatePhase::Error(err) => {
                                        let is_download = self.updates.last_download.is_some();
                                        let title = if is_download {
                                            "Не удалось скачать обновление"
                                        } else {
                                            "Не удалось проверить обновление"
                                        };
                                        result_banner(
                                            ui,
                                            BannerKind::Error,
                                            "triangle-alert",
                                            title,
                                            err,
                                        );
                                        warning_strip(
                                            ui,
                                            &format!(
                                                "Проверьте подключение к интернету или прокси. Текущая версия {} продолжает работать.",
                                                crate::display_version()
                                            ),
                                        );
                                        if details_open {
                                            egui::Frame::new()
                                                .fill(egui::Color32::from_rgba_unmultiplied(
                                                    16, 20, 28, 178,
                                                ))
                                                .stroke(egui::Stroke::new(
                                                    1.0_f32,
                                                    palette.border,
                                                ))
                                                .corner_radius(egui::CornerRadius::same(5))
                                                .inner_margin(egui::Margin::symmetric(9, 7))
                                                .show(ui, |ui| {
                                                    ui.set_width(ui.available_width());
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(err)
                                                                .size(10.0)
                                                                .monospace()
                                                                .color(palette.text),
                                                        )
                                                        .wrap(),
                                                    );
                                                });
                                        }
                                        footer_hint = format!(
                                            "Текущая версия {} продолжает работать",
                                            crate::display_version()
                                        );
                                        let details_label = if details_open {
                                            "Скрыть подробности"
                                        } else {
                                            "Подробности"
                                        };
                                        footer_actions = vec![
                                            ModalAction::new(details_label, ButtonKind::Ghost),
                                            ModalAction::new("Закрыть", ButtonKind::Ghost),
                                            ModalAction::new("Повторить", ButtonKind::Primary),
                                        ];
                                    }
                                }
                            });
                    });
                if let Some(index) = modal_footer_row(ui, &footer_hint, &footer_actions) {
                    action = update_footer_action(&self.updates.phase, index);
                }
            },
        );
        self.updates.open = open;
        self.updates.notes_open = notes_open;
        self.updates.error_details_open = details_open;
        match action {
            Some(UpdateAction::Download { install, binary }) => {
                if let UpdatePhase::Available(available) = &self.updates.phase {
                    let url = available.url.clone();
                    let version = available.display_version();
                    let notes = available.notes.clone();
                    self.start_update_download(&url, install, binary, version, notes);
                }
            }
            Some(UpdateAction::Skip) => {
                if let UpdatePhase::Available(available) = &self.updates.phase {
                    let key = available.skip_key();
                    let version = available.display_version();
                    self.skipped_update = Some(key);
                    let _ = self.current_settings().save(&settings_path());
                    self.updates.phase = UpdatePhase::Idle;
                    self.updates.open = false;
                    self.set_status(format!("Версия {version} пропущена"), false);
                }
            }
            Some(UpdateAction::Recheck) => self.start_update_check(),
            Some(UpdateAction::Retry) => {
                if let Some(request) = self.updates.last_download.clone() {
                    self.start_update_download(
                        &request.url,
                        request.install,
                        request.binary,
                        request.version,
                        request.notes,
                    );
                } else {
                    self.start_update_check();
                }
            }
            Some(UpdateAction::Cancel) => {
                self.updates.download_cancel_requested = true;
                if let Some(control) = &self.updates.download_control {
                    control.cancel();
                }
            }
            Some(UpdateAction::ToggleDetails) => {
                self.updates.error_details_open = !self.updates.error_details_open;
            }
            Some(UpdateAction::OpenFolder(path)) => {
                open_path_in_explorer(&path.display().to_string());
            }
            Some(UpdateAction::ApplyNow) => {
                let staged = if let UpdatePhase::Ready { path, binary, .. } = &self.updates.phase {
                    Some((path.clone(), *binary))
                } else {
                    None
                };
                if let Some((path, binary)) = staged {
                    let result = if binary {
                        crate::update::apply_binary_update(&path)
                    } else {
                        crate::update::run_installer(&path)
                    };
                    match result {
                        Ok(()) => {
                            self.set_status(
                                if binary {
                                    "Бинарное обновление — приложение перезапустится"
                                } else {
                                    "Установщик запущен — приложение закроется для обновления"
                                },
                                false,
                            );
                            self.updates.open = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(err) => {
                            let message = if binary {
                                format!("Не удалось применить бинарник: {err}")
                            } else {
                                format!("Не удалось запустить установщик: {err}")
                            };
                            self.updates.phase = UpdatePhase::Error(message);
                            self.updates.open = true;
                        }
                    }
                }
            }
            Some(UpdateAction::ApplyLater) => {
                if matches!(self.updates.phase, UpdatePhase::Ready { install: true, .. }) {
                    self.updates.open = false;
                    self.set_status("Обновление отложено — файл остаётся скачанным", false);
                }
            }
            Some(UpdateAction::Close) => {
                self.updates.open = false;
            }
            None => {}
        }
    }

    #[allow(dead_code)]
    fn status_banner(
        ui: &mut egui::Ui,
        palette: &theme::Palette,
        icon: &str,
        text: &str,
        color: egui::Color32,
    ) {
        let banner = egui::Frame::new()
            .fill(palette.card_alt)
            .stroke(egui::Stroke::new(1.5_f32, color.gamma_multiply(0.55)))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(12, 10));
        banner.show(ui, |ui| {
            ui.set_width(ui.available_width() - 24.0);
            ui.horizontal(|ui| {
                if let Some(icon) = theme::icon(icon, color, 20.0) {
                    ui.add(icon);
                }
                ui.label(egui::RichText::new(text).size(14.5).strong().color(color));
            });
        });
    }

    #[allow(dead_code)]
    fn updates_window_legacy(&mut self, ctx: &egui::Context, palette: &theme::Palette) {
        let mut open = self.updates.open;
        let mut action: Option<UpdateAction> = None;
        crate::progress::show_modal(
            ctx,
            "modal_updates",
            "Обновление DC Tools",
            Some(&mut open),
            |ui| {
                let body_size = egui::vec2(ui.available_width(), ui.available_height());
                ui.allocate_ui_with_layout(
                    body_size,
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| match &self.updates.phase {
                        UpdatePhase::Idle | UpdatePhase::Checking => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(value_text("Проверяю обновления…"));
                            });
                            modal_footer(ui, palette, |ui| {
                                if style_button(ui, palette, "Закрыть", ButtonKind::Secondary)
                                {
                                    action = Some(UpdateAction::Close);
                                }
                            });
                        }
                        UpdatePhase::Available(available) => {
                            let binary = available.is_binary();
                            let banner_color =
                                if binary { palette.accent } else { palette.success };
                            Self::status_banner(
                                ui,
                                palette,
                                "download",
                                &(if binary {
                                    format!("Доступна тестовая сборка {}.", available.display_version())
                                } else {
                                    format!("Доступна версия {}.", available.version)
                                }),
                                banner_color,
                            );
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(if binary {
                                    "Тестовая сборка · не релиз"
                                } else {
                                    "Релиз"
                                })
                                .size(12.5)
                                .color(palette.accent),
                            );
                            ui.add_space(8.0);
                            let notes_max =
                                (ui.available_height() - MODAL_FOOTER_HEIGHT - 48.0).max(90.0);
                            draw_update_notes(
                                ui,
                                palette,
                                &available.notes,
                                "update_notes_available",
                                notes_max,
                            );
                            modal_footer(ui, palette, |ui| {
                                if style_button(ui, palette, "Обновить", ButtonKind::Primary)
                                {
                                    action = Some(UpdateAction::Download {
                                        install: true,
                                        binary,
                                    });
                                }
                                if style_button(
                                    ui,
                                    palette,
                                    "Пропустить эту версию",
                                    ButtonKind::Secondary,
                                ) {
                                    action = Some(UpdateAction::Skip);
                                }
                            });
                        }
                        UpdatePhase::UpToDate => {
                            let version = crate::display_version();
                            let label = if crate::BUILD_ID.is_empty() {
                                format!("Установлена последняя версия: {version}. Всё актуально.")
                            } else {
                                format!("Установлена последняя тестовая сборка: {version}. Всё актуально.")
                            };
                            Self::status_banner(ui, palette, "check", &label, palette.success);
                            ui.add_space(8.0);
                            let notes_max =
                                (ui.available_height() - MODAL_FOOTER_HEIGHT - 48.0).max(90.0);
                            draw_update_notes(
                                ui,
                                palette,
                                &self.updates.latest_notes,
                                "update_notes_uptodate",
                                notes_max,
                            );
                            modal_footer(ui, palette, |ui| {
                                if style_button(ui, palette, "Проверить снова", ButtonKind::Primary)
                                {
                                    action = Some(UpdateAction::Recheck);
                                }
                                if style_button(ui, palette, "Закрыть", ButtonKind::Secondary)
                                {
                                    action = Some(UpdateAction::Close);
                                }
                            });
                        }
                        UpdatePhase::Downloading {
                            received,
                            total,
                            install,
                            binary,
                        } => {
                            let fraction = if *total > 0 {
                                *received as f32 / *total as f32
                            } else {
                                0.0
                            };
                            ui.label(value_text(if *install {
                                "Скачиваю обновление…"
                            } else if *binary {
                                "Скачиваю тестовую сборку…"
                            } else {
                                "Скачиваю установщик…"
                            }));
                            ui.add(egui::ProgressBar::new(fraction).show_percentage());
                            if *total > 0 {
                                ui.label(hint_text(
                                    format!(
                                        "{:.1} из {:.1} МБ",
                                        *received as f64 / 1_048_576.0,
                                        *total as f64 / 1_048_576.0
                                    ),
                                    palette,
                                ));
                            }
                            modal_footer(ui, palette, |ui| {
                                if style_button(ui, palette, "Закрыть", ButtonKind::Secondary)
                                {
                                    action = Some(UpdateAction::Close);
                                }
                            });
                        }
                        UpdatePhase::Ready {
                            path,
                            binary,
                            install,
                        } => {
                            if *install {
                                ui.label(value_text("Скачивание обновления завершено."));
                                if *binary {
                                    ui.label(
                                        egui::RichText::new("Тестовая сборка · не релиз")
                                            .size(12.5)
                                            .color(palette.accent),
                                    );
                                }
                                ui.add_space(8.0);
                                ui.label(value_text("Обновить сейчас и перезапустить программу?"));
                                ui.label(note_text(
                                    "Можно отложить — файл останется скачанным.",
                                    palette,
                                ));
                                ui.add(
                                    egui::Label::new(mono_hint_text(
                                        path.display().to_string(),
                                        palette,
                                    ))
                                    .wrap(),
                                );
                                modal_footer(ui, palette, |ui| {
                                    if style_button(
                                        ui,
                                        palette,
                                        "Обновить сейчас",
                                        ButtonKind::Primary,
                                    ) {
                                        action = Some(UpdateAction::ApplyNow);
                                    }
                                    if style_button(
                                        ui,
                                        palette,
                                        "Обновить позже",
                                        ButtonKind::Secondary,
                                    ) {
                                        action = Some(UpdateAction::ApplyLater);
                                    }
                                    if style_button(
                                        ui,
                                        palette,
                                        "Показать в папке",
                                        ButtonKind::Ghost,
                                    ) {
                                        action = Some(UpdateAction::OpenFolder(path.clone()));
                                    }
                                });
                            } else {
                                ui.label(value_text(if *binary {
                                    "Бинарник сохранён."
                                } else {
                                    "Установщик сохранён."
                                }));
                                if *binary {
                                    ui.label(
                                        egui::RichText::new("Тестовая сборка · не релиз")
                                            .size(12.5)
                                            .color(palette.accent),
                                    );
                                }
                                ui.add(
                                    egui::Label::new(mono_hint_text(
                                        path.display().to_string(),
                                        palette,
                                    ))
                                    .wrap(),
                                );
                                modal_footer(ui, palette, |ui| {
                                    if style_button(
                                        ui,
                                        palette,
                                        "Показать в папке",
                                        ButtonKind::Primary,
                                    ) {
                                        action = Some(UpdateAction::OpenFolder(path.clone()));
                                    }
                                    if style_button(ui, palette, "Закрыть", ButtonKind::Secondary)
                                    {
                                        action = Some(UpdateAction::Close);
                                    }
                                });
                            }
                        }
                        UpdatePhase::Error(err) => {
                            error_box(ui, palette, &format!("Не удалось: {err}"));
                            modal_footer(ui, palette, |ui| {
                                if style_button(ui, palette, "Повторить", ButtonKind::Primary)
                                {
                                    action = Some(UpdateAction::Recheck);
                                }
                                if style_button(ui, palette, "Закрыть", ButtonKind::Secondary)
                                {
                                    action = Some(UpdateAction::Close);
                                }
                            });
                        }
                    },
                )
                .inner
            },
        );
        self.updates.open = open;
        match action {
            Some(UpdateAction::Download { install, binary }) => {
                if let UpdatePhase::Available(available) = &self.updates.phase {
                    let url = available.url.clone();
                    let version = available.display_version();
                    let notes = available.notes.clone();
                    self.start_update_download(&url, install, binary, version, notes);
                }
            }
            Some(UpdateAction::Skip) => {
                if let UpdatePhase::Available(available) = &self.updates.phase {
                    let key = available.skip_key();
                    let version = available.display_version();
                    self.skipped_update = Some(key);
                    let _ = self.current_settings().save(&settings_path());
                    self.updates.phase = UpdatePhase::Idle;
                    self.updates.open = false;
                    self.set_status(format!("Версия {version} пропущена"), false);
                }
            }
            Some(UpdateAction::Recheck) => self.start_update_check(),
            Some(UpdateAction::OpenFolder(path)) => {
                let _ = std::process::Command::new("explorer")
                    .arg(format!("/select,{}", path.display()))
                    .spawn();
            }
            Some(UpdateAction::ApplyNow) => {
                let staged = if let UpdatePhase::Ready {
                    path,
                    binary,
                    install: true,
                } = &self.updates.phase
                {
                    Some((path.clone(), *binary))
                } else {
                    None
                };
                if let Some((path, binary)) = staged {
                    let result = if binary {
                        crate::update::apply_binary_update(&path)
                    } else {
                        crate::update::run_installer(&path)
                    };
                    match result {
                        Ok(()) => {
                            self.set_status(
                                if binary {
                                    "Бинарное обновление — приложение перезапустится"
                                } else {
                                    "Установщик запущен — приложение закроется для обновления"
                                },
                                false,
                            );
                            self.updates.open = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(err) => {
                            let message = if binary {
                                format!("Не удалось применить бинарник: {err}")
                            } else {
                                format!("Не удалось запустить установщик: {err}")
                            };
                            if let Some(modal) = self.progress.as_mut() {
                                let label = if modal.current_file.is_empty() {
                                    path.display().to_string()
                                } else {
                                    modal.current_file.clone()
                                };
                                modal.add_error(label, message.clone());
                            }
                            self.updates.phase = UpdatePhase::Error(message);
                            self.updates.open = true;
                        }
                    }
                }
            }
            Some(UpdateAction::ApplyLater) => {
                if matches!(self.updates.phase, UpdatePhase::Ready { install: true, .. }) {
                    self.updates.open = false;
                    self.set_status("Обновление отложено — файл остаётся скачанным", false);
                }
            }
            Some(UpdateAction::Close) => {
                self.updates.open = false;
            }
            _ => {}
        }
    }
}

/// Фоновая загрузка кодов из файлов/папки: CSV/TXT, PDF и изображения.
fn load_codes_worker(
    paths: Vec<PathBuf>,
    folder_hint: Option<PathBuf>,
    control: OperationControl,
    sender: std::sync::mpsc::Sender<LoadMessage>,
) {
    let total = paths.len();
    let bytes_total: u64 = paths
        .iter()
        .filter_map(|path| std::fs::metadata(path).ok())
        .map(|meta| meta.len())
        .sum();
    let mut codes: Vec<String> = Vec::new();
    let mut skipped = 0usize;
    let mut with_codes = 0usize;
    let mut csv_count = 0usize;
    let mut pdf_count = 0usize;
    let mut img_count = 0usize;
    let mut processed = 0usize;
    let mut failed = 0usize;
    let mut bytes_done = 0u64;
    let pdfium = pdfium_library().and_then(|library| bind_pdfium(&library).ok());

    for (index, path) in paths.iter().enumerate() {
        if !control.wait_if_paused() {
            let _ = sender.send(LoadMessage::Finished(LoadResult {
                canceled: true,
                codes: Vec::new(),
                paths,
                folder_hint,
                skipped,
                csv_count,
                pdf_count,
                img_count,
                with_codes,
                processed_files: processed,
                failed_files: failed,
                total_files: total,
            }));
            return;
        }
        let display = path.display().to_string();
        let _ = sender.send(LoadMessage::Progress {
            done: index,
            total,
            current: display.clone(),
            bytes_done,
            bytes_total,
        });
        let ext = path
            .extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let file_size = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        let mut file_codes: Vec<String> = Vec::new();
        let mut file_error: Option<String> = None;
        match ext.as_str() {
            "csv" | "txt" => {
                csv_count += 1;
                match std::fs::read_to_string(path) {
                    Ok(text) => {
                        let (found, bad) = split_zint_compatible(parse_csv_codes(&text));
                        skipped += bad.len();
                        file_codes = found;
                    }
                    Err(err) => {
                        file_error = Some(format!("не удалось прочитать: {err}"));
                    }
                }
            }
            "pdf" => {
                pdf_count += 1;
                match pdfium {
                    Some(pdfium) => {
                        let page_control = control.clone();
                        let result = decode_pdf_codes_with_control(
                            pdfium,
                            path,
                            300,
                            || !page_control.wait_if_paused(),
                            |page_no, page_total| {
                                let completed_pages = page_no.saturating_sub(1) as u64;
                                let pages_total = page_total.max(1) as u64;
                                let partial =
                                    file_size.saturating_mul(completed_pages) / pages_total;
                                let current = if page_total > 0 {
                                    format!("{display} — страница {page_no}/{page_total}")
                                } else {
                                    display.clone()
                                };
                                let _ = sender.send(LoadMessage::Progress {
                                    done: processed,
                                    total,
                                    current,
                                    bytes_done: bytes_done.saturating_add(partial.min(file_size)),
                                    bytes_total,
                                });
                            },
                        );
                        match result {
                            Ok(pages) => {
                                file_codes =
                                    pages.into_iter().flat_map(|page| page.codes).collect();
                                if file_codes.is_empty() && !control.is_canceled() {
                                    // Плотные DataMatrix на маленьких страницах могут
                                    // не распознаться с первого прохода 300 DPI.
                                    if let Ok(pages) = decode_pdf_codes_with_control(
                                        pdfium,
                                        path,
                                        600,
                                        || !page_control.wait_if_paused(),
                                        |_, _| {},
                                    ) {
                                        file_codes =
                                            pages.into_iter().flat_map(|page| page.codes).collect();
                                    }
                                }
                            }
                            Err(PdfCodesError::Canceled) => {}
                            Err(err) => {
                                file_error = Some(format!("не удалось прочитать PDF: {err}"));
                            }
                        }
                    }
                    None => {
                        file_error =
                            Some("не найден pdfium.dll или не удалось его загрузить".to_string());
                    }
                }
            }
            _ => {
                img_count += 1;
                match image::open(path) {
                    Ok(image) => match rxing::helpers::detect_multiple_in_image(image) {
                        Ok(found) => {
                            let mut page_codes: Vec<String> = found
                                .into_iter()
                                .filter(|item| {
                                    item.getBarcodeFormat() == &rxing::BarcodeFormat::DATA_MATRIX
                                })
                                .map(|item| item.getText().to_string())
                                .filter(|text| !text.is_empty())
                                .collect();
                            page_codes.dedup();
                            file_codes = page_codes;
                        }
                        Err(err) => {
                            file_error = Some(format!("не удалось распознать: {err}"));
                        }
                    },
                    Err(err) => {
                        file_error = Some(format!("не удалось открыть изображение: {err}"));
                    }
                }
            }
        }

        if control.is_canceled() {
            let _ = sender.send(LoadMessage::Finished(LoadResult {
                canceled: true,
                codes: Vec::new(),
                paths,
                folder_hint,
                skipped,
                csv_count,
                pdf_count,
                img_count,
                with_codes,
                processed_files: processed,
                failed_files: failed,
                total_files: total,
            }));
            return;
        }
        if let Some(reason) = file_error {
            failed += 1;
            let _ = sender.send(LoadMessage::Error {
                file: display,
                reason,
            });
        } else if file_codes.is_empty() {
            failed += 1;
            let _ = sender.send(LoadMessage::Error {
                file: display,
                reason: "в файле не обнаружено ни одного DataMatrix / кода маркировки. Проверьте качество сканирования (DPI ≥ 300) или выберите «Только DataMatrix».".to_string(),
            });
        } else {
            with_codes += 1;
            codes.extend(file_codes);
        }

        processed += 1;
        bytes_done += file_size;
        let next = paths
            .get(index + 1)
            .map(|next| next.display().to_string())
            .unwrap_or_default();
        let _ = sender.send(LoadMessage::Progress {
            done: processed,
            total,
            current: next,
            bytes_done,
            bytes_total,
        });
    }

    let canceled = control.is_canceled();
    codes.dedup();
    let _ = sender.send(LoadMessage::Finished(LoadResult {
        canceled,
        codes: if canceled { Vec::new() } else { codes },
        paths,
        folder_hint,
        skipped,
        csv_count,
        pdf_count,
        img_count,
        with_codes,
        processed_files: processed,
        failed_files: failed,
        total_files: total,
    }));
}

/// Имя итогового PDF: `dc_tools_<файлов>-merged_<ччммсс>-<ддммгггг>.pdf`.
fn merged_pdf_filename(file_count: usize, timestamp: chrono::NaiveDateTime) -> String {
    format!(
        "dc_tools_{file_count}-merged_{}-{}.pdf",
        timestamp.format("%H%M%S"),
        timestamp.format("%d%m%Y")
    )
}

const SUPPORT_HINT: &str = "Если ошибка повторяется — отправьте исходный файл и запись из журнала через «Справка → Сообщить об ошибке…» или в MAX.";

fn stage_error(stage: &str, why: &str, fix: &str) -> String {
    format!(
        "Этап «{stage}»: {}. Как исправить: {}. {SUPPORT_HINT}",
        why.trim().trim_end_matches('.'),
        fix.trim().trim_end_matches('.')
    )
}

fn code_preview(code: &str) -> String {
    let shown: String = code
        .chars()
        .map(|c| if c == '\u{1d}' { '|' } else { c })
        .collect();
    let mut chars = shown.chars();
    let preview: String = chars.by_ref().take(48).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

/// Открывает файл приложением, связанным с его расширением в Windows.
fn pdf_gtin_ok(code: &str) -> bool {
    let Some(rest) = code.strip_prefix("01") else {
        return false;
    };
    let gtin: String = rest.chars().take(14).collect();
    if gtin.chars().count() != 14 || !gtin.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let body: String = gtin.chars().take(13).collect();
    let actual = gtin.chars().nth(13).and_then(|c| c.to_digit(10));
    matches!(
        (check_digit(&body), actual),
        (Ok(expected), Some(actual)) if u32::from(expected) == actual
    )
}

fn pdf_is_codemark(code: &str) -> bool {
    code.starts_with("01") && validate_code_structure(code).is_empty()
}

fn pdf_preview_parts(code: &str) -> (String, String) {
    let mut gtin = String::new();
    let mut serial = String::new();
    if let Some(rest) = code.strip_prefix("01") {
        let take: String = rest.chars().take(14).collect();
        if take.chars().count() == 14 && take.chars().all(|c| c.is_ascii_digit()) {
            gtin = take;
            let after: String = rest.chars().skip(14).collect();
            if let Some(after_serial) = after.strip_prefix("21") {
                serial = after_serial
                    .split(GS)
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(24)
                    .collect();
            }
        }
    }
    (gtin, serial)
}

fn pdf_worker(
    library: PathBuf,
    jobs: Vec<(usize, PathBuf)>,
    output_dir: PathBuf,
    options: PdfJobOptions,
    control: OperationControl,
    sender: std::sync::mpsc::Sender<PdfMessage>,
) {
    let pdfium = match bind_pdfium(&library) {
        Ok(pdfium) => pdfium,
        Err(err) => {
            for (index, _) in jobs {
                let _ = sender.send(PdfMessage::Failed {
                    index,
                    error: format!("Ошибка pdfium: {err}"),
                    canceled: false,
                });
            }
            let _ = sender.send(PdfMessage::Finished { canceled: false });
            return;
        }
    };
    let mut canceled = false;
    for (index, path) in jobs {
        if control.is_canceled() {
            canceled = true;
            break;
        }
        let _ = sender.send(PdfMessage::Started {
            index,
            path: path.clone(),
        });
        let started = std::time::Instant::now();
        let progress_sender = sender.clone();
        let pages = decode_pdf_codes_range_with_control(
            pdfium,
            &path,
            options.dpi,
            options.page_range,
            || !control.wait_if_paused(),
            |page, pages| {
                let _ = progress_sender.send(PdfMessage::Progress { index, page, pages });
            },
        );
        let pages = match pages {
            Ok(pages) => pages,
            Err(PdfCodesError::Canceled) => {
                canceled = true;
                let _ = sender.send(PdfMessage::Failed {
                    index,
                    error: "Распознавание отменено".to_string(),
                    canceled: true,
                });
                break;
            }
            Err(err) => {
                let _ = sender.send(PdfMessage::Failed {
                    index,
                    error: format!("Ошибка чтения PDF: {err}"),
                    canceled: false,
                });
                continue;
            }
        };
        let recognized: usize = pages.iter().map(|page| page.codes.len()).sum();
        let mut seen: HashSet<String> = HashSet::new();
        let mut codes: Vec<String> = Vec::new();
        let mut per_page: Vec<(usize, usize)> = Vec::new();
        let mut empty_pages: Vec<usize> = Vec::new();
        let mut duplicates = 0usize;
        let mut gtin_invalid = 0usize;
        for page in &pages {
            let mut page_codes = 0usize;
            for code in &page.codes {
                let is_km = pdf_is_codemark(code);
                let keep = match options.extraction {
                    PdfExtractionKind::Auto => true,
                    PdfExtractionKind::DataMatrix => !is_km,
                    PdfExtractionKind::CodeMark => is_km,
                };
                if !keep {
                    continue;
                }
                let unique = seen.insert(code.clone());
                if !unique {
                    duplicates += 1;
                }
                if options.check_gtin && !pdf_gtin_ok(code) {
                    gtin_invalid += 1;
                }
                if !options.deduplicate || unique {
                    codes.push(code.clone());
                    page_codes += 1;
                }
            }
            per_page.push((page.page, page_codes));
            if page_codes == 0 {
                empty_pages.push(page.page);
            }
        }
        if codes.is_empty() {
            let error = if recognized == 0 {
                "DataMatrix в PDF не найдены".to_string()
            } else {
                "Коды не найдены после фильтрации".to_string()
            };
            let _ = sender.send(PdfMessage::Failed {
                index,
                error,
                canceled: false,
            });
            continue;
        }
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| "коды".to_string());
        let existing = output_dir.join(format!("{stem}.csv"));
        let overlap_file = existing.is_file().then_some(existing.clone());
        let overlap_count = overlap_file
            .as_ref()
            .and_then(|existing| std::fs::read_to_string(existing).ok())
            .map(|text| {
                let existing: HashSet<String> = parse_csv_codes(&text).into_iter().collect();
                codes.iter().filter(|code| existing.contains(*code)).count()
            })
            .unwrap_or(0);
        let target = unique_path(&existing);
        let written = match write_codes_csv(&target, &codes, Separator::Raw) {
            Ok(count) => count,
            Err(err) => {
                let _ = sender.send(PdfMessage::Failed {
                    index,
                    error: format!("Ошибка записи CSV: {err}"),
                    canceled: false,
                });
                continue;
            }
        };
        let result = PdfRunResult {
            file: path,
            csv: target,
            dpi: options.dpi,
            found: recognized,
            unique: seen.len(),
            written,
            duplicates,
            gtin_invalid,
            elapsed_ms: started.elapsed().as_millis(),
            per_page,
            empty_pages,
            codes,
            overlap_file,
            overlap_count,
            overlap_excluded: false,
        };
        let _ = sender.send(PdfMessage::Done {
            index,
            result: Box::new(result),
        });
    }
    let _ = sender.send(PdfMessage::Finished { canceled });
}

fn pdf_card<R>(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    title: &str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Frame::new()
        .fill(palette.card)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;
            if !title.is_empty() {
                ui.label(
                    egui::RichText::new(title)
                        .size(10.0)
                        .strong()
                        .color(palette.muted),
                );
            }
            add_contents(ui)
        })
        .inner
}

fn pdf_chip(ui: &mut egui::Ui, palette: &theme::Palette, text: &str, color: egui::Color32) {
    egui::Frame::new()
        .fill(palette.card_alt)
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(8.5).color(color));
        });
}

fn pdf_shorten(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn open_file_with_default_app(path: &std::path::Path) -> std::io::Result<()> {
    let mut command = std::process::Command::new("cmd");
    command.args(["/C", "start", ""]).arg(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command.spawn().map(|_| ())
}

/// Фоновая подготовка списка страниц и сборка итогового PDF.
fn merge_worker(
    library: PathBuf,
    paths: Vec<PathBuf>,
    target: PathBuf,
    label: LabelSize,
    control: OperationControl,
    sender: std::sync::mpsc::Sender<MergeMessage>,
) {
    let total = paths.len();
    let bytes_total: u64 = paths
        .iter()
        .filter_map(|path| std::fs::metadata(path).ok())
        .map(|meta| meta.len())
        .sum();
    let pdfium = match bind_pdfium(&library) {
        Ok(pdfium) => pdfium,
        Err(err) => {
            let _ = sender.send(MergeMessage::Error {
                file: "pdfium.dll".to_string(),
                reason: stage_error(
                    "Подготовка pdfium",
                    &format!("не удалось загрузить pdfium.dll: {err}"),
                    "переустановите DCTools или положите pdfium.dll рядом с DCTools-rust.exe",
                ),
            });
            let _ = sender.send(MergeMessage::Finished(MergeOutcome {
                canceled: false,
                pages: 0,
                path: None,
                processed_files: 0,
                failed_files: 1,
                total_files: total,
            }));
            return;
        }
    };
    let mut decoded_codes: Vec<DecodedCode> = Vec::new();
    let mut processed = 0usize;
    let mut failed = 0usize;
    let mut bytes_done = 0u64;

    for (index, path) in paths.iter().enumerate() {
        if !control.wait_if_paused() {
            let _ = sender.send(MergeMessage::Finished(MergeOutcome {
                canceled: true,
                pages: 0,
                path: None,
                processed_files: processed,
                failed_files: failed,
                total_files: total,
            }));
            return;
        }
        let display = path.display().to_string();
        let _ = sender.send(MergeMessage::Progress {
            done: index,
            total,
            current: format!("Распознавание: {display}"),
            bytes_done,
            bytes_total,
        });
        let file_size = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        match decode_pdf_codes_with_control(pdfium, path, 300, || control.is_canceled(), |_, _| {})
        {
            Ok(mut pages) => {
                pages.sort_by_key(|page| page.page);
                let mut found = 0usize;
                for page in pages {
                    for code in page.codes {
                        let code = code.trim().to_string();
                        if !code.is_empty() {
                            decoded_codes.push(DecodedCode {
                                file: display.clone(),
                                page: page.page,
                                code,
                            });
                            found += 1;
                        }
                    }
                }
                if found == 0 {
                    failed += 1;
                    let _ = sender.send(MergeMessage::Error {
                        file: display,
                        reason: stage_error(
                            "Распознавание PDF",
                            "на страницах файла не найдено ни одного кода DataMatrix",
                            "убедитесь, что это PDF с марками DataMatrix и страницы не повреждены; при необходимости перекачайте файл",
                        ),
                    });
                }
            }
            Err(PdfCodesError::Canceled) => {
                let _ = sender.send(MergeMessage::Finished(MergeOutcome {
                    canceled: true,
                    pages: 0,
                    path: None,
                    processed_files: processed,
                    failed_files: failed,
                    total_files: total,
                }));
                return;
            }
            Err(err) => {
                failed += 1;
                let _ = sender.send(MergeMessage::Error {
                    file: display,
                    reason: stage_error(
                        "Распознавание PDF",
                        &format!("не удалось прочитать или распознать файл: {err}"),
                        "убедитесь, что PDF открывается в просмотрщике, перекачайте файл; если файл повреждён — замените его",
                    ),
                });
            }
        }
        processed += 1;
        bytes_done += file_size;
        let next = paths
            .get(index + 1)
            .map(|next| next.display().to_string())
            .unwrap_or_default();
        let _ = sender.send(MergeMessage::Progress {
            done: processed,
            total,
            current: next,
            bytes_done,
            bytes_total,
        });
    }

    if control.is_canceled() {
        let _ = sender.send(MergeMessage::Finished(MergeOutcome {
            canceled: true,
            pages: 0,
            path: None,
            processed_files: processed,
            failed_files: failed,
            total_files: total,
        }));
        return;
    }
    if decoded_codes.is_empty() {
        let _ = sender.send(MergeMessage::Finished(MergeOutcome {
            canceled: false,
            pages: 0,
            path: None,
            processed_files: processed,
            failed_files: failed,
            total_files: total,
        }));
        return;
    }
    let Some(zint_path) = zint_exe() else {
        failed += 1;
        let _ = sender.send(MergeMessage::Error {
            file: "zint.exe".to_string(),
            reason: stage_error(
                "Сборка PDF",
                "не найден zint.exe — без него нельзя построить DataMatrix",
                "переустановите DCTools; если zint.exe уже есть рядом с DCTools-rust.exe, проверьте, что файл не заблокирован",
            ),
        });
        let _ = sender.send(MergeMessage::Finished(MergeOutcome {
            canceled: false,
            pages: 0,
            path: None,
            processed_files: processed,
            failed_files: failed,
            total_files: total,
        }));
        return;
    };
    let zint = Zint::new(zint_path);
    let options = SheetOptions {
        label_w_mm: label.width_mm,
        label_h_mm: label.height_mm,
        scale: dctools_labels::dm_scale_for(label.width_mm),
        show_code: false,
        code_pos: CodePos::Center,
        ..Default::default()
    };
    let mut items: Vec<LabelItem> = Vec::new();
    let mut origins: Vec<DecodedCode> = Vec::new();
    for decoded in decoded_codes {
        let zint_data = zint_data_for_label(&decoded.code, label.width_mm, label.height_mm);
        if let Some(problem) = zint_data_problem(&zint_data) {
            failed += 1;
            let _ = sender.send(MergeMessage::Error {
                file: format!("{} (стр. {})", decoded.file, decoded.page),
                reason: stage_error(
                    "Кодирование DataMatrix",
                    &format!(
                        "код «{}» не подходит для печати: {problem}",
                        code_preview(&decoded.code)
                    ),
                    "проверьте эту страницу в исходном PDF: марка повреждена или содержит нестандартный код; исправьте или замените исходный PDF",
                ),
            });
            continue;
        }
        origins.push(decoded.clone());
        items.push(LabelItem {
            code: decoded.code,
            ..Default::default()
        });
    }
    if items.is_empty() {
        let _ = sender.send(MergeMessage::Finished(MergeOutcome {
            canceled: false,
            pages: 0,
            path: None,
            processed_files: processed,
            failed_files: failed,
            total_files: total,
        }));
        return;
    }
    let _ = sender.send(MergeMessage::Progress {
        done: total,
        total,
        current: "Сборка итогового PDF…".to_string(),
        bytes_done: bytes_total,
        bytes_total,
    });
    match generate_sheet_pdf(&zint, &items, &target, &options) {
        Ok(pages) => {
            let _ = sender.send(MergeMessage::Finished(MergeOutcome {
                canceled: false,
                pages,
                path: Some(target),
                processed_files: processed,
                failed_files: failed,
                total_files: total,
            }));
        }
        Err(err) => {
            failed += 1;
            let (file, why, fix) = match &err {
                SheetError::Item {
                    index,
                    code,
                    reason,
                } => {
                    let file = origins
                        .get(index.saturating_sub(1))
                        .map(|origin| format!("{} (стр. {})", origin.file, origin.page))
                        .unwrap_or_else(|| target.display().to_string());
                    (
                        file,
                        format!("этикетка №{index} (код {code}): {reason}"),
                        "проверьте эту страницу в исходном PDF; если ошибка повторяется — пришлите исходный PDF в отчёт",
                    )
                }
                SheetError::Save(message) => (
                    target.display().to_string(),
                    format!("не удалось сохранить итоговый PDF: {message}"),
                    "проверьте свободное место и права на запись в папку вывода; закройте итоговый PDF, если он открыт",
                ),
                SheetError::Svg(message) => (
                    target.display().to_string(),
                    format!("не удалось преобразовать SVG DataMatrix: {message}"),
                    "обновите DCTools; если ошибка повторяется — пришлите исходный PDF в отчёт",
                ),
                other => (
                    target.display().to_string(),
                    format!("не удалось собрать итоговый PDF: {other}"),
                    "проверьте исходные PDF и свободное место в папке вывода; если ошибка повторяется — пришлите отчёт",
                ),
            };
            let _ = sender.send(MergeMessage::Error {
                file,
                reason: stage_error("Сборка PDF", &why, fix),
            });
            let _ = sender.send(MergeMessage::Finished(MergeOutcome {
                canceled: false,
                pages: 0,
                path: None,
                processed_files: processed,
                failed_files: failed,
                total_files: total,
            }));
        }
    }
}

/// Путь к файлу журнала событий рядом с настройками: `%APPDATA%\DCTools\DCTools_log.txt`.
fn log_file_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("DCTools").join("DCTools_log.txt")
}

/// Дописывает строку события в файловый журнал (если возможно).
fn append_event_log(line: &str) {
    let path = log_file_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    use std::io::Write;
    let mut fh = match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        Ok(fh) => fh,
        Err(_) => return,
    };
    let _ = writeln!(fh, "{line}");
}

/// Последние строки файла журнала для показа на вкладке «Журнал» после запуска.
fn recent_log_lines(max_lines: usize) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(log_file_path()) else {
        return Vec::new();
    };
    let lines: Vec<String> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect();
    if lines.len() > max_lines {
        lines[lines.len() - max_lines..].to_vec()
    } else {
        lines
    }
}

/// Записи журнала за выбранный день (`YYYY-MM-DD`): (время, текст).
fn log_lines_for_day(prefix: &str) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read_to_string(log_file_path()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for raw in text.lines() {
        let Some(rest) = raw.strip_prefix('[') else {
            continue;
        };
        let Some(end) = rest.find(']') else {
            continue;
        };
        let stamp = &rest[..end];
        if !stamp.starts_with(prefix) {
            continue;
        }
        out.push((stamp.to_string(), rest[end + 1..].trim().to_string()));
    }
    out
}

/// Окно «Отчёт о печати за день»: суммарная сводка + экспорт CSV/XLSX.
fn print_report_window(
    open: &mut bool,
    ctx: &egui::Context,
    palette: &theme::Palette,
    report: Option<&PrintReportData>,
) {
    let mut open_flag = *open;
    let mut close_after_save = false;
    let mut footer_error: Option<String> = None;
    crate::progress::show_modal(
        ctx,
        "modal_print_report",
        "Отчёт о печати за день",
        Some(&mut open_flag),
        |ui| {
            let Some(report) = report else {
                ui.label(note_text(
                    "Файл журнала ещё не создан или за сегодня нет записей.",
                    palette,
                ));
                modal_footer(ui, palette, |ui| {
                    if style_button(ui, palette, "Закрыть", ButtonKind::Primary) {
                        close_after_save = true;
                    }
                });
                return;
            };
            ui.label(value_text(format!("Отчёт о печати за {}", report.day)));
            ui.add_space(4.0);
            egui::Grid::new("print_report_stats")
                .num_columns(4)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    ui.label(hint_text("DataMatrix · ручная печать", palette));
                    ui.label(value_text(format!("{} шт.", report.total_dm)));
                    ui.label(hint_text("DataMatrix · авто из папки", palette));
                    ui.label(value_text(format!("{} шт.", report.total_auto)));
                    ui.end_row();
                    ui.label(hint_text("EAN-13 «Этикетка»", palette));
                    ui.label(value_text(format!("{} шт.", report.total_ean)));
                    ui.label(hint_text("Строк в журнале", palette));
                    ui.label(value_text(report.rows.len().to_string()));
                    ui.end_row();
                });
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(palette.accent_soft)
                .stroke(egui::Stroke::new(1.0_f32, palette.border))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Итого напечатано этикеток")
                                .size(13.0)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(total_text(format!("{} шт.", report.grand), palette));
                        });
                    });
                });
            modal_footer(ui, palette, |ui| {
                if style_button(ui, palette, "Сохранить CSV…", ButtonKind::Primary) {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name(format!("отчёт_печать_{}.csv", report.day))
                        .add_filter("CSV", &["csv"])
                        .save_file()
                    {
                        let mut content = "Время;Событие\n".to_string();
                        content.push_str(&format!(
                            "{};ИТОГО этикеток: {}\n",
                            report.day, report.grand
                        ));
                        for (stamp, text) in &report.rows {
                            content.push_str(&format!("{stamp};{text}\n"));
                        }
                        match std::fs::write(&path, content) {
                            Ok(()) => close_after_save = true,
                            Err(err) => footer_error = Some(format!("Ошибка CSV: {err}")),
                        }
                    }
                }
                if style_button(ui, palette, "Сохранить XLSX…", ButtonKind::Secondary) {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name(format!("отчёт_печать_{}.xlsx", report.day))
                        .add_filter("Excel", &["xlsx"])
                        .save_file()
                    {
                        let mut table = vec![
                            vec![format!("Отчёт о печати за {}", report.day), String::new()],
                            vec![String::new(), String::new()],
                            vec![
                                "Этикетки DataMatrix (ручная печать)".to_string(),
                                report.total_dm.to_string(),
                            ],
                            vec![
                                "Этикетки DataMatrix (авто из папки)".to_string(),
                                report.total_auto.to_string(),
                            ],
                            vec!["Этикетки EAN-13".to_string(), report.total_ean.to_string()],
                            vec!["ИТОГО этикеток".to_string(), report.grand.to_string()],
                            vec![String::new(), String::new()],
                            vec!["Время".to_string(), "Событие".to_string()],
                        ];
                        for (stamp, text) in &report.rows {
                            table.push(vec![stamp.clone(), text.clone()]);
                        }
                        let saved = dctools_convert::write_rows(&table)
                            .map_err(|err| err.to_string())
                            .and_then(|bytes| {
                                std::fs::write(&path, bytes).map_err(|err| err.to_string())
                            });
                        match saved {
                            Ok(()) => close_after_save = true,
                            Err(err) => footer_error = Some(format!("Ошибка XLSX: {err}")),
                        }
                    }
                }
                if style_button(ui, palette, "Закрыть", ButtonKind::Ghost) {
                    close_after_save = true;
                }
                if let Some(err) = footer_error.as_deref() {
                    let response = ui.add(
                        egui::Label::new(egui::RichText::new(err).size(12.0).color(palette.danger))
                            .truncate(),
                    );
                    response.on_hover_text(err);
                }
            });
        },
    );
    if close_after_save {
        open_flag = false;
    }
    *open = open_flag;
}

/// Окно «Журнал диагностики сканера»: текст отчёта, копирование и сохранение.
fn scanner_diag_window(
    open: &mut bool,
    ctx: &egui::Context,
    palette: &theme::Palette,
    text: Option<&str>,
) {
    let mut open_flag = *open;
    let mut close_after_save = false;
    crate::progress::show_modal(
        ctx,
        "modal_scanner_diag",
        "Журнал диагностики сканера",
        Some(&mut open_flag),
        |ui| {
            let Some(text) = text else {
                ui.label(note_text("Отчёт ещё не собран.", palette));
                modal_footer(ui, palette, |ui| {
                    if style_button(ui, palette, "Закрыть", ButtonKind::Primary) {
                        close_after_save = true;
                    }
                });
                return;
            };
            ui.horizontal(|ui| {
                ui.label(section_label_text("Отчёт диагностики", palette));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(hint_text(
                        format!("Символов: {}", text.chars().count()),
                        palette,
                    ));
                });
            });
            ui.add_space(4.0);
            let scroll_height = (ui.available_height() - MODAL_FOOTER_HEIGHT - 8.0).max(80.0);
            egui::Frame::new()
                .fill(palette.card_alt)
                .stroke(egui::Stroke::new(1.0_f32, palette.border))
                .corner_radius(6)
                .inner_margin(6)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("scanner_diag_scroll")
                        .auto_shrink([false, false])
                        .max_height((scroll_height - 12.0).max(60.0))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(text)
                                        .size(12.5)
                                        .monospace()
                                        .color(palette.text),
                                )
                                .selectable(true),
                            );
                        });
                });
            modal_footer(ui, palette, |ui| {
                if style_button(ui, palette, "Копировать", ButtonKind::Primary) {
                    ui.ctx().copy_text(text.to_string());
                }
                if style_button(ui, palette, "Сохранить…", ButtonKind::Secondary)
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("журнал_диагностики_сканера.txt")
                        .add_filter("Текст", &["txt"])
                        .save_file()
                    && std::fs::write(&path, text).is_ok()
                {
                    close_after_save = true;
                }
                if style_button(ui, palette, "Закрыть", ButtonKind::Ghost) {
                    close_after_save = true;
                }
            });
        },
    );
    if close_after_save {
        open_flag = false;
    }
    *open = open_flag;
}

impl DctoolsApp {
    fn show_notice(&mut self, text: impl Into<String>) {
        self.labels.notice_message = Some(text.into());
        self.labels.notice_deadline = Some(std::time::Instant::now() + Duration::from_secs(5));
    }

    fn notice(&mut self, ctx: &egui::Context) -> Option<String> {
        let deadline = self.labels.notice_deadline?;
        let now = std::time::Instant::now();
        if now >= deadline {
            self.labels.notice_message = None;
            self.labels.notice_deadline = None;
            return None;
        }
        ctx.request_repaint_after(deadline.saturating_duration_since(now));
        self.labels.notice_message.clone()
    }

    /// Скрывает алерт даты до следующей правки поля или смены формата.
    fn dismiss_date_alert(&mut self) {
        self.labels.date_alert_suppressed = true;
        self.labels.date_alert_message = None;
        self.labels.date_alert_deadline = None;
    }

    fn modal_open(&self) -> bool {
        self.show_about
            || self.show_feedback
            || self.updates.open
            || self.show_print_report
            || self.show_scanner_diag
            || self.show_source_files
            || self.show_recent_confirm
            || self.show_print_reset_confirm
            || self.print_confirm.is_some()
            || self.progress.is_some()
    }

    /// Собственный заголовок окна поверх всех панелей: логотип, заголовок,
    /// кнопки свернуть/развернуть/закрыть. Drag-зона перетаскивает окно.
    /// Как в HTML-макете: 30px, градиентная полоса, кнопки 38×30, текст 11.5px.
    fn render_title_bar(&mut self, ctx: &egui::Context, palette: &theme::Palette) {
        let mut close = false;
        let mut minimize = false;
        let mut toggle = false;
        let title_h = 30.0;
        let buttons_w = 114.0;
        let top_color = if palette.dark {
            egui::Color32::from_rgb(0x16, 0x1b, 0x25)
        } else {
            palette.card
        };
        let bottom_color = if palette.dark {
            egui::Color32::from_rgb(0x12, 0x16, 0x1f)
        } else {
            palette.panel
        };
        let nav_color = palette.text;
        egui::TopBottomPanel::top("title_bar")
            .resizable(false)
            .exact_height(title_h)
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::TRANSPARENT)
                    .inner_margin(egui::Margin::ZERO),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let total_w = ui.available_width();
                // Лёгкий вертикальный градиент: верх 1/3 чуть светлее.
                // Скруглённые верхние углы клипуют шапку по периметру окна.
                let max_rect = ui.max_rect();
                let separator_y = max_rect.top() + title_h * 0.33;
                ui.painter().rect_filled(
                    max_rect,
                    egui::CornerRadius {
                        nw: 10,
                        ne: 10,
                        sw: 0,
                        se: 0,
                    },
                    top_color,
                );
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(max_rect.left(), separator_y),
                        max_rect.max,
                    ),
                    egui::CornerRadius::ZERO,
                    bottom_color,
                );
                let drag_w = (total_w - buttons_w).max(120.0);
                let (drag_rect, response) = ui.allocate_exact_size(
                    egui::vec2(drag_w, title_h),
                    egui::Sense::click_and_drag(),
                );
                if response.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                let logo_len = 16.0;
                let logo_rect = egui::Rect::from_min_size(
                    egui::pos2(
                        drag_rect.left() + 8.0,
                        drag_rect.center().y - logo_len / 2.0,
                    ),
                    egui::vec2(logo_len, logo_len),
                );
                ui.put(logo_rect, theme::logo(logo_len));
                let title = format!(
                    "DC Tools {} — {}",
                    crate::display_version(),
                    self.tab.title()
                );
                let title_rect = egui::Rect::from_min_size(
                    egui::pos2(logo_rect.right() + 7.0, drag_rect.center().y - 9.0),
                    egui::vec2(drag_rect.right() - logo_rect.right() - 12.0, 18.0),
                );
                ui.painter().text(
                    title_rect.left_center(),
                    egui::Align2::LEFT_CENTER,
                    &title,
                    egui::FontId::proportional(11.5),
                    nav_color,
                );
                let btn_w = 38.0;
                let btn_h = 30.0;
                let buttons_rect = egui::Rect::from_min_size(
                    egui::pos2(drag_rect.right(), drag_rect.top()),
                    egui::vec2(buttons_w, btn_h),
                );
                let close_rect = egui::Rect::from_min_size(
                    egui::pos2(buttons_rect.right() - btn_w, buttons_rect.top()),
                    egui::vec2(btn_w, btn_h),
                );
                let toggle_rect = egui::Rect::from_min_size(
                    egui::pos2(buttons_rect.right() - 2.0 * btn_w, buttons_rect.top()),
                    egui::vec2(btn_w, btn_h),
                );
                let min_rect = egui::Rect::from_min_size(
                    egui::pos2(buttons_rect.right() - 3.0 * btn_w, buttons_rect.top()),
                    egui::vec2(btn_w, btn_h),
                );
                let response_min = ui.allocate_rect(min_rect, egui::Sense::click());
                if response_min.clicked() {
                    minimize = true;
                }
                if response_min.hovered() {
                    ui.painter().rect_filled(
                        min_rect,
                        0.0,
                        egui::Color32::from_rgb(0xff, 0xff, 0xff).linear_multiply(0.06),
                    );
                }
                let min_center = min_rect.center();
                ui.painter().line_segment(
                    [
                        egui::pos2(min_center.x - 5.0, min_center.y),
                        egui::pos2(min_center.x + 5.0, min_center.y),
                    ],
                    egui::Stroke::new(
                        1.2_f32,
                        if response_min.hovered() {
                            palette.text
                        } else {
                            nav_color
                        },
                    ),
                );
                response_min
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Свернуть");
                let response_toggle = ui.allocate_rect(toggle_rect, egui::Sense::click());
                if response_toggle.clicked() {
                    toggle = true;
                }
                if response_toggle.hovered() {
                    ui.painter().rect_filled(
                        toggle_rect,
                        0.0,
                        egui::Color32::from_rgb(0xff, 0xff, 0xff).linear_multiply(0.06),
                    );
                }
                if let Some(image) = theme::icon(
                    "square",
                    if response_toggle.hovered() {
                        palette.text
                    } else {
                        nav_color
                    },
                    11.0,
                ) {
                    ui.put(
                        egui::Rect::from_center_size(toggle_rect.center(), egui::vec2(11.0, 11.0)),
                        image,
                    );
                }
                response_toggle
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Развернуть / восстановить");
                let response_close = ui.allocate_rect(close_rect, egui::Sense::click());
                if response_close.clicked() {
                    close = true;
                }
                if response_close.hovered() {
                    ui.painter().rect_filled(
                        close_rect,
                        0.0,
                        egui::Color32::from_rgb(0xe1, 0x1d, 0x48),
                    );
                }
                if let Some(image) = theme::icon(
                    "x",
                    if response_close.hovered() {
                        egui::Color32::WHITE
                    } else {
                        nav_color
                    },
                    11.0,
                ) {
                    ui.put(
                        egui::Rect::from_center_size(close_rect.center(), egui::vec2(11.0, 11.0)),
                        image,
                    );
                }
                response_close
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Закрыть");
            });
        if minimize {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        if toggle {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(
                !ctx.input(|i| i.viewport().maximized.unwrap_or(false)),
            ));
        }
        if close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Тонкая разделительная линия по нижнему краю шапки.
        egui::TopBottomPanel::top("title_bar_separator")
            .resizable(false)
            .exact_height(1.0)
            .frame(
                egui::Frame::new()
                    .fill(palette.border)
                    .inner_margin(egui::Margin::symmetric(0, 0)),
            )
            .show(ctx, |_ui| {});
    }

    /// Текст и цвет плашки в свободной области шапки: ошибка/исправление даты
    /// приоритетнее, иначе предупреждение о мелкой этикетке для полного кода.
    fn header_alert(
        &mut self,
        ctx: &egui::Context,
        palette: &theme::Palette,
    ) -> Option<(String, egui::Color32, f32)> {
        if self.modal_open() {
            return None;
        }
        if let Some((message, color, ttl)) = self.date_alert(palette) {
            if !self.labels.date_alert_suppressed {
                let now = std::time::Instant::now();
                if self.labels.date_alert_message.as_deref() != Some(message.as_str())
                    || self.labels.date_alert_deadline.is_none()
                {
                    self.labels.date_alert_message = Some(message.clone());
                    self.labels.date_alert_deadline = Some(now + ttl);
                }
                let deadline = self.labels.date_alert_deadline.unwrap_or(now + ttl);
                if now >= deadline {
                    self.dismiss_date_alert();
                } else {
                    ctx.request_repaint_after(deadline.saturating_duration_since(now));
                    return Some((message, color, 1.0));
                }
            }
        } else {
            self.labels.date_alert_message = None;
            self.labels.date_alert_deadline = None;
            self.labels.date_alert_suppressed = false;
        }
        if let Some(message) = self.notice(ctx) {
            return Some((message, palette.accent, 1.0));
        }
        None
    }

    fn labels_warning(&mut self, _ctx: &egui::Context) -> Option<(String, f32)> {
        if !self.labels_size_warning_active() {
            return None;
        }
        Some((
            "AI 92: для полного кода рекомендуемый размер этикетки — от 20×20 мм. Меньше может не считаться сканером.".to_string(),
            1.0,
        ))
    }

    /// Текст и цвет алерта даты: красный при ошибке, зелёный «Исправлено!» —
    /// пока пользователь не начал править поле. Возвращает время жизни плашки.
    fn date_alert(&self, palette: &theme::Palette) -> Option<(String, egui::Color32, Duration)> {
        if !self.labels.prod_date_error.is_empty() {
            Some((
                format!("Дата производства: {}", self.labels.prod_date_error),
                palette.danger,
                DATE_ALERT_TTL,
            ))
        } else if !self.labels.exp_date_error.is_empty() {
            Some((
                format!("Годен до: {}", self.labels.exp_date_error),
                palette.danger,
                DATE_ALERT_TTL,
            ))
        } else if self.labels.date_alert_active && self.labels.date_format_changed {
            Some(("Исправлено!".to_string(), palette.success, DATE_FIXED_TTL))
        } else {
            None
        }
    }

    #[allow(dead_code)]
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
        let palette = self.skin.palette();
        let available = (ui.available_width() - 14.0).max(0.0);
        let gap = 8.0;
        let right_w = metrics::RIGHT_PANEL_WIDTH;
        let two_col = available >= 600.0;
        let left_w = if two_col {
            (available - right_w - gap).max(0.0)
        } else {
            available
        };
        let before = self.single_fields_snapshot();
        screen_header(
            ui,
            &palette,
            available,
            "Этикетка",
            "Одна этикетка: заполните поля и код маркировки",
        );
        let body_h = ui.available_height();
        if two_col {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                scroll_column(ui, "single_left_scroll", left_w, body_h, |ui| {
                    self.single_left_column(ui, &palette, left_w);
                });
                fixed_column(ui, right_w, body_h, |ui| {
                    self.single_right_column(ui, &palette, right_w);
                });
            });
        } else {
            egui::ScrollArea::vertical()
                .id_salt("single_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.single_left_column(ui, &palette, left_w);
                    ui.add_space(10.0);
                    self.single_right_column(ui, &palette, available);
                });
        }
        if before != self.single_fields_snapshot() {
            self.status = "Готово к работе".to_string();
            self.is_error = false;
        }
    }

    fn single_fields_snapshot(&self) -> [String; 6] {
        [
            self.single.code.clone(),
            self.single.heading.clone(),
            self.single.price.clone(),
            self.single.production_date.clone(),
            self.single.expiry.clone(),
            self.single.batch.clone(),
        ]
    }

    fn single_clear_fields(&mut self) {
        self.single.code.clear();
        self.single.heading.clear();
        self.single.price.clear();
        self.single.production_date.clear();
        self.single.expiry.clear();
        self.single.batch.clear();
        self.status = "Готово к работе".to_string();
        self.is_error = false;
    }

    fn single_left_column(&mut self, ui: &mut egui::Ui, palette: &theme::Palette, width: f32) {
        let focus_batch = take_batch_focus(ui.ctx());
        ui.scope_builder(
            egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_max_width(width);
                ui.spacing_mut().item_spacing.y = 6.0;
                let card_w = (width - 18.0).max(120.0);
                let col_gap = 6.0;
                let col_w = ((card_w - col_gap) / 2.0).max(90.0);
                let col3_w = ((card_w - 2.0 * col_gap) / 3.0).max(70.0);

                settings_card(
                    ui,
                    palette,
                    "Код и формат",
                    Some("DataMatrix / GS1"),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = col_gap;
                            ui.vertical(|ui| {
                                ui.set_width(col_w);
                                ui.label(field_label_text("Размер, мм", palette));
                                icon_combo(ui, palette, "ruler", col_w, |ui| {
                                    egui::ComboBox::from_id_salt("single_size")
                                        .selected_text(self.single.size.clone())
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            for size in SINGLE_SIZES {
                                                ui.selectable_value(
                                                    &mut self.single.size,
                                                    (*size).to_string(),
                                                    *size,
                                                );
                                            }
                                        });
                                });
                            });
                            ui.vertical(|ui| {
                                ui.set_width(col_w);
                                ui.label(field_label_text("Расположение кода", palette));
                                let pos_labels = [
                                    (CodePos::Center, "По центру"),
                                    (CodePos::Top, "Сверху"),
                                    (CodePos::Bottom, "Снизу"),
                                ];
                                let selected_label = pos_labels
                                    .iter()
                                    .find(|(pos, _)| *pos == self.single.code_pos)
                                    .map(|(_, label)| *label)
                                    .unwrap_or("По центру");
                                icon_combo(ui, palette, "grid-2x2", col_w, |ui| {
                                    egui::ComboBox::from_id_salt("single_code_pos")
                                        .selected_text(selected_label)
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            for (pos, label) in pos_labels {
                                                ui.selectable_value(
                                                    &mut self.single.code_pos,
                                                    pos,
                                                    label,
                                                );
                                            }
                                        });
                                });
                            });
                        });
                        ui.add_space(6.0);
                        labeled_field(ui, palette, "Код маркировки", card_w, |ui| {
                            mono_text_field_hint(
                                ui,
                                &mut self.single.code,
                                card_w,
                                "Вставьте или отсканируйте код: 0104620753720244...",
                            );
                        });
                        ui.add_space(6.0);
                        ui.checkbox(&mut self.single.show_code, "Печатать код под меткой");
                    },
                );

                settings_card(
                    ui,
                    palette,
                    "Данные этикетки",
                    Some("Наименование, цена, сроки"),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = col_gap;
                            labeled_field(ui, palette, "Наименование", col_w, |ui| {
                                text_field_max_hint(
                                    ui,
                                    &mut self.single.heading,
                                    col_w,
                                    None,
                                    Some("Например: Крем для рук 50 мл"),
                                );
                            });
                            labeled_field(ui, palette, "Цена / EAN", col_w, |ui| {
                                text_field_max_hint(
                                    ui,
                                    &mut self.single.price,
                                    col_w,
                                    None,
                                    Some("299.00 / 04620753720244"),
                                );
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = col_gap;
                            labeled_field(
                                ui,
                                palette,
                                "Дата производства",
                                col3_w,
                                |ui| {
                                    icon_text_field_hint(
                                        ui,
                                        palette,
                                        &mut self.single.production_date,
                                        col3_w,
                                        "calendar",
                                        "ММ.ГГГГ",
                                    );
                                },
                            );
                            labeled_field(ui, palette, "Годен до", col3_w, |ui| {
                                icon_text_field_hint(
                                    ui,
                                    palette,
                                    &mut self.single.expiry,
                                    col3_w,
                                    "calendar",
                                    "ММ.ГГГГ",
                                );
                            });
                            labeled_field(ui, palette, "Партия", col3_w, |ui| {
                                let max = field_max_chars(ui, col3_w);
                                text_field_max_hint_focus(
                                    ui,
                                    &mut self.single.batch,
                                    col3_w,
                                    Some(max),
                                    Some("LOT-2026-01"),
                                    "single_batch_input",
                                    focus_batch,
                                );
                            });
                        });
                    },
                );

                settings_card(
                    ui,
                    palette,
                    "Сохранение",
                    Some("PDF-файл"),
                    |ui| {
                        folder_field(
                            ui,
                            palette,
                            "Путь для сохранения",
                            card_w,
                            &mut self.single.output_dir,
                        );
                    },
                );
            },
        );
    }

    fn single_right_column(&mut self, ui: &mut egui::Ui, palette: &theme::Palette, width: f32) {
        ui.scope_builder(
            egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_max_width(width);
                ui.spacing_mut().item_spacing.y = 6.0;
                let size = self.single.size.clone();
                let (w_mm, h_mm) = parse_label_size(&size);
                let warn = w_mm.min(h_mm) < FULL_CODE_MIN_SIDE_MM;
                settings_card(ui, palette, "Предпросмотр", None, |ui| {
                    let stage_fill = if palette.dark {
                        egui::Color32::from_rgb(0x0e, 0x12, 0x18)
                    } else {
                        palette.field
                    };
                    egui::Frame::new()
                        .fill(stage_fill)
                        .stroke(egui::Stroke::new(1.0_f32, palette.border))
                        .corner_radius(egui::CornerRadius::same(5))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            preview_viewport(ui, |ui| {
                                let preview_w = preview_fit_width(w_mm, h_mm);
                                let key = self.single_preview_key();
                                let texture =
                                    self.preview_pdf_texture(ui.ctx(), "single", key, |app| {
                                        app.single_preview_pdf()
                                    });
                                if let Some(texture) = texture {
                                    pdf_preview_image(ui, palette, &texture, preview_w);
                                } else {
                                    let preview_data = self.single.preview();
                                    let code = preview_data.code.clone();
                                    let dm = code
                                        .as_deref()
                                        .and_then(|code| self.preview_dm(ui.ctx(), code, &size));
                                    label_preview(
                                        ui,
                                        palette,
                                        &preview_data,
                                        preview_w,
                                        dm.as_ref(),
                                    );
                                }
                            });
                        });
                    ui.add_space(2.0);
                    let orientation = if self.prefs.pdf_orientation.is_empty() {
                        "Книжная"
                    } else {
                        self.prefs.pdf_orientation.as_str()
                    };
                    preview_footer(ui, palette, "1 этикетка / стр.", orientation, &size, warn);
                });
                settings_card(ui, palette, "Действия", None, |ui| {
                    let full_w = ui.available_width();
                    if compact_action_button(
                        ui,
                        palette,
                        "Сгенерировать PDF",
                        full_w,
                        true,
                        Some("download"),
                    )
                    .clicked()
                    {
                        self.single_generate();
                    }
                    ui.add_space(4.0);
                    ui.columns(2, |cols| {
                        let w = cols[0].available_width();
                        if compact_action_button(
                            &mut cols[0],
                            palette,
                            "Печать",
                            w,
                            false,
                            Some("printer"),
                        )
                        .clicked()
                        {
                            self.open_print_confirm();
                        }
                        if compact_action_button(
                            &mut cols[1],
                            palette,
                            "Папка",
                            w,
                            false,
                            Some("folder-open"),
                        )
                        .clicked()
                        {
                            self.open_output_dir();
                        }
                    });
                    ui.add_space(4.0);
                    let (line, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 1.0),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(line, 0, palette.border);
                    ui.add_space(4.0);
                    if utility_action_button(ui, palette, "Очистить поля", full_w).clicked()
                    {
                        self.single_clear_fields();
                    }
                });
            },
        );
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui) {
        let palette = self.skin.palette();
        let ctx = ui.ctx().clone();
        let categories = [
            ("Общие", "settings"),
            ("Печать", "printer"),
            ("Этикетка", "grid-2x2"),
            ("Экспорт PDF", "file-text"),
            ("Проверка", "check"),
            ("Сканер", "scan-line"),
            ("Пути и папки", "folder"),
            ("Журнал", "scroll-text"),
            ("Обновления", "download"),
            ("О программе", "circle-question-mark"),
            ("Автоматизация", "settings-2"),
        ];
        let mut changed = false;
        screen_header(ui, &palette, ui.available_width(), "Настройки", "");
        let body_h = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(180.0);
                ui.set_max_height(body_h);
                ui.spacing_mut().item_spacing.y = 3.0;
                egui::ScrollArea::vertical()
                    .id_salt("settings_categories_scroll")
                    .max_height((ui.available_height() - 4.0).max(80.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (idx, (title, icon)) in categories.iter().enumerate() {
                            if settings_category_item(
                                ui,
                                &palette,
                                icon,
                                title,
                                self.settings_tab == idx,
                            ) {
                                self.settings_tab = idx;
                            }
                        }
                    });
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.set_max_height(body_h);
                let footer_h = if self.settings_tab == 0 || self.settings_tab == SETTINGS_TAB_PRINT
                {
                    38.0
                } else {
                    0.0
                };
                let scroll_h = (body_h - footer_h - 2.0).max(120.0);
                egui::ScrollArea::vertical()
                    .id_salt("settings_scroll")
                    .max_height(scroll_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 10.0;
                        let p = &palette;
                        changed |= match self.settings_tab {
                            0 => self.settings_general_ui(ui, p, &ctx),
                            SETTINGS_TAB_PRINT => self.settings_print_ui(ui, p),
                            2 => self.settings_label_ui(ui, p),
                            3 => self.settings_pdf_ui(ui, p),
                            4 => self.settings_validate_ui(ui, p),
                            5 => self.settings_scanner_ui(ui, p),
                            6 => self.settings_paths_ui(ui, p),
                            7 => self.settings_log_ui(ui, p),
                            8 => self.settings_updates_ui(ui, p),
                            9 => self.settings_about_ui(ui, p, &ctx),
                            _ => self.settings_automation_ui(ui, p),
                        };
                        if self.settings_tab != 0 && self.settings_tab != SETTINGS_TAB_PRINT {
                            ui.add_space(4.0);
                            ui.label(hint_text("Изменения применяются сразу", p));
                        }
                    });
                if self.settings_tab == 0 {
                    changed |= self.settings_general_footer(ui, &palette, &ctx);
                } else if self.settings_tab == SETTINGS_TAB_PRINT {
                    changed |= self.settings_print_footer(ui, &palette);
                }
            });
        });
        if changed {
            let _ = self.current_settings().save(&settings_path());
            self.set_status("Настройки сохранены", false);
        }
    }

    fn settings_general_ui(
        &mut self,
        ui: &mut egui::Ui,
        palette: &theme::Palette,
        ctx: &egui::Context,
    ) -> bool {
        let mut changed = false;
        ui.spacing_mut().item_spacing.y = 4.0;
        let mut scale_picked = metrics::normalize_scale(self.prefs.interface_scale);
        settings_card_tight(
            ui,
            palette,
            "Интерфейс",
            Some("Схема, язык и старт"),
            |ui| {
                let mut picked = self.skin;
                settings_row(
                    ui,
                    palette,
                    "Тема",
                    Some("Цветовая схема приложения"),
                    |ui| {
                        egui::ComboBox::from_id_salt("set_skin")
                            .selected_text(picked.title())
                            .width(172.0)
                            .show_ui(ui, |ui| {
                                for skin in Skin::ALL {
                                    ui.selectable_value(&mut picked, skin, skin.title());
                                }
                            });
                    },
                );
                if picked != self.skin {
                    self.skin = picked;
                    self.auto_theme = false;
                    theme::apply(ctx, picked);
                    changed = true;
                }
                let mut auto = self.auto_theme;
                settings_row(
                    ui,
                    palette,
                    "Авто-тема (по времени суток)",
                    Some("Ночью — тёмная, днём — светлая"),
                    |ui| {
                        changed |= settings_toggle(ui, palette, &mut auto);
                    },
                );
                if auto != self.auto_theme {
                    self.auto_theme = auto;
                    if auto {
                        self.apply_auto_theme(ctx);
                    }
                    changed = true;
                }
                settings_row(
                    ui,
                    palette,
                    "Масштаб интерфейса",
                    Some("70–130% · шаг 10% · 100% — базовый, 110% — как было"),
                    |ui| {
                        changed |= interface_scale_control(ui, palette, &mut scale_picked);
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Язык",
                    Some("Язык интерфейса"),
                    |ui| {
                        changed |= settings_combo(
                            ui,
                            "set_lang",
                            &mut self.prefs.language,
                            &["Русский", "English"],
                        );
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Стартовый экран",
                    Some("Что открывать при запуске"),
                    |ui| {
                        changed |= settings_combo(
                            ui,
                            "set_start",
                            &mut self.prefs.start_screen,
                            &[
                                "Этикетки DataMatrix",
                                "Этикетка",
                                "Быстрый DataMatrix",
                                "Сканер",
                                "PDF → CSV",
                                "Объединение PDF",
                                "Конвертер",
                                "Журнал",
                            ],
                        );
                    },
                );
            },
        );
        if scale_picked != metrics::normalize_scale(self.prefs.interface_scale) {
            self.set_interface_scale(ctx, scale_picked);
            changed = true;
        }
        settings_card_tight(ui, palette, "Поведение", None, |ui| {
            settings_row(
                ui,
                palette,
                "Проверять обновления при запуске",
                Some("Тихая проверка новой версии"),
                |ui| {
                    changed |= settings_toggle(ui, palette, &mut self.prefs.check_updates_on_start);
                },
            );
            settings_row(
                ui,
                palette,
                "Подтверждать закрытие",
                Some("Запрос, если есть несохранённые данные"),
                |ui| {
                    changed |= settings_toggle(ui, palette, &mut self.prefs.confirm_on_close);
                },
            );
            settings_row(
                ui,
                palette,
                "Восстанавливать последний экран",
                Some("Запоминать раздел и открытые файлы"),
                |ui| {
                    changed |= settings_toggle(ui, palette, &mut self.prefs.restore_last_screen);
                },
            );
            settings_row(
                ui,
                palette,
                "Показывать подсказки при первом запуске",
                Some("Онбординг и туториал по разделам"),
                |ui| {
                    changed |= settings_toggle(ui, palette, &mut self.prefs.show_onboarding_hints);
                },
            );
        });
        changed
    }

    fn settings_print_ui(&mut self, ui: &mut egui::Ui, palette: &theme::Palette) -> bool {
        let mut changed = false;
        ui.spacing_mut().item_spacing.y = 8.0;
        if !self.printers_loaded {
            self.printers = printing::available_printers();
            self.printers_loaded = true;
        }
        let printers = self.printers.clone();
        let default_printer = printing::default_printer();
        let default_label = match default_printer.as_deref() {
            Some(name) => format!("Как в Windows — {name}"),
            None => "Как в Windows".to_string(),
        };
        let mut refresh_printers = false;
        let mut test_print = false;

        // Карточка 1: принтер, способ печати и его статус.
        settings_card_tight(
            ui,
            palette,
            "Принтер",
            Some("Куда печатать по кнопке «Печать»"),
            |ui| {
                settings_row(
                    ui,
                    palette,
                    "Принтер для этикеток",
                    Some("Пусто — принтер Windows по умолчанию"),
                    |ui| {
                        let selected = if self.prefs.label_printer.trim().is_empty() {
                            default_label.clone()
                        } else {
                            self.prefs.label_printer.clone()
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let combo = egui::ComboBox::from_id_salt("set_label_printer")
                                .selected_text(selected.clone())
                                .width(320.0)
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_label(
                                            self.prefs.label_printer.is_empty(),
                                            default_label.as_str(),
                                        )
                                        .clicked()
                                    {
                                        self.prefs.label_printer.clear();
                                        changed = true;
                                    }
                                    for printer in &printers {
                                        if ui
                                            .selectable_label(
                                                self.prefs.label_printer == *printer,
                                                printer,
                                            )
                                            .clicked()
                                        {
                                            self.prefs.label_printer = printer.clone();
                                            changed = true;
                                        }
                                    }
                                });
                            combo.response.on_hover_text(selected);
                            if print_refresh_button(ui, palette).clicked() {
                                refresh_printers = true;
                            }
                        });
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Способ печати",
                    Some("Диалог Windows или сразу на принтер без подтверждения"),
                    |ui| {
                        changed |= print_mode_segment(ui, palette, &mut self.prefs.print_mode);
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Статус принтера",
                    Some("Текущее состояние выбранного устройства"),
                    |ui| {
                        let (kind, text) = printer_status(
                            &self.prefs.label_printer,
                            &printers,
                            default_printer.as_deref(),
                        );
                        settings_status_pill(ui, palette, kind, text);
                    },
                );
            },
        );

        // Карточка 2: параметры задания.
        settings_card_tight(
            ui,
            palette,
            "Параметры задания",
            Some("Копии, ориентация, калибровка"),
            |ui| {
                settings_row(
                    ui,
                    palette,
                    "Количество копий",
                    Some("Сколько экземпляров печатать по умолчанию"),
                    |ui| {
                        changed |= print_copies_input(ui, palette, &mut self.prefs.print_copies);
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Ориентация",
                    Some("Авто — по ориентации этикетки (30×20 — альбомная)"),
                    |ui| {
                        changed |=
                            print_orientation_combo(ui, palette, &mut self.prefs.print_orientation);
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Смещение печати",
                    Some("Калибровка термопринтера: сдвиг по X и Y, мм"),
                    |ui| {
                        changed |= print_offset_input(
                            ui,
                            palette,
                            "X",
                            "print_offset_x",
                            &mut self.prefs.print_offset_x_mm,
                        );
                        changed |= print_offset_input(
                            ui,
                            palette,
                            "Y",
                            "print_offset_y",
                            &mut self.prefs.print_offset_y_mm,
                        );
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Вписать в размер этикетки",
                    Some("Масштабировать PDF под рулон, если размеры не совпали"),
                    |ui| {
                        changed |= print_checkbox(ui, palette, &mut self.prefs.print_fit_to_label);
                    },
                );
            },
        );

        // Карточка 3: проверка печати и поведение после неё.
        settings_card_tight(
            ui,
            palette,
            "Проверка и поведение",
            Some("Тестовая печать"),
            |ui| {
                settings_row(
                    ui,
                    palette,
                    "Пробная печать",
                    Some("Отправить тестовую этикетку 30×20 с EAN-13 на выбранный принтер"),
                    |ui| {
                        if style_button_with_icon(
                            ui,
                            palette,
                            "Пробная печать",
                            ButtonKind::Secondary,
                            Some("printer"),
                            true,
                        )
                        .clicked()
                        {
                            test_print = true;
                        }
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "После печати",
                    Some("Что делать после успешной отправки задания"),
                    |ui| {
                        changed |= print_after_combo(ui, palette, &mut self.prefs.print_after);
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Показывать прогресс печати",
                    Some("Окно со статусом отправки задания на принтер"),
                    |ui| {
                        changed |= print_checkbox(ui, palette, &mut self.prefs.print_show_progress);
                    },
                );
            },
        );

        if refresh_printers {
            self.printers = printing::available_printers();
            self.printers_loaded = true;
            self.set_status("Список принтеров обновлён", false);
        }
        if test_print {
            self.print_test_label();
        }
        changed
    }

    fn reset_print_settings(&mut self) {
        self.prefs.reset_print_prefs();
        self.printers_loaded = false;
        let _ = self.current_settings().save(&settings_path());
        self.set_status("Настройки печати сброшены", false);
    }

    fn settings_print_footer(&mut self, ui: &mut egui::Ui, palette: &theme::Palette) -> bool {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 0, palette.card);
        ui.painter().line_segment(
            [rect.left_top(), rect.right_top()],
            egui::Stroke::new(1.0_f32, palette.border),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(
                    rect.shrink2(egui::vec2(10.0, 0.0))
                        .shrink2(egui::vec2(0.0, 2.0)),
                )
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        child.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(icon) = theme::icon("check", palette.success, 12.0) {
                ui.add(icon);
            }
            ui.label(
                egui::RichText::new("Изменения применяются сразу")
                    .size(9.5)
                    .color(palette.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if print_footer_reset_button(ui, palette, "Сбросить настройки печати")
                {
                    self.show_print_reset_confirm = true;
                }
            });
        });
        false
    }

    fn print_reset_confirm_window(&mut self, ctx: &egui::Context, palette: &theme::Palette) {
        let mut open = self.show_print_reset_confirm;
        let mut confirm = false;
        let mut cancel = false;
        crate::progress::show_modal(
            ctx,
            "modal_print_reset",
            "Сбросить настройки печати",
            Some(&mut open),
            |ui| {
                ui.label(value_text("Сбросить настройки экрана «Печать»?"));
                ui.add_space(4.0);
                ui.label(hint_text(
                    "Будут восстановлены принтер, способ печати, копии, ориентация, смещение и поведение после печати. Остальные настройки не изменятся.",
                    palette,
                ));
                modal_footer(ui, palette, |ui| {
                    if style_button(ui, palette, "Сбросить", ButtonKind::Primary) {
                        confirm = true;
                    }
                    if style_button(ui, palette, "Отмена", ButtonKind::Ghost) {
                        cancel = true;
                    }
                });
            },
        );
        if confirm || cancel {
            open = false;
        }
        if confirm {
            self.reset_print_settings();
        }
        self.show_print_reset_confirm = open;
    }

    fn print_test_label(&mut self) {
        let Some(zint_path) = zint_exe() else {
            self.set_status("Не найден zint.exe — положите его рядом с программой", true);
            return;
        };
        let zint = Zint::new(zint_path);
        let options = SheetOptions {
            label_w_mm: 30.0,
            label_h_mm: 20.0,
            scale: dctools_labels::dm_scale_for(30.0),
            show_code: false,
            ..Default::default()
        };
        let item = LabelItem {
            code: "4620753720244".to_string(),
            heading: Some("Тестовая этикетка".to_string()),
            price: None,
            production_date: None,
            expiry: None,
            batch: None,
        };
        let target = unique_path(&std::env::temp_dir().join("dctools-test-label.pdf"));
        if let Err(err) = generate_sheet_pdf(&zint, &[item], &target, &options) {
            self.set_status(
                format!("Не удалось подготовить пробную печать: {err}"),
                true,
            );
            return;
        }
        let Some(printer) = self.resolve_label_printer() else {
            return;
        };
        self.start_print_job(printer, target);
    }

    fn settings_general_footer(
        &mut self,
        ui: &mut egui::Ui,
        palette: &theme::Palette,
        ctx: &egui::Context,
    ) -> bool {
        let mut changed = false;
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 0, palette.card);
        ui.painter().line_segment(
            [rect.left_top(), rect.right_top()],
            egui::Stroke::new(1.0_f32, palette.border),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(egui::vec2(0.0, 2.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        child.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(icon) = theme::icon("check", palette.success, 12.0) {
                ui.add(icon);
            }
            ui.label(
                egui::RichText::new("Изменения применяются сразу")
                    .size(9.5)
                    .color(palette.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if style_button(ui, palette, "Сбросить до умолчаний", ButtonKind::Ghost)
                {
                    self.reset_all_settings(ctx);
                    changed = false;
                }
                if style_button(ui, palette, "Автомониторинг → Настроить", ButtonKind::Ghost)
                {
                    self.settings_tab = SETTINGS_TAB_AUTOMATION;
                }
            });
        });
        changed
    }

    fn settings_automation_ui(&mut self, ui: &mut egui::Ui, palette: &theme::Palette) -> bool {
        let running = self
            .watch
            .handle
            .as_ref()
            .is_some_and(|handle| !handle.is_finished());
        let has_folder = self.watch.selected_folder.is_some() || self.watch.folder.is_some();
        let folder_text = self
            .watch
            .selected_folder
            .as_ref()
            .or(self.watch.folder.as_ref())
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "Папка не выбрана".to_string());
        let status_text = if running {
            "Работает"
        } else {
            "Остановлен"
        };
        let mut changed = false;
        settings_card_right(
            ui,
            palette,
            "Автомониторинг папки",
            4,
            |ui| scanner_status_pill(ui, palette, running, status_text),
            |ui| {
                settings_row(
                    ui,
                    palette,
                    "Папка наблюдения",
                    Some("Новые PDF → автоматически PDF → CSV"),
                    |ui| {
                        if !running
                            && style_button(ui, palette, "Выбрать…", ButtonKind::Secondary)
                            && let Some(path) = rfd::FileDialog::new().pick_folder()
                        {
                            self.watch.selected_folder = Some(path);
                            changed = true;
                        }
                        if has_folder || running {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&folder_text)
                                        .size(10.5)
                                        .color(palette.text),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&folder_text);
                        } else {
                            ui.label(
                                egui::RichText::new("не выбрана")
                                    .size(10.5)
                                    .color(palette.muted),
                            );
                        }
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Запуск",
                    Some("Один переключатель вместо двух кнопок «Стоп/Запустить»"),
                    |ui| {
                        if running {
                            if style_button(ui, palette, "Остановить", ButtonKind::Secondary)
                            {
                                self.stop_watch();
                                changed = true;
                            }
                        } else if style_button(ui, palette, "Запустить", ButtonKind::Secondary)
                        {
                            if let Some(folder) = self
                                .watch
                                .selected_folder
                                .clone()
                                .or_else(|| self.watch.folder.clone())
                            {
                                self.start_watch_folder(folder);
                            } else {
                                self.start_watch_dialog();
                            }
                            changed = true;
                        }
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Состояние",
                    Some("События мониторинга отображаются в «Журнале»"),
                    |ui| {
                        ui.label(
                            egui::RichText::new(status_text)
                                .size(10.5)
                                .color(palette.text),
                        );
                    },
                );
            },
        );
        ui.add_space(4.0);
        ui.label(hint_text(
            "Мониторинг использует существующую обработку новых PDF → CSV; статистика обработанных файлов не ведётся.",
            palette,
        ));
        changed
    }

    fn settings_label_ui(&mut self, ui: &mut egui::Ui, palette: &theme::Palette) -> bool {
        let mut changed = false;
        settings_card(
            ui,
            palette,
            "Параметры по умолчанию",
            Some("Применяются к новым заданиям"),
            |ui| {
                settings_row(ui, palette, "Размер, мм", None, |ui| {
                    if settings_combo(ui, "set_label_size", &mut self.labels.size, SIZES) {
                        let size = self.labels.size.clone();
                        self.single.size = size.clone();
                        self.merge.size = size;
                        changed = true;
                    }
                });
                settings_row(
                    ui,
                    palette,
                    "Расположение DataMatrix",
                    None,
                    |ui| {
                        let mut pos = match self.labels.code_pos {
                            CodePos::Center => "По центру".to_string(),
                            CodePos::Left => "Слева".to_string(),
                            CodePos::Right => "Справа".to_string(),
                            CodePos::Top | CodePos::Bottom => "По центру".to_string(),
                        };
                        if settings_combo(
                            ui,
                            "set_code_pos",
                            &mut pos,
                            &["По центру", "Слева", "Справа"],
                        ) {
                            self.labels.code_pos = match pos.as_str() {
                                "Слева" => CodePos::Left,
                                "Справа" => CodePos::Right,
                                _ => CodePos::Center,
                            };
                            changed = true;
                        }
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Движок рендера",
                    Some("JasperReports по шаблону или встроенная вёрстка"),
                    |ui| {
                        if self.jasper_engine.is_some() {
                            let mut jasper = self.labels.use_jasper;
                            if settings_segmented(ui, &mut jasper, "Встроенный", "Jasper")
                            {
                                self.labels.use_jasper = jasper;
                                self.prefs.labels_jasper = jasper;
                                self.labels.jasper_job = None;
                                self.labels.jasper_key = None;
                                self.labels.jasper_pending = None;
                                changed = true;
                            }
                        } else {
                            ui.label(hint_text("Jasper недоступен", palette));
                        }
                    },
                );
                settings_row(ui, palette, "Шрифт", None, |ui| {
                    changed |= settings_combo(
                        ui,
                        "set_font",
                        &mut self.prefs.default_font,
                        &["Авто", "Моно", "Condensed"],
                    );
                });
                settings_row(ui, palette, "Формат даты", None, |ui| {
                    let mut fmt = self.labels.prod_format.label().to_string();
                    if settings_combo(
                        ui,
                        "set_date_fmt",
                        &mut fmt,
                        &["ДД.ММ.ГГГГ", "ММ.ГГГГ", "ДД.ММ.ГГ", "ММ.ГГ"],
                    ) {
                        let parsed = match fmt.as_str() {
                            "ММ.ГГГГ" => DateFormat::MonthYear,
                            "ДД.ММ.ГГ" => DateFormat::DayMonthYearShort,
                            "ММ.ГГ" => DateFormat::MonthYearShort,
                            _ => DateFormat::DayMonthYear,
                        };
                        self.labels.prod_format = parsed;
                        self.labels.exp_format = parsed;
                        changed = true;
                    }
                });
                settings_row(ui, palette, "Начертание", None, |ui| {
                    if settings_segmented(ui, &mut self.prefs.default_bold, "Обычный", "Жирный")
                    {
                        let v = self.prefs.default_bold;
                        self.labels.bold_date = v;
                        self.labels.bold_expiry = v;
                        self.labels.bold_batch = v;
                        self.labels.bold_code = v;
                        changed = true;
                    }
                });
            },
        );
        settings_card(ui, palette, "Содержимое", None, |ui| {
            settings_row(
                ui,
                palette,
                "Показывать партию",
                None,
                |ui| {
                    if settings_toggle(ui, palette, &mut self.labels.show_batch) {
                        self.prefs.show_batch_default = self.labels.show_batch;
                        changed = true;
                    }
                },
            );
            settings_row(
                ui,
                palette,
                "Показывать дату производства",
                None,
                |ui| {
                    if settings_toggle(ui, palette, &mut self.labels.show_date) {
                        self.prefs.show_prod_date_default = self.labels.show_date;
                        changed = true;
                    }
                },
            );
            settings_row(
                ui,
                palette,
                "Показывать «Годен до»",
                None,
                |ui| {
                    if settings_toggle(ui, palette, &mut self.labels.show_expiry) {
                        self.prefs.show_expiry_default = self.labels.show_expiry;
                        changed = true;
                    }
                },
            );
            settings_row(
                ui,
                palette,
                "Печатать код идентификации",
                None,
                |ui| {
                    if settings_toggle(ui, palette, &mut self.labels.show_code) {
                        self.prefs.show_code_default = self.labels.show_code;
                        changed = true;
                    }
                },
            );
        });
        changed
    }

    fn settings_pdf_ui(&mut self, ui: &mut egui::Ui, palette: &theme::Palette) -> bool {
        let mut changed = false;
        settings_card(ui, palette, "Страница", None, |ui| {
            settings_row(ui, palette, "Формат страницы", None, |ui| {
                changed |= settings_combo(
                    ui,
                    "set_pdf_page",
                    &mut self.prefs.pdf_page_format,
                    &["A4", "A5", "A6"],
                );
            });
            settings_row(ui, palette, "Ориентация", None, |ui| {
                changed |= settings_combo(
                    ui,
                    "set_pdf_orient",
                    &mut self.prefs.pdf_orientation,
                    &["Книжная", "Альбомная"],
                );
            });
            settings_row(ui, palette, "Раскладка", None, |ui| {
                changed |= settings_combo(
                    ui,
                    "set_pdf_layout",
                    &mut self.prefs.pdf_layout,
                    &[
                        "1 этикетка / страница",
                        "Сетка 2 × 2",
                        "Сетка 3 × 3",
                        "Сетка 4 × 4",
                    ],
                );
            });
        });
        settings_card(ui, palette, "Отступы", None, |ui| {
            settings_row(ui, palette, "Поля страницы", None, |ui| {
                changed |= settings_number_f32(ui, &mut self.prefs.pdf_margin_mm, 0.0, 50.0, "мм");
            });
            settings_row(
                ui,
                palette,
                "Зазор между этикетками",
                None,
                |ui| {
                    changed |= settings_number_f32(ui, &mut self.prefs.pdf_gap_mm, 0.0, 50.0, "мм");
                },
            );
            settings_row(ui, palette, "Метки реза", None, |ui| {
                changed |= settings_toggle(ui, palette, &mut self.prefs.pdf_cut_marks);
            });
        });
        settings_card(ui, palette, "Качество и сжатие", None, |ui| {
            settings_row(ui, palette, "Качество", None, |ui| {
                if settings_combo(
                    ui,
                    "set_pdf_quality",
                    &mut self.prefs.pdf_quality,
                    &["Обычное (72 dpi)", "Высокое (300 dpi)", "Печать (600 dpi)"],
                ) {
                    self.pdf.dpi = match self.prefs.pdf_quality.as_str() {
                        "Обычное (72 dpi)" => 72,
                        "Печать (600 dpi)" => 600,
                        _ => 300,
                    };
                    changed = true;
                }
            });
            settings_row(
                ui,
                palette,
                "Встраивать шрифты",
                None,
                |ui| {
                    changed |= settings_toggle(ui, palette, &mut self.prefs.pdf_embed_fonts);
                },
            );
            settings_row(ui, palette, "Сжимать PDF", None, |ui| {
                changed |= settings_toggle(ui, palette, &mut self.prefs.pdf_compress);
            });
        });
        changed
    }

    fn settings_validate_ui(&mut self, ui: &mut egui::Ui, palette: &theme::Palette) -> bool {
        let mut changed = false;
        settings_card(
            ui,
            palette,
            "Валидация кодов",
            Some("При загрузке источника"),
            |ui| {
                settings_row(
                    ui,
                    palette,
                    "Автопроверка при загрузке",
                    Some("Проверять формат КМ сразу после импорта"),
                    |ui| {
                        changed |=
                            settings_toggle(ui, palette, &mut self.prefs.auto_validate_on_load);
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Строгая проверка GTIN",
                    Some("Сверять контрольный разряд"),
                    |ui| {
                        changed |= settings_toggle(ui, palette, &mut self.prefs.strict_gtin_check);
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Останавливаться при ошибке",
                    Some("Не продолжать при первой невалидной строке"),
                    |ui| {
                        changed |=
                            settings_toggle(ui, palette, &mut self.prefs.stop_on_validation_error);
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Пропускать дубликаты",
                    Some("Игнорировать повторные КМ"),
                    |ui| {
                        changed |= settings_toggle(ui, palette, &mut self.prefs.skip_duplicates);
                    },
                );
            },
        );
        changed
    }

    fn settings_scanner_ui(&mut self, ui: &mut egui::Ui, palette: &theme::Palette) -> bool {
        let mut changed = false;
        settings_card(
            ui,
            palette,
            "Подключение",
            Some("Сканер штрих-кодов и DataMatrix"),
            |ui| {
                settings_row(
                    ui,
                    palette,
                    "COM-порт",
                    Some("Порт подключения сканера"),
                    |ui| {
                        let current = self
                            .scanner
                            .port
                            .clone()
                            .unwrap_or_else(|| "нет портов".to_string());
                        let mut picked = self.scanner.port.clone();
                        egui::ComboBox::from_id_salt("settings_scanner_port")
                            .selected_text(current)
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                for port in self.scanner.ports.clone() {
                                    let selected = picked.as_deref() == Some(port.as_str());
                                    if ui.selectable_label(selected, &port).clicked() {
                                        picked = Some(port);
                                    }
                                }
                            });
                        if picked != self.scanner.port {
                            self.scanner.port = picked;
                            changed = true;
                        }
                        ui.add_space(3.0);
                        if style_button(ui, palette, "Обновить", ButtonKind::Secondary) {
                            self.scanner.ports = dctools_scan::available_ports()
                                .into_iter()
                                .map(|port| port.port_name)
                                .collect();
                            if self.scanner.port.is_none() {
                                self.scanner.port = self.scanner.ports.first().cloned();
                            }
                            changed = true;
                        }
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Скорость",
                    Some("Скорость COM-порта"),
                    |ui| {
                        let before = self.scanner.baud;
                        egui::ComboBox::from_id_salt("settings_scanner_baud")
                            .selected_text(self.scanner.baud.to_string())
                            .width(120.0)
                            .show_ui(ui, |ui| {
                                for baud in [9600u32, 19200, 38400, 57600, 115200] {
                                    ui.selectable_value(
                                        &mut self.scanner.baud,
                                        baud,
                                        baud.to_string(),
                                    );
                                }
                            });
                        changed |= self.scanner.baud != before;
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Состояние",
                    Some("Подключение к сканеру"),
                    |ui| {
                        let connected = self.scanner.scanner.is_some();
                        ui.label(
                            egui::RichText::new(if connected {
                                "Подключён"
                            } else {
                                "Отключён"
                            })
                            .size(11.0)
                            .color(if connected {
                                palette.success
                            } else {
                                palette.muted
                            }),
                        );
                        ui.add_space(3.0);
                        if !connected
                            && style_button(ui, palette, "Подключить", ButtonKind::Primary)
                        {
                            self.scanner_connect();
                            changed = true;
                        }
                        if connected
                            && style_button(ui, palette, "Отключить", ButtonKind::Secondary)
                        {
                            self.scanner_disconnect();
                            changed = true;
                        }
                    },
                );
                settings_row(
                    ui,
                    palette,
                    "Диагностика сканера",
                    Some("Проверить COM-порты и HID-устройства"),
                    |ui| {
                        if style_button(ui, palette, "Журнал…", ButtonKind::Secondary) {
                            self.scanner_diag_text = Some(dctools_scan::collect_diagnostic());
                            self.show_scanner_diag = true;
                        }
                    },
                );
            },
        );
        settings_card(ui, palette, "Полученные коды", None, |ui| {
            settings_row(
                ui,
                palette,
                "Количество кодов",
                Some("Принято от сканера"),
                |ui| {
                    ui.label(
                        egui::RichText::new(self.scanner.codes.len().to_string())
                            .size(11.0)
                            .strong(),
                    );
                },
            );
            settings_row(
                ui,
                palette,
                "Сохранить коды в CSV",
                Some("Выгрузить полученные коды"),
                |ui| {
                    if style_button(ui, palette, "Сохранить…", ButtonKind::Secondary)
                        && let Some(path) = rfd::FileDialog::new()
                            .set_file_name("коды.csv")
                            .add_filter("CSV", &["csv"])
                            .save_file()
                    {
                        let body = self.scanner.codes.join("\r\n");
                        let _ = std::fs::write(&path, body);
                        self.set_status(format!("Сохранено: {}", path.display()), false);
                    }
                },
            );
            settings_row(
                ui,
                palette,
                "Очистить список кодов",
                Some("Убрать принятые коды"),
                |ui| {
                    if style_button(ui, palette, "Очистить", ButtonKind::Secondary) {
                        self.scanner.codes.clear();
                        changed = true;
                    }
                },
            );
        });
        changed
    }

    fn settings_paths_ui(&mut self, ui: &mut egui::Ui, palette: &theme::Palette) -> bool {
        let mut changed = false;
        settings_card(ui, palette, "Папки", None, |ui| {
            settings_row(ui, palette, "Папка сохранения", None, |ui| {
                let mut path = self.labels.output_dir.display().to_string();
                if settings_path_row(ui, palette, "set_out_dir", &mut path) {
                    let dir = PathBuf::from(path);
                    self.labels.output_dir = dir.clone();
                    self.single.output_dir = dir.clone();
                    self.quick.output_dir = dir.clone();
                    self.converter.output_dir = dir.clone();
                    self.pdf.output_dir = dir.clone();
                    self.merge.output_dir = dir;
                    changed = true;
                }
            });
            settings_row(ui, palette, "Папка шаблонов", None, |ui| {
                changed |=
                    settings_path_row(ui, palette, "set_tpl_dir", &mut self.prefs.templates_dir);
            });
            settings_row(ui, palette, "Папка журналов", None, |ui| {
                changed |= settings_path_row(ui, palette, "set_log_dir", &mut self.prefs.logs_dir);
            });
        });
        settings_card(ui, palette, "Поведение", None, |ui| {
            settings_row(
                ui,
                palette,
                "Открывать папку после генерации",
                Some("Проводник откроется автоматически"),
                |ui| {
                    changed |=
                        settings_toggle(ui, palette, &mut self.prefs.open_folder_after_generate);
                },
            );
            settings_row(
                ui,
                palette,
                "Открыть папку сохранения",
                Some("Проводник с готовыми файлами"),
                |ui| {
                    if style_button(ui, palette, "Открыть", ButtonKind::Secondary) {
                        self.open_output_dir();
                    }
                },
            );
        });
        changed
    }

    fn settings_log_ui(&mut self, ui: &mut egui::Ui, palette: &theme::Palette) -> bool {
        let mut changed = false;
        settings_card(ui, palette, "Логирование", None, |ui| {
            settings_row(
                ui,
                palette,
                "Уровень логирования",
                None,
                |ui| {
                    changed |= settings_combo(
                        ui,
                        "set_log_level",
                        &mut self.prefs.log_level,
                        &["ERROR", "WARN", "INFO", "DEBUG"],
                    );
                },
            );
            settings_row(ui, palette, "Хранить", None, |ui| {
                changed |=
                    settings_number_u32(ui, &mut self.prefs.log_retention_days, 1, 3650, "дней");
            });
            settings_row(
                ui,
                palette,
                "Максимальный размер файла",
                None,
                |ui| {
                    changed |= settings_number_u32(ui, &mut self.prefs.log_max_mb, 1, 1000, "МБ");
                },
            );
            settings_row(
                ui,
                palette,
                "Автоочистка старых записей",
                Some("Удалять файлы старше указанного срока"),
                |ui| {
                    changed |= settings_toggle(ui, palette, &mut self.prefs.log_auto_cleanup);
                },
            );
        });
        changed
    }

    fn settings_updates_ui(&mut self, ui: &mut egui::Ui, palette: &theme::Palette) -> bool {
        settings_card(ui, palette, "Обновления", None, |ui| {
            settings_row(
                ui,
                palette,
                "Проверить обновления",
                Some("Связаться с сервером обновлений"),
                |ui| {
                    if style_button(ui, palette, "Проверить", ButtonKind::Secondary) {
                        self.open_updates(false);
                    }
                },
            );
            settings_row(
                ui,
                palette,
                "Скачать обновление вручную",
                Some("Скачать установщик последней версии в «Загрузки»"),
                |ui| {
                    if style_button(ui, palette, "Скачать", ButtonKind::Secondary) {
                        self.open_updates(true);
                    }
                },
            );
        });
        false
    }

    fn settings_about_ui(
        &mut self,
        ui: &mut egui::Ui,
        palette: &theme::Palette,
        ctx: &egui::Context,
    ) -> bool {
        let mut changed = false;
        settings_card(ui, palette, "Сборка", None, |ui| {
            settings_value_row(ui, palette, "Версия", &crate::display_version());
            settings_value_row(ui, palette, "Ветка", "rust-3.0");
            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
            settings_value_row(ui, palette, "Дата сборки", &today);
            settings_value_row(
                ui,
                palette,
                "Платформа",
                &format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
            );
        });
        settings_card(ui, palette, "Действия", None, |ui| {
            settings_row(
                ui,
                palette,
                "Открыть папку с логами",
                Some("Проводник с журналами программы"),
                |ui| {
                    if style_button(ui, palette, "Открыть", ButtonKind::Secondary) {
                        let dir = PathBuf::from(&self.prefs.logs_dir);
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                    }
                },
            );
            settings_row(
                ui,
                palette,
                "Экспорт настроек",
                Some("Сохранить все настройки в JSON-файл"),
                |ui| {
                    if style_button(ui, palette, "Экспорт", ButtonKind::Secondary) {
                        self.export_settings();
                    }
                },
            );
            settings_row(
                ui,
                palette,
                "Импорт настроек",
                Some("Загрузить настройки из JSON-файла"),
                |ui| {
                    if style_button(ui, palette, "Импорт", ButtonKind::Secondary) {
                        self.import_settings(ctx);
                        changed = true;
                    }
                },
            );
            settings_row(
                ui,
                palette,
                "Журнал программы",
                Some("Открыть раздел «Журнал»"),
                |ui| {
                    if style_button(ui, palette, "Открыть", ButtonKind::Secondary) {
                        self.tab = Tab::Journal;
                        self.show_settings = false;
                    }
                },
            );
            settings_row(
                ui,
                palette,
                "О программе",
                Some("Сведения о сборке и версии"),
                |ui| {
                    if style_button(ui, palette, "Открыть", ButtonKind::Secondary) {
                        self.show_about = true;
                    }
                },
            );
            settings_row(
                ui,
                palette,
                "Сообщить об ошибке",
                Some("Открыть форму обратной связи"),
                |ui| {
                    if style_button(ui, palette, "Открыть", ButtonKind::Secondary) {
                        self.feedback_topic = "Ошибка".to_string();
                        self.show_feedback = true;
                    }
                },
            );
            settings_row(
                ui,
                palette,
                "Предложить улучшение",
                Some("Отправить идею разработчику"),
                |ui| {
                    if style_button(ui, palette, "Открыть", ButtonKind::Secondary) {
                        self.feedback_topic = "Предложение".to_string();
                        self.show_feedback = true;
                    }
                },
            );
            settings_row(
                ui,
                palette,
                "Сбросить все настройки",
                Some("Вернуть значения по умолчанию"),
                |ui| {
                    if style_button(ui, palette, "Сбросить…", ButtonKind::Secondary) {
                        self.reset_all_settings(ctx);
                        changed = false;
                    }
                },
            );
        });
        changed
    }

    fn reset_all_settings(&mut self, ctx: &egui::Context) {
        self.prefs = AppPrefs::default();
        self.skin = Skin::default();
        self.auto_theme = false;
        theme::apply(ctx, self.skin);
        self.recent_files.clear();
        self.skipped_update = None;
        let dir = downloads_dir();
        for target in [
            &mut self.labels.output_dir,
            &mut self.single.output_dir,
            &mut self.quick.output_dir,
            &mut self.converter.output_dir,
            &mut self.pdf.output_dir,
            &mut self.merge.output_dir,
        ] {
            *target = dir.clone();
        }
        self.labels.size = "15 × 15".to_string();
        self.single.size = "20 × 20".to_string();
        self.merge.size = "15 × 15".to_string();
        self.labels.code_pos = CodePos::Center;
        self.single.code_pos = CodePos::Center;
        self.single.show_code = true;
        self.quick.show_code = true;
        self.labels.show_date = true;
        self.labels.show_expiry = true;
        self.labels.show_batch = true;
        self.labels.show_code = true;
        self.labels.bold_date = false;
        self.labels.bold_expiry = false;
        self.labels.bold_batch = false;
        self.labels.bold_code = false;
        self.labels.font_pt = 0.0;
        self.labels.font_date = 0.0;
        self.labels.font_expiry = 0.0;
        self.labels.font_batch = 0.0;
        self.labels.prod_format = DateFormat::MonthYear;
        self.labels.exp_format = DateFormat::MonthYear;
        self.pdf.dpi = 300;
        self.scanner.baud = dctools_scan::DEFAULT_BAUD;
        self.scanner.port = self.scanner.ports.first().cloned();
        self.scanner.data_bits = 8;
        self.scanner.parity = dctools_scan::Parity::None;
        self.scanner.stop_bits = 1;
        self.scanner.flow = dctools_scan::FlowControl::None;
        self.watch.selected_folder = None;
        self.settings_tab = 0;
        self.apply_interface_scale_now(ctx, metrics::INTERFACE_SCALE_DEFAULT);
        self.persisted_ui = Some(self.ui_state());
        let _ = self.current_settings().save(&settings_path());
        self.set_status("Настройки сброшены к значениям по умолчанию", false);
    }

    /// Число кодов в источнике: в ручном режиме это 1, если поле заполнено,
    /// иначе — число загруженных из файлов кодов.
    fn labels_effective_count(&self) -> usize {
        if self.prefs.code_input_mode == "Вручную" {
            usize::from(!self.labels.manual_code.trim().is_empty())
        } else {
            self.labels.codes.len()
        }
    }

    /// Подпись справа в шапке «Этикетки DataMatrix»: сколько файлов и кодов
    /// загружено (или «файл не выбран» / «ручной ввод · 1 код»).
    fn labels_summary(&self) -> String {
        let effective_count = self.labels_effective_count();
        if self.prefs.code_input_mode == "Вручную" {
            if effective_count == 0 {
                "файл не выбран".to_string()
            } else {
                "ручной ввод · 1 код".to_string()
            }
        } else if self.labels.codes.is_empty() {
            "файл не выбран".to_string()
        } else {
            let files = self.labels.source_files.len().max(1);
            format!(
                "{files} {} · {effective_count} {}",
                plural_ru(files, "файл", "файла", "файлов"),
                plural_ru(effective_count, "код", "кода", "кодов")
            )
        }
    }

    fn labels_left_column(
        &mut self,
        ui: &mut egui::Ui,
        palette: &theme::Palette,
        width: f32,
        pick_source: &mut u8,
        clear_source: &mut bool,
    ) {
        let focus_batch = take_batch_focus(ui.ctx());
        let warning = self.labels_warning(ui.ctx());
        let effective_count = self.labels_effective_count();
        let square = is_square_size(&self.labels.size);
        let card_hint = square.then_some("Квадрат → DM по центру");
        ui.scope_builder(
            egui::UiBuilder::new()
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_max_width(width);
                ui.spacing_mut().item_spacing.y = 3.0;
                if let Some((message, opacity)) = warning {
                    label_warning_banner(ui, palette, &message, opacity);
                }

                // ===== КАРТОЧКА 1: ИСТОЧНИК =====
                settings_card(
                    ui,
                    palette,
                    "Источник",
                    Some("CSV · PDF · изображения"),
                    |ui| {
                        let mut recent_anchor: Option<egui::Rect> = None;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let field_w = (ui.available_width()
                                - 4.0 * 25.0
                                - 4.0 * 4.0
                                - 20.0)
                                .max(100.0);
                            let (field_clicked, field_rect) =
                                self.source_field_ui(ui, palette, field_w);
                            if field_clicked {
                                self.show_source_files = true;
                                ui.memory_mut(|memory| memory.close_popup());
                            }
                            let recent = compact_icon_button_response(
                                ui,
                                palette,
                                "clock",
                                "Недавние файлы",
                            );
                            if recent.clicked() {
                                ui.memory_mut(|memory| {
                                    memory.toggle_popup(egui::Id::new("labels_recent_popup"));
                                });
                            }
                            recent_anchor = Some(field_rect.union(recent.rect));
                            if compact_icon_button(ui, palette, "file-text", "Выбрать файлы") {
                                *pick_source = 1;
                                ui.memory_mut(|memory| memory.close_popup());
                            }
                            if compact_icon_button(ui, palette, "folder", "Выбрать папку") {
                                *pick_source = 2;
                                ui.memory_mut(|memory| memory.close_popup());
                            }
                            if compact_icon_button(ui, palette, "trash", "Очистить") {
                                *clear_source = true;
                                ui.memory_mut(|memory| memory.close_popup());
                            }
                        });
                        if let Some(anchor) = recent_anchor {
                            let popup_id = egui::Id::new("labels_recent_popup");
                            let mut picked: Option<String> = None;
                            let mut clear_requested = false;
                            if ui.memory(|memory| memory.is_popup_open(popup_id)) {
                                let screen = ui.ctx().screen_rect();
                                let width = 360.0_f32.min(screen.width() - 24.0).max(200.0);
                                let pos = egui::pos2(
                                    anchor.left().min(screen.right() - width - 12.0).max(12.0),
                                    anchor.bottom() + 4.0,
                                );
                                let area = egui::Area::new(popup_id)
                                    .kind(egui::UiKind::Popup)
                                    .order(egui::Order::Foreground)
                                    .fixed_pos(pos)
                                    .show(ui.ctx(), |ui| {
                                        egui::Frame::popup(ui.style())
                                            .inner_margin(egui::Margin::same(8))
                                            .show(ui, |ui| {
                                                ui.set_min_width(width);
                                                ui.set_max_width(width);
                                                recent_popup_contents(
                                                    ui,
                                                    palette,
                                                    &self.recent_files,
                                                    &mut picked,
                                                    &mut clear_requested,
                                                );
                                            });
                                    });
                                if picked.is_some() || clear_requested {
                                    ui.memory_mut(|memory| memory.close_popup());
                                } else if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                                    ui.memory_mut(|memory| memory.close_popup());
                                } else if ui.input(|input| input.pointer.any_click())
                                    && let Some(pointer) =
                                        ui.input(|input| input.pointer.interact_pos())
                                    && !anchor.contains(pointer)
                                    && !area.response.rect.contains(pointer)
                                {
                                    ui.memory_mut(|memory| memory.close_popup());
                                }
                            }
                            if let Some(path) = picked {
                                self.open_recent_file(&path);
                            } else if clear_requested {
                                self.show_recent_confirm = true;
                            }
                        }
                        ui.add_space(1.0);
                        if effective_count == 0 {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if let Some(icon) = theme::icon("circle-question-mark", palette.muted, 11.0) {
                                    ui.add(icon);
                                }
                                ui.label(hint_text(
                                    "Коды маркировки или таблицы: КМ / GTIN / Серия",
                                    palette,
                                ));
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let (dot, _) = ui.allocate_exact_size(
                                    egui::vec2(6.0, 6.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().circle_filled(dot.center(), 2.5, palette.success);
                                ui.label(hint_text(
                                    format!("{effective_count} кодов в источнике"),
                                    palette,
                                ));
                            });
                        }
                    },
                );

                // ===== КАРТОЧКА 2: ПАРАМЕТРЫ И ДАННЫЕ =====
                let col_gap = 6.0;
                let col_w = ((width - 18.0 - col_gap) / 2.0).max(120.0);
                square_prepare(self);
                settings_card(
                    ui,
                    palette,
                    "Параметры и данные",
                    card_hint,
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = col_gap;
                            ui.vertical(|ui| {
                                ui.set_width(col_w);
                                ui.label(field_label_text("Размер, мм", palette));
                                icon_combo(ui, palette, "ruler", col_w, |ui| {
                                    let square_now = is_square_size(&self.labels.size);
                                    let response = egui::ComboBox::from_id_salt("label_size")
                                        .selected_text(self.labels.size.clone())
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            let mut picked_square = false;
                                            for size in SIZES {
                                                let response = ui.selectable_value(
                                                    &mut self.labels.size,
                                                    (*size).to_string(),
                                                    *size,
                                                );
                                                if response.changed() && is_square_size(size) {
                                                    picked_square = true;
                                                }
                                            }
                                            if picked_square && !square_now {
                                                let mut notice = "На квадратной этикетке DataMatrix — только по центру".to_string();
                                                if self.labels.code_pos != CodePos::Center {
                                                    self.labels.code_pos = CodePos::Center;
                                                    notice.push_str(", расположение сброшено");
                                                }
                                                self.show_notice(notice);
                                            }
                                        });
                                    response.response.on_hover_text(
                                        "Размер этикетки, мм. На квадратной этикетке DataMatrix — только по центру",
                                    );
                                });
                            });
                            ui.vertical(|ui| {
                                ui.set_width(col_w);
                                ui.label(field_label_text("Расположение DM", palette));
                                let square = is_square_size(&self.labels.size);
                                let pos_labels = [
                                    (CodePos::Center, "По центру"),
                                    (CodePos::Left, "Слева"),
                                    (CodePos::Right, "Справа"),
                                ];
                                let selected_label = pos_labels
                                    .iter()
                                    .find(|(pos, _)| *pos == self.labels.code_pos)
                                    .map(|(_, label)| *label)
                                    .unwrap_or("По центру");
                                if square {
                                    icon_combo_disabled(ui, palette, "grid-2x2", col_w, |ui| {
                                        egui::ComboBox::from_id_salt("label_code_pos")
                                            .selected_text(selected_label)
                                            .width(ui.available_width())
                                            .show_ui(ui, |_| {});
                                    });
                                } else {
                                    icon_combo(ui, palette, "grid-2x2", col_w, |ui| {
                                        egui::ComboBox::from_id_salt("label_code_pos")
                                            .selected_text(selected_label)
                                            .width(ui.available_width())
                                            .show_ui(ui, |ui| {
                                                for (pos, label) in pos_labels {
                                                    ui.selectable_value(
                                                        &mut self.labels.code_pos,
                                                        pos,
                                                        label,
                                                    );
                                                }
                                            });
                                    });
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = col_gap;
                            ui.vertical(|ui| {
                                ui.set_width(col_w);
                                ui.label(field_label_text("Дата производства", palette));
                                let err = date_field(
                                    ui,
                                    &mut self.labels.production_date,
                                    col_w,
                                    &mut self.labels.prod_format,
                                    false,
                                    &mut self.labels.date_alert_active,
                                    &mut self.labels.date_format_changed,
                                    true,
                                    palette,
                                    None,
                                    None,
                                    "prod_date_fmt",
                                );
                                self.labels.prod_date_error = err.unwrap_or_default();
                            });
                            ui.vertical(|ui| {
                                ui.set_width(col_w);
                                ui.label(field_label_text("Годен до", palette));
                                let extra = if !self.labels.production_date.trim().is_empty()
                                    && !self.labels.expiry.trim().is_empty()
                                    && let (Some(prod), Some(exp)) = (
                                        parse_date(&self.labels.production_date, self.labels.prod_format),
                                        parse_date(&self.labels.expiry, self.labels.exp_format),
                                    )
                                    && exp < prod
                                {
                                    Some("Годен до раньше даты производства")
                                } else {
                                    None
                                };
                                let err = date_field(
                                    ui,
                                    &mut self.labels.expiry,
                                    col_w,
                                    &mut self.labels.exp_format,
                                    true,
                                    &mut self.labels.date_alert_active,
                                    &mut self.labels.date_format_changed,
                                    true,
                                    palette,
                                    None,
                                    extra,
                                    "exp_date_fmt",
                                );
                                self.labels.exp_date_error = err.unwrap_or_default();
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = col_gap;
                            ui.vertical(|ui| {
                                ui.set_width(col_w);
                                ui.label(field_label_text("Партия", palette));
                                let max = field_max_chars(ui, col_w);
                                text_field_max_hint_focus(
                                    ui,
                                    &mut self.labels.batch,
                                    col_w,
                                    Some(max),
                                    Some("LOT-2026-01"),
                                    "labels_batch_input",
                                    focus_batch,
                                );
                            });
                            ui.vertical(|ui| {
                                ui.set_width(col_w);
                                ui.label(field_label_text("Код идентификации", palette));
                                code_mode_select(
                                    ui,
                                    palette,
                                    col_w,
                                    &mut self.prefs.code_input_mode,
                                    &mut self.labels.show_code,
                                );
                                if self.prefs.code_input_mode == "Вручную" {
                                    ui.add_space(2.0);
                                    text_field_max(
                                        ui,
                                        &mut self.labels.manual_code,
                                        col_w,
                                        None,
                                    );
                                }
                            });
                        });
                    },
                );

                // ===== КАРТОЧКА 3: ОФОРМЛЕНИЕ И ЭКСПОРТ =====
                settings_card(
                    ui,
                    palette,
                    "Оформление и экспорт",
                    Some("Единые параметры"),
                    |ui| {
                        let jasper_available = self.jasper_engine.is_some();
                        let jasper_active = self.labels.use_jasper && jasper_available;
                        let template_name = template_file(&self.labels.size);
                        let template_path = self
                            .jasper_engine
                            .as_ref()
                            .map(|engine| engine.templates_dir.join(&template_name));
                        let template_path_text = template_path
                            .as_ref()
                            .map(|path| path.display().to_string())
                            .unwrap_or_else(|| template_name.clone());
                        let template_exists = template_path.as_ref().is_some_and(|p| p.is_file());
                        let col_gap = 6.0;
                        let col_w = ((ui.available_width() - col_gap) / 2.0).max(120.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = col_gap;
                            ui.vertical(|ui| {
                                ui.set_width(col_w);
                                ui.label(field_label_text("Движок рендера", palette));
                                if let Some(use_jasper) = engine_segment(
                                    ui,
                                    palette,
                                    self.labels.use_jasper,
                                    col_w,
                                    jasper_available,
                                ) {
                                    if use_jasper && jasper_available {
                                        self.labels.use_jasper = true;
                                        self.prefs.labels_jasper = true;
                                        self.labels.jasper_job = None;
                                        self.labels.jasper_key = None;
                                        self.labels.jasper_pending = None;
                                    } else if !use_jasper {
                                        self.labels.use_jasper = false;
                                        self.prefs.labels_jasper = false;
                                        self.labels.jasper_job = None;
                                        self.labels.jasper_key = None;
                                        self.labels.jasper_pending = None;
                                    }
                                }
                            });
                            ui.vertical(|ui| {
                                ui.set_width(col_w);
                                ui.label(field_label_text("Шаблон JasperReports", palette));
                                template_plate(
                                    ui,
                                    palette,
                                    &template_name,
                                    &template_path_text,
                                    col_w,
                                    jasper_active,
                                );
                            });
                        });

                        if jasper_active {
                            ui.add_space(5.0);
                            if let Some(engine) = self.jasper_engine.as_ref() {
                                let templates_dir = engine.templates_dir.clone();
                                ui.horizontal(|ui| {
                                    if flat_action_button(
                                        ui,
                                        palette,
                                        "Папка шаблонов",
                                        118.0,
                                    ) {
                                        open_folder_path(&templates_dir);
                                    }
                                });
                                ui.add_space(5.0);
                                let details = format!(
                                    "Java: {}\nJasperReports: {}\nШаблон: {}",
                                    engine.java.display(),
                                    engine.jar.display(),
                                    template_path_text
                                );
                                if template_exists {
                                    jasper_status_line(
                                        ui,
                                        palette,
                                        StatusTone::Ok,
                                        "Java найдена · JasperReports 6.20 · шрифты из шаблона",
                                        Some(("Детали", details.as_str())),
                                    );
                                } else {
                                    let text = format!(
                                        "Шаблон не найден: {template_name} — выберите другой размер или встроенную вёрстку"
                                    );
                                    jasper_status_line(
                                        ui,
                                        palette,
                                        StatusTone::Warn,
                                        &text,
                                        Some(("", details.as_str())),
                                    );
                                }
                            }
                        } else if !jasper_available {
                            ui.add_space(5.0);
                            let java_present = dctools_jasper::find_java().is_some();
                            let bridge_present = dctools_jasper::find_bridge().is_some();
                            let templates_present = dctools_jasper::find_templates().is_some();
                            let text = if !java_present {
                                "Java не найдена — установите Java 17+ или задайте DCTOOLS_JAVA"
                            } else if !bridge_present {
                                "JasperReports не найден — проверьте наличие dctools-jasper.jar"
                            } else if !templates_present {
                                "Папка шаблонов Jasper не найдена — проверьте установку"
                            } else {
                                "JasperReports недоступен — используется встроенный движок"
                            };
                            jasper_status_line(
                                ui,
                                palette,
                                StatusTone::Error,
                                text,
                                Some((
                                    "",
                                    "Установите Java 17+ и проверьте компоненты Jasper рядом с приложением",
                                )),
                            );
                        }

                        if !jasper_active {
                            let fonts_row = [
                                self.labels.font_date,
                                self.labels.font_expiry,
                                self.labels.font_batch,
                                self.labels.font_pt,
                            ];
                            let mut global_font = if fonts_row
                                .iter()
                                .all(|v| (*v - fonts_row[0]).abs() < 0.001)
                            {
                                fonts_row[0]
                            } else {
                                -1.0
                            };
                            let bold_now = self.labels.bold_date
                                && self.labels.bold_expiry
                                && self.labels.bold_batch
                                && self.labels.bold_code;
                            let controls_w = 84.0 + 64.0 + 138.0 + 6.0 * 3.0;
                            let label_w = (ui.available_width() - controls_w).max(60.0);
                            ui.add_space(5.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.allocate_ui_with_layout(
                                    egui::vec2(label_w, metrics::CONTROLS_HEIGHT),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new("Шрифт и начертание")
                                                    .size(9.5)
                                                    .color(palette.muted),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text("Применяется ко всем полям этикетки");
                                    },
                                );
                                if global_font_combo(ui, palette, 84.0, &mut global_font) {
                                    self.labels.font_date = global_font;
                                    self.labels.font_expiry = global_font;
                                    self.labels.font_batch = global_font;
                                    self.labels.font_pt = global_font;
                                }
                                if segment_button(ui, palette, "Об.", !bold_now, 32.0) {
                                    self.labels.bold_date = false;
                                    self.labels.bold_expiry = false;
                                    self.labels.bold_batch = false;
                                    self.labels.bold_code = false;
                                    self.prefs.default_bold = false;
                                }
                                if segment_button(ui, palette, "Жир.", bold_now, 32.0) {
                                    self.labels.bold_date = true;
                                    self.labels.bold_expiry = true;
                                    self.labels.bold_batch = true;
                                    self.labels.bold_code = true;
                                    self.prefs.default_bold = true;
                                }
                                let details_label = if self.labels_style_details {
                                    "▾ Отдельно по полям (3)"
                                } else {
                                    "▸ Отдельно по полям (3)"
                                };
                                if segment_button(
                                    ui,
                                    palette,
                                    details_label,
                                    false,
                                    138.0,
                                ) {
                                    self.labels_style_details = !self.labels_style_details;
                                }
                            });
                            if self.labels_style_details {
                                ui.add_space(2.0);
                                compact_style_row(
                                    ui,
                                    palette,
                                    "Начертание и шрифт даты",
                                    &mut self.labels.bold_date,
                                    &mut self.labels.font_date,
                                    "font_date",
                                );
                                compact_style_row(
                                    ui,
                                    palette,
                                    "Начертание и шрифт срока",
                                    &mut self.labels.bold_expiry,
                                    &mut self.labels.font_expiry,
                                    "font_expiry",
                                );
                                compact_style_row(
                                    ui,
                                    palette,
                                    "Начертание и шрифт партии",
                                    &mut self.labels.bold_batch,
                                    &mut self.labels.font_batch,
                                    "font_batch",
                                );
                            }
                        }
                        ui.add_space(5.0);
                        folder_field(
                            ui,
                            palette,
                            "Путь сохранения",
                            ui.available_width(),
                            &mut self.labels.output_dir,
                        );
                        ui.add_space(5.0);
                        ui.columns(2, |cols| {
                            if style_button(
                                &mut cols[0],
                                palette,
                                "Сохранить шаблон",
                                ButtonKind::Secondary,
                            ) {
                                self.save_template();
                            }
                            if style_button(
                                &mut cols[1],
                                palette,
                                "Загрузить шаблон",
                                ButtonKind::Secondary,
                            ) {
                                self.load_template();
                            }
                        });
                    },
                );
            },
        );
    }

    fn labels_right_column(&mut self, ui: &mut egui::Ui, palette: &theme::Palette, width: f32) {
        let warning_active = self.labels_size_warning_active();
        let jasper_hint = if self.labels.use_jasper && self.jasper_engine.is_some() {
            format!("Jasper · {}", template_file(&self.labels.size))
        } else {
            "Встроенный движок".to_string()
        };
        ui.scope_builder(
            egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_max_width(width);
                ui.spacing_mut().item_spacing.y = 6.0;
                settings_card(
                    ui,
                    palette,
                    "Предпросмотр",
                    Some(jasper_hint.as_str()),
                    |ui| {
                        let stage_fill = if palette.dark {
                            egui::Color32::from_rgb(0x0e, 0x12, 0x18)
                        } else {
                            palette.field
                        };
                        let mut real_jasper_preview = false;
                        egui::Frame::new()
                            .fill(stage_fill)
                            .stroke(egui::Stroke::new(1.0_f32, palette.border))
                            .corner_radius(egui::CornerRadius::same(5))
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                preview_viewport(ui, |ui| {
                                    let size = self.labels.size.clone();
                                    let (w_mm, h_mm) = parse_label_size(&size);
                                    let preview_w = preview_fit_width(w_mm, h_mm);
                                    let key = self.labels_preview_key();
                                    let texture =
                                        self.labels_preview_texture(ui.ctx(), &size, key.clone());
                                    real_jasper_preview = self.labels.use_jasper
                                        && self.jasper_engine.is_some()
                                        && self.preview_pdf_cache.get("labels").is_some_and(
                                            |(cached_key, texture)| {
                                                *cached_key == key && texture.is_some()
                                            },
                                        );
                                    if let Some(texture) = texture {
                                        pdf_preview_image(ui, palette, &texture, preview_w);
                                    } else {
                                        let mut preview_data = self.labels.preview();
                                        let preview_code = self.labels_preview_code();
                                        if preview_code.is_some() {
                                            preview_data.code = preview_code.clone();
                                        }
                                        let dm = preview_code.as_deref().and_then(|code| {
                                            self.preview_dm(ui.ctx(), code, &size)
                                        });
                                        label_preview(
                                            ui,
                                            palette,
                                            &preview_data,
                                            preview_w,
                                            dm.as_ref(),
                                        );
                                    }
                                });
                            });
                        ui.add_space(2.0);
                        let orientation = if self.prefs.pdf_orientation.is_empty() {
                            "Книжная"
                        } else {
                            self.prefs.pdf_orientation.as_str()
                        };
                        preview_footer(
                            ui,
                            palette,
                            "1 этикетка / стр.",
                            orientation,
                            &self.labels.size,
                            warning_active,
                        );
                        ui.add_space(4.0);
                        let note = if self.labels.use_jasper
                            && self.jasper_engine.is_some()
                        {
                            if real_jasper_preview {
                                "Рендер Jasper. Итоговый PDF формируется через JasperReports по шаблону."
                            } else {
                                "Схематичный предпросмотр. Итоговый PDF рендерится через Jasper по шаблону."
                            }
                        } else {
                            "WYSIWYG-предпросмотр. PDF генерируется встроенным движком, без Java."
                        };
                        preview_note(ui, palette, note);
                    },
                );
                settings_card(ui, palette, "Действия", None, |ui| {
                    let full_w = ui.available_width();
                    if compact_action_button(
                        ui,
                        palette,
                        "Сгенерировать PDF",
                        full_w,
                        true,
                        Some("download"),
                    )
                    .on_hover_text("Создать PDF-лист этикеток из загруженных кодов")
                    .clicked()
                    {
                        self.generate_labels();
                    }
                    ui.add_space(4.0);
                    ui.columns(2, |cols| {
                        let w = cols[0].available_width();
                        if compact_action_button(
                            &mut cols[0],
                            palette,
                            "Проверить",
                            w,
                            false,
                            Some("check"),
                        )
                        .on_hover_text("Сколько кодов загружено, есть ли повторы, какая длина")
                        .clicked()
                        {
                            self.check_codes();
                        }
                        if compact_action_button(
                            &mut cols[1],
                            palette,
                            "Журнал КМ",
                            w,
                            false,
                            Some("table"),
                        )
                        .on_hover_text("Показать загруженные коды с FNC1/GS и статистикой")
                        .clicked()
                        {
                            self.open_code_journal();
                        }
                    });
                    ui.add_space(4.0);
                    ui.columns(2, |cols| {
                        let w = cols[0].available_width();
                        if compact_action_button(
                            &mut cols[0],
                            palette,
                            "Печать",
                            w,
                            false,
                            Some("printer"),
                        )
                        .clicked()
                        {
                            self.open_print_confirm();
                        }
                        if compact_action_button(
                            &mut cols[1],
                            palette,
                            "Папка",
                            w,
                            false,
                            Some("folder-open"),
                        )
                        .clicked()
                        {
                            self.open_output_dir();
                        }
                    });
                });
            },
        );
    }

    fn labels_ui(&mut self, ui: &mut egui::Ui) {
        let palette = self.skin.palette();
        let available = (ui.available_width() - 14.0).max(0.0);
        let gap = 8.0;
        let right_w = metrics::RIGHT_PANEL_WIDTH;
        let two_col = available >= 600.0;
        let left_w = if two_col {
            (available - right_w - gap).max(0.0)
        } else {
            available
        };
        let mut pick_source: u8 = 0;
        let mut clear_source = false;
        let date_snapshot = (
            self.labels.production_date.clone(),
            self.labels.expiry.clone(),
            self.labels.prod_format,
            self.labels.exp_format,
        );

        // Шапка экрана — на всю ширину, над обеими колонками: так карточка
        // «Предпросмотр» начинается вровень с верхним блоком слева.
        let summary = self.labels_summary();
        screen_header(ui, &palette, available, "Этикетки DataMatrix", &summary);

        let body_h = ui.available_height();
        if two_col {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                scroll_column(ui, "labels_left_scroll", left_w, body_h, |ui| {
                    self.labels_left_column(
                        ui,
                        &palette,
                        left_w,
                        &mut pick_source,
                        &mut clear_source,
                    );
                });
                fixed_column(ui, right_w, body_h, |ui| {
                    self.labels_right_column(ui, &palette, right_w);
                });
            });
        } else {
            egui::ScrollArea::vertical()
                .id_salt("labels_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.labels_left_column(
                        ui,
                        &palette,
                        left_w,
                        &mut pick_source,
                        &mut clear_source,
                    );
                    ui.add_space(10.0);
                    self.labels_right_column(ui, &palette, available);
                });
        }

        if date_snapshot
            != (
                self.labels.production_date.clone(),
                self.labels.expiry.clone(),
                self.labels.prod_format,
                self.labels.exp_format,
            )
        {
            self.labels.date_alert_suppressed = false;
            self.labels.date_alert_message = None;
            self.labels.date_alert_deadline = None;
        }
        if pick_source == 1 {
            self.add_codes_files();
        } else if pick_source == 2 {
            self.add_codes_folder();
        }
        if clear_source {
            self.clear_source();
            self.set_status("Источник очищен", false);
        }
    }

    fn quick_ui(&mut self, ui: &mut egui::Ui) {
        let palette = self.skin.palette();
        let available = (ui.available_width() - 14.0).max(0.0);
        let gap = 8.0;
        let right_w = metrics::RIGHT_PANEL_WIDTH;
        let two_col = available >= 600.0;
        let left_w = if two_col {
            (available - right_w - gap).max(0.0)
        } else {
            available
        };
        let before = self.quick_fields_snapshot();
        screen_header(
            ui,
            &palette,
            available,
            "Быстрый DataMatrix",
            "Один код на лист A4",
        );
        let body_h = ui.available_height();
        if two_col {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                scroll_column(ui, "quick_left_scroll", left_w, body_h, |ui| {
                    self.quick_left_column(ui, &palette, left_w);
                });
                fixed_column(ui, right_w, body_h, |ui| {
                    self.quick_right_column(ui, &palette, right_w);
                });
            });
        } else {
            egui::ScrollArea::vertical()
                .id_salt("quick_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.quick_left_column(ui, &palette, left_w);
                    ui.add_space(10.0);
                    self.quick_right_column(ui, &palette, available);
                });
        }
        if before != self.quick_fields_snapshot() {
            self.status = "Готово к работе".to_string();
            self.is_error = false;
        }
    }

    fn quick_fields_snapshot(&self) -> [String; 5] {
        [
            self.quick.text.clone(),
            self.quick.heading.clone(),
            self.quick.production_date.clone(),
            self.quick.expiry.clone(),
            self.quick.batch.clone(),
        ]
    }

    fn quick_clear_fields(&mut self) {
        self.quick.text.clear();
        self.quick.heading.clear();
        self.quick.production_date.clear();
        self.quick.expiry.clear();
        self.quick.batch.clear();
        self.status = "Готово к работе".to_string();
        self.is_error = false;
    }

    fn quick_left_column(&mut self, ui: &mut egui::Ui, palette: &theme::Palette, width: f32) {
        let focus_batch = take_batch_focus(ui.ctx());
        ui.scope_builder(
            egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_max_width(width);
                ui.spacing_mut().item_spacing.y = 6.0;
                let card_w = (width - 18.0).max(120.0);
                let col_gap = 6.0;
                let col3_w = ((card_w - 2.0 * col_gap) / 3.0).max(70.0);
                let codes_count = parse_csv_codes(&self.quick.text).len();

                settings_card(
                    ui,
                    palette,
                    "Коды маркировки",
                    Some("По одному в строке"),
                    |ui| {
                        labeled_field(
                            ui,
                            palette,
                            "Коды — по одному в строке",
                            card_w,
                            |ui| {
                                code_list_field(ui, &mut self.quick.text, card_w);
                            },
                        );
                        ui.add_space(4.0);
                        if codes_count > 0 {
                            ui.label(hint_text(
                            format!(
                                "Кодов: {codes_count} · каждый код печатается на отдельном листе A4"
                            ),
                            palette,
                        ));
                        } else {
                            ui.label(hint_text(
                            "Каждый код печатается на отдельном листе A4 и занимает его целиком.",
                            palette,
                        ));
                        }
                    },
                );

                settings_card(
                    ui,
                    palette,
                    "Данные этикетки",
                    Some("Наименование, сроки"),
                    |ui| {
                        labeled_field(ui, palette, "Наименование", card_w, |ui| {
                            text_field_max_hint(
                                ui,
                                &mut self.quick.heading,
                                card_w,
                                None,
                                Some("Например: Крем для рук 50 мл"),
                            );
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = col_gap;
                            labeled_field(
                                ui,
                                palette,
                                "Дата производства",
                                col3_w,
                                |ui| {
                                    icon_text_field_hint(
                                        ui,
                                        palette,
                                        &mut self.quick.production_date,
                                        col3_w,
                                        "calendar",
                                        "ММ.ГГГГ",
                                    );
                                },
                            );
                            labeled_field(ui, palette, "Годен до", col3_w, |ui| {
                                icon_text_field_hint(
                                    ui,
                                    palette,
                                    &mut self.quick.expiry,
                                    col3_w,
                                    "calendar",
                                    "ММ.ГГГГ",
                                );
                            });
                            labeled_field(ui, palette, "Партия", col3_w, |ui| {
                                let max = field_max_chars(ui, col3_w);
                                text_field_max_hint_focus(
                                    ui,
                                    &mut self.quick.batch,
                                    col3_w,
                                    Some(max),
                                    Some("LOT-2026-01"),
                                    "quick_batch_input",
                                    focus_batch,
                                );
                            });
                        });
                        ui.add_space(6.0);
                        ui.checkbox(&mut self.quick.show_code, "Печатать код под меткой");
                    },
                );

                settings_card(
                    ui,
                    palette,
                    "Сохранение",
                    Some("PDF-файл"),
                    |ui| {
                        folder_field(
                            ui,
                            palette,
                            "Путь для сохранения",
                            card_w,
                            &mut self.quick.output_dir,
                        );
                    },
                );
            },
        );
    }

    fn quick_right_column(&mut self, ui: &mut egui::Ui, palette: &theme::Palette, width: f32) {
        ui.scope_builder(
            egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_max_width(width);
                ui.spacing_mut().item_spacing.y = 6.0;
                settings_card(ui, palette, "Предпросмотр", None, |ui| {
                    let stage_fill = if palette.dark {
                        egui::Color32::from_rgb(0x0e, 0x12, 0x18)
                    } else {
                        palette.field
                    };
                    egui::Frame::new()
                        .fill(stage_fill)
                        .stroke(egui::Stroke::new(1.0_f32, palette.border))
                        .corner_radius(egui::CornerRadius::same(5))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            preview_viewport(ui, |ui| {
                                let preview_w = preview_fit_width(210.0, 297.0);
                                let key = self.quick_preview_key();
                                let texture =
                                    self.preview_pdf_texture(ui.ctx(), "quick", key, |app| {
                                        app.quick_preview_pdf()
                                    });
                                if let Some(texture) = texture {
                                    pdf_preview_image(ui, palette, &texture, preview_w);
                                } else {
                                    let preview_data = self.quick.preview();
                                    let code = preview_data.code.clone();
                                    let dm = code.as_deref().and_then(|code| {
                                        self.preview_dm(ui.ctx(), code, "210 × 297")
                                    });
                                    quick_page_preview(
                                        ui,
                                        palette,
                                        &preview_data,
                                        preview_w,
                                        dm.as_ref(),
                                    );
                                }
                            });
                        });
                    ui.add_space(2.0);
                    preview_footer(
                        ui,
                        palette,
                        "1 код / стр.",
                        "Книжная",
                        "A4 · 210 × 297",
                        false,
                    );
                });
                settings_card(ui, palette, "Действия", None, |ui| {
                    let full_w = ui.available_width();
                    if compact_action_button(
                        ui,
                        palette,
                        "Сгенерировать PDF",
                        full_w,
                        true,
                        Some("download"),
                    )
                    .clicked()
                    {
                        self.quick_generate();
                    }
                    ui.add_space(4.0);
                    ui.columns(2, |cols| {
                        let w = cols[0].available_width();
                        if compact_action_button(
                            &mut cols[0],
                            palette,
                            "Печать",
                            w,
                            false,
                            Some("printer"),
                        )
                        .clicked()
                        {
                            self.open_print_confirm();
                        }
                        if compact_action_button(
                            &mut cols[1],
                            palette,
                            "Папка",
                            w,
                            false,
                            Some("folder-open"),
                        )
                        .clicked()
                        {
                            self.open_output_dir();
                        }
                    });
                    ui.add_space(4.0);
                    let (line, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 1.0),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(line, 0, palette.border);
                    ui.add_space(4.0);
                    if utility_action_button(ui, palette, "Очистить поля", full_w).clicked()
                    {
                        self.quick_clear_fields();
                    }
                });
            },
        );
    }

    fn clear_selected_pdf(&mut self) {
        if self.pdf.job.is_some() {
            return;
        }
        self.pdf.pdf = None;
        self.pdf.last_result = None;
        self.pdf.last_error = None;
        self.pdf.preview_key = None;
        self.pdf.preview_texture = None;
        self.pdf.preview_pages = None;
        self.pdf.preview_bytes = 0;
        self.pdf.preview_error = None;
    }

    fn retry_pdf_page(&mut self, page: usize) {
        if self.pdf.job.is_some() || self.pdf.pdf.is_none() {
            return;
        }
        self.pdf.dpi = 600;
        self.pdf.preset = PdfPreset::Custom;
        self.pdf.page_mode = PdfPageMode::Range;
        self.pdf.page_from = page.max(1) as i32;
        self.pdf.page_to = page.max(1) as i32;
        self.set_status(format!("Повтор страницы {page} при 600 DPI…"), false);
        self.start_pdf_job(false);
    }

    fn pdf_ui(&mut self, ui: &mut egui::Ui) {
        let palette = self.skin.palette();
        self.update_pdf_preview(ui.ctx());
        let dropped: Vec<PathBuf> = ui.ctx().input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.add_pdf_paths(dropped);
        }
        let dragging = ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
        let available = (ui.available_width() - 14.0).max(0.0);
        let gap = 8.0;
        let right_w = 300.0_f32.min((available * 0.55).max(240.0));
        let two_col = available >= 540.0;
        let left_w = if two_col {
            (available - right_w - gap).max(0.0)
        } else {
            available
        };
        let summary = if let Some(progress) = &self.pdf.progress {
            if progress.pages > 0 {
                format!(
                    "Распознавание… стр. {} из {}",
                    progress.page, progress.pages
                )
            } else {
                "Распознавание…".to_string()
            }
        } else if let Some(result) = &self.pdf.last_result {
            format!("Готово · {} кодов · CSV сохранён", result.written)
        } else if let Some(error) = &self.pdf.last_error {
            error.clone()
        } else if self.pdf.pdf.is_some() {
            "PDF выбран".to_string()
        } else {
            String::new()
        };
        screen_header(ui, &palette, available, "PDF → CSV", &summary);
        let body_h = ui.available_height();
        if two_col {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                scroll_column(ui, "pdf_left_scroll", left_w, body_h, |ui| {
                    self.pdf_left_column(ui, &palette, left_w, dragging);
                });
                fixed_column(ui, right_w, body_h, |ui| {
                    self.pdf_right_column(ui, &palette, right_w);
                });
            });
        } else {
            egui::ScrollArea::vertical()
                .id_salt("pdf_narrow_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.pdf_left_column(ui, &palette, left_w, dragging);
                    self.pdf_right_column(ui, &palette, left_w);
                });
        }
    }

    fn pdf_left_column(
        &mut self,
        ui: &mut egui::Ui,
        palette: &theme::Palette,
        width: f32,
        dragging: bool,
    ) {
        let mut pick_pdf = false;
        let mut clear_pdf = false;
        pdf_card(ui, palette, "Источник PDF", |ui| {
            egui::Frame::new()
                .fill(if dragging {
                    palette.accent_soft
                } else {
                    palette.field
                })
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    if dragging {
                        palette.accent
                    } else {
                        palette.border
                    },
                ))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(8, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        if let Some(icon) = theme::icon("file-text", palette.muted, 18.0) {
                            ui.add(icon);
                        }
                        let text_w = (ui.available_width() - 128.0).max(60.0);
                        ui.add_sized(
                            [text_w, 24.0],
                            egui::Label::new(
                                egui::RichText::new("Перетащите PDF сюда или нажмите «Выбрать…»")
                                    .size(10.0)
                                    .color(palette.muted),
                            )
                            .truncate(),
                        );
                        if compact_action_button(
                            ui,
                            palette,
                            "Выбрать…",
                            92.0,
                            false,
                            Some("file-text"),
                        )
                        .clicked()
                        {
                            pick_pdf = true;
                        }
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("×").size(13.0))
                                    .min_size(egui::vec2(24.0, 24.0)),
                            )
                            .on_hover_text("Очистить выбранный PDF")
                            .clicked()
                        {
                            clear_pdf = true;
                        }
                    });
                });

            if let Some(path) = self.pdf.pdf.clone() {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                let pages = self.pdf.preview_pages.unwrap_or(0);
                let result = self
                    .pdf
                    .last_result
                    .as_ref()
                    .filter(|result| result.file == path);
                ui.add_space(2.0);
                ui.horizontal_top(|ui| {
                    let (thumb, _) =
                        ui.allocate_exact_size(egui::vec2(52.0, 68.0), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(thumb, egui::CornerRadius::same(4), palette.card_alt);
                    if let Some(texture) = &self.pdf.preview_texture {
                        ui.painter().with_clip_rect(thumb).image(
                            texture.id(),
                            thumb,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            if palette.dark {
                                palette.card_alt
                            } else {
                                egui::Color32::WHITE
                            },
                        );
                    }
                    if pages > 0 {
                        ui.painter().text(
                            thumb.right_bottom() - egui::vec2(4.0, 3.0),
                            egui::Align2::RIGHT_BOTTOM,
                            format!("1/{pages}"),
                            egui::FontId::proportional(8.0),
                            palette.text,
                        );
                    }
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width()).max(80.0));
                        ui.add(
                            egui::Label::new(egui::RichText::new(&name).size(10.0).monospace())
                                .truncate(),
                        )
                        .on_hover_text(path.display().to_string());
                        let mut meta = format_bytes(self.pdf.preview_bytes);
                        if pages > 0 {
                            meta.push_str(&format!(" · {pages} стр."));
                        }
                        if let Some(result) = result {
                            meta.push_str(&format!(" · {} кодов", result.written));
                        }
                        ui.label(hint_text(meta, palette));
                        ui.horizontal_wrapped(|ui| {
                            pdf_chip(ui, palette, "PDF", palette.muted);
                            if pages > 0 {
                                pdf_chip(ui, palette, &format!("{pages} стр"), palette.muted);
                            }
                            if result.is_some() {
                                pdf_chip(
                                    ui,
                                    palette,
                                    &format!("{} кодов найдено", result.map_or(0, |r| r.written)),
                                    palette.success,
                                );
                            }
                        });
                        if let Some(error) = &self.pdf.preview_error {
                            ui.label(hint_text(error.clone(), palette));
                        }
                    });
                });
            }
        });
        if pick_pdf {
            if let Some(paths) = rfd::FileDialog::new()
                .add_filter("PDF", &["pdf"])
                .pick_files()
            {
                if let Some(first) = paths.first().cloned() {
                    self.add_pdf_paths(paths);
                    self.ensure_pdf_in_queue(first);
                }
            }
        }
        if clear_pdf {
            self.clear_selected_pdf();
        }

        ui.add_space(8.0);
        let mut add_files = false;
        let mut recognize_all = false;
        let mut remove_index: Option<usize> = None;
        let running = self.pdf.job.is_some();
        pdf_card(ui, palette, "Очередь PDF", |ui| {
            if self.pdf.queue.is_empty() {
                ui.label(hint_text(
                    "Файлы ещё не добавлены — перетащите PDF или нажмите «Добавить PDF».",
                    palette,
                ));
            }
            for (index, item) in self.pdf.queue.iter().enumerate() {
                ui.horizontal(|ui| {
                    let color = match item.status {
                        PdfQueueStatus::Pending => palette.muted,
                        PdfQueueStatus::Running => palette.accent,
                        PdfQueueStatus::Done => palette.success,
                        PdfQueueStatus::Error => palette.danger,
                    };
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.0, color);
                    let name = item
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string())
                        .unwrap_or_else(|| item.path.display().to_string());
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(pdf_shorten(&name, 36))
                                .size(10.0)
                                .monospace()
                                .color(palette.text),
                        )
                        .truncate(),
                    )
                    .on_hover_text(item.path.display().to_string());
                    let badge = match item.status {
                        PdfQueueStatus::Pending => "ожидает".to_string(),
                        PdfQueueStatus::Running => "обработка".to_string(),
                        PdfQueueStatus::Done => format!("{} кодов", item.codes),
                        PdfQueueStatus::Error => "ошибка".to_string(),
                    };
                    pdf_chip(ui, palette, &badge, color);
                    if ui
                        .add_enabled(!running, egui::Button::new("✕").small())
                        .clicked()
                    {
                        remove_index = Some(index);
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                if style_button_with_icon(
                    ui,
                    palette,
                    "Добавить PDF",
                    ButtonKind::Secondary,
                    Some("files"),
                    !running,
                )
                .clicked()
                {
                    add_files = true;
                }
                if style_button_with_icon(
                    ui,
                    palette,
                    "Распознать все",
                    ButtonKind::Secondary,
                    Some("play"),
                    !running && !self.pdf.queue.is_empty(),
                )
                .clicked()
                {
                    recognize_all = true;
                }
            });
        });
        if let Some(index) = remove_index {
            if index < self.pdf.queue.len() {
                let removed = self.pdf.queue.remove(index);
                if self.pdf.pdf.as_ref() == Some(&removed.path) {
                    self.clear_selected_pdf();
                }
            }
        }
        if add_files {
            if let Some(paths) = rfd::FileDialog::new()
                .add_filter("PDF", &["pdf"])
                .pick_files()
            {
                self.add_pdf_paths(paths);
            }
        }
        if recognize_all {
            self.start_pdf_job(true);
        }

        ui.add_space(8.0);
        let mut preset = self.pdf.preset;
        let mut dpi = self.pdf.dpi;
        let mut page_mode = self.pdf.page_mode;
        let mut page_from = self.pdf.page_from;
        let mut page_to = self.pdf.page_to;
        let mut extraction = self.pdf.extraction;
        let mut deduplicate = self.pdf.deduplicate;
        let mut check_gtin = self.pdf.check_gtin;
        let mut advanced_open = self.pdf.advanced_open;
        let pages_hint = self.pdf.preview_pages.unwrap_or(0);
        let card_w = (width - 20.0).max(160.0);
        pdf_card(
            ui,
            palette,
            "Параметры распознавания",
            |ui| {
                labeled_field(
                    ui,
                    palette,
                    "Пресет извлечения",
                    card_w,
                    |ui| {
                        egui::ComboBox::from_id_salt("pdf_preset")
                            .selected_text(preset.title())
                            .width(ui.available_width())
                            .show_ui(ui, |ui| {
                                for (value, title) in PdfPreset::ALL {
                                    ui.selectable_value(&mut preset, value, title);
                                }
                            });
                    },
                );
                labeled_field(
                    ui,
                    palette,
                    "Диапазон страниц",
                    card_w,
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (value, title) in PdfPageMode::ALL {
                                ui.selectable_value(&mut page_mode, value, title);
                            }
                        });
                        if page_mode == PdfPageMode::Range {
                            ui.horizontal(|ui| {
                                ui.label(hint_text("с", palette));
                                ui.add(
                                    egui::DragValue::new(&mut page_from)
                                        .range(1..=99999)
                                        .speed(1.0),
                                );
                                ui.label(hint_text("по", palette));
                                ui.add(
                                    egui::DragValue::new(&mut page_to)
                                        .range(1..=99999)
                                        .speed(1.0),
                                );
                                if pages_hint > 0 {
                                    ui.label(hint_text(format!("из {pages_hint}"), palette));
                                }
                            });
                        }
                    },
                );
                labeled_field(ui, palette, "Плотность, DPI", card_w, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for value in [150u32, 200, 300, 400, 600] {
                            ui.selectable_value(&mut dpi, value, value.to_string());
                        }
                    });
                });
                if dpi < 300 {
                    warning_strip(
                        ui,
                        "DPI ниже 300 может снизить качество распознавания мелких кодов.",
                    );
                }
                let adv_label = if advanced_open {
                    "▾ Дополнительно"
                } else {
                    "▸ Дополнительно"
                };
                if style_button(ui, palette, adv_label, ButtonKind::Ghost) {
                    advanced_open = !advanced_open;
                }
                if advanced_open {
                    labeled_field(ui, palette, "Тип извлечения", card_w, |ui| {
                        egui::ComboBox::from_id_salt("pdf_extraction")
                            .selected_text(extraction.title())
                            .width(ui.available_width())
                            .show_ui(ui, |ui| {
                                for (value, title) in PdfExtractionKind::ALL {
                                    ui.selectable_value(&mut extraction, value, title);
                                }
                            });
                    });
                    ui.label(hint_text(
                        "Формат CSV: UTF-8 без BOM, один код в строке (как в текущей версии).",
                        palette,
                    ));
                    ui.checkbox(
                        &mut deduplicate,
                        egui::RichText::new("Дедупликация").size(10.0),
                    );
                    ui.checkbox(
                        &mut check_gtin,
                        egui::RichText::new("Проверять контрольный разряд GTIN").size(10.0),
                    );
                }
            },
        );
        if preset != self.pdf.preset {
            self.apply_pdf_preset(preset);
        } else {
            let manual_changed = dpi != self.pdf.dpi
                || page_mode != self.pdf.page_mode
                || page_from != self.pdf.page_from
                || page_to != self.pdf.page_to
                || extraction != self.pdf.extraction
                || deduplicate != self.pdf.deduplicate
                || check_gtin != self.pdf.check_gtin;
            self.pdf.dpi = dpi;
            self.pdf.page_mode = page_mode;
            self.pdf.page_from = page_from;
            self.pdf.page_to = page_to;
            self.pdf.extraction = extraction;
            self.pdf.deduplicate = deduplicate;
            self.pdf.check_gtin = check_gtin;
            self.pdf.advanced_open = advanced_open;
            if manual_changed {
                self.pdf.preset = PdfPreset::Custom;
            }
        }

        ui.add_space(8.0);
        pdf_card(
            ui,
            palette,
            "Сохранение результата",
            |ui| {
                let field_w = ui.available_width();
                folder_field(
                    ui,
                    palette,
                    "Путь для сохранения",
                    field_w,
                    &mut self.pdf.output_dir,
                );
                if let Some(stem) = self
                    .pdf
                    .pdf
                    .as_ref()
                    .and_then(|path| path.file_stem())
                    .map(|stem| stem.to_string_lossy().to_string())
                {
                    ui.horizontal_wrapped(|ui| {
                        pdf_chip(ui, palette, &format!("{stem}.csv"), palette.text);
                        pdf_chip(ui, palette, "UTF-8 · один код в строке", palette.muted);
                    });
                }
                ui.checkbox(
                    &mut self.pdf.open_folder_after,
                    egui::RichText::new("Открыть папку после сохранения").size(10.0),
                );
                ui.checkbox(
                    &mut self.pdf.open_csv_after,
                    egui::RichText::new("Открыть CSV после сохранения").size(10.0),
                );
            },
        );
    }

    fn pdf_right_column(&mut self, ui: &mut egui::Ui, palette: &theme::Palette, _width: f32) {
        let progress = self.pdf.progress.clone();
        let result = self.pdf.last_result.clone();
        let error = self.pdf.last_error.clone();
        let selected = self.pdf.pdf.is_some();
        let running = self.pdf.job.is_some();
        let pages_hint = self.pdf.preview_pages.unwrap_or(0);
        let mut recognize = false;
        let mut cancel = false;
        let mut open_csv = false;
        let mut open_folder = false;
        let mut transfer = false;
        let mut copy_all = false;
        let mut open_journal = false;
        let mut clear = false;
        let mut overlap_choice: Option<bool> = None;
        let mut retry_page: Option<usize> = None;

        pdf_card(ui, palette, "Предпросмотр CSV", |ui| {
            let stage_w = ui.available_width();
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(stage_w, 170.0), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, egui::CornerRadius::same(6), palette.field);
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(6),
                egui::Stroke::new(1.0_f32, palette.border),
                egui::StrokeKind::Inside,
            );
            let row_count = result.as_ref().map_or(0, |result| result.written);
            painter.text(
                rect.right_top() + egui::vec2(-8.0, 7.0),
                egui::Align2::RIGHT_TOP,
                format!("CSV · {row_count} строк"),
                egui::FontId::proportional(8.5),
                palette.muted,
            );
            if let Some(progress) = &progress {
                painter.rect_filled(
                    rect,
                    egui::CornerRadius::same(6),
                    egui::Color32::from_rgba_unmultiplied(13, 16, 21, 220),
                );
                let fraction = if progress.pages > 0 {
                    progress.page as f32 / progress.pages as f32
                } else {
                    0.0
                };
                let inner = rect.shrink(12.0);
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(inner)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                    |ui| {
                        ui.label(
                            egui::RichText::new("Распознавание PDF…")
                                .size(10.5)
                                .strong()
                                .color(palette.text),
                        );
                        ui.label(
                            egui::RichText::new(&progress.file)
                                .size(9.5)
                                .color(palette.muted),
                        );
                        ui.add_space(4.0);
                        progress_track(ui, fraction);
                        ui.horizontal(|ui| {
                            ui.label(hint_text(
                                format!(
                                    "Страница {} из {}",
                                    progress.page.max(1),
                                    progress.pages.max(1)
                                ),
                                palette,
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(hint_text(
                                        format!("{:.0}%", fraction * 100.0),
                                        palette,
                                    ));
                                },
                            );
                        });
                        ui.horizontal(|ui| {
                            if style_button(ui, palette, "Отмена", ButtonKind::Secondary) {
                                cancel = true;
                            }
                            let elapsed = progress.started.elapsed().as_secs_f32();
                            let eta = if progress.page > 0 && progress.pages > progress.page {
                                elapsed * (progress.pages - progress.page) as f32
                                    / progress.page as f32
                            } else {
                                0.0
                            };
                            ui.label(hint_text(format!("Осталось ~{eta:.1} сек"), palette));
                        });
                    },
                );
            } else if let Some(result) = &result {
                let inner = rect.shrink(8.0);
                let inner_w = inner.width();
                let cols = [
                    inner.left(),
                    inner.left() + inner_w * 0.07,
                    inner.left() + inner_w * 0.50,
                    inner.left() + inner_w * 0.74,
                ];
                let mut y = inner.top() + 18.0;
                for (x, title) in [
                    (cols[0], "#"),
                    (cols[1], "Код"),
                    (cols[2], "GTIN"),
                    (cols[3], "Серийный"),
                ] {
                    painter.text(
                        egui::pos2(x, y),
                        egui::Align2::LEFT_TOP,
                        title,
                        egui::FontId::proportional(8.0),
                        palette.muted,
                    );
                }
                y += 14.0;
                for (index, code) in result.codes.iter().take(5).enumerate() {
                    let (gtin, serial) = pdf_preview_parts(code);
                    let values = [
                        (index + 1).to_string(),
                        pdf_shorten(code, 22),
                        if gtin.is_empty() {
                            "—".to_string()
                        } else {
                            gtin
                        },
                        if serial.is_empty() {
                            "—".to_string()
                        } else {
                            serial
                        },
                    ];
                    for (column, value) in values.iter().enumerate() {
                        painter.text(
                            egui::pos2(cols[column], y),
                            egui::Align2::LEFT_TOP,
                            value,
                            if column == 0 {
                                egui::FontId::proportional(8.5)
                            } else {
                                egui::FontId::monospace(8.0)
                            },
                            if column == 1 {
                                palette.text
                            } else {
                                palette.muted
                            },
                        );
                    }
                    y += 19.0;
                }
                if result.codes.len() > 5 {
                    painter.text(
                        egui::pos2(inner.left(), inner.bottom() - 8.0),
                        egui::Align2::LEFT_BOTTOM,
                        format!("… ещё {} строк", result.codes.len() - 5),
                        egui::FontId::proportional(8.0),
                        palette.muted,
                    );
                }
            } else if let Some(error) = &error {
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(rect.shrink(14.0))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                    |ui| {
                        ui.label(
                            egui::RichText::new("Ошибка распознавания")
                                .size(10.5)
                                .strong()
                                .color(palette.danger),
                        );
                        ui.label(egui::RichText::new(error).size(9.5).color(palette.muted));
                    },
                );
            } else {
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(rect.shrink(14.0)).layout(
                        egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    ),
                    |ui| {
                        ui.label(
                            egui::RichText::new(if selected {
                                "Структура CSV появится после распознавания"
                            } else {
                                "Выберите PDF — здесь появится структура CSV"
                            })
                            .size(10.0)
                            .color(palette.muted),
                        );
                    },
                );
            }
            ui.horizontal(|ui| {
                ui.label(hint_text(format!("Строк: {row_count}"), palette));
                ui.label(hint_text("|", palette));
                let pages = result
                    .as_ref()
                    .map_or(pages_hint, |result| result.per_page.len());
                ui.label(hint_text(format!("Стр. PDF: {pages}"), palette));
            });
        });

        if let Some(result) = &result {
            ui.add_space(6.0);
            pdf_card(ui, palette, "", |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let pages = result.per_page.len();
                ui.label(
                    egui::RichText::new(format!(
                        "✓ Распознано {} кодов из {} страниц",
                        result.written, pages
                    ))
                    .size(10.0)
                    .strong()
                    .color(palette.success),
                );
                ui.label(hint_text(
                    format!(
                        "{} ошибок · {} дубликатов отфильтровано · ~{:.1} сек при {} DPI",
                        result.empty_pages.len(),
                        result.duplicates,
                        result.elapsed_ms as f32 / 1000.0,
                        result.dpi
                    ),
                    palette,
                ));
                ui.horizontal(|ui| {
                    for (value, label) in [
                        (result.found, "найдено"),
                        (result.unique, "уникальных"),
                        (result.written, "в CSV"),
                    ] {
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(value.to_string())
                                    .size(11.0)
                                    .strong()
                                    .color(palette.text),
                            );
                            ui.label(egui::RichText::new(label).size(8.0).color(palette.muted));
                        });
                        ui.add_space(10.0);
                    }
                });
                if !result.per_page.is_empty() {
                    let line = result
                        .per_page
                        .iter()
                        .map(|(page, count)| format!("стр. {page} — {count}"))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    ui.add(
                        egui::Label::new(egui::RichText::new(line).size(8.5).color(palette.muted))
                            .wrap(),
                    );
                }
            });
            if !result.empty_pages.is_empty() || result.gtin_invalid > 0 {
                ui.add_space(6.0);
                pdf_card(ui, palette, "Проблемные страницы", |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for page in result.empty_pages.iter().take(2) {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("Стр. {page} · коды не найдены"))
                                    .size(9.0)
                                    .color(palette.text),
                            );
                            if ui
                                .add(egui::Button::new(
                                    egui::RichText::new("Повторить 600 DPI").size(8.0),
                                ))
                                .clicked()
                            {
                                retry_page = Some(*page);
                            }
                        });
                    }
                    if result.empty_pages.len() > 2 {
                        ui.label(hint_text(
                            format!("… и ещё {}", result.empty_pages.len() - 2),
                            palette,
                        ));
                    }
                    if result.gtin_invalid > 0 {
                        ui.label(hint_text(
                            format!(
                                "Кодов с проблемным контрольным разрядом GTIN: {}",
                                result.gtin_invalid
                            ),
                            palette,
                        ));
                    }
                });
            }
            if result.overlap_count > 0 {
                ui.add_space(6.0);
                pdf_card(
                    ui,
                    palette,
                    "Пересечения с существующим CSV",
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        let file = result
                            .overlap_file
                            .as_ref()
                            .and_then(|path| path.file_name())
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_default();
                        ui.label(
                            egui::RichText::new(format!(
                                "{} кодов уже есть в {file}",
                                result.overlap_count
                            ))
                            .size(9.0)
                            .color(palette.text),
                        );
                        if result.overlap_excluded {
                            ui.label(hint_text("Дубликаты исключены", palette));
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add(egui::Button::new(
                                        egui::RichText::new("Исключить дубликаты").size(8.0),
                                    ))
                                    .clicked()
                                {
                                    overlap_choice = Some(true);
                                }
                                if ui
                                    .add(egui::Button::new(
                                        egui::RichText::new("Оставить все").size(8.0),
                                    ))
                                    .clicked()
                                {
                                    overlap_choice = Some(false);
                                }
                            });
                        }
                    },
                );
            }
        }

        let actions_estimate = 156.0;
        let remaining = (ui.available_height() - actions_estimate).max(0.0);
        if remaining > 0.0 {
            ui.add_space(remaining);
        }
        pdf_card(ui, palette, "Действия", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if style_button_with_icon(
                ui,
                palette,
                "Распознать и сохранить CSV",
                ButtonKind::Primary,
                Some("file-spreadsheet"),
                selected && !running,
            )
            .clicked()
            {
                recognize = true;
            }
            ui.horizontal_wrapped(|ui| {
                if style_button_enabled(
                    ui,
                    palette,
                    "Открыть CSV",
                    ButtonKind::Secondary,
                    result.is_some(),
                ) {
                    open_csv = true;
                }
                if style_button(ui, palette, "Папка", ButtonKind::Secondary) {
                    open_folder = true;
                }
            });
            if let Some(result) = &result {
                if ui
                    .link(
                        egui::RichText::new(format!(
                            "Передать {} кодов в Этикетки DataMatrix →",
                            result.written
                        ))
                        .size(9.5)
                        .color(palette.accent),
                    )
                    .clicked()
                {
                    transfer = true;
                }
            }
            ui.horizontal_wrapped(|ui| {
                if style_button_enabled(
                    ui,
                    palette,
                    "Копировать все",
                    ButtonKind::Secondary,
                    result.is_some(),
                ) {
                    copy_all = true;
                }
                if style_button(ui, palette, "Журнал", ButtonKind::Secondary) {
                    open_journal = true;
                }
                if style_button_enabled(ui, palette, "Очистить", ButtonKind::Secondary, !running)
                {
                    clear = true;
                }
            });
        });

        if cancel {
            self.cancel_pdf_job();
        }
        if recognize {
            self.start_pdf_job(false);
        }
        if let Some(choice) = overlap_choice {
            self.apply_pdf_overlap_choice(choice);
        }
        if let Some(page) = retry_page {
            self.retry_pdf_page(page);
        }
        if open_csv {
            if let Some(result) = &self.pdf.last_result {
                match open_file_with_default_app(&result.csv) {
                    Ok(()) => self.set_status(format!("Открываю {}", result.csv.display()), false),
                    Err(err) => self.set_status(format!("Не удалось открыть CSV: {err}"), true),
                }
            }
        }
        if open_folder {
            let dir = self
                .pdf
                .last_result
                .as_ref()
                .and_then(|result| result.csv.parent().map(PathBuf::from))
                .unwrap_or_else(|| self.pdf.output_dir.clone());
            open_folder_path(&dir);
            self.set_status(format!("Открываю {}", dir.display()), false);
        }
        if transfer {
            self.transfer_pdf_result_to_labels();
        }
        if copy_all {
            if let Some(result) = &self.pdf.last_result {
                let text = result.codes.join("\r\n");
                ui.ctx().copy_text(text);
                self.set_status("Коды скопированы в буфер обмена", false);
            }
        }
        if open_journal {
            self.tab = Tab::Journal;
            self.show_settings = false;
        }
        if clear {
            self.clear_pdf_result();
        }
    }

    fn merge_ui(&mut self, ui: &mut egui::Ui) {
        let palette = self.skin.palette();
        let form_width = ui.available_width();
        screen_header(ui, &palette, form_width, "Объединение PDF", "");

        ui.horizontal(|ui| {
            if compact_action_button(ui, &palette, "Добавить PDF…", 150.0, true, Some("files"))
                .clicked()
                && let Some(paths) = rfd::FileDialog::new()
                    .add_filter("PDF", &["pdf"])
                    .pick_files()
            {
                self.merge.files.extend(paths);
            }
            if compact_action_button(ui, &palette, "Очистить список", 160.0, false, Some("trash"))
                .clicked()
            {
                self.merge.files.clear();
            }
        });

        ui.add_space(6.0);
        if self.merge.files.is_empty() {
            ui.label(hint_text(
                "Файлы не добавлены — порядок в списке станет порядком страниц.",
                &palette,
            ));
        }
        let mut remove: Option<usize> = None;
        let row_width = ui.available_width();
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (index, path) in self.merge.files.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let button_size = 22.0;
                    let label_width = (row_width - button_size - 4.0).max(80.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(label_width, button_size),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            let text = format!("{}. {}", index + 1, path.display());
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&text).size(12.0).color(palette.text),
                                )
                                .truncate(),
                            )
                            .on_hover_text(text);
                        },
                    );
                    if icon_button_sized(ui, "trash", palette.danger, "Удалить", button_size, 14.0)
                    {
                        remove = Some(index);
                    }
                });
            }
        });
        if let Some(index) = remove {
            self.merge.files.remove(index);
        }

        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(260.0);
                labeled_field(
                    ui,
                    &palette,
                    "Единый размер этикетки, мм",
                    240.0,
                    |ui| {
                        icon_combo(ui, &palette, "ruler", 240.0, |ui| {
                            egui::ComboBox::from_id_salt("merge_label_size")
                                .selected_text(self.merge.size.clone())
                                .width(ui.available_width())
                                .show_ui(ui, |ui| {
                                    for size in SIZES {
                                        ui.selectable_value(
                                            &mut self.merge.size,
                                            (*size).to_string(),
                                            *size,
                                        );
                                    }
                                });
                        });
                    },
                );
                ui.label(hint_text(
                    "PDF будет распознан и пересобран из кодов DataMatrix в выбранном размере.",
                    &palette,
                ));
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.label(field_label_text("Предпросмотр", &palette));
                let size = self.merge.size.clone();
                let texture = self.preview_pdf_texture(ui.ctx(), "merge", size.clone(), |app| {
                    app.merge_preview_pdf()
                });
                if let Some(texture) = texture {
                    pdf_preview_image(ui, &palette, &texture, 130.0);
                } else {
                    merge_label_preview(ui, &palette, &size);
                }
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        size_badge(ui, &palette, &size, false);
                    });
                });
            });
        });

        ui.add_space(8.0);
        folder_field(
            ui,
            &palette,
            "Путь для сохранения",
            form_width,
            &mut self.merge.output_dir,
        );

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if compact_action_button(ui, &palette, "Объединить PDF", 170.0, true, Some("files"))
                .clicked()
            {
                self.merge_pdfs();
            }
            let can_open = self
                .merge
                .last_pdf
                .as_ref()
                .is_some_and(|path| path.is_file());
            if crate::progress::centered_button(
                ui,
                &palette,
                "Открыть объединённый PDF",
                crate::progress::CenteredButtonDims {
                    width: 230.0,
                    height: 25.0,
                    primary: false,
                },
                None,
                can_open,
            )
            .clicked()
            {
                self.open_merged_pdf();
            }
        });
    }

    fn scanner_ui(&mut self, ui: &mut egui::Ui) {
        let palette = self.skin.palette();
        let available = (ui.available_width() - 14.0).max(0.0);
        let gap = 8.0;
        let right_w = SCANNER_RIGHT_PANEL_WIDTH;
        let two_col = available >= 600.0;
        let left_w = if two_col {
            (available - right_w - gap).max(0.0)
        } else {
            available
        };
        screen_header(
            ui,
            &palette,
            available,
            "Сканер",
            "Проверка COM-порта и потока DataMatrix в реальном времени",
        );
        let body_h = ui.available_height();
        if two_col {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                scroll_column(ui, "scanner_left_scroll", left_w, body_h, |ui| {
                    self.scanner_left_column(ui, &palette, left_w);
                });
                fixed_column(ui, right_w, body_h, |ui| {
                    self.scanner_right_column(ui, &palette, right_w);
                });
            });
        } else {
            egui::ScrollArea::vertical()
                .id_salt("scanner_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.scanner_left_column(ui, &palette, left_w);
                    ui.add_space(10.0);
                    self.scanner_right_column(ui, &palette, available);
                });
        }
    }

    fn scanner_left_column(&mut self, ui: &mut egui::Ui, palette: &theme::Palette, width: f32) {
        ui.scope_builder(
            egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_max_width(width);
                ui.spacing_mut().item_spacing.y = 4.0;

                let inner_gap = 6.0;
                let connected = self.scanner.connected();
                let pill_text = self
                    .scanner
                    .connected_label
                    .clone()
                    .unwrap_or_else(|| "Порт закрыт".to_string());

                settings_card_tight(
                    ui,
                    palette,
                    "Настройки COM-порта",
                    Some("параметры кадра"),
                    |ui| {
                        let inner = ui.available_width();
                        let two_w = ((inner - inner_gap) / 2.0).max(80.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = inner_gap;
                            labeled_field(ui, palette, "COM-порт", two_w, |ui| {
                                let current = self
                                    .scanner
                                    .port
                                    .clone()
                                    .unwrap_or_else(|| "нет портов".to_string());
                                egui::ComboBox::from_id_salt("scanner_port")
                                    .selected_text(current)
                                    .width(two_w)
                                    .show_ui(ui, |ui| {
                                        for port in self.scanner.ports.clone() {
                                            let selected =
                                                self.scanner.port.as_deref() == Some(port.as_str());
                                            if ui.selectable_label(selected, &port).clicked() {
                                                self.scanner.port = Some(port);
                                            }
                                        }
                                    });
                            });
                            labeled_field(ui, palette, "Скорость (Baud)", two_w, |ui| {
                                egui::ComboBox::from_id_salt("scanner_baud")
                                    .selected_text(self.scanner.baud.to_string())
                                    .width(two_w)
                                    .show_ui(ui, |ui| {
                                        for baud in [9600u32, 19200, 38400, 57600, 115200] {
                                            ui.selectable_value(
                                                &mut self.scanner.baud,
                                                baud,
                                                baud.to_string(),
                                            );
                                        }
                                    });
                            });
                        });
                        ui.add_space(4.0);
                        let four_w = ((inner - 3.0 * inner_gap) / 4.0).max(60.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = inner_gap;
                            labeled_field(ui, palette, "Биты данных", four_w, |ui| {
                                egui::ComboBox::from_id_salt("scanner_data_bits")
                                    .selected_text(self.scanner.data_bits.to_string())
                                    .width(four_w)
                                    .show_ui(ui, |ui| {
                                        for bits in [8u8, 7] {
                                            ui.selectable_value(
                                                &mut self.scanner.data_bits,
                                                bits,
                                                bits.to_string(),
                                            );
                                        }
                                    });
                            });
                            labeled_field(ui, palette, "Чётность", four_w, |ui| {
                                egui::ComboBox::from_id_salt("scanner_parity")
                                    .selected_text(self.scanner.parity.label())
                                    .width(four_w)
                                    .show_ui(ui, |ui| {
                                        for parity in [
                                            dctools_scan::Parity::None,
                                            dctools_scan::Parity::Even,
                                            dctools_scan::Parity::Odd,
                                        ] {
                                            ui.selectable_value(
                                                &mut self.scanner.parity,
                                                parity,
                                                parity.label(),
                                            );
                                        }
                                    });
                            });
                            labeled_field(ui, palette, "Стоп-биты", four_w, |ui| {
                                egui::ComboBox::from_id_salt("scanner_stop_bits")
                                    .selected_text(self.scanner.stop_bits.to_string())
                                    .width(four_w)
                                    .show_ui(ui, |ui| {
                                        for bits in [1u8, 2] {
                                            ui.selectable_value(
                                                &mut self.scanner.stop_bits,
                                                bits,
                                                bits.to_string(),
                                            );
                                        }
                                    });
                            });
                            labeled_field(ui, palette, "Поток", four_w, |ui| {
                                egui::ComboBox::from_id_salt("scanner_flow")
                                    .selected_text(self.scanner.flow.label())
                                    .width(four_w)
                                    .show_ui(ui, |ui| {
                                        for flow in [
                                            dctools_scan::FlowControl::None,
                                            dctools_scan::FlowControl::RtsCts,
                                            dctools_scan::FlowControl::XonXoff,
                                        ] {
                                            ui.selectable_value(
                                                &mut self.scanner.flow,
                                                flow,
                                                flow.label(),
                                            );
                                        }
                                    });
                            });
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = inner_gap;
                            let half = ((inner - inner_gap) / 2.0).max(70.0);
                            if compact_action_button(
                                ui,
                                palette,
                                "Обновить порты",
                                half,
                                false,
                                None,
                            )
                            .clicked()
                            {
                                self.scanner_refresh_ports(true);
                            }
                            let label = if self.scanner.connected() {
                                "Отключить"
                            } else {
                                "Подключить"
                            };
                            if compact_action_button(ui, palette, label, half, false, None)
                                .clicked()
                            {
                                if self.scanner.connected() {
                                    self.scanner_disconnect();
                                } else {
                                    self.scanner_connect();
                                }
                            }
                        });
                    },
                );

                settings_card_right(
                    ui,
                    palette,
                    "Режим проверки",
                    4,
                    |ui| scanner_status_pill(ui, palette, connected, &pill_text),
                    |ui| {
                        let inner = ui.available_width();
                        let half = ((inner - inner_gap) / 2.0).max(70.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = inner_gap;
                            if compact_action_button(
                                ui,
                                palette,
                                "Ожидать сканирование",
                                half,
                                false,
                                None,
                            )
                            .clicked()
                            {
                                self.scanner_wait_for_scan();
                            }
                            if compact_action_button(
                                ui,
                                palette,
                                "Отправить тестовый запрос",
                                half,
                                false,
                                None,
                            )
                            .clicked()
                            {
                                self.scanner_send_test_request();
                            }
                        });
                        ui.add_space(4.0);
                        let (line, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 1.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(line, 0, palette.border);
                        ui.add_space(4.0);
                        let third = ((inner - 2.0 * inner_gap) / 3.0).max(55.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = inner_gap;
                            if compact_action_button(
                                ui,
                                palette,
                                "Очистить лог",
                                third,
                                false,
                                None,
                            )
                            .clicked()
                            {
                                self.scanner_clear_log();
                            }
                            if compact_action_button(
                                ui,
                                palette,
                                "Сохранить CSV",
                                third,
                                false,
                                None,
                            )
                            .clicked()
                            {
                                self.scanner_save_csv();
                            }
                            if compact_action_button(
                                ui,
                                palette,
                                "Журнал диагностики",
                                third,
                                false,
                                None,
                            )
                            .clicked()
                            {
                                self.scanner_diag_text = Some(dctools_scan::collect_diagnostic());
                                self.show_scanner_diag = true;
                            }
                        });
                    },
                );

                settings_card_tight(
                    ui,
                    palette,
                    "Поток данных",
                    Some("ASCII / HEX / время"),
                    |ui| {
                        let log_width = ui.available_width();
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgb(0x0e, 0x12, 0x18))
                            .stroke(egui::Stroke::new(1.0_f32, palette.border))
                            .corner_radius(egui::CornerRadius::same(5))
                            .inner_margin(egui::Margin::same(6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.set_min_height(120.0);
                                ui.set_max_height(120.0);
                                egui::ScrollArea::vertical()
                                    .id_salt("scanner_log")
                                    .auto_shrink([false, false])
                                    .stick_to_bottom(true)
                                    .show(ui, |ui| {
                                        if self.scanner.log.is_empty() {
                                            ui.label(
                                                egui::RichText::new("Журнал пуст")
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(scan_log_muted()),
                                            );
                                        } else {
                                            for entry in &self.scanner.log {
                                                let job = scan_log_job(
                                                    entry,
                                                    (log_width - 12.0).max(80.0),
                                                );
                                                ui.add(egui::Label::new(job).selectable(true));
                                            }
                                        }
                                    });
                            });
                    },
                );
            },
        );
    }

    fn scanner_right_column(&mut self, ui: &mut egui::Ui, palette: &theme::Palette, width: f32) {
        ui.scope_builder(
            egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_max_width(width);
                ui.spacing_mut().item_spacing.y = 6.0;
                let last_code = self.scanner.last_code.clone();
                let dm = last_code
                    .as_deref()
                    .and_then(|code| self.preview_dm(ui.ctx(), code, "20 × 20"));
                let count = self.scanner.codes.len();
                let port = self.scanner.port.clone().unwrap_or_else(|| "—".to_string());
                let meta = format!(
                    "{port} @ {} {}",
                    self.scanner.baud,
                    self.scanner.frame_label()
                );

                settings_card(
                    ui,
                    palette,
                    "Последний код",
                    Some("DataMatrix"),
                    |ui| {
                        let stage_fill = if palette.dark {
                            egui::Color32::from_rgb(0x0e, 0x12, 0x18)
                        } else {
                            palette.field
                        };
                        egui::Frame::new()
                            .fill(stage_fill)
                            .stroke(egui::Stroke::new(1.0_f32, palette.border))
                            .corner_radius(egui::CornerRadius::same(5))
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 142.0),
                                    egui::Sense::hover(),
                                );
                                if let Some(code) = last_code.as_deref() {
                                    let dm_rect = egui::Rect::from_center_size(
                                        egui::pos2(rect.center().x, rect.top() + 46.0),
                                        egui::vec2(56.0, 56.0),
                                    );
                                    ui.painter().rect_filled(
                                        dm_rect.expand(4.0),
                                        egui::CornerRadius::same(4),
                                        egui::Color32::WHITE,
                                    );
                                    if let Some(texture) = dm.as_ref() {
                                        ui.painter().image(
                                            texture.id(),
                                            dm_rect,
                                            egui::Rect::from_min_max(
                                                egui::pos2(0.0, 0.0),
                                                egui::pos2(1.0, 1.0),
                                            ),
                                            egui::Color32::WHITE,
                                        );
                                    } else if let Some(icon) = theme::icon(
                                        "datamatrix",
                                        egui::Color32::from_rgb(0x11, 0x11, 0x11),
                                        44.0,
                                    ) {
                                        ui.put(
                                            egui::Rect::from_center_size(
                                                dm_rect.center(),
                                                egui::vec2(44.0, 44.0),
                                            ),
                                            icon,
                                        );
                                    }
                                    let display: String =
                                        code.chars().filter(|c| !c.is_control()).collect();
                                    let text_rect = egui::Rect::from_min_max(
                                        egui::pos2(rect.left(), rect.top() + 92.0),
                                        egui::pos2(rect.right(), rect.bottom()),
                                    );
                                    ui.allocate_new_ui(
                                        egui::UiBuilder::new().max_rect(text_rect),
                                        |ui| {
                                            ui.set_width(text_rect.width());
                                            ui.with_layout(
                                                egui::Layout::top_down(egui::Align::Center),
                                                |ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(display)
                                                                .monospace()
                                                                .size(10.0)
                                                                .color(palette.text),
                                                        )
                                                        .truncate(),
                                                    );
                                                },
                                            );
                                        },
                                    );
                                } else {
                                    ui.painter().text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "—",
                                        egui::FontId::proportional(20.0),
                                        palette.muted,
                                    );
                                }
                            });
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("Получено кодов: {count}"))
                                    .size(10.5)
                                    .color(palette.muted),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(meta)
                                                .size(10.5)
                                                .color(palette.muted),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        });
                    },
                );

                settings_card(ui, palette, "Действия", None, |ui| {
                    let full_w = ui.available_width();
                    if compact_action_button(ui, palette, "Сохранить CSV…", full_w, true, None)
                        .clicked()
                    {
                        self.scanner_save_csv();
                    }
                    ui.add_space(4.0);
                    ui.columns(2, |cols| {
                        let w = cols[0].available_width();
                        if compact_action_button(&mut cols[0], palette, "Печать", w, false, None)
                            .clicked()
                        {
                            self.scanner_print_log();
                        }
                        if compact_action_button(&mut cols[1], palette, "Папка", w, false, None)
                            .clicked()
                        {
                            self.scanner_open_folder();
                        }
                    });
                    ui.add_space(4.0);
                    let (line, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 1.0),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(line, 0, palette.border);
                    ui.add_space(4.0);
                    if utility_action_button(ui, palette, "Очистить", full_w).clicked() {
                        self.scanner_clear_all();
                    }
                });
            },
        );
    }

    fn journal_ui(&mut self, ui: &mut egui::Ui) {
        let palette = self.skin.palette();
        screen_header(ui, &palette, ui.available_width(), "Журнал", "");
        let log_path = log_file_path();
        ui.horizontal_wrapped(|ui| {
            if style_button_with_icon(
                ui,
                &palette,
                "Открыть файл журнала",
                ButtonKind::Secondary,
                Some("scroll-text"),
                true,
            )
            .clicked()
            {
                match open_file_with_default_app(&log_path) {
                    Ok(()) => self.set_status(format!("Открываю {}", log_path.display()), false),
                    Err(err) => self.set_status(format!("Не удалось открыть журнал: {err}"), true),
                }
            }
            ui.label(hint_text(
                format!("Файл журнала: {}", log_path.display()),
                &palette,
            ));
        });
        ui.add_space(6.0);
        ui.columns(2, |cols| {
            let w = cols[0].available_width();
            if compact_action_button(
                &mut cols[0],
                &palette,
                "Отчёт о печати за день",
                w,
                true,
                Some("chart-column"),
            )
            .clicked()
            {
                self.open_print_report();
            }
            if compact_action_button(
                &mut cols[1],
                &palette,
                "Excel-дашборд по партии",
                w,
                false,
                Some("file-spreadsheet"),
            )
            .clicked()
            {
                self.dashboard_dialog();
            }
        });
        ui.add_space(6.0);
        if self.journal.is_empty() {
            ui.label(hint_text(
                "Пока нет записей — операции будут появляться здесь.",
                &palette,
            ));
            return;
        }
        for line in self.journal.iter().rev() {
            ui.add(egui::Label::new(mono_hint_text(line, &palette)).wrap());
        }
    }

    fn converter_ui(&mut self, ui: &mut egui::Ui) {
        let palette = self.skin.palette();
        let form_width = ui.available_width();
        screen_header(
            ui,
            &palette,
            form_width,
            "Конвертер",
            "30 конверсий как в Python-версии: PDF, Word, Excel, HTML, Markdown, CSV, PNG и JPG.",
        );

        labeled_field(ui, &palette, "Конверсия", form_width, |ui| {
            egui::ComboBox::from_id_salt("conv_pair")
                .selected_text(self.converter.pair.label())
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for pair in dctools_convert::PAIRS {
                        ui.selectable_value(&mut self.converter.pair, pair, pair.label());
                    }
                });
        });

        labeled_field(ui, &palette, "Файл", form_width, |ui| {
            ui.horizontal(|ui| {
                let text = self
                    .converter
                    .input
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "файл не выбран".to_string());
                let field_w = (ui.available_width() - 112.0).max(80.0);
                path_frame(ui, &palette, &text, field_w);
                if style_button_with_icon(
                    ui,
                    &palette,
                    "Выбрать…",
                    ButtonKind::Secondary,
                    Some("file-text"),
                    true,
                )
                .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Входной файл", &[self.converter.pair.input_extension()])
                        .pick_file()
                {
                    self.converter.input = Some(path);
                }
            });
        });

        folder_field(
            ui,
            &palette,
            "Путь для сохранения",
            form_width,
            &mut self.converter.output_dir,
        );

        ui.add_space(4.0);
        let result_ext = self.converter.pair.output_extension();
        egui::Frame::new()
            .fill(palette.accent_soft)
            .stroke(egui::Stroke::new(1.0_f32, palette.border))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(11, 9))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(hint_text("Результат", &palette));
                    ui.label(total_text(result_ext, &palette));
                });
            });

        ui.add_space(8.0);
        if style_button_with_icon(
            ui,
            &palette,
            "Конвертировать",
            ButtonKind::Primary,
            Some("arrow-left-right"),
            true,
        )
        .clicked()
        {
            self.convert_file();
        }
        ui.add_space(6.0);
        if style_button_with_icon(
            ui,
            &palette,
            "Слияние CSV (дедупликация)",
            ButtonKind::Secondary,
            Some("files"),
            true,
        )
        .clicked()
        {
            self.merge_csv_dialog();
        }
    }
}

/// Настройки отображения текста в строке подписи: показ, жирный (иконка)
/// и размер шрифта (подпись сверху + иконка).
#[allow(dead_code)]
fn text_style_options(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    with_show: bool,
    show: &mut bool,
    bold: &mut bool,
    font_pt: &mut f32,
    font_id: &str,
) {
    ui.horizontal_top(|ui| {
        if with_show {
            labeled_field(ui, palette, " ", 68.0, |ui| {
                ui.add_space(8.0);
                ui.checkbox(show, "Показ.");
            });
        }
        // «Шрифт» и «Ж» — две отдельные плашки (выбор размера и кнопка жирного).
        // «Ж» ставим в конец строки, чтобы оно не сбивало выравнивание полей.
        // Пустая подпись сверху у каждой плашки — ровно на базовую линию полей.
        labeled_field(ui, palette, " ", FONT_SIZE_FIELD_WIDTH, |ui| {
            font_size_combo(ui, palette, font_pt, font_id);
        });
        labeled_field(ui, palette, " ", metrics::CONTROLS_HEIGHT, |ui| {
            icon_toggle(ui, palette, bold, "bold", "Ж", "Жирный шрифт");
        });
    });
}

/// Та же рамка поля, что у текстовых полей и выпадающих списков: путь
/// показывается внутри неё, кнопка выбора ставится справа.
fn path_frame(ui: &mut egui::Ui, palette: &theme::Palette, text: &str, width: f32) {
    let inner_width = (width - 16.0).max(40.0);
    egui::Frame::new()
        .fill(palette.field)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(8, 0))
        .show(ui, |ui| {
            ui.set_width(inner_width);
            ui.allocate_ui_with_layout(
                egui::vec2(inner_width, metrics::CONTROLS_HEIGHT),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let response = ui.add(
                        egui::Label::new(mono_hint_text(text.to_string(), palette)).truncate(),
                    );
                    response.on_hover_text(text.to_string());
                },
            );
        });
}

/// Поле выбора папки вывода: подпись сверху, рамка с путём и кнопка справа.
fn folder_field(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    label: &str,
    width: f32,
    dir: &mut PathBuf,
) {
    labeled_field(ui, palette, label, width, |ui| {
        ui.horizontal(|ui| {
            let text = dir.display().to_string();
            let field_w = (ui.available_width() - 112.0).max(80.0);
            path_frame(ui, palette, &text, field_w);
            if style_button(ui, palette, "Выбрать…", ButtonKind::Secondary)
                && let Some(picked) = rfd::FileDialog::new().pick_folder()
            {
                *dir = picked;
            }
        });
    });
}

/// Одна кнопка выбора источника — «Выбрать…» с пунктами «Файлы…» и «Папка…».
/// Нажатие выставляет `pick`: 1 — файлы, 2 — папка.
#[allow(dead_code)]
fn choose_source_buttons(ui: &mut egui::Ui, pick: &mut u8, palette: &theme::Palette) -> bool {
    let file_clicked = style_button_with_icon(
        ui,
        palette,
        "Выбрать файлы",
        ButtonKind::Secondary,
        Some("file-text"),
        true,
    )
    .on_hover_text("CSV/TXT, PDF или изображения (PNG/JPG/BMP/WebP)")
    .clicked();
    if file_clicked {
        *pick = 1;
    }

    let folder_clicked = style_button_with_icon(
        ui,
        palette,
        "Выбрать папку",
        ButtonKind::Secondary,
        Some("folder"),
        true,
    )
    .on_hover_text("Папка целиком: все CSV/TXT/PDF и изображения рекурсивно")
    .clicked();
    if folder_clicked {
        *pick = 2;
    }

    icon_button(ui, "trash", palette.danger, "Очистить источник")
}

/// Предупреждение о размере: текст этикетки меньше 20×20 мм.
fn full_code_size_warning(size: &str, _codes: &[String]) -> bool {
    let (label_w, label_h) = parse_label_size(size);
    label_w.min(label_h) < FULL_CODE_MIN_SIDE_MM
}

/// Запись журнала КМ: код в словесном формате с явными FNC1/GS.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CodeJournalEntry {
    index: usize,
    code: String,
    shown: String,
    description: String,
    duplicate_of: Option<usize>,
}

/// Журнал загруженных КМ и статистика по файлам/кодам.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CodeJournal {
    files: usize,
    codes: usize,
    unique: usize,
    duplicates: usize,
    entries: Vec<CodeJournalEntry>,
}

/// Показывает КМ как в GS1-строке: `[FNC1]` в начале и `[GS]` вместо
/// невидимого разделителя групп (0x1D).
fn format_code_markers(code: &str) -> String {
    let mut out = String::with_capacity(code.len() + 16);
    out.push_str("[FNC1]");
    for ch in code.chars() {
        if ch == GS {
            out.push_str("[GS]");
        } else {
            out.push(ch);
        }
    }
    out
}

fn build_code_journal(codes: &[String], files: usize) -> CodeJournal {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut entries = Vec::with_capacity(codes.len());
    let mut duplicates = 0usize;
    for (idx, code) in codes.iter().enumerate() {
        let duplicate_of = seen.get(code.as_str()).copied();
        if duplicate_of.is_some() {
            duplicates += 1;
        } else {
            seen.insert(code.as_str(), idx + 1);
        }
        entries.push(CodeJournalEntry {
            index: idx + 1,
            code: code.clone(),
            shown: format_code_markers(code),
            description: describe_ais(code),
            duplicate_of,
        });
    }
    CodeJournal {
        files,
        codes: codes.len(),
        unique: seen.len(),
        duplicates,
        entries,
    }
}

fn code_journal_summary_line(journal: &CodeJournal) -> String {
    format!(
        "Загружено файлов: {} · кодов: {} · уникальных: {} · повторяющихся: {}",
        journal.files, journal.codes, journal.unique, journal.duplicates
    )
}

fn build_code_journal_text(journal: &CodeJournal, source: &str) -> String {
    let mut lines = vec![
        "Журнал с КМ".to_string(),
        format!("Источник: {source}"),
        code_journal_summary_line(journal),
        "[FNC1] — начало GS1-кода, [GS] — разделитель групп (0x1D).".to_string(),
        String::new(),
    ];
    if journal.entries.is_empty() {
        lines.push("Коды не загружены.".to_string());
    }
    for entry in &journal.entries {
        let repeat = entry
            .duplicate_of
            .map(|number| format!(" [повтор №{number}]"))
            .unwrap_or_default();
        lines.push(format!("{}. {}{}", entry.index, entry.shown, repeat));
        lines.push(format!("   {}", entry.description));
    }
    lines.join("\n")
}

fn update_modal_badge(updates: &UpdatesState) -> String {
    match &updates.phase {
        UpdatePhase::Idle | UpdatePhase::Checking => "Проверка…".to_string(),
        UpdatePhase::Available(available) => format!(
            "{} → {}",
            crate::display_version(),
            available.display_version()
        ),
        UpdatePhase::UpToDate => "Актуально".to_string(),
        UpdatePhase::Downloading { .. } => "Загрузка…".to_string(),
        UpdatePhase::Ready { .. } => updates
            .last_download
            .as_ref()
            .map(|ctx| format!("{} → {}", crate::display_version(), ctx.version))
            .unwrap_or_else(|| "Готово".to_string()),
        UpdatePhase::Error(_) => "Ошибка".to_string(),
    }
}

fn update_footer_action(phase: &UpdatePhase, index: usize) -> Option<UpdateAction> {
    match phase {
        UpdatePhase::Idle | UpdatePhase::Checking => {
            if index == 0 {
                Some(UpdateAction::Close)
            } else {
                None
            }
        }
        UpdatePhase::Available(available) => match index {
            0 => Some(UpdateAction::Skip),
            1 => Some(UpdateAction::Close),
            2 => Some(UpdateAction::Download {
                install: true,
                binary: available.is_binary(),
            }),
            _ => None,
        },
        UpdatePhase::UpToDate => match index {
            0 => Some(UpdateAction::Close),
            1 => Some(UpdateAction::Recheck),
            _ => None,
        },
        UpdatePhase::Downloading { .. } => {
            if index == 0 {
                Some(UpdateAction::Cancel)
            } else {
                None
            }
        }
        UpdatePhase::Ready { path, install, .. } => match index {
            0 => Some(UpdateAction::OpenFolder(path.clone())),
            1 => Some(if *install {
                UpdateAction::ApplyLater
            } else {
                UpdateAction::Close
            }),
            2 => Some(UpdateAction::ApplyNow),
            _ => None,
        },
        UpdatePhase::Error(_) => match index {
            0 => Some(UpdateAction::ToggleDetails),
            1 => Some(UpdateAction::Close),
            2 => Some(UpdateAction::Retry),
            _ => None,
        },
    }
}

fn update_file_date_label(path: &Path) -> Option<String> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let local = chrono::DateTime::<chrono::Utc>::from(modified).with_timezone(&chrono::Local);
    Some(local.format("%d.%m.%Y %H:%M").to_string())
}

fn draw_update_note_list(ui: &mut egui::Ui, items: &[String]) {
    ui.spacing_mut().item_spacing.y = 3.0;
    for item in items {
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!("• {item}"))
                    .size(10.0)
                    .color(egui::Color32::from_rgb(0xa8, 0xb3, 0xc7)),
            )
            .wrap(),
        );
    }
}

fn open_folder_path(dir: &std::path::Path) {
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("explorer").arg(dir).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(dir).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(dir).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
    let result: std::io::Result<()> = Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "открытие папки не поддерживается",
    ));
    let _ = result;
}

fn open_path_in_explorer(path: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{path}"))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
    let _ = path;
}

/// Разбивает примечания к версии на пункты для нумерованного списка.
fn update_note_items(notes: &str) -> Vec<String> {
    let text = notes.trim();
    if text.is_empty() {
        return vec!["Заметок к версии нет.".to_string()];
    }
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let raw: Vec<&str> = if lines.len() == 1 && lines[0].contains(';') {
        lines[0]
            .split(';')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect()
    } else {
        lines
    };
    let items: Vec<String> = raw
        .into_iter()
        .map(strip_note_prefix)
        .filter(|item| !item.is_empty())
        .collect();
    if items.is_empty() {
        vec!["Заметок к версии нет.".to_string()]
    } else {
        items
    }
}

fn strip_note_prefix(line: &str) -> String {
    let mut text = line.trim();
    for prefix in ["- ", "• ", "* "] {
        if let Some(rest) = text.strip_prefix(prefix) {
            text = rest.trim();
            break;
        }
    }
    let digits: String = text.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    if !digits.is_empty() {
        let rest = text[digits.len()..].trim_start();
        if let Some(after) = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')')) {
            text = after.trim_start();
        }
    }
    text.to_string()
}

fn draw_update_notes(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    notes: &str,
    id_salt: &str,
    max_height: f32,
) {
    ui.label(section_label_text("Что нового:", palette));
    ui.add_space(4.0);
    egui::ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, true])
        .max_height(max_height)
        .show(ui, |ui| {
            for (index, item) in update_note_items(notes).iter().enumerate() {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("{}. {item}", index + 1))
                            .size(crate::progress::TEXT_NOTE_SIZE)
                            .color(palette.text),
                    )
                    .wrap(),
                );
                ui.add_space(3.0);
            }
        });
}

/// Плашка алерта даты в шапке: непрозрачная смесь фона панели и акцента,
/// чтобы текст не просвечивал сквозь подложку.
fn alert_fill(panel: egui::Color32, accent: egui::Color32) -> egui::Color32 {
    let mix = |a: u8, b: u8| -> u8 {
        (f32::from(a) + (f32::from(b) - f32::from(a)) * 0.22).round() as u8
    };
    egui::Color32::from_rgb(
        mix(panel.r(), accent.r()),
        mix(panel.g(), accent.g()),
        mix(panel.b(), accent.b()),
    )
}

fn plural_ru<'a>(n: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let n100 = n % 100;
    let n10 = n % 10;
    if (11..=14).contains(&n100) {
        many
    } else if n10 == 1 {
        one
    } else if (2..=4).contains(&n10) {
        few
    } else {
        many
    }
}

fn size_badge(ui: &mut egui::Ui, palette: &theme::Palette, size: &str, warn: bool) {
    let text = if warn {
        format!("⚠ {size} мм")
    } else {
        format!("{size} мм")
    };
    egui::Frame::new()
        .fill(if warn {
            egui::Color32::from_rgba_unmultiplied(245, 158, 11, 22)
        } else {
            palette.card_alt
        })
        .stroke(egui::Stroke::new(
            1.0_f32,
            if warn {
                egui::Color32::from_rgba_unmultiplied(245, 158, 11, 90)
            } else {
                palette.border
            },
        ))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(9.0).color(if warn {
                egui::Color32::from_rgb(252, 211, 77)
            } else {
                palette.muted
            }));
        });
}

/// Единая шапка экрана на всю ширину: название слева, подпись справа.
fn screen_header(ui: &mut egui::Ui, palette: &theme::Palette, width: f32, title: &str, hint: &str) {
    ui.scope_builder(
        egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.set_max_width(width);
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).size(12.5).strong());
                if !hint.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(hint).size(9.5).color(palette.muted),
                            )
                            .truncate(),
                        );
                    });
                }
            });
        },
    );
}

/// Прокручиваемая колонка с собственным вертикальным скроллом: прокручивается
/// только сама и только когда её содержимое не помещается по высоте.
fn scroll_column<R>(
    ui: &mut egui::Ui,
    id_salt: &str,
    width: f32,
    height: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.set_max_height(height);
        egui::ScrollArea::vertical()
            .id_salt(id_salt)
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, add_contents)
            .inner
    })
    .inner
}

/// Закреплённая колонка без прокрутки: стоит на месте, полоса прокрутки не
/// появляется; содержимое, не поместившееся по высоте, обрезается.
fn fixed_column<R>(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.set_max_height(height);
        let clip = ui.clip_rect().intersect(egui::Rect::from_min_size(
            ui.max_rect().min,
            egui::vec2(width, height),
        ));
        ui.set_clip_rect(clip);
        add_contents(ui)
    })
    .inner
}

/// Центрированная область превью: фиксированный вьюпорт ставится ровно
/// посередине сцены (родительская раскладка — по левому краю, поэтому
/// просто `allocate_ui_with_layout` смещал этикетку влево).
fn preview_viewport<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(
                metrics::PREVIEW_VIEWPORT_WIDTH,
                metrics::PREVIEW_VIEWPORT_HEIGHT,
            ),
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
            add_contents,
        )
    })
    .inner
}

/// Нижняя строка под превью: слева подпись («1 этикетка / стр.»),
/// справа — ориентация и плашка размера. Плашка размера никогда не
/// накладывается поверх области предпросмотра — только в этой строке.
fn preview_footer(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    left: &str,
    orientation: &str,
    size: &str,
    warn: bool,
) {
    ui.horizontal(|ui| {
        ui.label(hint_text(left, palette));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            size_badge(ui, palette, size, warn);
            ui.add_space(4.0);
            ui.add(egui::Label::new(hint_text(orientation, palette)).truncate());
        });
    });
}

fn label_warning_banner(ui: &mut egui::Ui, palette: &theme::Palette, message: &str, opacity: f32) {
    let amber = egui::Color32::from_rgb(210, 153, 34);
    let faded = |c: egui::Color32| {
        egui::Color32::from_rgba_unmultiplied(
            c.r(),
            c.g(),
            c.b(),
            ((c.a() as f32) * opacity.clamp(0.0, 1.0)).round() as u8,
        )
    };
    egui::Frame::new()
        .fill(faded(alert_fill(palette.card, amber)))
        .stroke(egui::Stroke::new(1.0_f32, faded(amber)))
        .corner_radius(egui::CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("⚠ {message}"))
                        .size(9.5)
                        .color(faded(amber)),
                )
                .wrap(),
            );
        });
}

fn code_mode_select(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    width: f32,
    mode: &mut String,
    show_code: &mut bool,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let eye_w = 25.0;
        let combo_w = (width - eye_w - 4.0).max(60.0);
        let (combo_rect, _) = ui.allocate_exact_size(
            egui::vec2(combo_w, metrics::CONTROLS_HEIGHT),
            egui::Sense::hover(),
        );
        let combo_hovered = ui.rect_contains_pointer(combo_rect);
        ui.painter().rect_filled(
            combo_rect,
            egui::CornerRadius::same(8),
            if combo_hovered {
                palette.card_alt
            } else {
                palette.field
            },
        );
        ui.painter().rect_stroke(
            combo_rect,
            egui::CornerRadius::same(8),
            egui::Stroke::new(
                1.0_f32,
                if combo_hovered {
                    palette.accent
                } else {
                    palette.border
                },
            ),
            egui::StrokeKind::Inside,
        );
        let inner = combo_rect.shrink2(egui::vec2(8.0, 0.0));
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.set_height(metrics::CONTROLS_HEIGHT);
                let visuals = ui.visuals_mut();
                for widget in [
                    &mut visuals.widgets.inactive,
                    &mut visuals.widgets.active,
                    &mut visuals.widgets.hovered,
                    &mut visuals.widgets.open,
                    &mut visuals.widgets.noninteractive,
                ] {
                    widget.weak_bg_fill = egui::Color32::TRANSPARENT;
                    widget.bg_fill = egui::Color32::TRANSPARENT;
                    widget.bg_stroke = egui::Stroke::NONE;
                    widget.expansion = 0.0;
                }
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                egui::ComboBox::from_id_salt("code_input_mode")
                    .selected_text(mode.clone())
                    .width(inner.width())
                    .show_ui(ui, |ui| {
                        for option in ["Авто (из файла)", "Вручную"] {
                            ui.selectable_value(mode, option.to_string(), option);
                        }
                    });
            },
        );
        let (eye_rect, eye_response) =
            ui.allocate_exact_size(egui::vec2(eye_w, eye_w), egui::Sense::click());
        let eye_hovered = ui.rect_contains_pointer(eye_rect);
        ui.painter()
            .rect_filled(eye_rect, egui::CornerRadius::same(6), palette.card_alt);
        ui.painter().rect_stroke(
            eye_rect,
            egui::CornerRadius::same(6),
            egui::Stroke::new(
                1.0_f32,
                if eye_hovered {
                    palette.accent
                } else {
                    palette.border
                },
            ),
            egui::StrokeKind::Inside,
        );
        let icon = if *show_code { "eye" } else { "eye-off" };
        if let Some(image) = theme::icon(
            icon,
            if eye_hovered {
                palette.text
            } else {
                palette.muted
            },
            13.0,
        ) {
            let origin = eye_rect.min + egui::vec2((eye_w - 13.0) / 2.0, (eye_w - 13.0) / 2.0);
            image.paint_at(
                ui,
                egui::Rect::from_min_size(origin, egui::vec2(13.0, 13.0)),
            );
        }
        let tooltip = if *show_code {
            "Скрыть код идентификации"
        } else {
            "Показать код идентификации"
        };
        if eye_response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tooltip)
            .clicked()
        {
            *show_code = !*show_code;
        }
    });
}

fn global_font_combo(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    width: f32,
    value: &mut f32,
) -> bool {
    let before = *value;
    let selected = if *value < 0.0 {
        "Разные".to_string()
    } else if *value <= 0.0 {
        "Авто".to_string()
    } else {
        format!("{:.1}", *value)
    };
    ui.scope(|ui| {
        ui.set_width(width);
        ui.spacing_mut().button_padding = egui::vec2(4.0, 0.0);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.weak_bg_fill = palette.field;
        visuals.widgets.inactive.bg_fill = palette.field;
        visuals.widgets.hovered.bg_fill = palette.card_alt;
        visuals.widgets.open.bg_fill = palette.card_alt;
        egui::ComboBox::from_id_salt("global_font_size")
            .selected_text(selected)
            .width(width)
            .show_ui(ui, |ui| {
                ui.selectable_value(value, 0.0, "Авто");
                for pt in [5.0_f32, 6.0, 7.0] {
                    ui.selectable_value(value, pt, format!("{pt:.1}"));
                }
            });
    });
    (*value - before).abs() > 0.001
}

#[derive(Clone, Copy)]
enum StatusTone {
    Ok,
    Warn,
    Error,
}

fn engine_segment(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    selected_jasper: bool,
    width: f32,
    jasper_available: bool,
) -> Option<bool> {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, metrics::CONTROLS_HEIGHT),
        egui::Sense::click(),
    );
    let hover_pos = ui.input(|input| input.pointer.hover_pos());
    // Не вызывать response.clicked() внутри ui.input: ui.input удерживает
    // блокировку контекста egui, а response.clicked() снова обращается к ctx.input,
    // что приводит к взаимной блокировке (RawRwLock) при клике по переключателю.
    let click_pos = if response.clicked() {
        ui.input(|input| input.pointer.interact_pos())
    } else {
        None
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(7), palette.field);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(7),
        egui::Stroke::new(1.0_f32, palette.border),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(2.0);
    let gap = 2.0_f32;
    let half = ((inner.width() - gap) / 2.0).max(0.0);
    let builtin_rect = egui::Rect::from_min_size(inner.min, egui::vec2(half, inner.height()));
    let jasper_rect = egui::Rect::from_min_size(
        egui::pos2(inner.min.x + half + gap, inner.min.y),
        egui::vec2(half, inner.height()),
    );
    let accent = palette.accent;
    let accent_border =
        egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 115);
    let accent_light = egui::Color32::from_rgb(
        accent.r().saturating_add((255 - accent.r()) / 4),
        accent.g().saturating_add((255 - accent.g()) / 4),
        accent.b().saturating_add((255 - accent.b()) / 4),
    );
    let mut picked = None;
    if let Some(pos) = click_pos {
        if builtin_rect.contains(pos) && selected_jasper {
            picked = Some(false);
        } else if jasper_rect.contains(pos) && jasper_available && !selected_jasper {
            picked = Some(true);
        }
    }
    for (part_rect, active, label, enabled) in [
        (builtin_rect, !selected_jasper, "Встроенный", true),
        (jasper_rect, selected_jasper, "Jasper", jasper_available),
    ] {
        let hovered = enabled && hover_pos.is_some_and(|pos| part_rect.contains(pos));
        let fill = if active {
            palette.accent_soft
        } else if hovered {
            palette.card_alt
        } else {
            egui::Color32::TRANSPARENT
        };
        if fill != egui::Color32::TRANSPARENT {
            ui.painter()
                .rect_filled(part_rect, egui::CornerRadius::same(5), fill);
        }
        if active {
            ui.painter().rect_stroke(
                part_rect,
                egui::CornerRadius::same(5),
                egui::Stroke::new(1.0_f32, accent_border),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter().text(
            part_rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(10.5),
            if active {
                accent_light
            } else if enabled {
                palette.muted
            } else {
                palette.border
            },
        );
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if !jasper_available {
        let _ = response.on_hover_text("Jasper недоступен: не найдена Java или dctools-jasper.jar");
    }
    picked
}

fn template_plate(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    file_name: &str,
    full_path: &str,
    width: f32,
    active: bool,
) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, metrics::CONTROLS_HEIGHT),
        egui::Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(8), palette.field);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(8),
        egui::Stroke::new(1.0_f32, palette.border),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink2(egui::vec2(8.0, 0.0));
    let chip_w = 34.0_f32;
    let chip_rect = egui::Rect::from_min_size(
        egui::pos2(inner.right() - chip_w, rect.center().y - 8.0),
        egui::vec2(chip_w, 16.0),
    );
    ui.painter().rect_stroke(
        chip_rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0_f32, palette.border),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        chip_rect.center(),
        egui::Align2::CENTER_CENTER,
        ".jrxml",
        egui::FontId::monospace(8.5),
        palette.muted,
    );
    let text_rect = egui::Rect::from_min_max(
        inner.min,
        egui::pos2((chip_rect.left() - 5.0).max(inner.left()), inner.max.y),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    text_ui.add(
        egui::Label::new(
            egui::RichText::new(file_name)
                .font(egui::FontId::monospace(10.5))
                .strong()
                .color(if active { palette.text } else { palette.muted }),
        )
        .truncate(),
    );
    let _ = response.on_hover_text(full_path.to_string());
}

fn flat_action_button(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    label: &str,
    width: f32,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, metrics::CONTROLS_HEIGHT),
        egui::Sense::click(),
    );
    let hovered = response.hovered();
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(5),
        if hovered {
            palette.card_alt
        } else {
            egui::Color32::TRANSPARENT
        },
    );
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(5),
        egui::Stroke::new(
            1.0_f32,
            if hovered {
                palette.accent
            } else {
                palette.border
            },
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(10.0),
        if hovered { palette.text } else { palette.muted },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn status_action_width(label: &str) -> f32 {
    (label.chars().count() as f32 * 5.6 + 16.0).max(36.0)
}

fn status_action_button(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    label: &str,
) -> egui::Response {
    let width = status_action_width(label);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 20.0), egui::Sense::hover());
    let hovered = response.hovered();
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(4),
        if hovered {
            palette.card_alt
        } else {
            palette.field
        },
    );
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(
            1.0_f32,
            if hovered {
                palette.accent
            } else {
                palette.border
            },
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(9.5),
        if hovered {
            egui::Color32::from_rgb(0xa7, 0x8b, 0xfa)
        } else {
            palette.muted
        },
    );
    response
}

fn jasper_status_line(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    tone: StatusTone,
    text: &str,
    action: Option<(&str, &str)>,
) {
    let (border, fill, text_color, dot_color) = match tone {
        StatusTone::Ok => (
            egui::Color32::from_rgba_unmultiplied(34, 197, 94, 90),
            egui::Color32::from_rgba_unmultiplied(34, 197, 94, 10),
            egui::Color32::from_rgb(0xa7, 0xf3, 0xd0),
            palette.success,
        ),
        StatusTone::Warn => (
            egui::Color32::from_rgba_unmultiplied(245, 158, 11, 97),
            egui::Color32::from_rgba_unmultiplied(245, 158, 11, 20),
            egui::Color32::from_rgb(0xfc, 0xd3, 0x4d),
            egui::Color32::from_rgb(0xf5, 0x9e, 0x0b),
        ),
        StatusTone::Error => (
            egui::Color32::from_rgba_unmultiplied(225, 29, 72, 102),
            egui::Color32::from_rgba_unmultiplied(225, 29, 72, 30),
            egui::Color32::from_rgb(0xfc, 0xa5, 0xa5),
            egui::Color32::from_rgb(0xe1, 0x1d, 0x48),
        ),
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .corner_radius(egui::CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (dot, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.0, dot_color);
                let action_w = action
                    .filter(|(label, _)| !label.is_empty())
                    .map(|(label, _)| status_action_width(label) + 5.0)
                    .unwrap_or(0.0);
                let text_w = (ui.available_width() - action_w).max(40.0);
                let text_response = ui.add_sized(
                    [text_w, 16.0],
                    egui::Label::new(egui::RichText::new(text).size(9.5).color(text_color))
                        .truncate(),
                );
                let mut text_tip = text.to_string();
                if let Some((label, tip)) = action {
                    if !label.is_empty() {
                        let response = status_action_button(ui, palette, label);
                        let _ = response.on_hover_text(tip);
                    } else {
                        text_tip = tip.to_string();
                    }
                }
                let _ = text_response.on_hover_text(text_tip);
            });
        });
}

fn preview_note(ui: &mut egui::Ui, palette: &theme::Palette, text: &str) {
    egui::Frame::new()
        .fill(egui::Color32::TRANSPARENT)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if let Some(icon) = crate::theme::icon("circle-question-mark", palette.muted, 11.0)
                {
                    ui.add(icon);
                }
                ui.add(
                    egui::Label::new(egui::RichText::new(text).size(9.0).color(palette.muted))
                        .wrap(),
                );
            });
        });
}

fn segment_button(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    label: &str,
    selected: bool,
    width: f32,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, metrics::CONTROLS_HEIGHT),
        egui::Sense::click(),
    );
    let hovered = ui.rect_contains_pointer(rect);
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(4),
        if selected {
            palette.accent_soft
        } else if hovered {
            palette.card_alt
        } else {
            palette.field
        },
    );
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(
            1.0_f32,
            if selected {
                palette.accent
            } else {
                palette.border
            },
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(9.5),
        if selected {
            palette.text
        } else {
            palette.muted
        },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn date_alert_badge(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    message: &str,
    color: egui::Color32,
    opacity: f32,
) -> egui::Response {
    let faded = |c: egui::Color32| {
        egui::Color32::from_rgba_unmultiplied(
            c.r(),
            c.g(),
            c.b(),
            ((c.a() as f32) * opacity.clamp(0.0, 1.0)).round() as u8,
        )
    };
    let border = faded(color);
    let fill = faded(alert_fill(palette.panel, color));
    let text_color = faded(color);
    let frame = egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("⚠ {message}"))
                        .size(12.5)
                        .strong()
                        .color(text_color),
                )
                .wrap(),
            );
        });
    frame.response
}

/// Пункт меню с иконкой слева: hover захватывает всю строку (как кнопки
/// обычного меню), подпись видна всегда.
#[allow(dead_code)]
fn menu_item(ui: &mut egui::Ui, icon: &str, label: &str) -> egui::Response {
    if let Some(icon) = theme::icon(icon, ui.visuals().text_color(), 15.0) {
        ui.add(egui::Button::image_and_text(icon, label))
    } else {
        ui.button(label)
    }
}

/// Кнопка-иконка с акцентом при наведении; возвращает факт клика.
fn icon_button(ui: &mut egui::Ui, icon: &str, icon_color: egui::Color32, hover_text: &str) -> bool {
    icon_button_sized(ui, icon, icon_color, hover_text, 32.0, 16.0)
}

/// Кнопка-иконка заданного размера; использует один кликабельный ответ,
/// чтобы клик не терялся между вложенными виджетами.
fn icon_button_sized(
    ui: &mut egui::Ui,
    icon: &str,
    icon_color: egui::Color32,
    hover_text: &str,
    button_size: f32,
    icon_size: f32,
) -> bool {
    let size = egui::vec2(button_size, button_size);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(6),
            icon_color.gamma_multiply(0.18),
        );
    }
    let color = if hovered {
        icon_color
    } else {
        ui.visuals().text_color()
    };
    if let Some(image) = theme::icon(icon, color, icon_size) {
        let icon_rect =
            egui::Rect::from_center_size(rect.center(), egui::vec2(icon_size, icon_size));
        image.paint_at(ui, icon_rect);
    } else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            match icon {
                "trash" => "🗑",
                "file-text" => "📄",
                "folder" => "📁",
                _ => "•",
            },
            egui::FontId::proportional(icon_size - 1.0),
            color,
        );
    }
    let clicked = response.clicked();
    let response = response.on_hover_text(hover_text.to_string());
    if hovered {
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    clicked
}

/// Поле «Источник»: кликабельный фрейм с путями. Клик открывает просмотр
/// файлов (модалка источника). Кнопка «Выбрать…» закреплена сверху отдельно.
impl DctoolsApp {
    fn source_field_ui(
        &mut self,
        ui: &mut egui::Ui,
        palette: &theme::Palette,
        width: f32,
    ) -> (bool, egui::Rect) {
        let height = metrics::CONTROLS_HEIGHT;
        let mut clicked = false;
        let field_color = if self.labels.source_files.is_empty() {
            egui::Color32::from_rgb(0x6f, 0x7b, 0x91)
        } else {
            palette.success
        };
        let text = if self.labels.source_files.is_empty() {
            "файл не выбран — выберите CSV, PDF или изображения".to_string()
        } else if self.labels.source_files.len() == 1 {
            self.labels.source_files[0].display().to_string()
        } else {
            let dir = self
                .labels
                .source_files
                .iter()
                .find_map(|p| p.parent())
                .map(|d| d.display().to_string())
                .unwrap_or_default();
            let first = self.labels.source_files[0]
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if !dir.is_empty()
                && self
                    .labels
                    .source_files
                    .iter()
                    .all(|p| p.parent().map(|d| d.display().to_string()) == Some(dir.clone()))
            {
                format!(
                    "{dir} • {first} и ещё {} шт.",
                    self.labels.source_files.len() - 1
                )
            } else {
                format!("файлов: {}", self.labels.source_files.len())
            }
        };
        let field_width = width.max(120.0);
        let listed: Vec<String> = self
            .labels
            .source_files
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        let hover_text = if listed.is_empty() {
            "Открыть список файлов".to_string()
        } else {
            format!(
                "{}\n\nНажмите, чтобы открыть список файлов",
                listed.join("\n")
            )
        };
        let frame = egui::Frame::new()
            .fill(palette.field)
            .stroke(egui::Stroke::new(1.0_f32, palette.border))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_min_width(field_width);
                ui.set_max_width(field_width);
                ui.set_min_height(height - 12.0);
                ui.set_max_height(height - 12.0);
                let response = ui.add(
                    egui::Label::new(
                        egui::RichText::new(&text)
                            .color(field_color)
                            .monospace()
                            .small(),
                    )
                    .truncate(),
                );
                if response.clicked() {
                    clicked = true;
                }
                response.on_hover_text(&hover_text);
            });
        (clicked, frame.response.rect)
    }

    /// Модалка просмотра выбранных файлов: список с удалением, кнопки
    /// «Добавить файлы…», «Добавить папку…», «Очистить», «Закрыть».
    fn source_files_window(&mut self, ctx: &egui::Context, palette: &theme::Palette) {
        let mut open = self.show_source_files;
        let mut action: Option<SourceFilesAction> = None;
        crate::progress::show_modal(
            ctx,
            "modal_source_files",
            "Источник — файлы",
            Some(&mut open),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(section_label_text("Файлы источника", palette));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(hint_text(
                            format!("Файлов: {}", self.labels.source_files.len()),
                            palette,
                        ));
                    });
                });
                ui.add_space(4.0);
                let list_height = (ui.available_height() - MODAL_FOOTER_HEIGHT - 8.0).max(120.0);
                egui::Frame::new()
                    .fill(palette.card_alt)
                    .stroke(egui::Stroke::new(1.0_f32, palette.border))
                    .corner_radius(6)
                    .inner_margin(6)
                    .show(ui, |ui| {
                        ui.set_min_height(list_height);
                        ui.set_max_height(list_height);
                        egui::ScrollArea::vertical()
                            .id_salt("source_files_scroll")
                            .auto_shrink([false, false])
                            .max_height((list_height - 12.0).max(80.0))
                            .show(ui, |ui| {
                                if self.labels.source_files.is_empty() {
                                    ui.label(hint_text("Файлы не выбраны", palette));
                                } else {
                                    let files = self.labels.source_files.clone();
                                    let mut remove: Option<usize> = None;
                                    for (index, path) in files.iter().enumerate() {
                                        ui.horizontal(|ui| {
                                            let name = path
                                                .file_name()
                                                .map(|n| n.to_string_lossy().to_string())
                                                .unwrap_or_else(|| path.display().to_string());
                                            ui.label(mono_hint_text(
                                                format!("{}.", index + 1),
                                                palette,
                                            ));
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&name)
                                                        .size(12.5)
                                                        .monospace()
                                                        .color(palette.text),
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(path.display().to_string());
                                            if icon_button(ui, "trash", palette.danger, "Удалить")
                                            {
                                                remove = Some(index);
                                            }
                                        });
                                    }
                                    if let Some(index) = remove {
                                        self.labels.source_files.remove(index);
                                    }
                                }
                            });
                    });
                modal_footer(ui, palette, |ui| {
                    if style_button(ui, palette, "Добавить файлы…", ButtonKind::Primary)
                    {
                        action = Some(SourceFilesAction::AddFiles);
                    }
                    if style_button(ui, palette, "Добавить папку…", ButtonKind::Secondary)
                    {
                        action = Some(SourceFilesAction::AddFolder);
                    }
                    if style_button(ui, palette, "Закрыть", ButtonKind::Secondary) {
                        action = Some(SourceFilesAction::Close);
                    }
                    if !self.labels.source_files.is_empty()
                        && style_button(ui, palette, "Очистить", ButtonKind::Ghost)
                    {
                        action = Some(SourceFilesAction::Clear);
                    }
                });
            },
        );
        self.show_source_files = open;
        match action {
            Some(SourceFilesAction::AddFiles) => self.add_more_files(),
            Some(SourceFilesAction::AddFolder) => self.add_more_folder(),
            Some(SourceFilesAction::Clear) => self.clear_source(),
            Some(SourceFilesAction::Close) => self.show_source_files = false,
            None => {}
        }
    }
}

/// Ширина поля ровно под 10 символов даты (`00.00.0000`).
#[allow(dead_code)]
fn date_field_width(ui: &egui::Ui, format: DateFormat) -> f32 {
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let sample = match format {
        DateFormat::DayMonthYear => "00.00.0000",
        DateFormat::MonthYear => "00.0000",
        DateFormat::DayMonthYearShort => "00.00.00",
        DateFormat::MonthYearShort => "00.00",
    };
    let text_width = ui.fonts(|fonts| {
        fonts
            .layout_no_wrap(sample.to_string(), font_id, egui::Color32::PLACEHOLDER)
            .size()
            .x
    });
    (text_width + 12.0).ceil()
}

#[allow(clippy::too_many_arguments)]
fn date_field(
    ui: &mut egui::Ui,
    text: &mut String,
    width: f32,
    format: &mut DateFormat,
    allow_future: bool,
    alert_active: &mut bool,
    format_changed: &mut bool,
    with_calendar: bool,
    palette: &theme::Palette,
    mut out_rect: Option<&mut egui::Rect>,
    extra_error: Option<&str>,
    format_id: &str,
) -> Option<String> {
    let before = text.clone();
    let format_before = *format;
    let hint = format.label();
    let mut output: Option<egui::text_edit::TextEditOutput> = None;
    // Дата и формат — две отдельные ячейки в одной строке: слева поле ввода
    // с иконкой календаря, справа самостоятельный селект формата. Так маска
    // не дублируется внутри одного поля.
    let gap = 5.0_f32;
    let combo_w = 108.0_f32.min((width * 0.45).max(84.0));
    let field_w = (width - combo_w - gap).max(48.0);
    let hovered = ui.rect_contains_pointer(egui::Rect::from_min_size(
        ui.cursor().min,
        egui::vec2(field_w, metrics::CONTROLS_HEIGHT),
    ));
    let fill = if hovered {
        palette.card_alt
    } else {
        palette.field
    };
    let stroke_color = if hovered {
        palette.accent
    } else {
        palette.border
    };
    ui.allocate_ui_with_layout(
        egui::vec2(width, metrics::CONTROLS_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let frame_resp = egui::Frame::new()
                .fill(fill)
                .stroke(egui::Stroke::new(1.0_f32, stroke_color))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(8, 0))
                .show(ui, |ui| {
                    ui.set_min_width((field_w - 16.0).max(20.0));
                    ui.set_max_width((field_w - 16.0).max(20.0));
                    ui.set_min_height(metrics::CONTROLS_HEIGHT);
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if with_calendar
                        && let Some(image) = crate::theme::icon("calendar", palette.muted, 15.0)
                    {
                        ui.add(image);
                    }
                    let input_w =
                        (field_w - 16.0 - if with_calendar { 19.0 } else { 0.0 }).max(20.0);
                    let hint = egui::RichText::new(hint).size(11.0).color(palette.muted);
                    output = Some(
                        ui.scope(|ui| {
                            let visuals = ui.visuals_mut();
                            for widget in [
                                &mut visuals.widgets.inactive,
                                &mut visuals.widgets.active,
                                &mut visuals.widgets.hovered,
                                &mut visuals.widgets.open,
                            ] {
                                widget.weak_bg_fill = egui::Color32::TRANSPARENT;
                                widget.bg_fill = egui::Color32::TRANSPARENT;
                                widget.bg_stroke = egui::Stroke::NONE;
                                widget.expansion = 0.0;
                            }
                            egui::TextEdit::singleline(text)
                                .desired_width(input_w)
                                .clip_text(true)
                                .hint_text(hint)
                                .vertical_align(egui::Align::Center)
                                .frame(false)
                                .min_size(egui::vec2(input_w, metrics::CONTROLS_HEIGHT))
                                .show(ui)
                        })
                        .inner,
                    );
                });
            if let Some(out) = out_rect.as_mut() {
                **out = frame_resp.response.rect;
            }
            ui.scope(|ui| {
                let visuals = ui.visuals_mut();
                visuals.widgets.inactive.weak_bg_fill = palette.field;
                visuals.widgets.inactive.bg_fill = palette.field;
                visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, palette.border);
                visuals.widgets.hovered.bg_fill = palette.card_alt;
                visuals.widgets.hovered.weak_bg_fill = palette.card_alt;
                visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, palette.accent);
                visuals.widgets.open.bg_fill = palette.card_alt;
                visuals.widgets.open.weak_bg_fill = palette.card_alt;
                ui.spacing_mut().button_padding = egui::vec2(6.0, 0.0);
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                egui::ComboBox::from_id_salt(format_id)
                    .selected_text(egui::RichText::new(format.label()).size(10.0))
                    .width(combo_w)
                    .show_ui(ui, |ui| {
                        for option in [
                            DateFormat::MonthYear,
                            DateFormat::MonthYearShort,
                            DateFormat::DayMonthYear,
                            DateFormat::DayMonthYearShort,
                        ] {
                            ui.selectable_value(&mut *format, option, option.label());
                        }
                    })
                    .response
                    .on_hover_text("Формат даты");
            });
        },
    );
    if *format != format_before {
        // Формат выбран в этой же ячейке — как и отдельным комбо: помечаем
        // смену формата, чтобы показать зелёное «Исправлено!».
        *format_changed = true;
    }
    let format = *format;
    let output = output.expect("date_field выводит поле");
    let response = output.response.clone();
    if response.changed() {
        // Пользователь снова правит поле: зелёное «Исправлено!» актуально
        // только сразу после смены формата, поэтому сбрасываем признак.
        *format_changed = false;
        // Если поле уже валидно (было зелёное «Исправлено!»), убираем алерт.
        if *alert_active && normalize_date(text, format).is_ok() {
            *alert_active = false;
        }
        // При удалении не дописываем точку заново: иначе её нельзя стереть.
        // Маску тоже не дожимаем: удалённая цифра оставляет «пустое место»,
        // а следующие цифры не сдвигаются влево (пользователь сам вставит новую).
        let deleting = text.chars().count() < before.chars().count();
        if !deleting {
            let mut masked = apply_date_mask(text, format);
            if let Some(with_dot) = append_segment_dot(&masked, format) {
                masked = with_dot;
            }
            if masked != *text {
                *text = masked;
                // После перезаписи текста маской egui сохранил состояние со старым
                // курсором: вернуть курсор в конец нового текста (только при вводе).
                let id = response.id;
                let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                use egui::text::{CCursor, CCursorRange};
                let end = CCursor::new(text.chars().count());
                state.cursor.set_char_range(Some(CCursorRange::one(end)));
                egui::TextEdit::store_state(ui.ctx(), id, state);
            }
        }
    }
    if response.lost_focus() && !text.trim().is_empty() {
        if let Ok(value) = normalize_date(text, format) {
            *text = value;
        } else {
            // Без системного окна: залипающий умный алерт поверх всех форм.
            let hint = date_error_hint(text, format, allow_future);
            *alert_active = true;
            return Some(hint);
        }
    }
    // Live-проверка: показываем подсказку только когда дата дописана до конца
    // маски (введены все цифры для выбранного формата), иначе это мешает вводу.
    let error_hint = if date_is_complete(text, format) {
        date_error_hint(text, format, allow_future)
    } else {
        String::new()
    };
    let extra_hint = extra_error.unwrap_or("").to_string();
    // Объединяем: сначала неверная дата, затем «годен до раньше производства».
    let combined = if !error_hint.is_empty() {
        Some(error_hint)
    } else if !extra_hint.is_empty() {
        Some(extra_hint)
    } else {
        None
    };
    if let Some(hint) = combined {
        *alert_active = true;
        return Some(hint);
    }
    None
}

/// Дата считается «дописанной», когда введено нужное число цифр формата
/// (4 для ММ.ГГ, 6 для ММ.ГГГГ / ДД.ММ.ГГ, 8 для ДД.ММ.ГГГГ).
fn date_is_complete(raw: &str, format: DateFormat) -> bool {
    let digits = raw.chars().filter(|c| c.is_ascii_digit()).count();
    let needed = match format {
        DateFormat::MonthYear | DateFormat::DayMonthYearShort => 6,
        DateFormat::MonthYearShort => 4,
        DateFormat::DayMonthYear => 8,
    };
    digits >= needed
}

/// Умный разбор ошибки даты: конкретная причина + конкретная подсказка.
fn date_error_hint(raw: &str, format: DateFormat, allow_future: bool) -> String {
    let format_label = format.label();
    let raw = raw.trim();
    let digits: Vec<char> = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    let parts: Vec<&str> = raw.split('.').collect();
    let day = |s: &str| s.trim().parse::<i64>().ok();
    let month = |s: &str| s.trim().parse::<i64>().ok();
    let year = |s: &str| s.trim().parse::<i64>().ok();

    // 1. Вводится день при формате «ММ.ГГГГ» — предлагаем формат с днём.
    if !format.has_day() && parts.len() >= 3 {
        return format!(
            "Вы вводите день, но выбран формат {format_label}. Переключите формат на «ДД.ММ.ГГГГ», чтобы указать день"
        );
    }
    // 2. Вводится только месяц.год при формате «ДД.ММ.ГГГГ» — предлагаем без дня.
    if format.has_day() && parts.len() == 2 {
        return format!(
            "Вы вводите без дня, но выбран формат {format_label}. Переключите формат на «ММ.ГГГГ», или введите день.месяц.год"
        );
    }
    // 3. Не хватает цифр — незаконченный ввод, не ругаемся.
    let need = match format {
        DateFormat::MonthYear | DateFormat::DayMonthYearShort => 6,
        DateFormat::MonthYearShort => 4,
        DateFormat::DayMonthYear => 8,
    };
    if digits.len() < need {
        return format!(
            "Дата не дописана: нужно {need} цифр в формате {format_label}, сейчас {}",
            digits.len()
        );
    }
    // 4. Месяц вне 1..12.
    let month_val = match (parts.len(), format.has_day()) {
        (2, false) => month(parts[0]),
        (3, _) => month(parts[1]),
        _ => None,
    };
    if let Some(m) = month_val
        && !(1..=12).contains(&m)
    {
        return format!("Месяца {m} не существует — введите месяц от 01 до 12");
    }
    // 5. День: нулевой/большой для месяца.
    if format.has_day() && parts.len() == 3 {
        let d = day(parts[0]);
        let m = month(parts[1]);
        if let (Some(d), Some(_)) = (d, m)
            && !(1..=31).contains(&d)
        {
            return format!("Дня {d} не существует — введите день от 01 до 31");
        }
        // Точная проверка дней в месяце (31.02 — нет).
        if let (Some(d), Some(_)) = (d, m)
            && let Some(compact) = parse_date(raw, format)
        {
            let max_day = days_in_month(compact.year(), compact.month());
            if d > max_day {
                return format!(
                    "В месяце {:02} только {max_day} дн. — указан день {d}",
                    compact.month()
                );
            }
        }
    }
    // 6. Год: двузначный vs полный, слишком старый, будущий.
    if let Some(y) = match (parts.len(), format.has_day()) {
        (2, false) => year(parts[1]),
        (3, _) => year(parts[2]),
        _ => None,
    } {
        if !format.has_full_year() && !(0..=99).contains(&y) {
            return format!(
                "Год {y} больше 99 — в формате {format_label} год из двух цифр (напр. 26). Либо переключите формат на «ДД.ММ.ГГГГ»"
            );
        }
        if format.has_full_year() && y < 1900 {
            return format!(
                "Года {y} не существует — введите год от 1900. Если имели в виду короткий год, переключите формат на «ММ.ГГ»"
            );
        }
        if format.has_full_year() && y > 2100 {
            return format!("Год {y} выглядит нереалистичным — проверьте год (например 2026)");
        }
    }
    // 7. Будущее для даты производства.
    match validate_date_today(raw, format, allow_future) {
        Err(dctools_core::DateProblem::FutureDay) => {
            "Дата производства не может быть позже сегодняшнего дня".to_string()
        }
        Err(dctools_core::DateProblem::FutureMonth) => {
            "Дата производства не может быть позже текущего месяца".to_string()
        }
        Err(_) => format!("Такой даты нет ({format_label}) — проверьте день, месяц и год"),
        Ok(()) => String::new(),
    }
}

/// Применяет маску ввода даты: оставляет только цифры (не больше, чем в формате),
/// подставляет точки и ограничивает длину числом цифр формата + число точек.
fn apply_date_mask(raw: &str, format: DateFormat) -> String {
    let (mask, mask_len) = match format {
        DateFormat::DayMonthYear => ([2, 4], 2usize),
        DateFormat::DayMonthYearShort => ([2, 4], 2usize),
        DateFormat::MonthYear => ([2, 0], 1usize),
        DateFormat::MonthYearShort => ([2, 0], 1usize),
    };
    let max_digits = match format {
        DateFormat::DayMonthYear => 8,
        DateFormat::DayMonthYearShort => 6,
        DateFormat::MonthYear => 6,
        DateFormat::MonthYearShort => 4,
    };
    let digits: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit())
        .take(max_digits)
        .collect();
    let mut formatted = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if mask[..mask_len].contains(&index) {
            formatted.push('.');
        }
        formatted.push(ch);
    }
    formatted
}

/// Точка сразу после завершённого сегмента: «03» → «03.», «03.05» → «03.05.».
/// Не срабатывает, когда дата уже дописана целиком.
fn append_segment_dot(masked: &str, format: DateFormat) -> Option<String> {
    let digits = masked.chars().filter(|c| c.is_ascii_digit()).count();
    let (boundaries, max_digits): (&[usize], usize) = match format {
        DateFormat::DayMonthYear => (&[2, 4], 8),
        DateFormat::DayMonthYearShort => (&[2, 4], 6),
        DateFormat::MonthYear => (&[2], 6),
        DateFormat::MonthYearShort => (&[2], 4),
    };
    if digits < max_digits && boundaries.contains(&digits) && !masked.ends_with('.') {
        Some(format!("{masked}."))
    } else {
        None
    }
}

fn days_in_month(year: i32, month: u32) -> i64 {
    let (y, m) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let first_next = chrono::NaiveDate::from_ymd_opt(y, m, 1)
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(year, month, 28).expect("дата"));
    let last = first_next.pred_opt().unwrap_or(first_next);
    last.day() as i64
}

/// Высота шрифта: «авто» (0.0 — подбирается по ширине этикетки и длине
/// строки) либо фиксированные 5/6/7 пт.
fn font_size_combo(ui: &mut egui::Ui, palette: &theme::Palette, value: &mut f32, id: &str) {
    let selected = if *value <= 0.0 {
        "авто".to_string()
    } else {
        format!("{:.1}", *value)
    };
    icon_combo(ui, palette, "font-size", FONT_SIZE_FIELD_WIDTH, |ui| {
        egui::ComboBox::from_id_salt(id)
            .selected_text(selected)
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                ui.selectable_value(value, 0.0, "Авто");
                for pt in [5.0_f32, 6.0, 7.0] {
                    ui.selectable_value(value, pt, format!("{pt:.1}"));
                }
            });
    });
}

/// Сколько символов помещается в поле ширины `width` (округление по 5,
/// минимум 5): нужно для ограничения ввода «Партии».
fn field_max_chars(ui: &egui::Ui, width: f32) -> usize {
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let char_w = ui.fonts(|fonts| fonts.glyph_width(&font_id, '0')).max(6.0);
    let raw = ((width - 14.0) / char_w).floor().max(5.0);
    ((raw / 5.0).round() as usize * 5).max(5)
}

/// Однострочное поле с ограничением длины `max` (если задано).
fn text_field_max(ui: &mut egui::Ui, text: &mut String, width: f32, max: Option<usize>) {
    text_field_max_hint(ui, text, width, max, None);
}

/// Забирает одноразовый запрос фокуса на поле «Партия».
fn take_batch_focus(ctx: &egui::Context) -> bool {
    ctx.data_mut(|data| {
        data.remove_temp::<bool>(egui::Id::new("print_confirm_focus_batch"))
            .unwrap_or(false)
    })
}

/// То же поле, но с приглушённым плейсхолдером.
fn text_field_max_hint(
    ui: &mut egui::Ui,
    text: &mut String,
    width: f32,
    max: Option<usize>,
    placeholder: Option<&str>,
) {
    let _ = text_field_with_options(ui, text, width, max, placeholder, None, false);
}

/// Поле «Партия» со стабильным id и возможностью перевести на него фокус
/// после перехода из модального окна печати.
fn text_field_max_hint_focus(
    ui: &mut egui::Ui,
    text: &mut String,
    width: f32,
    max: Option<usize>,
    placeholder: Option<&str>,
    id_source: &str,
    focus: bool,
) {
    let _ = text_field_with_options(
        ui,
        text,
        width,
        max,
        placeholder,
        Some(egui::Id::new(id_source)),
        focus,
    );
}

fn text_field_with_options(
    ui: &mut egui::Ui,
    text: &mut String,
    width: f32,
    max: Option<usize>,
    placeholder: Option<&str>,
    id: Option<egui::Id>,
    focus: bool,
) -> egui::Response {
    if let Some(max) = max
        && text.chars().count() > max
    {
        text.truncate(max);
    }
    let mut edit = egui::TextEdit::singleline(text)
        .desired_width(width)
        .clip_text(true)
        .vertical_align(egui::Align::Center)
        .min_size(egui::vec2(width, metrics::CONTROLS_HEIGHT));
    if let Some(id) = id {
        edit = edit.id(id);
    }
    if let Some(placeholder) = placeholder {
        edit = edit.hint_text(
            egui::RichText::new(placeholder)
                .size(12.5)
                .color(egui::Color32::from_rgb(0x6f, 0x7b, 0x91)),
        );
    }
    let response = ui.add(edit);
    if focus {
        response.request_focus();
        response.scroll_to_me(Some(egui::Align::Center));
    }
    response
}

fn text_field(ui: &mut egui::Ui, text: &mut String, width: f32) {
    ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(width)
            .clip_text(true)
            .vertical_align(egui::Align::Center)
            .min_size(egui::vec2(width, metrics::CONTROLS_HEIGHT)),
    );
}

/// Поле ввода кода маркировки: моноширинный шрифт и приглушённый плейсхолдер.
fn mono_text_field_hint(ui: &mut egui::Ui, text: &mut String, width: f32, placeholder: &str) {
    ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(width)
            .clip_text(true)
            .font(egui::FontId::monospace(10.5))
            .hint_text(
                egui::RichText::new(placeholder)
                    .size(10.5)
                    .color(egui::Color32::from_rgb(0x6f, 0x7b, 0x91)),
            )
            .vertical_align(egui::Align::Center)
            .min_size(egui::vec2(width, metrics::CONTROLS_HEIGHT)),
    );
}

/// Многострочное поле со списком кодов маркировки: моноширинный шрифт и
/// приглушённый плейсхолдер.
fn code_list_field(ui: &mut egui::Ui, text: &mut String, width: f32) {
    ui.add(
        egui::TextEdit::multiline(text)
            .desired_rows(5)
            .desired_width(width)
            .font(egui::FontId::monospace(10.5))
            .hint_text(
                egui::RichText::new("010880334803571821ABC123…")
                    .size(10.5)
                    .color(egui::Color32::from_rgb(0x6f, 0x7b, 0x91)),
            ),
    );
}

/// Однострочное поле с иконкой слева и плейсхолдером: только оформление,
/// без маски и валидации даты (логика вкладки «Этикетка» не меняется).
fn icon_text_field_hint(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    text: &mut String,
    width: f32,
    icon: &str,
    placeholder: &str,
) {
    let hovered = ui.rect_contains_pointer(egui::Rect::from_min_size(
        ui.cursor().min,
        egui::vec2(width, metrics::CONTROLS_HEIGHT),
    ));
    let fill = if hovered {
        palette.card_alt
    } else {
        palette.field
    };
    let stroke_color = if hovered {
        palette.accent
    } else {
        palette.border
    };
    ui.allocate_ui_with_layout(
        egui::vec2(width, metrics::CONTROLS_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            egui::Frame::new()
                .fill(fill)
                .stroke(egui::Stroke::new(1.0_f32, stroke_color))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(8, 0))
                .show(ui, |ui| {
                    ui.set_min_width((width - 16.0).max(40.0));
                    ui.set_min_height(metrics::CONTROLS_HEIGHT);
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let visuals = ui.visuals_mut();
                    for widget in [
                        &mut visuals.widgets.inactive,
                        &mut visuals.widgets.active,
                        &mut visuals.widgets.hovered,
                        &mut visuals.widgets.open,
                    ] {
                        widget.weak_bg_fill = egui::Color32::TRANSPARENT;
                        widget.bg_fill = egui::Color32::TRANSPARENT;
                        widget.bg_stroke = egui::Stroke::NONE;
                        widget.expansion = 0.0;
                    }
                    if let Some(image) = crate::theme::icon(icon, palette.muted, 16.0) {
                        ui.add(image);
                    }
                    let field_w = (width - 24.0 - 20.0).max(40.0);
                    let hint = egui::RichText::new(placeholder)
                        .size(13.0)
                        .color(palette.muted);
                    ui.add(
                        egui::TextEdit::singleline(text)
                            .desired_width(field_w)
                            .clip_text(true)
                            .hint_text(hint)
                            .vertical_align(egui::Align::Center)
                            .frame(false)
                            .min_size(egui::vec2(field_w, metrics::CONTROLS_HEIGHT)),
                    );
                });
        },
    );
}

fn non_empty(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Данные живого предпросмотра этикетки (общие для всех экранов).
/// Ширина растра страницы PDF для предпросмотра (px).
const PREVIEW_PDF_WIDTH: i32 = 520;

/// Временный PDF предпросмотра — свой для каждого окна с превью.
/// Ширина превью, с которой страница заданных пропорций целиком помещается
/// в фиксированную область предпросмотра.
fn preview_fit_width(width_mm: f32, height_mm: f32) -> f32 {
    let max_w = metrics::PREVIEW_VIEWPORT_WIDTH;
    let max_h = metrics::PREVIEW_VIEWPORT_HEIGHT;
    if width_mm <= 0.0 || height_mm <= 0.0 {
        return max_w;
    }
    max_w.min(max_h * width_mm / height_mm)
}

fn preview_pdf_path(slot: &str) -> PathBuf {
    std::env::temp_dir().join(format!("dctools-preview-{slot}-{}.pdf", std::process::id()))
}

/// Рендерит первую страницу готового PDF в текстуру — предпросмотр 1:1 с печатью.
fn render_pdf_preview_texture(ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
    let library = pdfium_library()?;
    let pdfium = bind_pdfium(&library).ok()?;
    let page = render_pdf_page(pdfium, path, 0, PREVIEW_PDF_WIDTH).ok()?;
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [page.width as usize, page.height as usize],
        &page.rgba,
    );
    Some(ctx.load_texture("preview-pdf", image, egui::TextureOptions::LINEAR))
}

/// Показывает отрендеренную страницу PDF заданной ширины (пропорции — из PDF).
/// В тёмных скинах белые поля страницы тонируются под карточку, чтобы превью
/// не выглядело белым пятном.
fn pdf_preview_image(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    texture: &egui::TextureHandle,
    width: f32,
) {
    let size = texture.size_vec2();
    let height = (width * size.y / size.x.max(1.0)).clamp(60.0, 420.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let tint = if palette.dark {
        palette.card_alt
    } else {
        egui::Color32::WHITE
    };
    ui.painter().with_clip_rect(rect).image(
        texture.id(),
        rect,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        tint,
    );
}

struct PreviewData {
    size: String,
    heading: String,
    price: String,
    date: String,
    expiry: String,
    batch: String,
    code: Option<String>,
    show_code: bool,
    code_pos: CodePos,
    font_heading: f32,
    font_price: f32,
    font_date: f32,
    font_expiry: f32,
    font_batch: f32,
    font_code: f32,
    bold_date: bool,
    bold_expiry: bool,
    bold_batch: bool,
    bold_code: bool,
}

fn parse_label_size(size: &str) -> (f32, f32) {
    let cleaned = size.replace(' ', "");
    let mut parts = cleaned.split('×');
    let width = parts.next().and_then(|v| v.parse::<f32>().ok());
    let height = parts.next().and_then(|v| v.parse::<f32>().ok());
    match (width, height) {
        (Some(w), Some(h)) if w > 0.0 && h > 0.0 => (w, h),
        _ => (30.0, 20.0),
    }
}

/// Квадратная ли этикетка: для неё боковая раскладка не имеет смысла —
/// на 15×15 рядом с DataMatrix текст не помещается.
fn is_square_size(size: &str) -> bool {
    let (w, h) = parse_label_size(size);
    (w - h).abs() < 0.01
}

/// Переносит текст по словам под ширину строки (в символах), чтобы в
/// предпросмотре ничего не обрезалось многоточием.
fn wrap_preview(text: &str, max_chars: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.chars().count()
        } else {
            current.chars().count() + 1 + word.chars().count()
        };
        if candidate <= max_chars {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        } else {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            current.push_str(word);
            while current.chars().count() > max_chars {
                let head: String = current.chars().take(max_chars).collect();
                current = current.chars().skip(max_chars).collect();
                lines.push(head);
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Компактный предпросмотр результата «Объединения PDF»: DataMatrix
/// занимает меньшую сторону этикетки (как в `generate_sheet_pdf` без текста),
/// квадратные этикетки — по центру, неквадратные — тоже по центру.
fn merge_label_preview(ui: &mut egui::Ui, palette: &theme::Palette, size: &str) {
    let (w_mm, h_mm) = parse_label_size(size);
    let max_w = 150.0;
    let max_h = 110.0;
    let scale = (max_w / w_mm).min(max_h / h_mm).max(0.4);
    let w = (w_mm * scale).max(40.0);
    let h = (h_mm * scale).max(30.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
    let paper = if palette.dark {
        palette.card_alt
    } else {
        egui::Color32::WHITE
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(4), paper);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0_f32, palette.border),
        egui::StrokeKind::Inside,
    );
    let side = w.min(h) * dctools_labels::DATAMATRIX_SCALE;
    let dm_rect = egui::Rect::from_min_size(
        egui::pos2(
            rect.left() + (w - side) / 2.0,
            rect.top() + (h - side) / 2.0,
        ),
        egui::vec2(side, side),
    );
    if let Some(icon) = theme::icon("data-matrix-edit", palette.muted, side) {
        icon.paint_at(ui, dm_rect);
    }
    ui.label(hint_text(
        format!(
            "{w_mm}×{h_mm} мм · DataMatrix {}% меньшей стороны, тихая зона 1 модуль",
            (dctools_labels::DATAMATRIX_SCALE * 100.0).round()
        ),
        palette,
    ));
}

/// Квадратная область DataMatrix в предпросмотре этикетки — одна и та же
/// для реального кода и для заглушки-иконки.
fn label_preview_dm_rect(inner: egui::Rect, code_pos: CodePos) -> (egui::Rect, f32) {
    let side = matches!(code_pos, CodePos::Left | CodePos::Right);
    let scale = dctools_labels::DATAMATRIX_SCALE;
    let dm_size = if side {
        ((inner.width() * 0.52).min(inner.height() * 0.9) * scale).max(24.0)
    } else {
        ((inner.width() * 0.49).min(inner.height() * 0.49)).clamp(24.0, 64.0)
    };
    let dm_x = match code_pos {
        CodePos::Left => inner.left(),
        CodePos::Right => inner.right() - dm_size,
        _ => inner.left() + (inner.width() - dm_size) / 2.0,
    };
    let dm_y = match code_pos {
        CodePos::Left | CodePos::Right => inner.center().y - dm_size / 2.0,
        CodePos::Top => inner.top(),
        CodePos::Bottom => inner.bottom() - dm_size,
        CodePos::Center => inner.top(),
    };
    (
        egui::Rect::from_min_size(egui::pos2(dm_x, dm_y), egui::vec2(dm_size, dm_size)),
        dm_size,
    )
}

fn shorten_preview(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        value.to_string()
    } else {
        let mut text: String = value.chars().take(max.saturating_sub(1)).collect();
        text.push('…');
        text
    }
}

/// До четырёх коротких строк под DataMatrix для маленькой этикетки.
fn preview_small_lines(data: &PreviewData) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut gtin: Option<String> = None;
    let mut ai92: Option<String> = None;
    let mut serial: Option<String> = None;
    if data.show_code
        && let Some(code) = data.code.as_deref()
    {
        let normalized = normalize_separators(code);
        for part in normalized.split(GS) {
            if let Some(rest) = part.strip_prefix("01")
                && rest.len() >= 14
                && rest[..14].chars().all(|c| c.is_ascii_digit())
            {
                gtin = Some(rest[..14].to_string());
                let tail = &rest[14..];
                if let Some(serial_value) = tail.strip_prefix("21") {
                    serial = Some(shorten_preview(serial_value, 14));
                }
            } else if let Some(signature) = part.strip_prefix("92") {
                if !signature.is_empty() {
                    ai92 = Some(shorten_preview(signature, 12));
                }
            } else if let Some(serial_value) = part.strip_prefix("21") {
                if serial.is_none() && !serial_value.is_empty() {
                    serial = Some(shorten_preview(serial_value, 14));
                }
            }
        }
    }
    let has_code_info = gtin.is_some() || ai92.is_some() || serial.is_some();
    if has_code_info {
        lines.push(if let Some(gtin_value) = gtin {
            format!("GTIN {gtin_value}")
        } else {
            "GTIN 04620753720244".to_string()
        });
        lines.push(if let Some(ai92_value) = ai92 {
            format!("AI 92 {ai92_value}")
        } else {
            "AI 92 / SN".to_string()
        });
        if !data.batch.trim().is_empty() {
            lines.push(format!("LOT {}", shorten_preview(data.batch.trim(), 14)));
        } else if let Some(serial_value) = serial {
            lines.push(format!("SERIAL {serial_value}"));
        } else {
            lines.push("SERIAL 1".to_string());
        }
        lines.push("ITEM 1".to_string());
    } else {
        lines.push("GTIN 04620753720244".to_string());
        lines.push("AI 92 / SN".to_string());
        if !data.batch.trim().is_empty() {
            lines.push(format!("LOT {}", shorten_preview(data.batch.trim(), 14)));
        } else {
            lines.push("SERIAL 1".to_string());
        }
        lines.push("ITEM 1".to_string());
    }
    lines.truncate(4);
    lines
}

fn label_preview(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    data: &PreviewData,
    width: f32,
    dm: Option<&egui::TextureHandle>,
) {
    let (w_mm, h_mm) = parse_label_size(&data.size);
    let small_label = w_mm.min(h_mm) < FULL_CODE_MIN_SIDE_MM;
    let height = (width * h_mm / w_mm).clamp(90.0, 420.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    // В тёмных скинах «бумага» светлее фона, но не белая: как в прежнем
    // тёмном превью — карточка вместо лампового белого пятна.
    let (paper, ink, edge) = if palette.dark {
        (palette.card_alt, palette.text, palette.border)
    } else {
        (
            egui::Color32::WHITE,
            egui::Color32::from_rgb(0x11, 0x11, 0x11),
            egui::Color32::from_rgb(0xbf, 0xc5, 0xcf),
        )
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(10), paper);
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(10),
        egui::Stroke::new(1.0_f32, edge),
        egui::StrokeKind::Inside,
    );

    let inner = rect.shrink(10.0);
    let px_per_mm = inner.height() / h_mm;
    let to_px = |pt: f32| (pt * 0.3528 * px_per_mm).clamp(6.0, 34.0);
    let heading = data.heading.trim();
    let mut rows: Vec<(String, f32, bool)> = Vec::new();
    if !heading.is_empty() {
        rows.push((heading.to_string(), data.font_heading, true));
    }
    if !data.price.trim().is_empty() {
        rows.push((
            format!("Цена/EAN: {}", data.price.trim()),
            data.font_price,
            false,
        ));
    }
    if !data.date.trim().is_empty() {
        rows.push((
            format!("Дата изг.: {}", data.date.trim()),
            data.font_date,
            data.bold_date,
        ));
    }
    if !data.expiry.trim().is_empty() {
        rows.push((
            format!("Годен до: {}", data.expiry.trim()),
            data.font_expiry,
            data.bold_expiry,
        ));
    }
    if !data.batch.trim().is_empty() {
        rows.push((
            format!("Партия: {}", data.batch.trim()),
            data.font_batch,
            data.bold_batch,
        ));
    }

    // Раскладка как в оригинале: по центру — DM сверху, строки по центру
    // под ним; сверху/снизу — DM над или под текстом; слева/справа — DM
    // сбоку по центру высоты, текст в соседней колонке с отступом 6 pt.
    // На квадратной этикетке боковая раскладка не имеет смысла.
    let code_pos =
        if is_square_size(&data.size) && matches!(data.code_pos, CodePos::Left | CodePos::Right) {
            CodePos::Center
        } else {
            data.code_pos
        };
    let side = matches!(code_pos, CodePos::Left | CodePos::Right);
    let gap = 6.0 * 0.3528 * px_per_mm;
    let (mut dm_rect, mut dm_size) = label_preview_dm_rect(inner, code_pos);

    // Текстовый столбец нужен до отрисовки DM: от высоты текста зависит
    // вертикальное центрирование всего блока (как в generate_sheet_pdf).
    let (text_x, text_w) = match code_pos {
        CodePos::Left => (
            inner.left() + dm_size + gap,
            (inner.width() - dm_size - gap).max(8.0),
        ),
        CodePos::Right => (inner.left(), (inner.width() - dm_size - gap).max(8.0)),
        CodePos::Center | CodePos::Top | CodePos::Bottom => (inner.left(), inner.width()),
    };
    let text_w_mm = text_w / px_per_mm;
    let col_center = text_x + text_w / 2.0;

    // Строки собираем заранее: нужна высота блока для вертикального
    // центрирования DataMatrix и подписей.
    let mut lines: Vec<(String, f32, bool, bool)> = Vec::new();
    if !small_label {
        for (row, pt, bold) in rows {
            let pt = if pt <= 0.0 {
                dctools_labels::auto_font_pt(text_w_mm, row.chars().count())
            } else {
                pt
            };
            let px = to_px(pt);
            let max_chars = (text_w / (px * 0.55)).floor().max(4.0) as usize;
            for line in wrap_preview(&row, max_chars) {
                lines.push((line, px, bold, false));
            }
        }
        if data.show_code
            && let Some(code) = data.code.as_deref()
        {
            // Код идентификации: 01+GTIN+21+серия [GS] 91+ключ — без криптоподписи
            // 92. Это «КИ» из выгрузок ЧЗ; печатается под DataMatrix читаемым.
            let identification = code_identification(code);
            let short: String = identification
                .replace('\u{1d}', "")
                .chars()
                .take(34)
                .collect();
            let code_pt = if data.font_code <= 0.0 {
                dctools_labels::auto_font_pt(text_w_mm, short.chars().count())
            } else {
                data.font_code
            };
            let px = to_px(code_pt);
            let max_chars = (text_w / (px * 0.6)).floor().max(4.0) as usize;
            for line in wrap_preview(&short, max_chars) {
                lines.push((line, px, data.bold_code, true));
            }
        }
    }
    let total_h: f32 = lines.iter().map(|(_, px, _, _)| px * 1.25).sum();
    let bottom_code = matches!(code_pos, CodePos::Bottom);
    let mut text_start_y: Option<f32> = None;
    if !small_label {
        if side {
            dm_rect = egui::Rect::from_min_size(
                egui::pos2(dm_rect.left(), inner.center().y - dm_size / 2.0),
                egui::vec2(dm_size, dm_size),
            );
        } else {
            let safe_px = ((w_mm.min(h_mm) * 0.03).clamp(1.0, 2.5)) * px_per_mm;
            let code_gap = 4.0_f32;
            let available = (inner.height() - 2.0 * safe_px).max(0.0);
            if total_h > 0.0 {
                let max_dm = (available - total_h - code_gap).max(24.0);
                dm_size = dm_size.min(max_dm);
                let content_h = dm_size + code_gap + total_h;
                let free = (available - content_h).max(0.0);
                let block_top = inner.top() + safe_px + free / 2.0;
                let dm_y = if bottom_code {
                    text_start_y = Some(block_top);
                    block_top + total_h + code_gap
                } else {
                    text_start_y = Some(block_top + dm_size + code_gap);
                    block_top
                };
                dm_rect = egui::Rect::from_min_size(
                    egui::pos2(inner.center().x - dm_size / 2.0, dm_y),
                    egui::vec2(dm_size, dm_size),
                );
            } else {
                dm_rect = egui::Rect::from_min_size(
                    egui::pos2(
                        inner.center().x - dm_size / 2.0,
                        inner.center().y - dm_size / 2.0,
                    ),
                    egui::vec2(dm_size, dm_size),
                );
            }
        }
    }
    let cell = dm_size / 8.0;
    if let Some(texture) = dm {
        painter.image(
            texture.id(),
            dm_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            if palette.dark {
                paper
            } else {
                egui::Color32::WHITE
            },
        );
    } else if let Some(icon) = theme::icon("data-matrix-edit", ink, dm_size) {
        // Заглушка вместо DataMatrix: та же квадратная область dm_rect,
        // что и у реального кода, поэтому размеры адаптивно совпадают.
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(dm_rect), |ui| {
            ui.centered_and_justified(|ui| {
                ui.add(icon);
            });
        });
    } else {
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
    }

    if small_label {
        let muted = data.code.is_none() && data.batch.trim().is_empty();
        let text_color = if muted {
            egui::Color32::from_rgb(0x6f, 0x7b, 0x91)
        } else {
            ink
        };
        let lines = preview_small_lines(data);
        let shown: Vec<&String> = lines.iter().take(4).collect();
        let line_h = 6.5;
        let bottom_code = matches!(code_pos, CodePos::Bottom);
        let start_y = if bottom_code {
            (dm_rect.top() - 5.0 - shown.len() as f32 * line_h).max(inner.top())
        } else {
            dm_rect.bottom() + 5.0
        };
        let painter = ui.painter();
        for (index, line) in shown.iter().enumerate() {
            let y = start_y + index as f32 * line_h;
            if y + line_h > inner.bottom() + 0.5 {
                break;
            }
            if bottom_code && y + line_h > dm_rect.top() - 1.0 {
                break;
            }
            painter.text(
                egui::pos2(inner.center().x, y),
                egui::Align2::CENTER_TOP,
                line,
                egui::FontId::monospace(5.4),
                text_color,
            );
        }
        return;
    }

    let bottom_code = matches!(code_pos, CodePos::Bottom);
    let limit_y = if bottom_code {
        (dm_rect.top() - 1.0).max(inner.top())
    } else {
        inner.bottom()
    };
    let mut y = if let Some(start_y) = text_start_y {
        start_y
    } else if side {
        (inner.center().y - total_h / 2.0).max(inner.top())
    } else if bottom_code {
        (dm_rect.top() - 4.0 - total_h).max(inner.top())
    } else {
        dm_rect.bottom() + 4.0
    };
    for (line, px, bold, _mono) in lines {
        if y + px > limit_y {
            break;
        }
        let font = egui::FontId::monospace(px);
        let char_w = 0.6;
        let line_w = line.chars().count() as f32 * px * char_w;
        let x = if side {
            (col_center - line_w / 2.0).max(text_x)
        } else {
            (inner.center().x - line_w / 2.0).max(inner.left())
        };
        let color = if bold { ink } else { ink.gamma_multiply(0.9) };
        painter.text(
            egui::pos2(x, y),
            egui::Align2::LEFT_TOP,
            &line,
            font.clone(),
            color,
        );
        if bold {
            // В egui нет отдельного жирного начертания — дублируем
            // со сдвигом на доли пикселя.
            painter.text(
                egui::pos2(x + 0.7, y),
                egui::Align2::LEFT_TOP,
                &line,
                font,
                color,
            );
        }
        y += px * 1.25;
    }
}

/// Подписи под DataMatrix на листе A4 («Быстрый DataMatrix»): тот же набор,
/// порядок и перенос, что и в `generate_codes_pdf`.
fn quick_page_lines(data: &PreviewData) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let heading = data.heading.trim();
    if !heading.is_empty() {
        lines.push(heading.to_string());
    }
    let date = data.date.trim();
    if !date.is_empty() {
        lines.push(format!("Дата изг.: {date}"));
    }
    let expiry = data.expiry.trim();
    if !expiry.is_empty() {
        lines.push(format!("Годен до: {expiry}"));
    }
    let batch = data.batch.trim();
    if !batch.is_empty() {
        lines.push(format!("Партия: {batch}"));
    }
    if data.show_code
        && let Some(code) = data.code.as_deref()
    {
        let shown = code.replace('\u{1d}', "");
        if !shown.is_empty() {
            lines.push(shown);
        }
    }
    lines
        .into_iter()
        .flat_map(|line| wrap_preview(&line, 118))
        .collect()
}

/// Компактный предпросмотр листа A4: DataMatrix по центру с полями 10 мм и
/// подписи под ним — та же раскладка, что в `generate_codes_pdf`.
fn quick_page_preview(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    data: &PreviewData,
    width: f32,
    dm: Option<&egui::TextureHandle>,
) {
    let height = width * 297.0 / 210.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    let (paper, ink, edge) = if palette.dark {
        (palette.card_alt, palette.text, palette.border)
    } else {
        (
            egui::Color32::WHITE,
            egui::Color32::from_rgb(0x11, 0x11, 0x11),
            egui::Color32::from_rgb(0xbf, 0xc5, 0xcf),
        )
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(4), paper);
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0_f32, edge),
        egui::StrokeKind::Inside,
    );

    let px_per_mm = rect.width() / 210.0;
    let margin = 10.0_f32;
    let area_w = 210.0 - 2.0 * margin;
    let lines = quick_page_lines(data);
    let band = if lines.is_empty() {
        0.0
    } else {
        (3.0 + lines.len() as f32 * 4.2).min(297.0 * 0.35)
    };
    let area_h = (297.0 - 2.0 * margin - band).max(20.0);
    let side_mm = area_w.min(area_h).max(10.0);
    let side = side_mm * px_per_mm;
    let dm_x = rect.left() + (rect.width() - side) / 2.0;
    let dm_y = rect.top() + (margin + (area_h - side_mm) / 2.0) * px_per_mm;
    let dm_rect = egui::Rect::from_min_size(egui::pos2(dm_x, dm_y), egui::vec2(side, side));
    if let Some(texture) = dm {
        painter.image(
            texture.id(),
            dm_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            if palette.dark {
                paper
            } else {
                egui::Color32::WHITE
            },
        );
    } else if let Some(icon) = theme::icon("data-matrix-edit", ink, side) {
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(dm_rect), |ui| {
            ui.centered_and_justified(|ui| {
                ui.add(icon);
            });
        });
    } else {
        let cell = side / 8.0;
        for row in 0..8 {
            for col in 0..8 {
                if (row + col) % 3 != 0 {
                    let cell_rect = egui::Rect::from_min_size(
                        egui::pos2(dm_x + col as f32 * cell, dm_y + row as f32 * cell),
                        egui::vec2(cell, cell),
                    );
                    ui.painter()
                        .rect_filled(cell_rect, egui::CornerRadius::ZERO, ink);
                }
            }
        }
    }

    let font_px = (8.0_f32 * 0.3528 * px_per_mm).clamp(3.5, 8.0);
    let mut text_y = margin + area_h + 3.0;
    for line in lines.iter().take(24) {
        if text_y + 4.2 > 297.0 - margin {
            break;
        }
        let y = rect.top() + text_y * px_per_mm;
        painter.text(
            egui::pos2(rect.center().x, y),
            egui::Align2::CENTER_TOP,
            line,
            egui::FontId::monospace(font_px),
            ink.gamma_multiply(0.9),
        );
        text_y += 4.2;
    }
}

impl LabelsState {
    fn preview(&self) -> PreviewData {
        PreviewData {
            size: self.size.clone(),
            heading: String::new(),
            price: String::new(),
            date: self.production_date.clone(),
            expiry: self.expiry.clone(),
            batch: self.batch.clone(),
            code: self.codes.first().cloned(),
            show_code: self.show_code,
            code_pos: self.code_pos,
            font_heading: 6.0,
            font_price: 6.0,
            font_date: self.font_date,
            font_expiry: self.font_expiry,
            font_batch: self.font_batch,
            font_code: self.font_pt,
            bold_date: self.bold_date,
            bold_expiry: self.bold_expiry,
            bold_batch: self.bold_batch,
            bold_code: self.bold_code,
        }
    }
}

impl SingleState {
    fn preview(&self) -> PreviewData {
        PreviewData {
            size: self.size.clone(),
            heading: self.heading.clone(),
            price: self.price.clone(),
            date: self.production_date.clone(),
            expiry: self.expiry.clone(),
            batch: self.batch.clone(),
            code: if self.code.trim().is_empty() {
                None
            } else {
                Some(self.code.clone())
            },
            show_code: self.show_code,
            code_pos: self.code_pos,
            font_heading: 0.0,
            font_price: 0.0,
            font_date: 0.0,
            font_expiry: 0.0,
            font_batch: 0.0,
            font_code: 0.0,
            bold_date: false,
            bold_expiry: false,
            bold_batch: false,
            bold_code: false,
        }
    }
}

impl QuickState {
    fn preview(&self) -> PreviewData {
        PreviewData {
            size: "210 × 297".to_string(),
            heading: self.heading.clone(),
            price: String::new(),
            date: self.production_date.clone(),
            expiry: self.expiry.clone(),
            batch: self.batch.clone(),
            code: self
                .text
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(str::to_string),
            show_code: self.show_code,
            code_pos: CodePos::Center,
            font_heading: 0.0,
            font_price: 0.0,
            font_date: 0.0,
            font_expiry: 0.0,
            font_batch: 0.0,
            font_code: 0.0,
            bold_date: false,
            bold_expiry: false,
            bold_batch: false,
            bold_code: false,
        }
    }
}

/// Компактный пункт сайдбара: 32×32, иконка 15 px, тултип с названием.
fn nav_item(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    icon: &str,
    label: &str,
    active: bool,
    expanded: bool,
) -> (bool, egui::Rect) {
    let (width, height) = if expanded {
        (ui.available_width(), 29.0)
    } else {
        (32.0, 32.0)
    };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let hovered = ui.rect_contains_pointer(rect);
    if active {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(6), palette.accent_soft);
        let accent_border = egui::Color32::from_rgba_unmultiplied(
            palette.accent.r(),
            palette.accent.g(),
            palette.accent.b(),
            89,
        );
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(6),
            egui::Stroke::new(1.0_f32, accent_border),
            egui::StrokeKind::Inside,
        );
    } else if hovered {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(6), palette.card_alt);
    }
    let color = if active {
        palette.accent
    } else if hovered {
        palette.text
    } else {
        palette.muted
    };
    if expanded {
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(egui::vec2(9.0, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if let Some(image) = theme::icon(icon, color, 15.0) {
                    ui.add(image);
                }
                ui.add(
                    egui::Label::new(egui::RichText::new(label).size(11.5).color(if active {
                        palette.text
                    } else {
                        palette.muted
                    }))
                    .truncate(),
                );
            },
        );
    } else {
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.centered_and_justified(|ui| {
                if let Some(image) = theme::icon(icon, color, 15.0) {
                    ui.add(image);
                }
            });
        });
    }
    let clicked = ui
        .interact(
            rect,
            ui.id().with(("compact_nav", label)),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
        .clicked();
    (clicked, rect)
}

fn settings_category_item(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    icon: &str,
    label: &str,
    active: bool,
) -> bool {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 28.0), egui::Sense::hover());
    let hovered = ui.rect_contains_pointer(rect);
    if active {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(5), palette.accent_soft);
        let accent_border = egui::Color32::from_rgba_unmultiplied(
            palette.accent.r(),
            palette.accent.g(),
            palette.accent.b(),
            89,
        );
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(5),
            egui::Stroke::new(1.0_f32, accent_border),
            egui::StrokeKind::Inside,
        );
    } else if hovered {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(5), palette.card_alt);
    }
    let color = if active {
        palette.accent
    } else if hovered {
        palette.text
    } else {
        palette.muted
    };
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(7.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(image) = theme::icon(icon, color, 13.0) {
                ui.add(image);
            }
            ui.label(
                egui::RichText::new(label)
                    .size(11.0)
                    .strong()
                    .color(if active {
                        palette.accent
                    } else if hovered {
                        palette.text
                    } else {
                        palette.muted
                    }),
            );
        },
    );
    ui.interact(
        rect,
        ui.id().with(("settings_cat", label)),
        egui::Sense::click(),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

fn card_title_color(palette: &theme::Palette) -> egui::Color32 {
    if palette.dark {
        palette.muted
    } else {
        egui::Color32::from_rgb(0x47, 0x55, 0x69)
    }
}

fn settings_card_with_margin<R>(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    title: &str,
    hint: Option<&str>,
    margin_y: i8,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Frame::new()
        .fill(palette.card)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(9, margin_y))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(title.to_uppercase())
                        .size(10.0)
                        .strong()
                        .color(card_title_color(palette)),
                );
                if let Some(hint) = hint {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(hint).size(9.5).color(palette.muted));
                    });
                }
            });
            ui.add_space(2.0);
            add_contents(ui)
        })
        .inner
}

fn settings_card<R>(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    title: &str,
    hint: Option<&str>,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    settings_card_with_margin(ui, palette, title, hint, 6, add_contents)
}

/// Более плотная карточка для экрана «Сканер»: три карточки должны целиком
/// помещаться в окно 800×560 без обрезки.
fn settings_card_tight<R>(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    title: &str,
    hint: Option<&str>,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    settings_card_with_margin(ui, palette, title, hint, 4, add_contents)
}

/// Карточка настроек с произвольным виджетом справа в заголовке
/// (например, статус-пилюлей «Режима проверки»).
fn settings_card_right<R>(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    title: &str,
    margin_y: i8,
    add_right: impl FnOnce(&mut egui::Ui),
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Frame::new()
        .fill(palette.card)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(9, margin_y))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(title.to_uppercase())
                        .size(10.0)
                        .strong()
                        .color(card_title_color(palette)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    add_right(ui);
                });
            });
            ui.add_space(2.0);
            add_contents(ui)
        })
        .inner
}

/// Статус-пилюля подключения COM-порта.
fn scanner_status_pill(ui: &mut egui::Ui, palette: &theme::Palette, connected: bool, text: &str) {
    let border = if connected {
        palette.accent
    } else {
        palette.border
    };
    egui::Frame::new()
        .fill(palette.card_alt)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .corner_radius(egui::CornerRadius::same(9))
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            // Родительский заголовок карточки выровнен справа налево, поэтому
            // порядок точки и подписи задаём явной раскладкой слева направо.
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (dot, _) = ui.allocate_exact_size(egui::vec2(5.0, 5.0), egui::Sense::hover());
                ui.painter().circle_filled(
                    dot.center(),
                    2.5,
                    if connected {
                        palette.success
                    } else {
                        palette.muted
                    },
                );
                ui.label(egui::RichText::new(text).size(9.5).color(if connected {
                    palette.text
                } else {
                    palette.muted
                }));
            });
        });
}

/// Текст кода из сырых байтов строки: печатный ASCII, GS и FNC1 становятся
/// разделителем GS (U+001D), как и в старой версии `extract_codes`.
fn scan_code_from_raw(raw: &[u8]) -> String {
    let mut out = String::new();
    for &byte in raw {
        match byte {
            0x1D | 0xE8 => out.push('\u{1d}'),
            0x20..=0x7E => out.push(byte as char),
            _ => {}
        }
    }
    out.trim().to_string()
}

/// ASCII-представление строки для журнала и CSV.
fn scan_ascii_display(raw: &[u8]) -> String {
    let mut out = String::new();
    for &byte in raw {
        match byte {
            0x1D => out.push_str("[GS]"),
            0xE8 => out.push_str("[FNC1]"),
            0x20..=0x7E => out.push(byte as char),
            _ => out.push('·'),
        }
    }
    out
}

/// HEX-представление строки: байты через пробел в верхнем регистре.
fn scan_hex_display(raw: &[u8]) -> String {
    raw.iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn csv_field(value: &str) -> String {
    if value.contains([';', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// CSV журнала сканера: колонки время, ASCII, HEX.
fn scan_log_csv(entries: &[ScanLogEntry]) -> String {
    let mut out = String::from("Время;ASCII;HEX\r\n");
    for entry in entries {
        let (ascii, hex) = match &entry.kind {
            ScanLogKind::Info(text) => (text.clone(), String::new()),
            ScanLogKind::Data(raw) => (scan_ascii_display(raw), scan_hex_display(raw)),
        };
        out.push_str(&csv_field(&entry.time));
        out.push(';');
        out.push_str(&csv_field(&ascii));
        out.push(';');
        out.push_str(&csv_field(&hex));
        out.push_str("\r\n");
    }
    out
}

/// Текст журнала для печати: время, ASCII и HEX через табуляцию.
fn scan_log_plain(entries: &[ScanLogEntry]) -> String {
    let mut out = String::new();
    for entry in entries {
        match &entry.kind {
            ScanLogKind::Info(text) => {
                out.push_str(&format!("{}\t{}\r\n", entry.time, text));
            }
            ScanLogKind::Data(raw) => {
                out.push_str(&format!(
                    "{}\t{}\t{}\r\n",
                    entry.time,
                    scan_ascii_display(raw),
                    scan_hex_display(raw)
                ));
            }
        }
    }
    out
}

/// Приглушённый цвет служебных сообщений на тёмном фоне журнала.
fn scan_log_muted() -> egui::Color32 {
    egui::Color32::from_rgb(0x6f, 0x7b, 0x91)
}

/// Строка журнала с подсветкой: GS (0x1D) зелёный, FNC1 (0xE8) красный.
fn scan_log_job(entry: &ScanLogEntry, max_width: f32) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};

    let muted = scan_log_muted();
    let dim = egui::Color32::from_rgb(0x8b, 0x96, 0xab);
    let normal = egui::Color32::from_rgb(0xe6, 0xed, 0xf7);
    let gs = egui::Color32::from_rgb(0x86, 0xef, 0xac);
    let fnc1 = egui::Color32::from_rgb(0xfc, 0xa5, 0xa5);

    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width;
    let font = egui::FontId::monospace(10.0);
    let append = |job: &mut LayoutJob, text: &str, color: egui::Color32| {
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: font.clone(),
                color,
                ..Default::default()
            },
        );
    };
    append(&mut job, &entry.time, muted);
    append(&mut job, "  ", dim);
    match &entry.kind {
        ScanLogKind::Info(text) => append(&mut job, text, normal),
        ScanLogKind::Data(raw) => {
            for &byte in raw {
                match byte {
                    0x1D => append(&mut job, "[GS]", gs),
                    0xE8 => append(&mut job, "[FNC1]", fnc1),
                    0x20..=0x7E => {
                        let ch = (byte as char).to_string();
                        append(&mut job, &ch, normal);
                    }
                    _ => append(&mut job, "·", dim),
                }
            }
            append(&mut job, "  |  ", dim);
            for (index, &byte) in raw.iter().enumerate() {
                let token = if index + 1 == raw.len() {
                    format!("{byte:02X}")
                } else {
                    format!("{byte:02X} ")
                };
                let color = match byte {
                    0x1D => gs,
                    0xE8 => fnc1,
                    _ => dim,
                };
                append(&mut job, &token, color);
            }
        }
    }
    job
}

fn settings_row<R>(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    title: &str,
    desc: Option<&str>,
    add_control: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.push_id(title, |ui| {
        let total_w = ui.available_width();
        let left_w = (total_w - 360.0).clamp(140.0, (total_w * 0.56).max(140.0));
        let result = ui
            .horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(left_w, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_max_width(left_w);
                        ui.label(egui::RichText::new(title).size(11.0).color(palette.text));
                        if let Some(desc) = desc {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(desc).size(9.5).color(palette.muted),
                                )
                                .wrap(),
                            );
                        }
                    },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    add_control(ui)
                })
                .inner
            })
            .inner;
        let (line, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().rect_filled(line, 0, palette.border);
        ui.add_space(2.0);
        result
    })
    .inner
}

fn settings_value_row(ui: &mut egui::Ui, palette: &theme::Palette, title: &str, value: &str) {
    settings_row(ui, palette, title, None, |ui| {
        ui.label(
            egui::RichText::new(value)
                .size(11.0)
                .color(palette.text)
                .strong(),
        );
    });
}

fn settings_toggle(ui: &mut egui::Ui, palette: &theme::Palette, value: &mut bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(30.0, 16.0), egui::Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let bg = if *value {
        palette.accent
    } else if hovered {
        palette.card_alt
    } else {
        palette.border
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(8), bg);
    let knob_x = if *value {
        rect.right() - 8.0
    } else {
        rect.left() + 8.0
    };
    ui.painter().circle_filled(
        egui::pos2(knob_x, rect.center().y),
        5.5,
        egui::Color32::WHITE,
    );
    let response = ui
        .interact(rect, ui.id().with("settings_toggle"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        *value = !*value;
        true
    } else {
        false
    }
}

fn settings_combo(ui: &mut egui::Ui, id: &str, value: &mut String, options: &[&str]) -> bool {
    let before = value.clone();
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.clone())
        .width(172.0)
        .show_ui(ui, |ui| {
            for option in options {
                ui.selectable_value(value, (*option).to_string(), *option);
            }
        });
    *value != before
}

fn settings_segmented(ui: &mut egui::Ui, value: &mut bool, off: &str, on: &str) -> bool {
    let before = *value;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.selectable_value(value, false, off);
        ui.selectable_value(value, true, on);
    });
    *value != before
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PrinterStatusKind {
    Ok,
    Warn,
    Idle,
}

fn printer_status(
    saved: &str,
    printers: &[String],
    default: Option<&str>,
) -> (PrinterStatusKind, &'static str) {
    let contains = |name: &str| {
        printers
            .iter()
            .any(|item| item.to_lowercase() == name.trim().to_lowercase())
    };
    let saved = saved.trim();
    if !saved.is_empty() {
        if contains(saved) {
            (PrinterStatusKind::Ok, "Онлайн")
        } else {
            (PrinterStatusKind::Warn, "Не найден")
        }
    } else if let Some(name) = default.filter(|name| !name.trim().is_empty()) {
        if contains(name) {
            (PrinterStatusKind::Ok, "Онлайн · по умолчанию")
        } else {
            (PrinterStatusKind::Warn, "Не найден")
        }
    } else {
        (PrinterStatusKind::Idle, "Не выбран")
    }
}

fn settings_status_pill(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    kind: PrinterStatusKind,
    text: &str,
) {
    let ok = palette.success;
    let warn = if palette.dark {
        egui::Color32::from_rgb(0xfc, 0xd3, 0x4d)
    } else {
        egui::Color32::from_rgb(0xb4, 0x53, 0x09)
    };
    let (bg, border, color) = match kind {
        PrinterStatusKind::Ok => (
            egui::Color32::from_rgba_unmultiplied(ok.r(), ok.g(), ok.b(), 31),
            egui::Color32::from_rgba_unmultiplied(ok.r(), ok.g(), ok.b(), 89),
            ok,
        ),
        PrinterStatusKind::Warn => (
            egui::Color32::from_rgba_unmultiplied(warn.r(), warn.g(), warn.b(), 20),
            egui::Color32::from_rgba_unmultiplied(warn.r(), warn.g(), warn.b(), 97),
            warn,
        ),
        PrinterStatusKind::Idle => (palette.field, palette.border, palette.muted),
    };
    egui::Frame::new()
        .fill(bg)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (dot, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.0, color);
                ui.label(egui::RichText::new(text).size(10.5).color(color));
            });
        });
}

fn print_mode_segment(ui: &mut egui::Ui, palette: &theme::Palette, value: &mut String) -> bool {
    let before = value.clone();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for option in ["Без диалога", "Системный диалог"] {
            let active = value == option;
            let text_color = if active {
                palette.accent
            } else {
                palette.muted
            };
            let border = if active {
                egui::Color32::from_rgba_unmultiplied(
                    palette.accent.r(),
                    palette.accent.g(),
                    palette.accent.b(),
                    89,
                )
            } else {
                palette.border
            };
            let button = egui::Button::new(
                egui::RichText::new(option)
                    .size(10.5)
                    .strong()
                    .color(text_color),
            )
            .fill(if active {
                palette.card
            } else {
                palette.card_alt
            })
            .stroke(egui::Stroke::new(1.0_f32, border))
            .corner_radius(egui::CornerRadius::same(4))
            .min_size(egui::vec2(0.0, 24.0));
            if ui.add(button).clicked() {
                *value = option.to_string();
            }
        }
    });
    *value != before
}

fn print_copies_input(ui: &mut egui::Ui, palette: &theme::Palette, value: &mut u32) -> bool {
    let before = *value;
    ui.push_id("print_copies", |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_sized(
                egui::vec2(64.0, 28.0),
                egui::DragValue::new(value).range(1..=999).speed(1.0),
            );
            ui.label(egui::RichText::new("шт.").size(10.0).color(palette.muted));
        });
    });
    *value != before
}

fn print_orientation_combo(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    value: &mut String,
) -> bool {
    let before = value.clone();
    let _ = palette;
    ui.push_id("print_orientation", |ui| {
        egui::ComboBox::from_id_salt("print_orientation_combo")
            .selected_text(value.clone())
            .width(320.0)
            .show_ui(ui, |ui| {
                for option in ["Авто по этикетке", "Книжная", "Альбомная"]
                {
                    ui.selectable_value(value, option.to_string(), option);
                }
            });
    });
    *value != before
}

fn print_after_combo(ui: &mut egui::Ui, palette: &theme::Palette, value: &mut String) -> bool {
    let before = value.clone();
    let _ = palette;
    ui.push_id("print_after", |ui| {
        egui::ComboBox::from_id_salt("print_after_combo")
            .selected_text(value.clone())
            .width(320.0)
            .show_ui(ui, |ui| {
                for option in [
                    "Ничего не делать",
                    "Открыть папку с PDF",
                    "Открыть очередь печати Windows",
                ] {
                    ui.selectable_value(value, option.to_string(), option);
                }
            });
    });
    *value != before
}

fn print_offset_input(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    axis: &str,
    id: &str,
    value: &mut f32,
) -> bool {
    let before = *value;
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(egui::RichText::new(axis).size(10.0).color(palette.muted));
            ui.add_sized(
                egui::vec2(64.0, 28.0),
                egui::DragValue::new(value)
                    .range(-10.0..=10.0)
                    .speed(0.5)
                    .max_decimals(1),
            );
            ui.label(egui::RichText::new("мм").size(10.0).color(palette.muted));
        });
    });
    (*value - before).abs() > f32::EPSILON
}

fn print_checkbox(ui: &mut egui::Ui, palette: &theme::Palette, value: &mut bool) -> bool {
    let before = *value;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(82.0, 20.0), egui::Sense::hover());
    let box_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left(), rect.center().y - 8.0),
        egui::vec2(16.0, 16.0),
    );
    let response = ui
        .interact(rect, ui.id().with("print_checkbox"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let bg = if *value {
        palette.accent
    } else if hovered {
        palette.card_alt
    } else {
        palette.field
    };
    let border = if *value || hovered {
        palette.accent
    } else {
        palette.border
    };
    ui.painter()
        .rect_filled(box_rect, egui::CornerRadius::same(3), bg);
    ui.painter().rect_stroke(
        box_rect,
        egui::CornerRadius::same(3),
        egui::Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    if *value && let Some(icon) = theme::icon("check", egui::Color32::WHITE, 10.0) {
        ui.put(box_rect, icon);
    }
    let label_pos = egui::pos2(box_rect.right() + 8.0, rect.center().y);
    ui.painter().text(
        label_pos,
        egui::Align2::LEFT_CENTER,
        "Включено",
        egui::FontId::proportional(11.0),
        palette.text,
    );
    if response.clicked() {
        *value = !*value;
    }
    *value != before
}

fn settings_number_f32(ui: &mut egui::Ui, value: &mut f32, min: f32, max: f32, unit: &str) -> bool {
    let before = *value;
    ui.add(
        egui::DragValue::new(value)
            .range(min..=max)
            .speed(0.5)
            .max_decimals(1),
    );
    ui.label(
        egui::RichText::new(unit)
            .size(10.0)
            .color(ui.visuals().text_color()),
    );
    (*value - before).abs() > f32::EPSILON
}

fn settings_number_u32(ui: &mut egui::Ui, value: &mut u32, min: u32, max: u32, unit: &str) -> bool {
    let before = *value;
    ui.add(egui::DragValue::new(value).range(min..=max).speed(1.0));
    ui.label(
        egui::RichText::new(unit)
            .size(10.0)
            .color(ui.visuals().text_color()),
    );
    *value != before
}

fn settings_path_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    id: &str,
    value: &mut String,
) -> bool {
    let before = value.clone();
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add(
                egui::TextEdit::singleline(value)
                    .desired_width(170.0)
                    .font(egui::TextStyle::Small),
            );
            if style_button(ui, palette, "…", ButtonKind::Secondary)
                && let Some(dir) = rfd::FileDialog::new().pick_folder()
            {
                *value = dir.display().to_string();
            }
        });
    });
    *value != before
}

/// Подготовка состояния перед карточкой параметров: на квадратной этикетке
/// расположение всегда по центру.
fn square_prepare(app: &mut DctoolsApp) {
    if is_square_size(&app.labels.size) {
        app.labels.code_pos = CodePos::Center;
    }
}

/// Маленькая квадратная кнопка с иконкой (25×25) для карточек.
fn zoom_button(ui: &mut egui::Ui, palette: &theme::Palette, symbol: &str, size: f32) -> bool {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let hovered = ui.rect_contains_pointer(rect);
    let fill = if hovered {
        palette.accent_soft
    } else {
        palette.card_alt
    };
    let stroke = if hovered {
        palette.accent
    } else {
        palette.border
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(4), fill);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.0_f32, stroke),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        symbol,
        egui::FontId::proportional(12.0),
        if hovered {
            palette.accent
        } else {
            palette.muted
        },
    );
    ui.interact(
        rect,
        ui.id().with(("zoom_btn", symbol)),
        egui::Sense::click(),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .on_hover_text(if symbol == "+" {
        "Увеличить масштаб"
    } else {
        "Уменьшить масштаб"
    })
    .clicked()
}

fn interface_scale_control(ui: &mut egui::Ui, palette: &theme::Palette, value: &mut u16) -> bool {
    let before = *value;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if zoom_button(ui, palette, "−", 26.0) && *value > metrics::INTERFACE_SCALE_MIN {
            *value = metrics::normalize_scale(*value - metrics::INTERFACE_SCALE_STEP);
        }
        ui.allocate_ui_with_layout(
            egui::vec2(48.0, 26.0),
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
            |ui| {
                ui.label(
                    egui::RichText::new(format!("{}%", metrics::normalize_scale(*value)))
                        .size(11.0)
                        .strong()
                        .color(palette.text),
                );
            },
        );
        if zoom_button(ui, palette, "+", 26.0) && *value < metrics::INTERFACE_SCALE_MAX {
            *value = metrics::normalize_scale(*value + metrics::INTERFACE_SCALE_STEP);
        }
        if *value != metrics::INTERFACE_SCALE_DEFAULT
            && style_button(ui, palette, "100%", ButtonKind::Ghost)
        {
            *value = metrics::INTERFACE_SCALE_DEFAULT;
        }
    });
    *value != before
}

fn print_footer_reset_button(ui: &mut egui::Ui, palette: &theme::Palette, label: &str) -> bool {
    let accent_border = egui::Color32::from_rgba_unmultiplied(
        palette.accent.r(),
        palette.accent.g(),
        palette.accent.b(),
        89,
    );
    let response = ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.weak_bg_fill = palette.card;
        visuals.widgets.inactive.bg_fill = palette.card;
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, palette.border);
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, palette.muted);
        visuals.widgets.hovered.weak_bg_fill = palette.accent_soft;
        visuals.widgets.hovered.bg_fill = palette.accent_soft;
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, accent_border);
        visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, palette.accent);
        visuals.widgets.active.weak_bg_fill = palette.accent_soft;
        visuals.widgets.active.bg_fill = palette.accent_soft;
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, palette.accent);
        visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, palette.accent);
        ui.add(
            egui::Button::new(egui::RichText::new(label).size(11.0))
                .corner_radius(egui::CornerRadius::same(5))
                .min_size(egui::vec2(0.0, 28.0)),
        )
    });
    response.inner.clicked()
}

fn print_refresh_button(ui: &mut egui::Ui, palette: &theme::Palette) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let fill = if hovered {
        palette.accent_soft
    } else {
        palette.card
    };
    let stroke = if hovered {
        palette.accent
    } else {
        palette.border
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(5), fill);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(5),
        egui::Stroke::new(1.0_f32, stroke),
        egui::StrokeKind::Inside,
    );
    let color = if hovered {
        palette.accent
    } else {
        palette.muted
    };
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.centered_and_justified(|ui| {
            if let Some(image) = theme::icon("refresh-cw", color, 13.0) {
                ui.add(image);
            }
        });
    });
    ui.interact(rect, ui.id().with("print_refresh"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Обновить список принтеров")
}

fn compact_icon_button_response(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    icon: &str,
    tooltip: &str,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(25.0, 25.0), egui::Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(5), palette.card_alt);
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(5),
        egui::Stroke::new(
            1.0_f32,
            if hovered {
                palette.accent
            } else {
                palette.border
            },
        ),
        egui::StrokeKind::Inside,
    );
    let color = if icon == "trash" && hovered {
        palette.danger
    } else if hovered {
        palette.text
    } else {
        palette.muted
    };
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.centered_and_justified(|ui| {
            if let Some(image) = theme::icon(icon, color, 13.0) {
                ui.add(image);
            }
        });
    });
    ui.interact(
        rect,
        ui.id().with(("compact_icon", tooltip)),
        egui::Sense::click(),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .on_hover_text(tooltip)
}

fn compact_icon_button(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    icon: &str,
    tooltip: &str,
) -> bool {
    compact_icon_button_response(ui, palette, icon, tooltip).clicked()
}

fn recent_popup_contents(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    recent_files: &[String],
    picked: &mut Option<String>,
    clear_requested: &mut bool,
) {
    let existing: Vec<&String> = recent_files
        .iter()
        .filter(|path| std::path::Path::new(path).exists())
        .collect();
    ui.label(hint_text("Недавние файлы", palette));
    ui.add_space(2.0);
    if existing.is_empty() {
        ui.label(note_text("Список недавних файлов пуст", palette));
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("recent_files_popup_scroll")
        .max_height(260.0)
        .show(ui, |ui| {
            for path in existing {
                let parsed = std::path::Path::new(path);
                let name = parsed
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.clone());
                let meta = recent_file_meta(parsed);
                if recent_file_row(ui, palette, &name, &meta, path) {
                    *picked = Some(path.clone());
                }
            }
        });
    ui.add_space(4.0);
    let clear = ui.add_sized(
        [ui.available_width(), 24.0],
        egui::Button::new(
            egui::RichText::new("Очистить список недавних…")
                .size(10.0)
                .color(palette.danger),
        )
        .fill(palette.card_alt)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(egui::CornerRadius::same(4)),
    );
    if clear.clicked() {
        *clear_requested = true;
    }
}

fn recent_file_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    name: &str,
    meta: &str,
    full_path: &str,
) -> bool {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 34.0), egui::Sense::hover());
    let hovered = ui.rect_contains_pointer(rect);
    if hovered {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(4), palette.card_alt);
    }
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(6.0, 3.0)))
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            ui.set_width((width - 12.0).max(10.0));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(name)
                        .size(10.5)
                        .monospace()
                        .color(palette.text),
                )
                .truncate(),
            );
            ui.add(
                egui::Label::new(egui::RichText::new(meta).size(9.0).color(palette.muted))
                    .truncate(),
            );
        },
    );
    ui.interact(
        rect,
        ui.id().with(("recent_file", full_path)),
        egui::Sense::click(),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .on_hover_text(full_path)
    .clicked()
}

fn recent_file_meta(path: &std::path::Path) -> String {
    let mut parts = Vec::new();
    if let Some(parent) = path.parent() {
        let text = parent.display().to_string();
        if !text.is_empty() {
            parts.push(text);
        }
    }
    if let Ok(metadata) = std::fs::metadata(path) {
        if let Ok(modified) = metadata.modified() {
            let date: chrono::DateTime<chrono::Local> = modified.into();
            parts.push(date.format("%d.%m.%Y").to_string());
        }
        parts.push(format_bytes(metadata.len()));
    }
    parts.join(" · ")
}

/// Компактная кнопка действия на всю ширину колонки (25 px, основная — 30 px).
fn compact_action_button(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    label: &str,
    width: f32,
    primary: bool,
    icon: Option<&str>,
) -> egui::Response {
    let height = if primary { 30.0 } else { 25.0 };
    crate::progress::centered_button(
        ui,
        palette,
        label,
        crate::progress::CenteredButtonDims {
            width,
            height,
            primary,
        },
        icon,
        true,
    )
}

/// Утилитарная кнопка (23 px, прозрачный фон, тонкая рамка) в карточке действий.
fn utility_action_button(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    label: &str,
    width: f32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 23.0), egui::Sense::click());
    let hovered = response.hovered();
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(5),
        if hovered {
            palette.card_alt
        } else {
            egui::Color32::TRANSPARENT
        },
    );
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(5),
        egui::Stroke::new(
            1.0_f32,
            if hovered {
                palette.accent
            } else {
                palette.border
            },
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(10.0),
        if hovered { palette.text } else { palette.muted },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Строка «подпись — шрифт и жирность» в карточке оформления.
fn compact_style_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    label: &str,
    bold: &mut bool,
    font_pt: &mut f32,
    id: &str,
) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).size(10.0).color(palette.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            icon_toggle(ui, palette, bold, "bold", "Ж", "Жирный шрифт");
            font_size_combo(ui, palette, font_pt, id);
        });
    });
}

/// Размер окна в физических пикселях: `SetWindowRgn` работает в пикселях,
/// а `inner_rect` egui — в логических points (с учётом зума и DPI). Раньше
/// регион строился по points и обрезал окно справа и снизу.
#[cfg(windows)]
fn window_pixel_size(hwnd: *mut std::ffi::c_void) -> (i32, i32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let ok = unsafe { GetClientRect(hwnd as _, &mut rect) };
    if ok == 0 {
        return (0, 0);
    }
    (
        (rect.right - rect.left).max(0),
        (rect.bottom - rect.top).max(0),
    )
}

#[cfg(not(windows))]
fn window_pixel_size(_hwnd: *mut std::ffi::c_void) -> (i32, i32) {
    (0, 0)
}

/// Округлого окна: рендерим закруглённую маску через Win32 API.
#[cfg(windows)]
fn apply_rounded_window(hwnd: *mut std::ffi::c_void, radius: i32) {
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};

    let (w, h) = window_pixel_size(hwnd);
    if w <= 0 || h <= 0 {
        return;
    }
    unsafe {
        // CreateRoundRectRgn не включает правую и нижнюю границы — +1 px,
        // чтобы область покрывала окно целиком.
        let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, radius * 2, radius * 2);
        if region != 0 {
            let _ = SetWindowRgn(hwnd as _, region, 1);
        }
    }
}

#[cfg(not(windows))]
fn apply_rounded_window(_hwnd: *mut std::ffi::c_void, _radius: i32) {}

/// Получаем нативный HWND окна.
#[cfg(windows)]
fn window_hwnd(cc: &eframe::CreationContext<'_>) -> Option<*mut std::ffi::c_void> {
    use raw_window_handle::HasWindowHandle;
    let handle = cc.window_handle().ok()?;
    let raw = handle.as_raw();
    match raw {
        raw_window_handle::RawWindowHandle::Win32(h) => Some(h.hwnd.get() as *mut std::ffi::c_void),
        _ => None,
    }
}

#[cfg(not(windows))]
fn window_hwnd(_cc: &eframe::CreationContext<'_>) -> Option<*mut std::ffi::c_void> {
    None
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printer_status_reports_online_missing_idle_and_default() {
        let printers = vec![
            "Zebra ZD230".to_string(),
            "Microsoft Print to PDF".to_string(),
        ];
        assert!(matches!(
            printer_status("Zebra ZD230", &printers, None),
            (PrinterStatusKind::Ok, "Онлайн")
        ));
        assert!(matches!(
            printer_status("zebra zd230", &printers, None),
            (PrinterStatusKind::Ok, "Онлайн")
        ));
        assert!(matches!(
            printer_status("Нет такого", &printers, None),
            (PrinterStatusKind::Warn, "Не найден")
        ));
        assert!(matches!(
            printer_status("", &printers, Some("Microsoft Print to PDF")),
            (PrinterStatusKind::Ok, "Онлайн · по умолчанию")
        ));
        assert!(matches!(
            printer_status("", &printers, Some("Пропал")),
            (PrinterStatusKind::Warn, "Не найден")
        ));
        assert!(matches!(
            printer_status("", &printers, None),
            (PrinterStatusKind::Idle, "Не выбран")
        ));
    }

    #[test]
    fn interface_scale_percent_uses_ten_percent_steps_and_110_is_legacy() {
        assert_eq!(metrics::normalize_scale(70), 70);
        assert_eq!(metrics::normalize_scale(75), 80);
        assert_eq!(metrics::normalize_scale(100), 100);
        assert_eq!(metrics::normalize_scale(130), 130);
        assert_eq!(metrics::normalize_scale(10), 70);
        assert_eq!(metrics::normalize_scale(999), 130);
        assert!((metrics::scale_factor(110) - 1.4).abs() < 1e-5);
        assert!((metrics::scale_factor(100) - 1.4 / 1.1).abs() < 1e-5);
        assert!((metrics::scale_factor(70) - 1.4 / 1.1 * 0.7).abs() < 1e-5);
        assert!((metrics::scale_factor(130) - 1.4 / 1.1 * 1.3).abs() < 1e-5);
    }

    #[test]
    fn code_pos_scanner_and_flow_keys_round_trip() {
        for pos in [
            CodePos::Center,
            CodePos::Left,
            CodePos::Right,
            CodePos::Top,
            CodePos::Bottom,
        ] {
            assert_eq!(code_pos_from_key(code_pos_key(pos)), Some(pos));
        }
        for parity in [
            dctools_scan::Parity::None,
            dctools_scan::Parity::Even,
            dctools_scan::Parity::Odd,
        ] {
            assert_eq!(parity_from_key(parity.label()), Some(parity));
        }
        for flow in [
            dctools_scan::FlowControl::None,
            dctools_scan::FlowControl::RtsCts,
            dctools_scan::FlowControl::XonXoff,
        ] {
            assert_eq!(flow_from_key(flow.label()), Some(flow));
        }
    }

    #[test]
    fn preview_viewport_is_centered_in_stage() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 400.0));
        let mut stage = egui::Rect::NOTHING;
        let mut content = egui::Rect::NOTHING;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width(228.0);
                            stage = ui.max_rect();
                            let _ = preview_viewport(ui, |ui| {
                                content = ui.max_rect();
                            });
                        });
                });
            },
        );
        assert!(
            (stage.center().x - content.center().x).abs() < 0.6,
            "вьюпорт должен быть по центру сцены: сцена {:?}, вьюпорт {:?}",
            stage,
            content
        );
        assert!((content.width() - metrics::PREVIEW_VIEWPORT_WIDTH).abs() < 0.6);
        assert!((content.height() - metrics::PREVIEW_VIEWPORT_HEIGHT).abs() < 0.6);
    }

    #[test]
    fn left_column_scrolls_while_fixed_right_column_stays() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 400.0));
        let mut left_marker = egui::Rect::NOTHING;
        let mut right_marker = egui::Rect::NOTHING;

        let draw =
            |input: egui::RawInput, left_marker: &mut egui::Rect, right_marker: &mut egui::Rect| {
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let h = ui.available_height();
                        ui.horizontal_top(|ui| {
                            scroll_column(ui, "test_left_scroll", 200.0, h, |ui| {
                                let (_, rect) = ui.allocate_space(egui::vec2(200.0, 900.0));
                                *left_marker = rect;
                            });
                            fixed_column(ui, 200.0, h, |ui| {
                                let (_, rect) = ui.allocate_space(egui::vec2(200.0, 900.0));
                                *right_marker = rect;
                            });
                        });
                    });
                });
            };

        draw(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            &mut left_marker,
            &mut right_marker,
        );
        let left_top_before = left_marker.top();
        let right_top_before = right_marker.top();

        // Сначала колесо над правой колонкой: она закреплена и не должна
        // прокручиваться сама и двигать левую.
        let right_pointer = egui::pos2(300.0, 200.0);
        draw(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerMoved(right_pointer)],
                ..Default::default()
            },
            &mut left_marker,
            &mut right_marker,
        );
        for _ in 0..4 {
            draw(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(right_pointer),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0.0, -120.0),
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                &mut left_marker,
                &mut right_marker,
            );
        }
        assert!(
            (left_marker.top() - left_top_before).abs() < 0.1,
            "колесо над правой колонкой не должно двигать левую: было {:?}, стало {:?}",
            left_top_before,
            left_marker.top()
        );
        assert!(
            (right_marker.top() - right_top_before).abs() < 0.1,
            "правая колонка закреплена и не прокручивается: было {:?}, стало {:?}",
            right_top_before,
            right_marker.top()
        );

        // Теперь колесо над левой: она прокручивается, правая стоит на месте.
        let pointer = egui::pos2(100.0, 200.0);
        draw(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerMoved(pointer)],
                ..Default::default()
            },
            &mut left_marker,
            &mut right_marker,
        );
        for _ in 0..4 {
            draw(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(pointer),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0.0, -120.0),
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                &mut left_marker,
                &mut right_marker,
            );
        }
        assert!(
            left_marker.top() < left_top_before - 1.0,
            "левая колонка должна прокрутиться: было {:?}, стало {:?}",
            left_top_before,
            left_marker.top()
        );
        assert!(
            (right_marker.top() - right_top_before).abs() < 0.1,
            "правая колонка должна остаться на месте: было {:?}, стало {:?}",
            right_top_before,
            right_marker.top()
        );
    }

    #[test]
    fn preview_metrics_match_print_screen_spec() {
        assert_eq!(metrics::RIGHT_PANEL_WIDTH, 260.0);
        assert_eq!(metrics::PREVIEW_VIEWPORT_HEIGHT, 168.0);
        assert_eq!(metrics::STATUS_BAR_HEIGHT, 22.0);
        assert_eq!(
            preview_fit_width(30.0, 20.0),
            metrics::PREVIEW_VIEWPORT_WIDTH
        );
        assert!(preview_fit_width(15.0, 25.0) <= metrics::PREVIEW_VIEWPORT_HEIGHT * 15.0 / 25.0);
    }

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
                    .exact_width((ctx.screen_rect().width() * 0.16).clamp(170.0, 230.0))
                    .show(ctx, |ui| {
                        ui.add_space(2.0);
                        let (hit, rect) =
                            nav_item(ui, &palette, "arrow-left-right", "Конвертер", false, true);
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
    fn long_nav_label_does_not_widen_sidebar() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, theme::Skin::Sapphire);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 560.0));
        let palette = theme::Skin::Sapphire.palette();
        let mut sidebar_right = 0.0;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                let panel = egui::SidePanel::left("nav")
                    .resizable(false)
                    .exact_width(204.0)
                    .frame(
                        egui::Frame::new()
                            .fill(palette.panel)
                            .inner_margin(egui::Margin::symmetric(8, 10)),
                    )
                    .show(ctx, |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        let _ = nav_item(
                            ui,
                            &palette,
                            "moon",
                            "Сменить скин: Сапфир (тёмный)",
                            false,
                            true,
                        );
                    });
                sidebar_right = panel.response.rect.max.x;
            },
        );
        assert!(
            (sidebar_right - 204.0).abs() < 0.6,
            "длинная подпись распирает сайдбар: правый край {sidebar_right}, ожидалось 204"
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
    fn trash_icon_button_returns_click_in_same_sequence() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 768.0));
        let palette = theme::Skin::Sapphire.palette();
        let draw = |input: egui::RawInput| {
            let mut rect = egui::Rect::NOTHING;
            let mut clicked = false;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let pos = ui.available_rect_before_wrap().min;
                    clicked = icon_button_sized(ui, "trash", palette.danger, "Удалить", 22.0, 14.0);
                    rect = egui::Rect::from_min_size(pos, egui::vec2(22.0, 22.0));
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
        assert!(clicked, "клик по корзине должен срабатывать");
    }

    #[test]
    fn load_codes_worker_reports_good_and_bad_files() {
        let dir = std::env::temp_dir().join(format!("dctools-load-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        let csv = dir.join("codes.csv");
        std::fs::write(&csv, "010460123456789021ABC\n010460123456789021XYZ\n").expect("csv");
        let empty = dir.join("empty.txt");
        std::fs::write(&empty, "").expect("пустой");
        let broken = dir.join("broken.pdf");
        std::fs::write(&broken, b"not a pdf").expect("битый pdf");

        let paths = vec![csv, empty, broken];
        let control = OperationControl::new();
        let (sender, receiver) = std::sync::mpsc::channel();
        load_codes_worker(paths, None, control, sender);

        let mut errors = 0usize;
        let mut finished = None;
        for message in receiver.try_iter() {
            match message {
                LoadMessage::Error { .. } => errors += 1,
                LoadMessage::Finished(result) => finished = Some(result),
                LoadMessage::Progress { .. } => {}
            }
        }
        let result = finished.expect("итог");
        assert_eq!(result.processed_files, 3);
        assert_eq!(result.failed_files, 2);
        assert_eq!(errors, 2);
        assert_eq!(result.codes.len(), 2);
        assert!(!result.canceled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn progress_modal_has_fixed_size() {
        assert_eq!(crate::progress::MODAL_SIZE, [552.0, 480.0]);
    }

    #[test]
    fn label_template_round_trip() {
        let template = LabelTemplate {
            size: "30 × 20".to_string(),
            production_date: "01.12.2026".to_string(),
            expiry: "10.12.2026".to_string(),
            batch: "42".to_string(),
            show_code: true,
        };
        let text = serde_json::to_string(&template).expect("json");
        let parsed: LabelTemplate = serde_json::from_str(&text).expect("разбор");
        assert_eq!(parsed.size, template.size);
        assert_eq!(parsed.production_date, template.production_date);
        assert_eq!(parsed.expiry, template.expiry);
        assert_eq!(parsed.batch, template.batch);
        assert!(parsed.show_code);
    }

    #[test]
    fn date_mask_inserts_dots_and_limits_length() {
        assert_eq!(apply_date_mask("", DateFormat::MonthYear), "");
        assert_eq!(apply_date_mask("1", DateFormat::MonthYear), "1");
        assert_eq!(apply_date_mask("10", DateFormat::MonthYear), "10");
        assert_eq!(apply_date_mask("102026", DateFormat::MonthYear), "10.2026");
        assert_eq!(apply_date_mask("1020267", DateFormat::MonthYear), "10.2026");
        assert_eq!(apply_date_mask("1252026", DateFormat::MonthYear), "12.5202");
        assert_eq!(
            apply_date_mask("01212026", DateFormat::DayMonthYear),
            "01.21.2026"
        );
        assert_eq!(
            apply_date_mask("0121202689", DateFormat::DayMonthYear),
            "01.21.2026"
        );
        assert_eq!(apply_date_mask("1026", DateFormat::MonthYearShort), "10.26");
        assert_eq!(
            apply_date_mask("012126", DateFormat::DayMonthYearShort),
            "01.21.26"
        );
        assert_eq!(
            apply_date_mask("0121267", DateFormat::DayMonthYearShort),
            "01.21.26"
        );
    }

    #[test]
    fn segment_dot_appears_right_after_complete_part() {
        assert_eq!(
            append_segment_dot("03", DateFormat::DayMonthYear).as_deref(),
            Some("03.")
        );
        assert_eq!(
            append_segment_dot("03.05", DateFormat::DayMonthYear).as_deref(),
            Some("03.05.")
        );
        assert_eq!(
            append_segment_dot("03.05.2026", DateFormat::DayMonthYear),
            None
        );
        assert_eq!(append_segment_dot("03.0", DateFormat::DayMonthYear), None);
        assert_eq!(
            append_segment_dot("10", DateFormat::MonthYear).as_deref(),
            Some("10.")
        );
        assert_eq!(append_segment_dot("10.2026", DateFormat::MonthYear), None);
        assert_eq!(
            append_segment_dot("01.05", DateFormat::DayMonthYearShort).as_deref(),
            Some("01.05.")
        );
    }

    #[test]
    fn date_is_complete_checks_full_input() {
        assert!(!date_is_complete("", DateFormat::MonthYear));
        assert!(!date_is_complete("01.05", DateFormat::MonthYear));
        assert!(!date_is_complete("01.05.2", DateFormat::MonthYear));
        assert!(date_is_complete("01.05.2026", DateFormat::MonthYear));
        assert!(date_is_complete("01.05.2026", DateFormat::DayMonthYear));
        assert!(!date_is_complete("01.05.20", DateFormat::DayMonthYear));
        assert!(date_is_complete("01.05.20", DateFormat::DayMonthYearShort));
        assert!(date_is_complete("05.26", DateFormat::MonthYearShort));
        assert!(!date_is_complete("05.2", DateFormat::MonthYearShort));
    }

    #[test]
    fn date_field_types_full_date_sequentially() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 200.0));
        let mut text = String::new();
        let mut field_rect = egui::Rect::NOTHING;

        let draw = |input: egui::RawInput, text: &mut String, field_rect: &mut egui::Rect| {
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut alert_active = false;
                    let mut format_changed = false;
                    let palette = theme::Skin::Sapphire.palette();
                    let mut format = DateFormat::DayMonthYear;
                    date_field(
                        ui,
                        text,
                        300.0,
                        &mut format,
                        true,
                        &mut alert_active,
                        &mut format_changed,
                        false,
                        &palette,
                        Some(field_rect),
                        None,
                        "test_date_fmt",
                    );
                });
            });
        };

        draw(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            &mut text,
            &mut field_rect,
        );

        // Кликаем по полю ввода (левая часть ячейки), чтобы оно получило фокус
        let centre = field_rect.left_center() + egui::vec2(24.0, 0.0);
        draw(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(centre),
                    egui::Event::PointerButton {
                        pos: centre,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::default(),
                    },
                    egui::Event::PointerButton {
                        pos: centre,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::default(),
                    },
                ],
                ..Default::default()
            },
            &mut text,
            &mut field_rect,
        );

        // По одному символу, как печатает пользователь: 0 1 0 5 2 0 2 6
        for ch in ['0', '1', '0', '5', '2', '0', '2', '6'] {
            draw(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![egui::Event::Text(ch.to_string())],
                    ..Default::default()
                },
                &mut text,
                &mut field_rect,
            );
            // egui применяет сохранённое состояние курсора со следующего кадра
            draw(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                &mut text,
                &mut field_rect,
            );
        }

        assert_eq!(text, "01.05.2026");
    }

    #[test]
    fn header_alert_badge_is_compact() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(980.0, 700.0));
        let palette = theme::Skin::Sapphire.palette();
        let mut badge_rect = egui::Rect::NOTHING;
        let mut panel_rect = egui::Rect::NOTHING;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                let output = egui::TopBottomPanel::top("header").show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("DC Tools");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label("skin");
                            ui.add_space(10.0);
                            let max_width = (ui.available_width() - 4.0).clamp(140.0, 560.0);
                            ui.scope(|ui| {
                                ui.set_max_width(max_width);
                                badge_rect = date_alert_badge(
                                    ui,
                                    &palette,
                                    "Дата производства: Год 5050 выглядит нереалистичным — проверьте год (например 2026)",
                                    palette.danger,
                                    1.0,
                                )
                                .rect;
                            });
                        });
                    });
                });
                panel_rect = output.response.rect;
            },
        );
        assert!(
            badge_rect.height() < 40.0,
            "плашка слишком высокая: {badge_rect:?}"
        );
        assert!(
            badge_rect.width() <= 560.0,
            "плашка не влезает в шапку: {badge_rect:?}"
        );
        assert!(panel_rect.height() < 40.0, "шапка выросла: {panel_rect:?}");
    }

    #[test]
    fn updates_modal_available_fits_fixed_size_at_125_percent() {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.25);
        let palette = theme::Skin::Sapphire.palette();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(784.0, 544.0));
        let mut open = true;
        let mut rect = egui::Rect::NOTHING;
        for _ in 0..100 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    crate::progress::show_modal(
                        ctx,
                        "modal_updates_probe",
                        "Обновление DC Tools",
                        Some(&mut open),
                        |ui| {
                            let body_size =
                                egui::vec2(ui.available_width(), ui.available_height());
                            ui.allocate_ui_with_layout(
                                body_size,
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.label("Доступна тестовая сборка 2.0.7-binary.test.");
                                    ui.label("Тестовая сборка · не релиз");
                                    ui.add_space(8.0);
                                    let notes_max = (ui.available_height() - 70.0).max(90.0);
                                    draw_update_notes(
                                        ui,
                                        &palette,
                                        "1. Крестик закрытия теперь виден во всех модальных окнах; шапка модалки выделена цветом, заголовок с отступами.\n2. В «Обновлении» список «Что нового» стал крупнее, выше и пронумерован; кнопки перенесены вниз без пустого пространства.\n3. Предупреждение о размере показывается только для полного DataMatrix (AI 92) на этикетке меньше 20×20 мм; алерты скрываются по таймауту и при действиях.\n4. Тестовые сборки обновляются через приложение без установщика и релиза; версия помечается как binary.\n5. После обновления приложение перезапускается автоматически.",
                                        "probe_notes",
                                        notes_max,
                                    );
                                    let gap = (ui.available_height() - 34.0).max(6.0);
                                    ui.add_space(gap);
                                    ui.horizontal(|ui| {
                                        let _ = ui.button("Обновить");
                                        let _ = ui.button("Пропустить эту версию");
                                    });
                                },
                            )
                            .inner
                        },
                    );
                },
            );
            rect = ctx.used_rect();
        }
        let scale = ctx.pixels_per_point();
        let physical = rect.size() * scale;
        let expected = egui::vec2(552.0, 480.0) * scale;
        assert!(
            (physical.x - expected.x).abs() < 0.6 && (physical.y - expected.y).abs() < 0.6,
            "бинарное обновление должно занимать 552×480 points (масштабируется пропорционально), а не {}×{}",
            physical.x,
            physical.y
        );
    }

    #[test]
    fn updates_modal_ready_confirm_fits_fixed_size_at_125_percent() {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.25);
        let palette = theme::Skin::Sapphire.palette();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(784.0, 544.0));
        let mut open = true;
        let mut rect = egui::Rect::NOTHING;
        let path = std::path::PathBuf::from("C:\\Temp\\dctools\\update.bin");
        for _ in 0..100 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    crate::progress::show_modal(
                        ctx,
                        "modal_updates_ready_probe",
                        "Обновление DC Tools",
                        Some(&mut open),
                        |ui| {
                            let body_size = egui::vec2(ui.available_width(), ui.available_height());
                            ui.allocate_ui_with_layout(
                                body_size,
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new("Скачивание обновления завершено.")
                                            .strong()
                                            .size(15.0),
                                    );
                                    ui.label(
                                        egui::RichText::new("Тестовая сборка · не релиз")
                                            .small()
                                            .color(palette.accent),
                                    );
                                    ui.add_space(8.0);
                                    ui.label("Обновить сейчас и перезапустить программу?");
                                    ui.label("Можно отложить — файл останется скачанным.");
                                    ui.label(
                                        egui::RichText::new(path.display().to_string())
                                            .small()
                                            .color(palette.muted),
                                    );
                                    let gap = (ui.available_height() - 64.0).max(6.0);
                                    ui.add_space(gap);
                                    ui.horizontal(|ui| {
                                        let _ = ui.button("Обновить сейчас");
                                        let _ = ui.button("Обновить позже");
                                        let _ = ui.button("Показать в папке");
                                    });
                                },
                            )
                            .inner
                        },
                    );
                },
            );
            rect = ctx.used_rect();
        }
        let scale = ctx.pixels_per_point();
        let physical = rect.size() * scale;
        let expected = egui::vec2(552.0, 480.0) * scale;
        assert!(
            (physical.x - expected.x).abs() < 0.6 && (physical.y - expected.y).abs() < 0.6,
            "подтверждение обновления должно занимать 552×480 points (масштабируется пропорционально), а не {}×{}",
            physical.x,
            physical.y
        );
    }

    #[test]
    fn update_notes_are_split_into_numbered_items() {
        assert_eq!(
            update_note_items("Первое; второе; третье"),
            vec!["Первое", "второе", "третье"]
        );
        assert_eq!(
            update_note_items("1. Первое\n2. Второе\n- Третье"),
            vec!["Первое", "Второе", "Третье"]
        );
        assert_eq!(
            update_note_items(""),
            vec!["Заметок к версии нет.".to_string()]
        );
    }

    #[test]
    fn code_journal_marks_fnc1_gs_and_counts_duplicates() {
        let gtin = "08803348035718";
        let first = format!("01{gtin}21ABC123{GS}91KEY{GS}92SIG");
        let second = format!("01{gtin}21XYZ{GS}91KEY2{GS}92SIG2");
        let codes = vec![first.clone(), second, first];
        let journal = build_code_journal(&codes, 2);
        assert_eq!(journal.files, 2);
        assert_eq!(journal.codes, 3);
        assert_eq!(journal.unique, 2);
        assert_eq!(journal.duplicates, 1);
        assert_eq!(
            journal.entries[0].shown,
            format!("[FNC1]01{gtin}21ABC123[GS]91KEY[GS]92SIG")
        );
        assert_eq!(journal.entries[2].duplicate_of, Some(1));
        assert!(
            journal.entries[0]
                .description
                .contains("GTIN 08803348035718")
        );
        assert_eq!(
            code_journal_summary_line(&journal),
            "Загружено файлов: 2 · кодов: 3 · уникальных: 2 · повторяющихся: 1"
        );
        let text = build_code_journal_text(&journal, "in");
        assert!(text.contains("Журнал с КМ"));
        assert!(text.contains("[FNC1]"));
        assert!(text.contains("[GS]"));
        assert!(text.contains("[повтор №1]"));
    }

    #[test]
    fn small_preview_lines_fit_four_lines() {
        let data = PreviewData {
            size: "15 × 15".to_string(),
            heading: String::new(),
            price: String::new(),
            date: "05.2026".to_string(),
            expiry: "05.2027".to_string(),
            batch: "B1".to_string(),
            code: Some(format!("010462075372024421ABC123{GS}91999{GS}92SIG123456")),
            show_code: true,
            code_pos: CodePos::Center,
            font_heading: 6.0,
            font_price: 6.0,
            font_date: 0.0,
            font_expiry: 0.0,
            font_batch: 0.0,
            font_code: 0.0,
            bold_date: false,
            bold_expiry: false,
            bold_batch: false,
            bold_code: false,
        };
        let lines = preview_small_lines(&data);
        assert_eq!(lines.len(), 4);
        assert!(lines.iter().any(|l| l == "GTIN 04620753720244"));
        assert!(lines.iter().any(|l| l.starts_with("AI 92 ")));
        assert!(lines.iter().any(|l| l == "LOT B1"));
        assert!(lines.iter().any(|l| l == "ITEM 1"));
    }

    #[test]
    fn small_preview_shows_placeholder_lines_without_source() {
        let data = PreviewData {
            size: "15 × 15".to_string(),
            heading: String::new(),
            price: String::new(),
            date: String::new(),
            expiry: String::new(),
            batch: String::new(),
            code: None,
            show_code: true,
            code_pos: CodePos::Center,
            font_heading: 6.0,
            font_price: 6.0,
            font_date: 0.0,
            font_expiry: 0.0,
            font_batch: 0.0,
            font_code: 0.0,
            bold_date: false,
            bold_expiry: false,
            bold_batch: false,
            bold_code: false,
        };
        let lines = preview_small_lines(&data);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0], "GTIN 04620753720244");
        assert_eq!(lines[1], "AI 92 / SN");
        assert_eq!(lines[2], "SERIAL 1");
        assert_eq!(lines[3], "ITEM 1");
    }

    #[test]
    fn preview_pdf_renders_real_page_at_label_aspect() {
        let Some(library) = pdfium_library() else {
            eprintln!("pdfium.dll не найден — тест пропущен");
            return;
        };
        let Some(zint_path) = zint_exe() else {
            eprintln!("zint.exe не найден — тест пропущен");
            return;
        };
        let zint = Zint::new(zint_path);
        let dir = std::env::temp_dir().join(format!("dctools-preview-pdf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        let pdf = dir.join("label.pdf");
        let options = SheetOptions {
            label_w_mm: 30.0,
            label_h_mm: 20.0,
            show_code: false,
            ..Default::default()
        };
        generate_sheet_pdf(
            &zint,
            &[LabelItem {
                code: "010880334803571821ABC123/91KEY/92SIG".to_string(),
                ..Default::default()
            }],
            &pdf,
            &options,
        )
        .expect("PDF");
        let pdfium = bind_pdfium(&library).expect("pdfium");
        let page = render_pdf_page(pdfium, &pdf, 0, 300).expect("рендер страницы");
        assert!(page.width > 0 && page.height > 0);
        let ratio = page.width as f32 / page.height as f32;
        assert!(
            (ratio - 1.5).abs() < 0.05,
            "предпросмотр должен повторять пропорции этикетки 30×20: {ratio}"
        );
        assert_eq!(
            page.rgba.len(),
            (page.width * page.height * 4) as usize,
            "RGBA-буфер должен соответствовать размеру страницы"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn small_preview_dm_is_62_to_64_pixels() {
        let inner = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(130.0, 130.0));
        let (_, size) = label_preview_dm_rect(inner, CodePos::Center);
        assert!((62.0..=64.0).contains(&size), "размер DM: {size}");
    }

    #[test]
    fn label_placeholder_uses_same_dm_rect_as_real_code() {
        let inner = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(300.0, 180.0));
        let (center, center_size) = label_preview_dm_rect(inner, CodePos::Center);
        assert!((center.width() - center_size).abs() < 0.01);
        assert!((center.height() - center_size).abs() < 0.01);
        assert!((center.width() - center.height()).abs() < 0.01);
        assert!((center.center().x - inner.center().x).abs() < 0.01);
        assert!((center.top() - inner.top()).abs() < 0.01);

        let (left, left_size) = label_preview_dm_rect(inner, CodePos::Left);
        let (right, right_size) = label_preview_dm_rect(inner, CodePos::Right);
        assert!((left_size - right_size).abs() < 0.01);
        assert!((left.left() - inner.left()).abs() < 0.01);
        assert!((right.right() - inner.right()).abs() < 0.01);
        assert!((left.center().y - inner.center().y).abs() < 0.01);
        assert!((right.center().y - inner.center().y).abs() < 0.01);
        assert!(left_size <= inner.width() && left_size <= inner.height());
    }

    #[test]
    fn code_top_bottom_preview_sticks_to_vertical_edges() {
        let inner = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(300.0, 180.0));
        let (top, top_size) = label_preview_dm_rect(inner, CodePos::Top);
        let (bottom, bottom_size) = label_preview_dm_rect(inner, CodePos::Bottom);
        assert!((top_size - bottom_size).abs() < 0.01);
        assert!((top.center().x - inner.center().x).abs() < 0.01);
        assert!((bottom.center().x - inner.center().x).abs() < 0.01);
        assert!((top.top() - inner.top()).abs() < 0.01);
        assert!((bottom.bottom() - inner.bottom()).abs() < 0.01);
    }

    #[test]
    fn quick_page_lines_follow_generated_pdf_format() {
        let data = PreviewData {
            size: "210 × 297".to_string(),
            heading: "Крем для рук".to_string(),
            price: String::new(),
            date: "05.2026".to_string(),
            expiry: "05.2027".to_string(),
            batch: "B1".to_string(),
            code: Some(format!("010462075372024421ABC{GS}91999")),
            show_code: true,
            code_pos: CodePos::Center,
            font_heading: 0.0,
            font_price: 0.0,
            font_date: 0.0,
            font_expiry: 0.0,
            font_batch: 0.0,
            font_code: 0.0,
            bold_date: false,
            bold_expiry: false,
            bold_batch: false,
            bold_code: false,
        };
        let lines = quick_page_lines(&data);
        assert_eq!(lines[0], "Крем для рук");
        assert_eq!(lines[1], "Дата изг.: 05.2026");
        assert_eq!(lines[2], "Годен до: 05.2027");
        assert_eq!(lines[3], "Партия: B1");
        assert!(!lines[4].contains('\u{1d}'));
        assert!(lines[4].starts_with("010462075372024421ABC"));

        let mut hidden = data;
        hidden.show_code = false;
        let lines = quick_page_lines(&hidden);
        assert_eq!(lines.len(), 4);
    }

    #[test]
    fn full_code_size_warning_depends_on_label_size() {
        assert!(full_code_size_warning("15 × 15", &[]));
        assert!(full_code_size_warning("15 × 20", &[]));
        assert!(!full_code_size_warning("20 × 20", &[]));
        assert!(!full_code_size_warning("25 × 25", &[]));
        assert!(!full_code_size_warning("30 × 20", &[]));
    }

    #[test]
    fn square_size_is_detected_for_code_position_control() {
        assert!(is_square_size("15 × 15"));
        assert!(is_square_size("25 × 25"));
        assert!(!is_square_size("15 × 20"));
        assert!(!is_square_size("20 × 15"));
        assert!(!is_square_size("30 × 20"));
    }

    #[test]
    fn merged_pdf_filename_uses_program_count_and_local_timestamp() {
        let timestamp = chrono::NaiveDate::from_ymd_opt(2026, 12, 18)
            .and_then(|date| date.and_hms_opt(10, 37, 30))
            .expect("дата");
        assert_eq!(
            merged_pdf_filename(6, timestamp),
            "dc_tools_6-merged_103730-18122026.pdf"
        );
    }

    #[test]
    fn stage_error_explains_stage_cause_fix_and_support() {
        let text = stage_error(
            "Кодирование DataMatrix",
            "пустое значение для AI [21]",
            "проверьте исходный PDF",
        );
        assert!(text.contains("Этап «Кодирование DataMatrix»"));
        assert!(text.contains("пустое значение для AI [21]"));
        assert!(text.contains("Как исправить: проверьте исходный PDF"));
        assert!(text.contains("Сообщить об ошибке"));
        assert!(text.contains("MAX"));
    }

    #[test]
    fn merge_worker_decodes_and_rebuilds_pdfs_at_uniform_size() {
        let Some(library) = pdfium_library() else {
            eprintln!("pdfium.dll не найден — тест пропущен");
            return;
        };
        let Some(zint_path) = zint_exe() else {
            eprintln!("zint.exe не найден — тест пропущен");
            return;
        };
        let zint = Zint::new(zint_path);
        let dir = std::env::temp_dir().join(format!("dctools-merge-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        let code_a = format!("010880334803571821ABC123{}91KEY{}92SIG", '\u{1d}', '\u{1d}');
        let code_b = format!("010880334803571821XYZ789{}91KEY{}92SIG", '\u{1d}', '\u{1d}');
        let code_c = format!("010880334803571821QWE456{}91KEY{}92SIG", '\u{1d}', '\u{1d}');
        let input_a = dir.join("a15.pdf");
        let input_b = dir.join("b25.pdf");
        let options15 = SheetOptions {
            label_w_mm: 15.0,
            label_h_mm: 15.0,
            show_code: false,
            ..Default::default()
        };
        let options25 = SheetOptions {
            label_w_mm: 25.0,
            label_h_mm: 25.0,
            show_code: false,
            ..Default::default()
        };
        generate_sheet_pdf(
            &zint,
            &[
                LabelItem {
                    code: code_a.clone(),
                    ..Default::default()
                },
                LabelItem {
                    code: code_b.clone(),
                    ..Default::default()
                },
            ],
            &input_a,
            &options15,
        )
        .expect("входной PDF 15×15");
        generate_sheet_pdf(
            &zint,
            &[LabelItem {
                code: code_c.clone(),
                ..Default::default()
            }],
            &input_b,
            &options25,
        )
        .expect("входной PDF 25×25");

        let target = dir.join("merged.pdf");
        let (sender, receiver) = channel();
        merge_worker(
            library.clone(),
            vec![input_a, input_b],
            target.clone(),
            LabelSize {
                width_mm: 25.0,
                height_mm: 25.0,
            },
            OperationControl::new(),
            sender,
        );
        let mut result_path = None;
        let mut pages = 0usize;
        let mut errors = 0usize;
        while let Ok(message) = receiver.try_recv() {
            match message {
                MergeMessage::Finished(outcome) => {
                    result_path = outcome.path;
                    pages = outcome.pages;
                }
                MergeMessage::Error { .. } => errors += 1,
                MergeMessage::Progress { .. } => {}
            }
        }
        assert_eq!(errors, 0);
        assert_eq!(pages, 3);
        let output = result_path.expect("итоговый PDF");
        assert_eq!(output, target);
        let pdfium = bind_pdfium(&library).expect("pdfium");
        let sizes: Vec<(f32, f32)> = {
            let document = pdfium.load_pdf_from_file(&output, None).expect("PDF");
            document
                .pages()
                .iter()
                .map(|page| {
                    (
                        page.width().value * 25.4 / 72.0,
                        page.height().value * 25.4 / 72.0,
                    )
                })
                .collect()
        };
        assert_eq!(sizes.len(), 3);
        for (width, height) in sizes {
            assert!(
                (width - 25.0).abs() < 0.1 && (height - 25.0).abs() < 0.1,
                "страница должна быть 25×25 мм, а не {width}×{height}"
            );
        }
        let decoded: Vec<String> = decode_pdf_codes(pdfium, &output, 300)
            .expect("распознавание результата")
            .into_iter()
            .flat_map(|page| page.codes)
            .collect();
        for expected in [&code_a, &code_b, &code_c] {
            assert!(
                decoded.iter().any(|found| found == expected),
                "код не найден после пересборки: {expected:?}; найдено {decoded:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scanner_ascii_and_hex_mark_gs_and_fnc1() {
        let raw = b"01A\x1d91B\xe892C";
        assert_eq!(scan_ascii_display(raw), "01A[GS]91B[FNC1]92C");
        assert_eq!(scan_hex_display(raw), "30 31 41 1D 39 31 42 E8 39 32 43");
        let code = scan_code_from_raw(raw);
        assert_eq!(code, "01A\u{1d}91B\u{1d}92C");
    }

    #[test]
    fn scanner_log_csv_has_time_ascii_hex_columns() {
        let entries = vec![
            ScanLogEntry {
                time: "12:00:00".to_string(),
                kind: ScanLogKind::Info("Подключение установлено".to_string()),
            },
            ScanLogEntry {
                time: "12:00:01".to_string(),
                kind: ScanLogKind::Data(b"01A\x1d91B".to_vec()),
            },
        ];
        let csv = scan_log_csv(&entries);
        let lines: Vec<&str> = csv.trim_end().split("\r\n").collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "Время;ASCII;HEX");
        assert_eq!(lines[1], "12:00:00;Подключение установлено;");
        assert_eq!(lines[2], "12:00:01;01A[GS]91B;30 31 41 1D 39 31 42");
    }

    #[test]
    fn scanner_log_job_highlights_control_tokens() {
        let entry = ScanLogEntry {
            time: "12:00:01".to_string(),
            kind: ScanLogKind::Data(b"01A\x1d91B\xe892C".to_vec()),
        };
        let job = scan_log_job(&entry, 400.0);
        assert!(job.text.contains("[GS]"));
        assert!(job.text.contains("[FNC1]"));
        assert!(job.text.contains("1D"));
        assert!(job.text.contains("E8"));
        let green = job
            .sections
            .iter()
            .any(|section| section.format.color == egui::Color32::from_rgb(0x86, 0xef, 0xac));
        let red = job
            .sections
            .iter()
            .any(|section| section.format.color == egui::Color32::from_rgb(0xfc, 0xa5, 0xa5));
        assert!(green && red);
    }

    #[test]
    fn recent_file_meta_has_folder_date_and_size() {
        let dir = std::env::temp_dir().join(format!("dctools-recent-meta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("папка");
        let file = dir.join("codes.csv");
        std::fs::write(&file, "01ABC\n").expect("файл");
        let meta = recent_file_meta(&file);
        assert!(meta.contains(&dir.display().to_string()), "{meta}");
        assert_eq!(meta.matches(" · ").count(), 2, "{meta}");
        assert!(meta.ends_with("6 Б"), "{meta}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pdf_codemark_is_detected_and_split_for_preview() {
        let code = format!("010880334803571821ABC123{GS}91KEY{GS}92SIG");
        assert!(pdf_gtin_ok(&code));
        assert!(pdf_is_codemark(&code));
        let (gtin, serial) = pdf_preview_parts(&code);
        assert_eq!(gtin, "08803348035718");
        assert_eq!(serial, "ABC123");
        let bad = format!("010880334803571921ABC123{GS}91KEY{GS}92SIG");
        assert!(!pdf_gtin_ok(&bad));
        assert_eq!(pdf_shorten("0123456789", 6), "01234…");
    }

    #[test]
    fn pdf_worker_writes_csv_from_data_matrix_pdf() {
        let Some(library) = pdfium_library() else {
            eprintln!("pdfium.dll не найден — тест пропущен");
            return;
        };
        let Some(zint_path) = zint_exe() else {
            eprintln!("zint.exe не найден — тест пропущен");
            return;
        };
        let zint = Zint::new(zint_path);
        let dir = std::env::temp_dir().join(format!("dctools-pdf-worker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let out_dir = dir.join("out");
        std::fs::create_dir_all(&out_dir).expect("папка");
        let input = dir.join("source.pdf");
        let code_a = format!("010880334803571821ABC123{GS}91KEY{GS}92SIG");
        let code_b = format!("010880334803571821XYZ789{GS}91KEY{GS}92SIG");
        generate_sheet_pdf(
            &zint,
            &[
                LabelItem {
                    code: code_a.clone(),
                    ..Default::default()
                },
                LabelItem {
                    code: code_b.clone(),
                    ..Default::default()
                },
            ],
            &input,
            &SheetOptions {
                label_w_mm: 25.0,
                label_h_mm: 25.0,
                show_code: false,
                ..Default::default()
            },
        )
        .expect("входной PDF");
        let (sender, receiver) = channel();
        let options = PdfJobOptions {
            dpi: 300,
            page_range: None,
            extraction: PdfExtractionKind::Auto,
            deduplicate: true,
            check_gtin: true,
        };
        pdf_worker(
            library,
            vec![(0, input)],
            out_dir,
            options,
            OperationControl::new(),
            sender,
        );
        let mut finished = false;
        let mut result = None;
        while let Ok(message) = receiver.try_recv() {
            match message {
                PdfMessage::Done { result: done, .. } => result = Some(*done),
                PdfMessage::Failed { error, .. } => panic!("ошибка распознавания: {error}"),
                PdfMessage::Finished { .. } => finished = true,
                _ => {}
            }
        }
        assert!(finished, "работник не завершился");
        let result = result.expect("результат распознавания");
        assert_eq!(result.written, 2);
        assert_eq!(result.gtin_invalid, 0);
        let text = std::fs::read_to_string(&result.csv).expect("CSV");
        assert!(text.contains(&code_a));
        assert!(text.contains(&code_b));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
