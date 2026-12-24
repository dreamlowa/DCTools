//! Приём кодов маркировки со сканера через COM-порт.

use std::io::{Read, Write};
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

/// Тестовый запрос для кнопки «Отправить тестовый запрос».
pub const TEST_REQUEST: &[u8] = b"VERSION\r\n";

/// Подпись отправляемой тестовой команды (без CR/LF).
pub const TEST_REQUEST_LABEL: &str = "VERSION";

/// Чётность байта COM-порта.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Parity {
    #[default]
    None,
    Even,
    Odd,
}

impl Parity {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Even => "Even",
            Self::Odd => "Odd",
        }
    }
}

/// Управление потоком COM-порта.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlowControl {
    #[default]
    None,
    RtsCts,
    XonXoff,
}

impl FlowControl {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::RtsCts => "RTS/CTS",
            Self::XonXoff => "XON/XOFF",
        }
    }
}

/// Параметры кадра COM-порта (всё, кроме скорости).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameConfig {
    /// 7 или 8 бит данных.
    pub data_bits: u8,
    pub parity: Parity,
    /// 1 или 2 стоп-бита.
    pub stop_bits: u8,
    pub flow: FlowControl,
}

impl Default for FrameConfig {
    fn default() -> Self {
        Self {
            data_bits: 8,
            parity: Parity::None,
            stop_bits: 1,
            flow: FlowControl::None,
        }
    }
}

impl FrameConfig {
    /// Компактная запись кадра: `8N1`, `7E2` и т.п.
    #[must_use]
    pub fn label(self) -> String {
        let parity = match self.parity {
            Parity::None => 'N',
            Parity::Even => 'E',
            Parity::Odd => 'O',
        };
        format!("{}{}{}", self.data_bits, parity, self.stop_bits)
    }
}

fn serial_data_bits(bits: u8) -> serialport::DataBits {
    match bits {
        5 => serialport::DataBits::Five,
        6 => serialport::DataBits::Six,
        7 => serialport::DataBits::Seven,
        _ => serialport::DataBits::Eight,
    }
}

fn serial_parity(parity: Parity) -> serialport::Parity {
    match parity {
        Parity::None => serialport::Parity::None,
        Parity::Even => serialport::Parity::Even,
        Parity::Odd => serialport::Parity::Odd,
    }
}

fn serial_stop_bits(bits: u8) -> serialport::StopBits {
    if bits == 2 {
        serialport::StopBits::Two
    } else {
        serialport::StopBits::One
    }
}

fn serial_flow_control(flow: FlowControl) -> serialport::FlowControl {
    match flow {
        FlowControl::None => serialport::FlowControl::None,
        FlowControl::RtsCts => serialport::FlowControl::Hardware,
        FlowControl::XonXoff => serialport::FlowControl::Software,
    }
}

/// Событие чтения для журнала диагностики.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanEvent {
    /// Сырые байты очередной строки из порта (без завершающего CR/LF).
    /// Сохраняются как есть, включая GS (0x1D) и FNC1 (0xE8).
    Line(Vec<u8>),
    /// Ошибка чтения — поток чтения остановлен.
    Error(String),
}

#[derive(Debug, Error)]
pub enum ScanError {
    #[error("не удалось открыть {port}: {message}")]
    Open { port: String, message: String },
    #[error("ошибка чтения: {0}")]
    Read(String),
    #[error("ошибка записи: {0}")]
    Write(String),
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

/// Вынимает из буфера сырые строки (без завершающих CR/LF).
///
/// В отличие от [`extract_codes`] не проверяет UTF-8 и сохраняет все байты
/// строки (GS 0x1D, FNC1 0xE8 и др.) — для журнала ASCII/HEX.
#[must_use]
pub fn extract_raw_lines(buffer: &mut Vec<u8>) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    let mut start = 0usize;
    for index in 0..buffer.len() {
        if buffer[index] == b'\r' || buffer[index] == b'\n' {
            if index > start {
                lines.push(buffer[start..index].to_vec());
            }
            start = index + 1;
        }
    }
    if start > 0 {
        buffer.drain(..start);
    }
    lines
}

/// Читающий поток сканера; останавливается через [`SerialScanner::stop`].
pub struct SerialScanner {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
    writer: Option<Box<dyn serialport::SerialPort>>,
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
            writer: None,
        })
    }

    /// Открывает порт с параметрами кадра и шлёт сырые строки в `sender`.
    ///
    /// В отличие от [`SerialScanner::start`] строки приходят как есть
    /// (`ScanEvent::Line`), без обрезки и проверки UTF-8 — так журнал видит
    /// GS/FNC1. Поток также умеет писать в порт через [`SerialScanner::write`].
    pub fn start_with_config(
        port: &str,
        baud: u32,
        config: FrameConfig,
        sender: Sender<ScanEvent>,
    ) -> Result<Self, ScanError> {
        let mut serial = serialport::new(port, baud)
            .timeout(Duration::from_millis(200))
            .data_bits(serial_data_bits(config.data_bits))
            .parity(serial_parity(config.parity))
            .stop_bits(serial_stop_bits(config.stop_bits))
            .flow_control(serial_flow_control(config.flow))
            .open()
            .map_err(|err| ScanError::Open {
                port: port.to_string(),
                message: err.to_string(),
            })?;
        let writer = serial.try_clone().ok();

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
                        for line in extract_raw_lines(&mut buffer) {
                            if sender.send(ScanEvent::Line(line)).is_err() {
                                return;
                            }
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::TimedOut => {}
                    Err(err) => {
                        let _ = sender.send(ScanEvent::Error(err.to_string()));
                        return;
                    }
                }
            }
        });

        Ok(Self {
            stop,
            handle: Some(handle),
            writer,
        })
    }

    /// Пишет байты в открытый порт (например, тестовый запрос).
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), ScanError> {
        let Some(writer) = self.writer.as_mut() else {
            return Err(ScanError::Write("порт недоступен для записи".to_string()));
        };
        writer
            .write_all(bytes)
            .and_then(|()| writer.flush())
            .map_err(|err| ScanError::Write(err.to_string()))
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

    #[test]
    fn raw_lines_keep_control_bytes() {
        let mut buffer = b"01X\x1d91Y\r\n01A\xe892B\npar".to_vec();
        let lines = extract_raw_lines(&mut buffer);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], b"01X\x1d91Y");
        assert_eq!(lines[1], b"01A\xe892B");
        assert_eq!(buffer, b"par");
    }

    #[test]
    fn frame_label_is_compact() {
        assert_eq!(FrameConfig::default().label(), "8N1");
        let frame = FrameConfig {
            data_bits: 7,
            parity: Parity::Even,
            stop_bits: 2,
            flow: FlowControl::RtsCts,
        };
        assert_eq!(frame.label(), "7E2");
        assert_eq!(Parity::Odd.label(), "Odd");
        assert_eq!(FlowControl::XonXoff.label(), "XON/XOFF");
    }
}
