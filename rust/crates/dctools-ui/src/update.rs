//! Проверка и установка обновлений Rust-версии DCTools.
//!
//! Манифест `update-rust.json` лежит в ветке `rust` и содержит версию,
//! прямую ссылку на установщик и примечания к выпуску.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use dctools_update::parse_update_json;

use crate::progress::OperationControl;

/// Манифест обновлений Rust-версии.
pub(crate) const MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/dreamlowa/DCTools/rust/update-rust.json";

/// Имя файла установщика по умолчанию.
const DEFAULT_INSTALLER: &str = "dctools-rust_setup.exe";

/// Найденное обновление.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Available {
    pub version: String,
    pub url: String,
    pub notes: String,
}

/// Итог проверки: обновление (если есть) + заметки последней версии
/// манифеста — они нужны и в случае «обновлений нет», чтобы показать,
/// что было в текущей/предыдущей версии.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CheckResult {
    pub available: Option<Available>,
    pub latest_notes: String,
}

/// Сообщения фоновых задач проверки и загрузки.
pub(crate) enum Message {
    Checked(Result<CheckResult, String>),
    Progress { received: u64, total: u64 },
    Downloaded { path: PathBuf, install: bool },
    Canceled,
    Failed(String),
}

/// Запускает проверку манифеста в фоновом потоке.
pub(crate) fn start_check() -> Receiver<Message> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let result = fetch_manifest();
        let _ = sender.send(Message::Checked(result));
    });
    receiver
}

/// Запускает скачивание установщика в фоновом потоке.
///
/// `install` = true — файл кладётся во временную папку и запускается;
/// false — в «Загрузки» под уникальным именем.
pub(crate) fn start_download(
    url: String,
    install: bool,
    control: OperationControl,
) -> Receiver<Message> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let target = download_target(&url, install);
        let progress_sender = sender.clone();
        let result = dctools_update::download_update_with_control(
            &url,
            &target,
            |received, total| {
                let _ = progress_sender.send(Message::Progress { received, total });
            },
            || {
                if control.wait_if_paused() {
                    Ok(())
                } else {
                    Err(dctools_update::DownloadError::Canceled)
                }
            },
        );
        match result {
            Ok(result) => {
                let _ = sender.send(Message::Downloaded {
                    path: result.path,
                    install,
                });
            }
            Err(dctools_update::DownloadError::Canceled) => {
                let _ = sender.send(Message::Canceled);
            }
            Err(err) => {
                let _ = sender.send(Message::Failed(err.to_string()));
            }
        }
    });
    receiver
}

/// Запускает установщик в тихом режиме.
pub(crate) fn run_installer(path: &Path) -> Result<(), String> {
    std::process::Command::new(path)
        .arg("/VERYSILENT")
        .arg("/SUPPRESSMSGBOXES")
        .arg("/CLOSEAPPLICATIONS")
        .arg("/NORESTART")
        .spawn()
        .map(|_| ())
        .map_err(|err| err.to_string())
}

fn fetch_manifest() -> Result<CheckResult, String> {
    let url = std::env::var("DCTOOLS_UPDATE_MANIFEST").unwrap_or_else(|_| MANIFEST_URL.to_string());
    let body = ureq::get(&url)
        .header("User-Agent", "dctools-rust-updater")
        .call()
        .map_err(|err| match err {
            ureq::Error::StatusCode(code) => format!("HTTP {code}"),
            other => other.to_string(),
        })?
        .into_body()
        .read_to_string()
        .map_err(|err| err.to_string())?;
    let check = parse_update_json(crate::APP_VERSION, &body).map_err(|err| err.to_string())?;
    let latest_notes = check.notes.clone();
    let available = if check.is_newer() {
        Some(Available {
            version: check.remote.to_string(),
            url: check.download_url,
            notes: check.notes,
        })
    } else {
        None
    };
    Ok(CheckResult {
        available,
        latest_notes,
    })
}

fn download_target(url: &str, install: bool) -> PathBuf {
    let name = file_name(url);
    if install {
        std::env::temp_dir().join("dctools-rust-update").join(name)
    } else {
        crate::paths::unique_path(&crate::paths::downloads_dir().join(name))
    }
}

/// Имя файла из ссылки: последний сегмент пути без параметров.
pub(crate) fn file_name(url: &str) -> String {
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    let candidate = without_query
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(DEFAULT_INSTALLER);
    let cleaned: String = candidate
        .chars()
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            other => other,
        })
        .collect();
    if cleaned.to_ascii_lowercase().ends_with(".exe") {
        cleaned
    } else {
        DEFAULT_INSTALLER.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_file_name_from_release_url() {
        assert_eq!(
            file_name(
                "https://github.com/o/r/releases/download/v2.0.1-rust/dctools-rust_setup.exe"
            ),
            "dctools-rust_setup.exe"
        );
        assert_eq!(
            file_name("https://example.com/DCTools-rust.exe?raw=1"),
            "DCTools-rust.exe"
        );
        assert_eq!(file_name("https://example.com/download"), DEFAULT_INSTALLER);
        assert_eq!(file_name("https://example.com/a:b.exe"), "a_b.exe");
    }
}
