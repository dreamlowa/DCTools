//! Распознавание кодов DataMatrix и сборка PDF из страниц.

pub mod merge;
pub mod recognize;
pub mod text;

/// Pdfium не потокобезопасен: все обращения к нему идут под этим замком.
pub(crate) static PDFIUM_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
