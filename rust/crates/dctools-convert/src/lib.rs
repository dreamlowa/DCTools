//! Конвертация документов: те же 30 пар, что в Python-версии.

mod docx;
mod images;
mod pdf_doc;
mod xlsx;

use std::path::Path;

use pdfium_render::prelude::Pdfium;

/// Запись строк таблицы в XLSX (используется отчётами приложения).
pub use xlsx::{write_rows, write_sheets};

/// Форматы, между которыми конвертирует приложение.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Docx,
    Txt,
    Xlsx,
    Html,
    Markdown,
    Csv,
    Png,
    Jpg,
}

impl Format {
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Docx => "Word",
            Self::Txt => "TXT",
            Self::Xlsx => "Excel",
            Self::Html => "HTML",
            Self::Markdown => "Markdown",
            Self::Csv => "CSV",
            Self::Png => "PNG",
            Self::Jpg => "JPG",
        }
    }

    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Txt => "txt",
            Self::Xlsx => "xlsx",
            Self::Html => "html",
            Self::Markdown => "md",
            Self::Csv => "csv",
            Self::Png => "png",
            Self::Jpg => "jpg",
        }
    }
}

/// Пара конвертации «из → в».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    pub from: Format,
    pub to: Format,
}

impl Pair {
    const fn new(from: Format, to: Format) -> Self {
        Self { from, to }
    }

    #[must_use]
    pub fn label(self) -> String {
        format!("{} → {}", self.from.title(), self.to.title())
    }

    #[must_use]
    pub fn input_extension(self) -> &'static str {
        self.from.extension()
    }

    #[must_use]
    pub fn output_extension(self) -> &'static str {
        self.to.extension()
    }
}

/// Полный набор пар Python-версии.
pub const PAIRS: [Pair; 30] = [
    Pair::new(Format::Pdf, Format::Docx),
    Pair::new(Format::Pdf, Format::Txt),
    Pair::new(Format::Pdf, Format::Xlsx),
    Pair::new(Format::Docx, Format::Pdf),
    Pair::new(Format::Html, Format::Pdf),
    Pair::new(Format::Html, Format::Docx),
    Pair::new(Format::Html, Format::Txt),
    Pair::new(Format::Txt, Format::Pdf),
    Pair::new(Format::Txt, Format::Docx),
    Pair::new(Format::Txt, Format::Html),
    Pair::new(Format::Markdown, Format::Html),
    Pair::new(Format::Markdown, Format::Pdf),
    Pair::new(Format::Markdown, Format::Docx),
    Pair::new(Format::Markdown, Format::Txt),
    Pair::new(Format::Csv, Format::Xlsx),
    Pair::new(Format::Csv, Format::Docx),
    Pair::new(Format::Csv, Format::Txt),
    Pair::new(Format::Csv, Format::Html),
    Pair::new(Format::Csv, Format::Pdf),
    Pair::new(Format::Xlsx, Format::Csv),
    Pair::new(Format::Xlsx, Format::Docx),
    Pair::new(Format::Xlsx, Format::Txt),
    Pair::new(Format::Xlsx, Format::Html),
    Pair::new(Format::Xlsx, Format::Pdf),
    Pair::new(Format::Png, Format::Png),
    Pair::new(Format::Png, Format::Jpg),
    Pair::new(Format::Png, Format::Pdf),
    Pair::new(Format::Jpg, Format::Png),
    Pair::new(Format::Jpg, Format::Jpg),
    Pair::new(Format::Jpg, Format::Pdf),
];

#[derive(Debug, thiserror::Error)]
pub enum ConvertError {
    #[error("не удалось прочитать файл: {0}")]
    Read(String),
    #[error("не удалось записать файл: {0}")]
    Write(String),
    #[error("формат не поддерживается: {0}")]
    Unsupported(String),
    #[error("ошибка Word: {0}")]
    Docx(String),
    #[error("ошибка Excel: {0}")]
    Xlsx(String),
    #[error("ошибка PDF: {0}")]
    Pdf(String),
    #[error("ошибка изображения: {0}")]
    Image(String),
    #[error("для чтения PDF нужен pdfium")]
    PdfiumMissing,
}

/// Конвертирует файл по выбранной паре.
///
/// `pdfium` нужен только для источников PDF.
pub fn convert(
    pair: Pair,
    input: &Path,
    output: &Path,
    pdfium: Option<&Pdfium>,
) -> Result<(), ConvertError> {
    match (pair.from, pair.to) {
        (Format::Png | Format::Jpg, Format::Png | Format::Jpg | Format::Pdf) => {
            images::convert(input, output, pair.to)
        }
        (Format::Markdown, Format::Html) => {
            let text = read_plain(input)?;
            write_text_file(output, &markdown_to_html(&text))
        }
        (Format::Csv, Format::Xlsx) => {
            let text = read_plain(input)?;
            let rows = dctools_core::parse_csv_rows(&text);
            let bytes = xlsx::write_rows(&rows)?;
            write_bytes(output, &bytes)
        }
        (Format::Xlsx, Format::Csv) => {
            let rows = xlsx::read_rows(input)?;
            write_text_file(output, &xlsx::rows_to_csv(&rows))
        }
        _ => {
            let text = read_text(pair.from, input, pdfium)?;
            write_text(pair.to, &text, output)
        }
    }
}

