//! Автообновление DCTools: разбор `update.json`, сравнение версий.

pub mod download;
pub mod version;

pub use download::{
    DownloadError, DownloadResult, download_update, download_update_with_control,
    install_replacement, looks_like_exe,
};
pub use version::{UpdateCheck, UpdateInfo, Version, is_newer, parse_update_json};

pub mod error {
    use thiserror::Error;

    #[derive(Debug, Error, PartialEq, Eq)]
    pub enum UpdateError {
        #[error("неверный номер версии: {0}")]
        BadVersion(String),
        #[error("не удалось разобрать update.json: {0}")]
        BadJson(String),
        #[error("в update.json нет поля {0}")]
        MissingField(&'static str),
    }
}
