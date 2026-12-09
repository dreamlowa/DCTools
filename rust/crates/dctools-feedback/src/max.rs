//! Клиент MAX: загрузка вложений и отправка сообщений.

use std::path::Path;

use thiserror::Error;

/// Базовый адрес API MAX.
pub const MAX_API: &str = "https://platform-api2.max.ru";
/// Максимум вложений в одном отчёте.
pub const MAX_ATTACHMENTS: usize = 12;
/// Ограничение текста сообщения.
pub const TEXT_LIMIT: usize = 4000;

const IMAGE_SUFFIXES: &[&str] = &["jpg", "jpeg", "png", "gif", "tif", "tiff", "bmp", "heic"];
const IMAGE_LIMIT_BYTES: u64 = 50 * 1024 * 1024;
const FILE_LIMIT_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum FeedbackError {
    #[error("не задан токен бота MAX")]
    NoToken,
    #[error("не задан ID получателя в MAX")]
    NoRecipient,
    #[error("{0}")]
    Invalid(String),
    #[error("ошибка сети: {0}")]
    Network(String),
    #[error("MAX ответил ошибкой: {0}")]
    Api(String),
    #[error("вложение не читается: {0}")]
    Io(String),
}

/// Текст отчёта: тема, версия, контакт и описание.
#[must_use]
pub fn build_report(topic: &str, description: &str, contact: &str, app_version: &str) -> String {
    let mut lines = vec![
        format!("Тема: {topic}"),
        format!("Версия программы: {app_version}"),
    ];
    if !contact.trim().is_empty() {
        lines.push(format!("Контакт: {}", contact.trim()));
    }
    lines.push(String::new());
    lines.push(description.trim().to_string());
    let text = lines.join("\n");
    let text = text.trim().to_string();
    text.chars().take(TEXT_LIMIT).collect()
}

/// Тип вложения для MAX: `image` или `file`.
#[must_use]
pub fn attachment_kind(path: &Path) -> &'static str {
    let suffix = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if IMAGE_SUFFIXES.contains(&suffix.as_str()) {
        "image"
    } else {
        "file"
    }
}

