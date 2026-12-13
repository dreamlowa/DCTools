//! Приём кодов маркировки со сканера через COM-порт.

use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use thiserror::Error;

mod diagnostics;

pub use diagnostics::collect_diagnostic;
pub use serialport::SerialPortInfo;

/// Порт по умолчанию, как в Python-версии.
pub const DEFAULT_BAUD: u32 = 9600;

#[derive(Debug, Error)]
pub enum ScanError {
    #[error("не удалось открыть {port}: {message}")]
    Open { port: String, message: String },
    #[error("ошибка чтения: {0}")]
    Read(String),
}

/// Список доступных COM-портов.
#[must_use]
pub fn available_ports() -> Vec<SerialPortInfo> {
    serialport::available_ports().unwrap_or_default()
}

/// Вынимает готовые коды из буфера: строка завершается `\r` или `\n`.
///
/// Возвращает коды без завершающих переводов строки; пустые строки
/// пропускаются.
#[must_use]
pub fn extract_codes(buffer: &mut Vec<u8>) -> Vec<String> {
    let mut codes = Vec::new();
    let mut start = 0usize;
    for index in 0..buffer.len() {
        if buffer[index] == b'\r' || buffer[index] == b'\n' {
            if index > start {
                let raw = &buffer[start..index];
                if let Ok(text) = std::str::from_utf8(raw) {
                    let code = text.trim();
                    if !code.is_empty() {
                        codes.push(code.to_string());
                    }
                }
            }
            start = index + 1;
        }
    }
    if start > 0 {
        buffer.drain(..start);
    }
    codes
}

/// Читающий поток сканера; останавливается через [`SerialScanner::stop`].
pub struct SerialScanner {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl SerialScanner {
    /// Открывает порт и запускает чтение в фоне.
    ///
    /// Коды приходят построчно в `sender`; ошибка чтения приходит один раз
    /// и завершает поток.
    pub fn start(
        port: &str,
        baud: u32,
        sender: Sender<Result<String, String>>,
    ) -> Result<Self, ScanError> {
        let mut serial = serialport::new(port, baud)
            .timeout(Duration::from_millis(200))
            .open()
            .map_err(|err| ScanError::Open {
                port: port.to_string(),
                message: err.to_string(),
            })?;

        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            let mut buffer: Vec<u8> = Vec::new();
            let mut chunk = [0u8; 512];
            while !thread_stop.load(Ordering::Relaxed) {
                match serial.read(&mut chunk) {
                    Ok(0) => std::thread::sleep(Duration::from_millis(50)),
                    Ok(read) => {
                        buffer.extend_from_slice(&chunk[..read]);
                        for code in extract_codes(&mut buffer) {
                            if sender.send(Ok(code)).is_err() {
                                return;
                            }
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::TimedOut => {}
                    Err(err) => {
                        let _ = sender.send(Err(err.to_string()));
                        return;
                    }
                }
            }
        });

        Ok(Self {
            stop,
            handle: Some(handle),
        })
    }

    /// Останавливает чтение и дожидается потока.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_crlf_and_lf() {
        let mut buffer = b"010880334803571821A\r\n010880334803571821B\npar".to_vec();
        let codes = extract_codes(&mut buffer);
        assert_eq!(codes.len(), 2);
        assert_eq!(codes[0], "010880334803571821A");
        assert_eq!(codes[1], "010880334803571821B");
        assert_eq!(buffer, b"par");
    }

    #[test]
    fn keeps_partial_line_in_buffer() {
        let mut buffer = b"code".to_vec();
        assert!(extract_codes(&mut buffer).is_empty());
        assert_eq!(buffer, b"code");
        buffer.extend_from_slice(b"\r");
        assert_eq!(extract_codes(&mut buffer), vec!["code".to_string()]);
        assert!(buffer.is_empty());
    }

    #[test]
    fn skips_empty_lines_and_trims() {
        let mut buffer = b"\r\n  \n 0100880334803571 \r\n".to_vec();
        assert_eq!(
            extract_codes(&mut buffer),
            vec!["0100880334803571".to_string()]
        );
    }

    #[test]
    fn keeps_gs_separators() {
        let mut buffer = b"01X\x1d91Y\r".to_vec();
        assert_eq!(extract_codes(&mut buffer), vec!["01X\u{1d}91Y".to_string()]);
    }
}
