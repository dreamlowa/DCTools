//! Скачивание обновления и подмена EXE.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("ошибка сети: {0}")]
    Network(String),
    #[error("сервер ответил HTTP {0}")]
    Status(u16),
    #[error("не удалось записать файл: {0}")]
    Io(String),
    #[error("скачанный файл не похож на EXE")]
    NotExe,
    #[error("файл пустой")]
    Empty,
    #[error("загрузка отменена")]
    Canceled,
}

/// Результат загрузки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadResult {
    pub path: PathBuf,
    pub bytes: u64,
}

/// Скачивает файл обновления и проверяет, что это непустой EXE.
///
/// `progress` получает (получено байт, всего байт).
pub fn download_update(
    url: &str,
    target: &Path,
    progress: impl FnMut(u64, u64),
) -> Result<DownloadResult, DownloadError> {
    download_update_with_control(url, target, progress, || Ok(()))
}

/// То же, что [`download_update`], но с управлением паузой и отменой.
///
/// `control` вызывается перед каждым блоком чтения; `Err(Canceled)` прерывает
/// загрузку с удалением недокачанного файла.
pub fn download_update_with_control(
    url: &str,
    target: &Path,
    mut progress: impl FnMut(u64, u64),
    mut control: impl FnMut() -> Result<(), DownloadError>,
) -> Result<DownloadResult, DownloadError> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|err| DownloadError::Io(err.to_string()))?;
    }

    let request = ureq::get(url).call().map_err(|err| match err {
        ureq::Error::StatusCode(code) => DownloadError::Status(code),
        other => DownloadError::Network(other.to_string()),
    })?;

    let total: u64 = request
        .headers()
        .get("Content-Length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);

    let mut reader = request.into_body().into_reader();
    let mut file =
        std::fs::File::create(target).map_err(|err| DownloadError::Io(err.to_string()))?;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut received: u64 = 0;
    loop {
        if let Err(err) = control() {
            drop(file);
            let _ = std::fs::remove_file(target);
            return Err(err);
        }
        let read = reader
            .read(&mut buffer)
            .map_err(|err| DownloadError::Io(err.to_string()))?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|err| DownloadError::Io(err.to_string()))?;
        received += read as u64;
        progress(received, total);
    }
    if let Err(err) = control() {
        drop(file);
        let _ = std::fs::remove_file(target);
        return Err(err);
    }
    file.flush()
        .map_err(|err| DownloadError::Io(err.to_string()))?;

    if received == 0 {
        let _ = std::fs::remove_file(target);
        return Err(DownloadError::Empty);
    }
    if !looks_like_exe(target) {
        let _ = std::fs::remove_file(target);
        return Err(DownloadError::NotExe);
    }
    Ok(DownloadResult {
        path: target.to_path_buf(),
        bytes: received,
    })
}

/// Проверяет, что файл начинается с сигнатуры `MZ`.
#[must_use]
pub fn looks_like_exe(path: &Path) -> bool {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    let mut signature = [0u8; 2];
    file.read_exact(&mut signature).is_ok() && &signature == b"MZ"
}

/// Заменяет целевой EXE скачанным файлом.
///
/// Windows не даёт перезаписать работающий процесс, поэтому вызывать после
/// выхода приложения; при занятости файла делает несколько попыток.
pub fn install_replacement(downloaded: &Path, target: &Path) -> Result<(), DownloadError> {
    if !looks_like_exe(downloaded) {
        return Err(DownloadError::NotExe);
    }
    let mut last_error = String::new();
    for attempt in 0..10 {
        match std::fs::copy(downloaded, target) {
            Ok(_) => return Ok(()),
            Err(err) => {
                last_error = err.to_string();
                std::thread::sleep(std::time::Duration::from_millis(300 * (attempt + 1)));
            }
        }
    }
    Err(DownloadError::Io(last_error))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dctools-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("папка");
        dir
    }

    #[test]
    fn detects_exe_signature() {
        let dir = temp_dir("exe");
        let exe = dir.join("a.exe");
        std::fs::write(&exe, b"MZrest").expect("файл");
        assert!(looks_like_exe(&exe));

        let txt = dir.join("a.txt");
        std::fs::write(&txt, b"hello").expect("файл");
        assert!(!looks_like_exe(&txt));
        assert!(!looks_like_exe(&dir.join("нет.exe")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replaces_target_file() {
        let dir = temp_dir("replace");
        let new_exe = dir.join("new.exe");
        std::fs::write(&new_exe, b"MZnew-version").expect("новый");
        let target = dir.join("DCTools.exe");
        std::fs::write(&target, b"MZold").expect("старый");

        install_replacement(&new_exe, &target).expect("замена");
        assert_eq!(std::fs::read(&target).unwrap(), b"MZnew-version");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_non_exe_replacement() {
        let dir = temp_dir("bad");
        let fake = dir.join("fake.exe");
        std::fs::write(&fake, b"not an exe").expect("файл");
        let target = dir.join("DCTools.exe");
        assert!(matches!(
            install_replacement(&fake, &target),
            Err(DownloadError::NotExe)
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