/// Проверяет вложения по правилам MAX и возвращает список проблем.
#[must_use]
pub fn validate_attachments(paths: &[std::path::PathBuf]) -> Vec<String> {
    let mut problems = Vec::new();
    if paths.len() > MAX_ATTACHMENTS {
        problems.push(format!(
            "Слишком много вложений: {} (MAX принимает не больше {MAX_ATTACHMENTS}).",
            paths.len()
        ));
    }
    for path in paths {
        let Ok(meta) = std::fs::metadata(path) else {
            problems.push(format!("Файл не найден: {}", path.display()));
            continue;
        };
        let size = meta.len();
        let kind = attachment_kind(path);
        let limit = if kind == "image" {
            IMAGE_LIMIT_BYTES
        } else {
            FILE_LIMIT_BYTES
        };
        if size > limit {
            problems.push(format!(
                "{}: {:.1} МБ — больше лимита MAX ({} МБ).",
                path.file_name().unwrap_or_default().to_string_lossy(),
                size as f64 / 1024.0 / 1024.0,
                limit / (1024 * 1024)
            ));
        }
        let name_len = path
            .file_name()
            .map(|name| name.to_string_lossy().chars().count())
            .unwrap_or(0);
        if name_len > 200 {
            problems.push(format!(
                "{}: имя длиннее 200 символов.",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
    }
    problems
}

/// Собирает multipart-тело для загрузки файла.
pub(crate) fn multipart_body(path: &Path, boundary: &str) -> Result<Vec<u8>, FeedbackError> {
    let content = std::fs::read(path).map_err(|err| FeedbackError::Io(err.to_string()))?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let mime = if attachment_kind(path) == "image" {
        "image/jpeg"
    } else {
        "application/octet-stream"
    };

    let mut body = Vec::with_capacity(content.len() + 256);
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"data\"; filename=\"{name}\"\r\n")
            .as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {mime}\r\n\r\n").as_bytes());
    body.extend_from_slice(&content);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok(body)
}

/// Клиент бота MAX.
#[derive(Debug, Clone)]
pub struct MaxClient {
    token: String,
    user_id: String,
    api: String,
}

impl MaxClient {
    /// Создаёт клиент; токен и получатель проверяются заранее.
    pub fn new(token: &str, user_id: &str) -> Result<Self, FeedbackError> {
        let token = token.trim().to_string();
        let user_id = user_id.trim().to_string();
        if token.is_empty() {
            return Err(FeedbackError::NoToken);
        }
        if user_id.is_empty() {
            return Err(FeedbackError::NoRecipient);
        }
        Ok(Self {
            token,
            user_id,
            api: MAX_API.to_string(),
        })
    }

    /// Отправляет текст и вложения, возвращая число сообщений.
    pub fn send_feedback(
        &self,
        text: &str,
        paths: &[std::path::PathBuf],
        mut progress: impl FnMut(String),
    ) -> Result<usize, FeedbackError> {
        let problems = validate_attachments(paths);
        if !problems.is_empty() {
            return Err(FeedbackError::Invalid(problems.join("\n")));
        }

        let images: Vec<&std::path::PathBuf> = paths
            .iter()
            .filter(|path| attachment_kind(path) == "image")
            .collect();
        let documents: Vec<&std::path::PathBuf> = paths
            .iter()
            .filter(|path| attachment_kind(path) != "image")
            .collect();

        let mut image_attachments = Vec::new();
        for (index, path) in images.iter().enumerate() {
            progress(format!(
                "Загрузка изображения {} из {}: {}",
                index + 1,
                images.len(),
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
            let (kind, token) = self.upload_attachment(path)?;
            image_attachments.push(serde_json::json!({
                "type": kind,
                "payload": {"token": token}
            }));
        }

        progress("Отправка сообщения…".to_string());
        self.send_message(
            text,
            if image_attachments.is_empty() {
                None
            } else {
                Some(image_attachments)
            },
        )?;
        let mut sent = 1;

        for (index, path) in documents.iter().enumerate() {
            progress(format!(
                "Загрузка документа {} из {}: {}",
                index + 1,
                documents.len(),
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
            let (kind, token) = self.upload_attachment(path)?;
            std::thread::sleep(std::time::Duration::from_millis(600));
            self.send_message(
                &format!(
                    "Вложение к сообщению об ошибке: {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                Some(vec![serde_json::json!({
                    "type": kind,
                    "payload": {"token": token}
                })]),
            )?;
            sent += 1;
        }
        Ok(sent)
    }

    fn upload_attachment(&self, path: &Path) -> Result<(String, String), FeedbackError> {
        let kind = attachment_kind(path);
        let upload: serde_json::Value = self.request_json(
            ureq::http::Method::POST,
            &format!("{}/uploads?type={kind}", self.api),
            None,
            None,
        )?;
        let url = upload
            .get("url")
            .and_then(|value| value.as_str())
            .ok_or_else(|| FeedbackError::Api(format!("MAX не выдал адрес загрузки: {upload}")))?;

        let boundary = format!(
            "----DCTools{:x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let body = multipart_body(path, &boundary)?;
        let uploaded: serde_json::Value = self.request_json(
            ureq::http::Method::POST,
            url,
            Some((&boundary, &body)),
            None,
        )?;
        let token = find_token(&uploaded).ok_or_else(|| {
            FeedbackError::Api(format!("MAX не вернул токен вложения: {uploaded}"))
        })?;
        Ok((kind.to_string(), token))
    }

    fn send_message(
        &self,
        text: &str,
        attachments: Option<Vec<serde_json::Value>>,
    ) -> Result<(), FeedbackError> {
        let mut payload =
            serde_json::json!({"text": text.chars().take(TEXT_LIMIT).collect::<String>()});
        if let Some(attachments) = attachments {
            payload["attachments"] = serde_json::Value::Array(attachments);
        }
        let body =
            serde_json::to_vec(&payload).map_err(|err| FeedbackError::Api(err.to_string()))?;
        let encoded_user = urlencode(&self.user_id);
        let _: serde_json::Value = self.request_json(
            ureq::http::Method::POST,
            &format!("{}/messages?user_id={encoded_user}", self.api),
            None,
            Some(&body),
        )?;
        Ok(())
    }

    fn request_json(
        &self,
        method: ureq::http::Method,
        url: &str,
        multipart: Option<(&str, &[u8])>,
        json: Option<&[u8]>,
    ) -> Result<serde_json::Value, FeedbackError> {
        let mut request = ureq::http::Request::builder()
            .method(method)
            .uri(url)
            .header("Authorization", format!("Bearer {}", self.token));
        let body: Vec<u8> = if let Some((boundary, data)) = multipart {
            request = request.header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            );
            data.to_vec()
        } else if let Some(data) = json {
            request = request.header("Content-Type", "application/json");
            data.to_vec()
        } else {
            Vec::new()
        };
        let request = request
            .body(body)
            .map_err(|err| FeedbackError::Network(err.to_string()))?;

        let mut response = match ureq::run(request) {
            Ok(response) => response,
            Err(ureq::Error::StatusCode(code)) => {
                return Err(FeedbackError::Api(format!("HTTP {code}")));
            }
            Err(err) => return Err(FeedbackError::Network(err.to_string())),
        };
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|err| FeedbackError::Network(err.to_string()))?;
        serde_json::from_str(&text).map_err(|err| FeedbackError::Api(format!("{err}: {text}")))
    }
}

fn find_token(payload: &serde_json::Value) -> Option<String> {
    match payload {
        serde_json::Value::Object(map) => map.iter().find_map(|(key, value)| {
            if key == "token" {
                value.as_str().map(ToString::to_string)
            } else {
                find_token(value)
            }
        }),
        serde_json::Value::Array(items) => items.iter().find_map(find_token),
        _ => None,
    }
}

fn urlencode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_contains_topic_and_version() {
        let text = build_report("Ошибка", "   не сохраняется  ", "  +7999 ", "1.9.94");
        assert!(text.starts_with("Тема: Ошибка"));
        assert!(text.contains("Версия программы: 1.9.94"));
        assert!(text.contains("Контакт: +7999"));
        assert!(text.ends_with("не сохраняется"));
    }

    #[test]
    fn report_is_limited() {
        let text = build_report("t", &"a".repeat(10_000), "", "1");
        assert_eq!(text.chars().count(), TEXT_LIMIT);
    }

    #[test]
    fn kinds_by_extension() {
        assert_eq!(attachment_kind(Path::new("a.PNG")), "image");
        assert_eq!(attachment_kind(Path::new("a.pdf")), "file");
        assert_eq!(attachment_kind(Path::new("noext")), "file");
    }

    #[test]
    fn missing_file_reported() {
        let problems = validate_attachments(&[std::path::PathBuf::from("нет-такого-файла.pdf")]);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("не найден"));
    }

    #[test]
    fn multipart_has_boundary_and_name() {
        let dir = std::env::temp_dir().join(format!("dctools-feedback-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("папка");
        let file = dir.join("скрин.png");
        std::fs::write(&file, b"data").expect("файл");
        let body = multipart_body(&file, "BOUND").expect("multipart");
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("--BOUND"));
        assert!(text.contains("filename=\"скрин.png\""));
        assert!(text.contains("image/jpeg"));
        assert!(text.contains("data"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn client_requires_token_and_recipient() {
        assert!(matches!(
            MaxClient::new("", "1"),
            Err(FeedbackError::NoToken)
        ));
        assert!(matches!(
            MaxClient::new("t", " "),
            Err(FeedbackError::NoRecipient)
        ));
        assert!(MaxClient::new("t", "1").is_ok());
    }
}
