//! Проверка и установка обновлений Rust-версии DCTools.
//!
//! Манифест `update-rust.json` лежит в ветке `rust-3.0` и содержит версию,
//! прямую ссылку на установщик и примечания к выпуску.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use dctools_update::{UpdateCheck, Version, parse_update_json};

use crate::progress::OperationControl;

/// Манифест релизных обновлений Rust-версии (установщик).
pub(crate) const MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/dreamlowa/DCTools/rust-3.0/update-rust.json";

/// Манифест бинарного канала (ветка rust-binary, без GitHub Release и установщика).
pub(crate) const BINARY_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/dreamlowa/DCTools/rust-binary/update-binary.json";

/// Имя файла установщика по умолчанию.
const DEFAULT_INSTALLER: &str = "dctools-rust_setup.exe";

/// Найденное обновление.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Available {
    pub version: String,
    pub url: String,
    pub notes: String,
    /// `binary` — готовая EXE для самозамены без установщика.
    pub kind: String,
    pub build: String,
}

impl Available {
    #[must_use]
    pub(crate) fn is_binary(&self) -> bool {
        self.kind == "binary"
    }

    #[must_use]
    pub(crate) fn display_version(&self) -> String {
        if self.is_binary() && !self.build.is_empty() {
            format!("{}-binary.{}", self.version, self.build)
        } else {
            self.version.clone()
        }
    }

    /// Ключ пропуска версии: релиз — по версии, тестовая сборка — по версии и build.
    #[must_use]
    pub(crate) fn skip_key(&self) -> String {
        if self.is_binary() {
            format!("binary:{}:{}", self.version, self.build.trim())
        } else {
            format!("release:{}", self.version)
        }
    }
}

/// Выбирает доступное обновление (релиз приоритетнее) с учётом пропуска.
pub(crate) fn offered_update(
    result: &CheckResult,
    skipped_update: Option<&str>,
) -> Option<Available> {
    let candidate = result.release.clone().or_else(|| result.binary.clone())?;
    let key = candidate.skip_key();
    if skipped_update == Some(key.as_str()) {
        None
    } else {
        Some(candidate)
    }
}

/// Итог проверки: релизное обновление, бинарная сборка и заметки версии.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CheckResult {
    pub release: Option<Available>,
    /// Последний релизный установщик независимо от того, новее ли он текущей
    /// версии — нужен для ручного скачивания из раздела «Обновления».
    pub release_installer: Option<Available>,
    pub binary: Option<Available>,
    pub latest_notes: String,
}

/// Сообщения фоновых задач проверки и загрузки.
pub(crate) enum Message {
    Checked(Result<Box<CheckResult>, String>),
    Progress {
        received: u64,
        total: u64,
    },
    Downloaded {
        path: PathBuf,
        install: bool,
        binary: bool,
    },
    Canceled,
    Failed(String),
}

/// Запускает проверку манифеста в фоновом потоке.
pub(crate) fn start_check() -> Receiver<Message> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let result = fetch_manifest();
        let _ = sender.send(Message::Checked(result.map(Box::new)));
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
    binary: bool,
    version: String,
    control: OperationControl,
) -> Receiver<Message> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let target = download_target(&url, install, binary, &version);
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
                    binary,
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

/// Заменяет текущий EXE скачанным бинарником и перезапускает его —
/// без установщика и GitHub Release.
pub(crate) fn apply_binary_update(downloaded: &Path) -> Result<(), String> {
    let target = std::env::current_exe().map_err(|err| err.to_string())?;
    let script = std::env::temp_dir()
        .join("dctools-rust-binary-update")
        .join("apply-binary-update.cmd");
    write_binary_update_script(&script, downloaded, &target)?;
    let mut cmd = std::process::Command::new("cmd.exe");
    cmd.arg("/C").arg(&script);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(|err| err.to_string())?;
    Ok(())
}

fn write_binary_update_script(
    script: &Path,
    downloaded: &Path,
    target: &Path,
) -> Result<(), String> {
    if let Some(parent) = script.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let src = downloaded.display().to_string().replace('%', "%%");
    let dst = target.display().to_string().replace('%', "%%");
    let body = format!(
        "@echo off\r\nsetlocal\r\nset \"SRC={src}\"\r\nset \"DST={dst}\"\r\n:wait\r\ncopy /Y \"%SRC%\" \"%DST%\" >nul 2>&1\r\nif errorlevel 1 (\r\n  ping -n 2 127.0.0.1 >nul\r\n  goto wait\r\n)\r\ndel \"%SRC%\" >nul 2>&1\r\nstart \"\" \"%DST%\"\r\n"
    );
    std::fs::write(script, body).map_err(|err| err.to_string())
}

