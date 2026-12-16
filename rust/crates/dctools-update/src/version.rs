//! Версии и содержимое `update.json`.

use serde::Deserialize;

use crate::error::UpdateError;

/// Версия вида `1.9.95` (major.minor.patch).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    /// Разбирает строку `1.9.95`; лишние части игнорируются.
    pub fn parse(text: &str) -> Result<Self, UpdateError> {
        let trimmed = text.trim().trim_start_matches('v');
        let mut parts = trimmed.split('.');
        let mut next = |name: &str| -> Result<u32, UpdateError> {
            parts
                .next()
                .and_then(|part| {
                    part.chars()
                        .take_while(char::is_ascii_digit)
                        .collect::<String>()
                        .parse()
                        .ok()
                })
                .ok_or_else(|| UpdateError::BadVersion(format!("{text} ({name})")))
        };
        let major = next("major")?;
        let minor = next("minor")?;
        let patch = next("patch")?;
        Ok(Self {
            major,
            minor,
            patch,
        })
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Содержимое `update.json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    #[serde(default)]
    pub notes: String,
    /// Канал обновления: пусто/`release` — установщик, `binary` — готовая EXE.
    #[serde(default)]
    pub kind: String,
    /// Идентификатор бинарной сборки (например, `20261216-143000`).
    #[serde(default)]
    pub build: String,
}

/// Итог проверки: нужно ли обновляться.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCheck {
    pub current: Version,
    pub remote: Version,
    pub download_url: String,
    pub notes: String,
    pub kind: String,
    pub build: String,
}

impl UpdateCheck {
    #[must_use]
    pub fn is_newer(&self) -> bool {
        self.remote > self.current
    }
}

/// Сравнивает текущую версию с `update.json`.
pub fn is_newer(current: &str, remote: &str) -> Result<bool, UpdateError> {
    Ok(Version::parse(remote)? > Version::parse(current)?)
}

/// Разбирает `update.json` и сравнивает с текущей версией.
pub fn parse_update_json(current: &str, json: &str) -> Result<UpdateCheck, UpdateError> {
    let info: UpdateInfo =
        serde_json::from_str(json).map_err(|err| UpdateError::BadJson(err.to_string()))?;
    if info.version.trim().is_empty() {
        return Err(UpdateError::MissingField("version"));
    }
    if info.url.trim().is_empty() {
        return Err(UpdateError::MissingField("url"));
    }
    Ok(UpdateCheck {
        current: Version::parse(current)?,
        remote: Version::parse(&info.version)?,
        download_url: info.url,
        notes: info.notes,
        kind: info.kind,
        build: info.build,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(
            Version::parse("1.9.95").unwrap(),
            Version {
                major: 1,
                minor: 9,
                patch: 95
            }
        );
        assert_eq!(Version::parse(" v2.0.0 ").unwrap().major, 2);
        assert!(Version::parse("1.9").is_err());
        assert!(Version::parse("abc").is_err());
    }

    #[test]
    fn compares_numerically() {
        assert!(is_newer("1.9.94", "1.9.95").unwrap());
        assert!(!is_newer("1.9.95", "1.9.95").unwrap());
        assert!(is_newer("1.9.9", "1.9.10").unwrap());
        assert!(!is_newer("2.0.0", "1.99.99").unwrap());
    }

    #[test]
    fn parses_update_json() {
        let json = r#"{"version":"1.9.95","url":"https://example/DCTools.exe","notes":"размеры"}"#;
        let check = parse_update_json("1.9.94", json).unwrap();
        assert!(check.is_newer());
        assert_eq!(check.download_url, "https://example/DCTools.exe");
        assert_eq!(check.notes, "размеры");
    }

    #[test]
    fn parses_binary_channel_fields() {
        let json = r#"{"kind":"binary","version":"2.0.7","build":"20261216-143000","url":"https://example/DCTools-rust.exe","notes":"пункт"}"#;
        let check = parse_update_json("2.0.7", json).unwrap();
        assert_eq!(check.kind, "binary");
        assert_eq!(check.build, "20261216-143000");
        assert_eq!(check.download_url, "https://example/DCTools-rust.exe");
    }

    #[test]
    fn same_version_is_not_newer() {
        let json = r#"{"version":"1.9.95","url":"u"}"#;
        assert!(!parse_update_json("1.9.95", json).unwrap().is_newer());
    }

    #[test]
    fn rejects_broken_json() {
        assert!(parse_update_json("1.0.0", "не json").is_err());
        assert!(parse_update_json("1.0.0", r#"{"version":"","url":"u"}"#).is_err());
        assert!(parse_update_json("1.0.0", r#"{"version":"1.1.0"}"#).is_err());
    }
}