/// Markdown → HTML (CommonMark).
#[must_use]
pub fn markdown_to_html(markdown: &str) -> String {
    use pulldown_cmark::{Parser, html};
    let mut out = String::new();
    html::push_html(&mut out, Parser::new(markdown));
    out
}

fn read_plain(input: &Path) -> Result<String, ConvertError> {
    std::fs::read_to_string(input).map_err(|err| ConvertError::Read(err.to_string()))
}

fn read_text(from: Format, input: &Path, pdfium: Option<&Pdfium>) -> Result<String, ConvertError> {
    match from {
        Format::Txt => read_plain(input),
        Format::Html => Ok(dctools_core::html_to_text(&read_plain(input)?)),
        Format::Markdown => Ok(dctools_core::markdown_to_text(&read_plain(input)?)),
        Format::Csv => Ok(dctools_core::csv_to_text(&read_plain(input)?)),
        Format::Docx => docx::read_text(input),
        Format::Xlsx => xlsx::read_rows(input).map(|rows| xlsx::rows_to_text(&rows)),
        Format::Pdf => {
            let pdfium = pdfium.ok_or(ConvertError::PdfiumMissing)?;
            dctools_pdf::text::extract_text(pdfium, input)
                .map_err(|err| ConvertError::Pdf(err.to_string()))
        }
        Format::Png | Format::Jpg => Err(ConvertError::Unsupported(format!(
            "{} как источник текста",
            from.title()
        ))),
    }
}

fn write_text(to: Format, text: &str, output: &Path) -> Result<(), ConvertError> {
    match to {
        Format::Txt => write_text_file(output, text),
        Format::Html => write_text_file(output, &dctools_core::txt_to_html(text)),
        Format::Docx => write_bytes(output, &docx::write_text(text)?),
        Format::Pdf => pdf_doc::write_text(text, output),
        Format::Xlsx => {
            let rows: Vec<Vec<String>> = text.lines().map(|line| vec![line.to_string()]).collect();
            write_bytes(output, &xlsx::write_rows(&rows)?)
        }
        other => Err(ConvertError::Unsupported(format!(
            "вывод в {}",
            other.title()
        ))),
    }
}

fn write_text_file(output: &Path, text: &str) -> Result<(), ConvertError> {
    std::fs::write(output, text).map_err(|err| ConvertError::Write(err.to_string()))
}

fn write_bytes(output: &Path, bytes: &[u8]) -> Result<(), ConvertError> {
    std::fs::write(output, bytes).map_err(|err| ConvertError::Write(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_cover_python_set() {
        assert_eq!(PAIRS.len(), 30);
        assert!(PAIRS.contains(&Pair::new(Format::Pdf, Format::Xlsx)));
        assert!(PAIRS.contains(&Pair::new(Format::Jpg, Format::Pdf)));
        assert!(!PAIRS.contains(&Pair::new(Format::Markdown, Format::Csv)));
    }

    #[test]
    fn labels_use_titles() {
        assert_eq!(Pair::new(Format::Csv, Format::Xlsx).label(), "CSV → Excel");
        assert_eq!(Pair::new(Format::Jpg, Format::Jpg).label(), "JPG → JPG");
    }

    #[test]
    fn pair_labels_are_unique_and_non_empty() {
        let labels: Vec<String> = PAIRS.iter().map(|pair| pair.label()).collect();
        let unique: std::collections::HashSet<&String> = labels.iter().collect();
        assert_eq!(unique.len(), PAIRS.len());
        assert!(labels.iter().all(|label| !label.trim().is_empty()));
    }

    #[test]
    fn markdown_to_html_renders_heading() {
        let html = markdown_to_html("# Заголовок\n\nтекст");
        assert!(html.contains("<h1>Заголовок</h1>"));
        assert!(html.contains("текст"));
    }

    #[test]
    fn docx_round_trip_keeps_text() {
        let bytes = docx::write_text("Первая строка\nВторая строка").expect("docx");
        let text = docx::read_text_bytes(&bytes).expect("текст");
        assert!(text.contains("Первая строка"));
        assert!(text.contains("Вторая строка"));
    }

    #[test]
    fn xlsx_round_trip_keeps_rows() {
        let rows = vec![
            vec!["код".to_string(), "название".to_string()],
            vec!["0104".to_string(), "товар".to_string()],
        ];
        let bytes = xlsx::write_rows(&rows).expect("xlsx");
        let parsed = xlsx::read_rows_bytes(&bytes).expect("строки");
        assert_eq!(parsed, rows);
    }

    #[test]
    fn rows_to_csv_quotes_specials() {
        let rows = vec![vec!["a;b".to_string(), "c,d".to_string()]];
        let csv = xlsx::rows_to_csv(&rows);
        assert!(csv.contains("\"a;b\""));
        assert!(csv.contains("\"c,d\""));
    }
}