fn fetch_body(url: &str) -> Result<String, String> {
    let request_url = if url.starts_with("https://raw.githubusercontent.com") {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or_default();
        let separator = if url.contains('?') { '&' } else { '?' };
        format!("{url}{separator}t={stamp}")
    } else {
        url.to_string()
    };
    ureq::get(&request_url)
        .header("User-Agent", "dctools-rust-updater")
        .call()
        .map_err(|err| match err {
            ureq::Error::StatusCode(code) => format!("HTTP {code}"),
            other => other.to_string(),
        })?
        .into_body()
        .read_to_string()
        .map_err(|err| err.to_string())
}

fn fetch_manifest_at(url: &str) -> Result<UpdateCheck, String> {
    let body = fetch_body(url)?;
    parse_update_json(crate::APP_VERSION, &body).map_err(|err| err.to_string())
}

fn release_manifest_url() -> String {
    std::env::var("DCTOOLS_UPDATE_MANIFEST").unwrap_or_else(|_| MANIFEST_URL.to_string())
}

fn binary_manifest_url() -> Option<String> {
    if let Ok(url) = std::env::var("DCTOOLS_BINARY_MANIFEST") {
        let url = url.trim().to_string();
        return if url.is_empty() { None } else { Some(url) };
    }
    if std::env::var("DCTOOLS_UPDATE_MANIFEST").is_ok() {
        return None;
    }
    Some(BINARY_MANIFEST_URL.to_string())
}

fn binary_is_newer(check: &UpdateCheck, current_version: &str, current_build: &str) -> bool {
    if check.kind != "binary" || check.build.trim().is_empty() {
        return false;
    }
    let Ok(current) = Version::parse(current_version) else {
        return false;
    };
    if check.remote > current {
        return true;
    }
    if check.remote < current {
        return false;
    }
    current_build.is_empty() || check.build.trim() > current_build
}

fn check_to_available(check: &UpdateCheck) -> Available {
    Available {
        version: check.remote.to_string(),
        url: check.download_url.clone(),
        notes: check.notes.clone(),
        kind: check.kind.clone(),
        build: check.build.clone(),
    }
}

fn fetch_manifest() -> Result<CheckResult, String> {
    let release_check = fetch_manifest_at(&release_manifest_url())?;
    let latest_notes = release_check.notes.clone();
    let release_installer = Some(check_to_available(&release_check));
    let release = if release_check.is_newer() {
        release_installer.clone()
    } else {
        None
    };
    let binary = binary_manifest_url()
        .and_then(|url| fetch_manifest_at(&url).ok())
        .filter(|check| binary_is_newer(check, crate::APP_VERSION, crate::BUILD_ID))
        .map(|check| check_to_available(&check));
    Ok(CheckResult {
        release,
        release_installer,
        binary,
        latest_notes,
    })
}

fn download_target(url: &str, install: bool, binary: bool, version: &str) -> PathBuf {
    if install {
        let folder = if binary {
            "dctools-rust-binary-update"
        } else {
            "dctools-rust-update"
        };
        let name = if binary {
            file_name(url)
        } else {
            installer_file_name(version)
        };
        std::env::temp_dir().join(folder).join(name)
    } else if binary {
        crate::paths::unique_path(&crate::paths::downloads_dir().join(file_name(url)))
    } else {
        // Имя установщика с версией: без «(1)», «(2)» и т.п. Существующий
        // файл перезаписывается текущим загрузчиком (File::create).
        crate::paths::downloads_dir().join(installer_file_name(version))
    }
}

