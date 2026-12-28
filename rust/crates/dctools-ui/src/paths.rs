//! Папки по умолчанию и уникальные имена файлов.

use std::path::{Path, PathBuf};

include!(concat!(env!("OUT_DIR"), "/embedded_pdfium.rs"));

/// Папка «Загрузки» текущего пользователя (или домашняя, если её нет).
#[must_use]
pub fn downloads_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let downloads = Path::new(&profile).join("Downloads");
        if downloads.is_dir() {
            return downloads;
        }
        return PathBuf::from(profile);
    }
    std::env::temp_dir()
}

/// Подбирает свободное имя: `файл.pdf`, `файл (2).pdf`, `файл (3).pdf`…
#[must_use]
pub fn unique_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| "файл".to_string());
    let suffix = path
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy()))
        .unwrap_or_default();
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    for counter in 2..10_000 {
        let candidate = parent.join(format!("{stem} ({counter}){suffix}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    path.to_path_buf()
}

fn pdfium_store_dir() -> Option<PathBuf> {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return Some(PathBuf::from(local).join("DCTools").join("bin"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Some(PathBuf::from(appdata).join("DCTools").join("bin"));
    }
    Some(std::env::temp_dir().join("DCTools").join("bin"))
}

fn write_pdfium_bytes(dir: &Path, bytes: &[u8]) -> Option<PathBuf> {
    std::fs::create_dir_all(dir).ok()?;
    let path = dir.join("pdfium.dll");
    if std::fs::read(&path).is_ok_and(|existing| existing == bytes) {
        return Some(path);
    }
    if std::fs::write(&path, bytes).is_ok() {
        return Some(path);
    }
    let fallback = dir.join(format!("pdfium-{}.dll", bytes.len()));
    if std::fs::read(&fallback).is_ok_and(|existing| existing == bytes)
        || std::fs::write(&fallback, bytes).is_ok()
    {
        return Some(fallback);
    }
    None
}

fn extract_embedded_pdfium() -> Option<PathBuf> {
    let bytes = EMBEDDED_PDFIUM?;
    write_pdfium_bytes(&pdfium_store_dir()?, bytes)
}

/// Ищет `pdfium.dll` рядом с exe, в установленной копии, в `rust/vendor`
/// и в переменной окружения; если файла нет — извлекает встроенную копию.
#[must_use]
pub fn pdfium_library() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("DCTOOLS_PDFIUM") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(current) = std::env::current_exe()
        && let Some(dir) = current.parent()
    {
        candidates.push(dir.join("pdfium.dll"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local)
                .join("Programs")
                .join("DC Tools Rust")
                .join("pdfium.dll"),
        );
    }
    candidates
        .push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/pdfium.dll"));
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pdfium/bin/x64/pdfium.dll"),
    );
    if let Some(found) = candidates.into_iter().find(|path| path.is_file()) {
        return Some(found);
    }
    extract_embedded_pdfium()
}

/// Ищет `zint.exe` рядом с exe, в корне репозитория и в стандартных местах.
#[must_use]
pub fn zint_exe() -> Option<PathBuf> {
    if let Ok(current) = std::env::current_exe()
        && let Some(dir) = current.parent()
        && dir.join("zint.exe").is_file()
    {
        return Some(dir.join("zint.exe"));
    }
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../zint.exe");
    if repo.is_file() {
        return Some(repo);
    }
    [
        PathBuf::from(r"C:\Program Files\Zint\zint.exe"),
        PathBuf::from(r"C:\Program Files (x86)\Zint\zint.exe"),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_adds_counter() {
        let dir = std::env::temp_dir().join(format!("dctools-ui-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("папка");
        let first = dir.join("labels.pdf");
        std::fs::write(&first, b"x").expect("файл");
        assert_eq!(unique_path(&first), dir.join("labels (2).pdf"));
        std::fs::write(dir.join("labels (2).pdf"), b"x").expect("файл");
        assert_eq!(unique_path(&first), dir.join("labels (3).pdf"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unique_keeps_free_name() {
        let dir = std::env::temp_dir().join(format!("dctools-ui-free-{}", std::process::id()));
        let path = dir.join("new.pdf");
        assert_eq!(unique_path(&path), path);
    }

    #[test]
    fn pdfium_bytes_are_written_and_reused() {
        let dir = std::env::temp_dir().join(format!("dctools-pdfium-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = write_pdfium_bytes(&dir, b"pdfium-bytes").expect("запись");
        assert_eq!(std::fs::read(&first).expect("чтение"), b"pdfium-bytes");
        let second = write_pdfium_bytes(&dir, b"pdfium-bytes").expect("повтор");
        assert_eq!(first, second);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
