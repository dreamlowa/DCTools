//! Обратная связь DCTools: отчёт в MAX и на собственный сервер.
//!
//! Порт `feedback.py`: текст отчёта, проверка вложений, multipart-загрузка
//! и отправка сообщения ботом MAX.

pub mod max;

pub use max::{
    MAX_ATTACHMENTS, MaxClient, TEXT_LIMIT, attachment_kind, build_report, validate_attachments,
};