/// Имя установщика релиза: `DC-Tools-<version>-setup.exe`.
pub(crate) fn installer_file_name(version: &str) -> String {
    let cleaned: String = version
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        DEFAULT_INSTALLER.to_string()
    } else {
        format!("DC-Tools-{cleaned}-setup.exe")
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
    fn skip_key_depends_on_channel_and_build() {
        let release = Available {
            version: "2.0.9".to_string(),
            url: "u".to_string(),
            notes: String::new(),
            kind: "release".to_string(),
            build: String::new(),
        };
        let binary = Available {
            version: "2.0.7".to_string(),
            url: "u".to_string(),
            notes: String::new(),
            kind: "binary".to_string(),
            build: "20261216-161119".to_string(),
        };
        assert_eq!(release.skip_key(), "release:2.0.9");
        assert_eq!(binary.skip_key(), "binary:2.0.7:20261216-161119");
    }

    #[test]
    fn skipped_update_is_hidden_until_new_version_or_build() {
        let binary = Available {
            version: "2.0.7".to_string(),
            url: "u".to_string(),
            notes: String::new(),
            kind: "binary".to_string(),
            build: "20261216-161119".to_string(),
        };
        let result = CheckResult {
            release: None,
            release_installer: None,
            binary: Some(binary.clone()),
            latest_notes: String::new(),
        };
        assert_eq!(offered_update(&result, None), Some(binary.clone()));
        let skipped = binary.skip_key();
        assert_eq!(offered_update(&result, Some(&skipped)), None);
        let newer = Available {
            build: "20261216-170000".to_string(),
            ..binary
        };
        let newer_result = CheckResult {
            release: None,
            release_installer: None,
            binary: Some(newer.clone()),
            latest_notes: String::new(),
        };
        assert_eq!(offered_update(&newer_result, Some(&skipped)), Some(newer));
    }

    #[test]
    fn binary_build_is_newer_by_version_or_build_id() {
        let check = |version: &str, build: &str| UpdateCheck {
            current: Version::parse("2.0.7").unwrap(),
            remote: Version::parse(version).unwrap(),
            download_url: "https://example/DCTools-rust.exe".to_string(),
            notes: String::new(),
            kind: "binary".to_string(),
            build: build.to_string(),
        };
        assert!(binary_is_newer(
            &check("2.0.7", "20261216-150000"),
            "2.0.7",
            ""
        ));
        assert!(binary_is_newer(
            &check("2.0.7", "20261216-150000"),
            "2.0.7",
            "20261216-140000"
        ));
        assert!(!binary_is_newer(
            &check("2.0.7", "20261216-140000"),
            "2.0.7",
            "20261216-140000"
        ));
        assert!(binary_is_newer(
            &check("2.0.8", "20261216-140000"),
            "2.0.7",
            "20261216-140000"
        ));
        assert!(!binary_is_newer(
            &check("2.0.6", "20261216-150000"),
            "2.0.7",
            ""
        ));
    }

    #[test]
    fn binary_update_script_replaces_and_restarts() {
        let dir = std::env::temp_dir().join(format!("dctools-binary-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let script = dir.join("apply.cmd");
        let src = dir.join("new.exe");
        let dst = dir.join("DCTools-rust.exe");
        write_binary_update_script(&script, &src, &dst).expect("скрипт");
        let body = std::fs::read_to_string(&script).expect("чтение");
        assert!(body.contains("copy /Y"));
        assert!(body.contains("new.exe"));
        assert!(body.contains("DCTools-rust.exe"));
        assert!(body.contains("start \"\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn binary_update_script_actually_replaces_file() {
        let dir =
            std::env::temp_dir().join(format!("dctools-binary-exec-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("каталог");
        let script = dir.join("apply.cmd");
        let src = dir.join("new.exe");
        let dst = dir.join("DCTools-rust.exe");
        let marker = dir.join("started.txt");
        std::fs::write(&src, b"new-binary").expect("новый файл");
        std::fs::write(&dst, b"old-binary").expect("старый файл");
        write_binary_update_script(&script, &src, &dst).expect("скрипт");
        let body = std::fs::read_to_string(&script).expect("чтение");
        let start_line = "start \"\" \"%DST%\"";
        assert!(body.contains(start_line));
        let test_body = body.replace(
            start_line,
            &format!(">\"{}\" echo started", marker.display()),
        );
        std::fs::write(&script, test_body).expect("тестовый скрипт");
        let status = std::process::Command::new("cmd.exe")
            .arg("/C")
            .arg(&script)
            .status()
            .expect("запуск скрипта");
        assert!(status.success(), "скрипт завершился с ошибкой: {status}");
        assert_eq!(std::fs::read(&dst).expect("цель"), b"new-binary");
        assert!(!src.exists(), "скачанный файл должен быть удалён");
        assert!(marker.exists(), "новая версия должна запускаться");
        assert!(script.exists(), "скрипт остаётся во временной папке");
        let _ = std::fs::remove_dir_all(&dir);
    }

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

    #[test]
    fn installer_name_contains_version_without_counter() {
        assert_eq!(installer_file_name("3.1.0"), "DC-Tools-3.1.0-setup.exe");
        assert_eq!(installer_file_name(" 3.1.0 "), "DC-Tools-3.1.0-setup.exe");
        assert_eq!(
            installer_file_name("3.1.0/test"),
            "DC-Tools-3.1.0_test-setup.exe"
        );
        assert_eq!(installer_file_name(""), DEFAULT_INSTALLER);
    }
}
