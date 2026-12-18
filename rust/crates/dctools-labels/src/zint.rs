//! Вызов `zint.exe` для отрисовки DataMatrix.

use std::path::{Path, PathBuf};
use std::process::Command;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ZintError {
    #[error("zint.exe не найден")]
    NotFound,
    #[error("не удалось запустить zint: {0}")]
    Spawn(String),
    #[error("zint вернул код {code}: {message}")]
    Failed { code: i32, message: String },
    #[error("zint не создал файл {0}")]
    NoOutput(String),
}

/// Внешний zint: путь к exe и запуск отрисовки.
#[derive(Debug, Clone)]
pub struct Zint {
    exe: PathBuf,
}

impl Zint {
    /// Создаёт обёртку для конкретного exe.
    #[must_use]
    pub fn new(exe: impl Into<PathBuf>) -> Self {
        Self { exe: exe.into() }
    }

    /// Ищет zint.exe: явный путь, переменная `DCTOOLS_ZINT`, папка программы,
    /// корень репозитория, затем стандартные места установки и `PATH`.
    #[must_use]
    pub fn find(explicit: Option<&Path>) -> Option<Self> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(path) = explicit {
            candidates.push(path.to_path_buf());
        }
        if let Some(path) = std::env::var_os("DCTOOLS_ZINT") {
            candidates.push(PathBuf::from(path));
        }
        if let Ok(current) = std::env::current_exe()
            && let Some(dir) = current.parent()
        {
            candidates.push(dir.join("zint.exe"));
        }
        candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../zint.exe"));
        candidates.push(PathBuf::from(r"C:\Program Files\Zint\zint.exe"));
        candidates.push(PathBuf::from(r"C:\Program Files (x86)\Zint\zint.exe"));
        candidates.push(PathBuf::from("zint.exe"));

        candidates
            .into_iter()
            .find(|path| path.is_file())
            .map(Self::new)
    }

    #[must_use]
    pub fn exe(&self) -> &Path {
        &self.exe
    }

    /// Рисует DataMatrix в PNG. `zint_data` — строка в формате `[01]…[21]…`.
    ///
    /// `scale` — размер модуля в пикселях (как `--scale` в CLI).
    pub fn render_datamatrix(
        &self,
        zint_data: &str,
        output: &Path,
        scale: u32,
    ) -> Result<(), ZintError> {
        let mut command = Command::new(&self.exe);
        command.args([
            "-b",
            "DATAMATRIX",
            "--gs1",
            "--gssep",
            "--square",
            &format!("--scale={scale}"),
            "-d",
            zint_data,
            "-o",
        ]);
        command.arg(output);
        self.run(&mut command, output)
    }

    /// Рисует DataMatrix в SVG (векторный путь) без растрового растра.
    /// Тихая зона zint (`--quietzones`) равна ровно одному модулю по периметру.
    pub fn render_datamatrix_svg(&self, zint_data: &str, output: &Path) -> Result<(), ZintError> {
        let mut command = Command::new(&self.exe);
        command.args([
            "-b",
            "DATAMATRIX",
            "--gs1",
            "--gssep",
            "--square",
            "--quietzones",
            "-d",
            zint_data,
            "-o",
        ]);
        command.arg(output);
        self.run(&mut command, output)
    }

    fn run(&self, command: &mut Command, output: &Path) -> Result<(), ZintError> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }

        let result = command
            .output()
            .map_err(|err| ZintError::Spawn(err.to_string()))?;
        if !result.status.success() {
            let message = String::from_utf8_lossy(&result.stderr).trim().to_string();
            return Err(ZintError::Failed {
                code: result.status.code().unwrap_or(-1),
                message,
            });
        }
        if !output.is_file() {
            return Err(ZintError::NoOutput(output.display().to_string()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_datamatrix_png() {
        let Some(zint) = Zint::find(None) else {
            eprintln!("zint.exe не найден — тест пропущен");
            return;
        };
        let dir = std::env::temp_dir().join(format!("dctools-labels-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("временная папка");
        let png = dir.join("dm.png");
        let data = "[01]08803348035718[21]ABC123[91]KEY[92]SIG";
        zint.render_datamatrix(data, &png, 4).expect("отрисовка");
        let size = std::fs::metadata(&png).expect("файл создан").len();
        assert!(size > 100, "png подозрительно маленький: {size}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn renders_datamatrix_svg() {
        let Some(zint) = Zint::find(None) else {
            eprintln!("zint.exe не найден — тест пропущен");
            return;
        };
        let dir = std::env::temp_dir().join(format!("dctools-labels-svg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("временная папка");
        let svg = dir.join("dm.svg");
        let data = "[01]08803348035718[21]ABC123[91]KEY[92]SIG";
        zint.render_datamatrix_svg(data, &svg).expect("отрисовка");
        let text = std::fs::read_to_string(&svg).expect("файл создан");
        assert!(text.contains("<svg"));
        assert!(text.contains("<path"));
        assert!(
            text.contains("M2 2"),
            "тихая зона должна быть в один модуль"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
