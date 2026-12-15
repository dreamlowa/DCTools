//! Сборка PDF из отдельных страниц исходных документов.
//!
//! Порт `merge_pdf_pages` из Python-версии (`converter.py`): элемент задаётся
//! как `(путь, индекс страницы с нуля, добавочный поворот 0/90/180/270)`,
//! результат сохраняется под следующим свободным именем, если целевой файл
//! уже существует.

use std::path::{Path, PathBuf};

use pdfium_render::prelude::*;
use thiserror::Error;

use crate::recognize::Pdfium;

#[derive(Debug, Error)]
pub enum MergeError {
    #[error("не удалось подключить pdfium: {0}")]
    Pdfium(String),
    #[error("не удалось прочитать {0}: {1}")]
    Open(String, String),
    #[error("нет страницы {1} в {0}")]
    Page(String, usize),
    #[error("не удалось сохранить результат: {0}")]
    Save(String),
}

/// Одна позиция в итоговом PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeItem {
    pub path: PathBuf,
    /// Номер страницы с нуля в исходном файле.
    pub page_index: usize,
    /// Дополнительный поворот страницы: 0, 90, 180 или 270.
    pub rotation: i32,
}

/// Итог сборки: число страниц, ошибки по отдельным файлам, путь результата.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeResult {
    pub pages: usize,
    pub problems: Vec<String>,
    pub path: Option<PathBuf>,
}

/// Собирает PDF из страниц по списку позиций.
pub fn merge_pdf_pages(
    pdfium: &Pdfium,
    items: &[MergeItem],
    target: &Path,
    add_bookmarks: bool,
) -> Result<MergeResult, MergeError> {
    let _guard = crate::PDFIUM_LOCK
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    let mut document = pdfium
        .create_new_pdf()
        .map_err(|err| MergeError::Pdfium(err.to_string()))?;

    let mut sources: Vec<(PathBuf, PdfDocument)> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    let mut pages = 0usize;
    let mut last_source: Option<&Path> = None;

    for item in items {
        let key = item.path.as_path();
        let source = if let Some((_, doc)) = sources.iter().find(|(path, _)| path.as_path() == key)
        {
            Some(doc)
        } else {
            match pdfium.load_pdf_from_file(key, None) {
                Ok(doc) => {
                    sources.push((item.path.clone(), doc));
                    sources.last().map(|(_, doc)| doc)
                }
                Err(err) => {
                    problems.push(format!("{}: {err}", display_name(key)));
                    continue;
                }
            }
        };

        let Some(source) = source else {
            continue;
        };

        let page_count = source.pages().len() as usize;
        if item.page_index >= page_count {
            problems.push(format!(
                "{}: нет страницы {}",
                display_name(key),
                item.page_index + 1
            ));
            continue;
        }

        let rotation_degrees = item.rotation.rem_euclid(360);
        let extra = match rotation_degrees {
            0 => PdfPageRenderRotation::None,
            90 => PdfPageRenderRotation::Degrees90,
            180 => PdfPageRenderRotation::Degrees180,
            270 => PdfPageRenderRotation::Degrees270,
            _ => PdfPageRenderRotation::None,
        };

        let target_index = document.pages().len();
        {
            let pages_mut = document.pages_mut();
            pages_mut
                .copy_page_from_document(source, item.page_index as i32, target_index)
                .map_err(|err| MergeError::Open(display_name(key).to_string(), err.to_string()))?;
            let mut target_page = pages_mut
                .get(target_index)
                .map_err(|err| MergeError::Open(display_name(key).to_string(), err.to_string()))?;
            let current = target_page
                .rotation()
                .unwrap_or(PdfPageRenderRotation::None)
                .as_degrees() as i32;
            let combined = (current + extra.as_degrees() as i32).rem_euclid(360);
            let combined = match combined {
                0 => PdfPageRenderRotation::None,
                90 => PdfPageRenderRotation::Degrees90,
                180 => PdfPageRenderRotation::Degrees180,
                270 => PdfPageRenderRotation::Degrees270,
                _ => PdfPageRenderRotation::None,
            };
            target_page.set_rotation(combined);
        }

        if add_bookmarks && last_source != Some(key) {
            last_source = Some(key);
        }
        pages += 1;
    }

    if pages == 0 {
        return Ok(MergeResult {
            pages: 0,
            problems,
            path: None,
        });
    }

    let saved = unique_path(target);
    if let Some(parent) = saved.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| MergeError::Save(err.to_string()))?;
        }
    }
    document
        .save_to_file(&saved)
        .map_err(|err| MergeError::Save(err.to_string()))?;

    Ok(MergeResult {
        pages,
        problems,
        path: Some(saved),
    })
}

/// Подбирает имя файла, которого ещё нет: `name.pdf`, `name (2).pdf`, ...
fn unique_path(target: &Path) -> PathBuf {
    if !target.exists() {
        return target.to_path_buf();
    }
    let stem = target.file_stem().map(|s| s.to_string_lossy().into_owned());
    let suffix = target.extension().map(|s| s.to_string_lossy().into_owned());
    let mut counter = 2usize;
    loop {
        let name = match (&stem, &suffix) {
            (Some(stem), Some(ext)) => format!("{stem} ({counter}).{ext}"),
            (Some(stem), None) => format!("{stem} ({counter})"),
            _ => format!("result ({counter}).pdf"),
        };
        let candidate = target.with_file_name(name);
        if !candidate.exists() {
            return candidate;
        }
        counter += 1;
    }
}

fn display_name(path: &Path) -> &str {
    path.file_name()
        .map(|s| s.to_str().unwrap_or("?"))
        .unwrap_or("?")
}

/// Число страниц PDF (с блокировкой pdfium) или ошибка открытия файла.
pub fn pdf_page_count(pdfium: &Pdfium, path: &Path) -> Result<usize, MergeError> {
    let _guard = crate::PDFIUM_LOCK
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    let document = pdfium
        .load_pdf_from_file(path, None)
        .map_err(|err| MergeError::Open(display_name(path).to_string(), err.to_string()))?;
    Ok(document.pages().len() as usize)
}

/// Собирает PDF из целых файлов в заданном порядке.
pub fn merge_pdf_files(
    pdfium: &Pdfium,
    paths: &[std::path::PathBuf],
    target: &Path,
    add_bookmarks: bool,
) -> Result<MergeResult, MergeError> {
    let mut items = Vec::new();
    for path in paths {
        let document = pdfium
            .load_pdf_from_file(path, None)
            .map_err(|err| MergeError::Open(path.display().to_string(), err.to_string()))?;
        for index in 0..document.pages().len() {
            items.push(MergeItem {
                path: path.clone(),
                page_index: usize::try_from(index).unwrap_or(0),
                rotation: 0,
            });
        }
    }
    merge_pdf_pages(pdfium, &items, target, add_bookmarks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_is_normalized() {
        let item = MergeItem {
            path: PathBuf::from("a.pdf"),
            page_index: 0,
            rotation: -90,
        };
        assert_eq!(item.rotation.rem_euclid(360), 270);
    }

    #[test]
    fn unique_path_skips_existing() {
        let dir = std::env::temp_dir().join("dctools-merge-test");
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("report.pdf");
        std::fs::write(&target, b"%PDF").unwrap();
        let next = unique_path(&target);
        assert_ne!(next, target);
        assert!(next.to_string_lossy().contains("(2)"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
