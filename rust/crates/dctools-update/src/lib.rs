//! Автообновление DCTools: разбор `update.json`, сравнение версий.

pub mod version;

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
