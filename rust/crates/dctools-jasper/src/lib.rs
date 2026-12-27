//! Рендер этикеток по Jasper-шаблонам (`templates/jasperreports/*.jrxml`).
//!
//! Шаблоны компилируются и заполняются Java-мостом `dctools-jasper.jar`
//! (JasperReports 6.20): приложение не линкует Java и работает без него —
//! просто сообщает, что движок Jasper недоступен, и остаётся на встроенной
//! вёрстке. DataMatrix по-прежнему рисует zint, а мост вставляет PNG в
//! параметр `datamatrix`.

use std::path::{Path, PathBuf};
use std::process::Command;

use dctools_labels::{LabelItem, Zint, dm_scale_for};
use thiserror::Error;

/// Размеры, для которых есть готовый шаблон `label-<W>x<H>.jrxml`.
pub const JASPER_SIZES: &[&str] = &[
    "15 × 15", "20 × 20", "25 × 25", "30 × 20", "40 × 30", "43 × 25", "50 × 30", "57 × 40",
    "58 × 40", "58 × 60", "60 × 40", "90 × 60",
];

/// Метка размера для имени шаблона: `30 × 20` → `30x20`.
#[must_use]
pub fn size_key(size: &str) -> String {
    size.replace(' ', "")
        .replace(['×', '*', 'X'], "x")
        .to_lowercase()
}

/// Имя файла шаблона для размера: `30x20` → `label-30x20.jrxml`.
#[must_use]
pub fn template_file(size: &str) -> String {
    format!("label-{}.jrxml", size_key(size))
}

#[derive(Debug, Error)]
pub enum JasperError {
    #[error("Java не найдена (нужен JRE 17+ для JasperReports)")]
    NoJava,
    #[error("не найден dctools-jasper.jar")]
    NoBridge,
    #[error("не найден шаблон {0}")]
    NoTemplate(String),
    #[error("нет этикеток для PDF")]
    NoItems,
    #[error("не удалось подготовить DataMatrix: {0}")]
    Zint(String),
    #[error("JasperReports завершился с ошибкой: {0}")]
    Failed(String),
    #[error("не удалось сохранить PDF: {0}")]
    Save(String),
}

/// Найденные Java, мост и папка шаблонов.
#[derive(Debug, Clone)]
pub struct JasperEngine {
    pub java: PathBuf,
    pub jar: PathBuf,
    pub templates_dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct JasperOptions {
    pub show_code: bool,
}

/// Ищет Java в `DCTOOLS_JAVA`, `JAVA_HOME`, рядом с exe и в стандартных местах.
#[must_use]
pub fn find_java() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("DCTOOLS_JAVA") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
        let in_bin = path.join("bin").join(java_exe());
        if in_bin.is_file() {
            return Some(in_bin);
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        candidates.push(PathBuf::from(home).join("bin").join(java_exe()));
    }
    if let Ok(current) = std::env::current_exe()
        && let Some(dir) = current.parent()
    {
        for relative in [
            PathBuf::from("jre").join("bin"),
            PathBuf::from("runtime").join("bin"),
            PathBuf::from("bin"),
            PathBuf::new(),
        ] {
            candidates.push(dir.join(relative).join(java_exe()));
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        candidates.extend(
            std::env::split_paths(&path_var)
                .map(|dir| dir.join(java_exe()))
                .collect::<Vec<_>>(),
        );
    }

    #[cfg(windows)]
    {
        let mut roots: Vec<PathBuf> = vec![
            PathBuf::from(r"C:\Program Files\Java"),
            PathBuf::from(r"C:\Program Files\Eclipse Adoptium"),
            PathBuf::from(r"C:\Program Files\AdoptOpenJDK"),
            PathBuf::from(r"C:\Program Files\Microsoft"),
            PathBuf::from(r"C:\Program Files (x86)\Java"),
            PathBuf::from(r"C:\Program Files\Android\Android Studio\jbr"),
        ];
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let profile = PathBuf::from(profile);
            roots.push(profile.join(".jdks"));
            roots.push(profile.join("java"));
        }
        let mut discovered: Vec<PathBuf> = Vec::new();
        for root in roots {
            if root.join("bin").join(java_exe()).is_file() {
                discovered.push(root.join("bin").join(java_exe()));
                continue;
            }
            if let Ok(entries) = std::fs::read_dir(&root) {
                for entry in entries.flatten() {
                    let candidate = entry.path().join("bin").join(java_exe());
                    if candidate.is_file() {
                        discovered.push(candidate);
                    }
                }
            }
        }
        // Сначала Java 21/17: JasperReports 6.20 проверен на них.
        discovered.sort_by_key(|path| {
            let text = path.to_string_lossy().to_lowercase();
            if text.contains("21") {
                0
            } else if text.contains("17") {
                1
            } else if text.contains("jbr") {
                2
            } else {
                3
            }
        });
        candidates.extend(discovered);
    }

    candidates.into_iter().find(|path| path.is_file())
}

/// Ищет `dctools-jasper.jar` рядом с exe, в `DCTOOLS_JASPER_JAR` и в репозитории.
#[must_use]
pub fn find_bridge() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("DCTOOLS_JASPER_JAR") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(current) = std::env::current_exe()
        && let Some(dir) = current.parent()
    {
        candidates.push(dir.join("jasper").join("dctools-jasper.jar"));
        candidates.push(dir.join("dctools-jasper.jar"));
    }
    let manifest = env!("CARGO_MANIFEST_DIR");
    candidates.push(PathBuf::from(manifest).join("../../../jasper/target/dctools-jasper.jar"));
    candidates.push(PathBuf::from(manifest).join("../../../jasper/dctools-jasper.jar"));
    candidates.into_iter().find(|path| path.is_file())
}

/// Ищет папку шаблонов рядом с exe (`templates/jasperreports`) или в репозитории.
#[must_use]
pub fn find_templates() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("DCTOOLS_JASPER_TEMPLATES") {
        let path = PathBuf::from(explicit);
        if path.is_dir() {
            return Some(path);
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(current) = std::env::current_exe()
        && let Some(dir) = current.parent()
    {
        candidates.push(dir.join("templates").join("jasperreports"));
        candidates.push(dir.join("jasperreports"));
    }
    let manifest = env!("CARGO_MANIFEST_DIR");
    candidates.push(PathBuf::from(manifest).join("../../../templates/jasperreports"));
    candidates.into_iter().find(|path| path.is_dir())
}

impl JasperEngine {
    /// Собирает движок из найденных компонентов; `None`, если чего-то нет.
    #[must_use]
    pub fn detect() -> Option<Self> {
        Some(Self {
            java: find_java()?,
            jar: find_bridge()?,
            templates_dir: find_templates()?,
        })
    }

    /// Проверяет, что движок доступен для указанного размера.
    #[must_use]
    pub fn template_for(&self, size: &str) -> Option<PathBuf> {
        let path = self.templates_dir.join(template_file(size));
        path.is_file().then_some(path)
    }
}

/// Рендерит этикетки шаблоном JasperReports в PDF (страница = размер этикетки).
pub fn generate_jasper_pdf(
    zint: &Zint,
    engine: &JasperEngine,
    items: &[LabelItem],
    output: &Path,
    size: &str,
    options: &JasperOptions,
) -> Result<usize, JasperError> {
    if items.is_empty() {
        return Err(JasperError::NoItems);
    }
    let template = engine
        .template_for(size)
        .ok_or_else(|| JasperError::NoTemplate(template_file(size)))?;
    let label = dctools_labels::LabelSize::parse(size)
        .map_err(|_| JasperError::NoTemplate(size.to_string()))?;

    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let temp = std::env::temp_dir().join(format!(
        "dctools-jasper-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&temp).map_err(|err| JasperError::Save(err.to_string()))?;

    let result = (|| {
        let mut rows = String::new();
        for (index, item) in items.iter().enumerate() {
            let data =
                dctools_core::zint_data_for_label(&item.code, label.width_mm, label.height_mm);
            if let Some(problem) = dctools_core::zint_data_problem(&data) {
                return Err(JasperError::Zint(problem));
            }
            let png = temp.join(format!("{index}.png"));
            zint.render_datamatrix(&data, &png, dm_scale_for(label.width_mm))
                .map_err(|err| JasperError::Zint(err.to_string()))?;
            rows.push_str(&tsv_row(item, &png));
            rows.push('\n');
        }
        let data_path = temp.join("rows.tsv");
        std::fs::write(&data_path, rows).map_err(|err| JasperError::Save(err.to_string()))?;

        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent).map_err(|err| JasperError::Save(err.to_string()))?;
        }
        let _ = std::fs::remove_file(output);

        let mut command = Command::new(&engine.java);
        command
            .arg("-XX:TieredStopAtLevel=1")
            .arg("-jar")
            .arg(&engine.jar)
            .arg("--template")
            .arg(&template)
            .arg("--output")
            .arg(output)
            .arg("--data")
            .arg(&data_path)
            .arg("--show-code")
            .arg(if options.show_code { "true" } else { "false" });
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let result = command
            .output()
            .map_err(|err| JasperError::Failed(err.to_string()))?;
        if !result.status.success() {
            let message = String::from_utf8_lossy(&result.stderr).trim().to_string();
            let message = if message.is_empty() {
                String::from_utf8_lossy(&result.stdout).trim().to_string()
            } else {
                message
            };
            return Err(JasperError::Failed(message));
        }
        let stdout = String::from_utf8_lossy(&result.stdout);
        let pages = stdout
            .lines()
            .find_map(|line| line.trim().strip_prefix("pages="))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(items.len());
        Ok(pages)
    })();

    let _ = std::fs::remove_dir_all(&temp);
    result
}

fn tsv_row(item: &LabelItem, datamatrix: &Path) -> String {
    let clean = |value: &Option<String>| {
        value
            .as_deref()
            .map(|text| text.replace(['\t', '\r', '\n'], " "))
            .unwrap_or_default()
    };
    [
        clean(&item.heading),
        clean(&item.price),
        clean(&item.production_date),
        clean(&item.expiry),
        clean(&item.batch),
        item.code.replace(['\t', '\r', '\n'], " "),
        datamatrix.display().to_string(),
    ]
    .join("\t")
}

fn java_exe() -> &'static str {
    if cfg!(windows) { "java.exe" } else { "java" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_key_and_template_name() {
        assert_eq!(size_key("30 × 20"), "30x20");
        assert_eq!(size_key("58x40"), "58x40");
        assert_eq!(template_file("15 × 15"), "label-15x15.jrxml");
    }

    #[test]
    fn all_jasper_sizes_have_templates_in_repo() {
        let dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../templates/jasperreports");
        for size in JASPER_SIZES {
            let path = dir.join(template_file(size));
            assert!(path.is_file(), "нет шаблона {}", path.display());
        }
    }

    #[test]
    fn renders_real_pdf_when_java_is_available() {
        let Some(engine) = JasperEngine::detect() else {
            eprintln!("Java/Jasper не найдены — тест рендера пропущен");
            return;
        };
        let Some(zint_path) = dctools_labels::Zint::find(None)
            .map(|z| z.exe().to_path_buf())
            .or_else(|| {
                let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../zint.exe");
                repo.is_file().then_some(repo)
            })
        else {
            eprintln!("zint.exe не найден — тест рендера пропущен");
            return;
        };
        let zint = Zint::new(zint_path);
        let output =
            std::env::temp_dir().join(format!("dctools-jasper-test-{}.pdf", std::process::id()));
        let items = vec![
            LabelItem {
                code: "010880334803571821ABC123".to_string(),
                production_date: Some("12.05.2026".to_string()),
                expiry: Some("12.11.2026".to_string()),
                batch: Some("L-042".to_string()),
                ..Default::default()
            },
            LabelItem {
                code: "010880334803571821DEF456".to_string(),
                ..Default::default()
            },
        ];
        let pages = generate_jasper_pdf(
            &zint,
            &engine,
            &items,
            &output,
            "30 × 20",
            &JasperOptions { show_code: true },
        )
        .expect("PDF по Jasper-шаблону");
        assert_eq!(pages, 2);
        assert!(output.is_file());
        let bytes = std::fs::read(&output).expect("файл");
        assert!(bytes.starts_with(b"%PDF"));
        // Регрессия: в shaded-jar без объединения extension-файлов терялся
        // font extension и кириллица выпадала в PDF (Helvetica без глифов).
        let pdf_text = String::from_utf8_lossy(&bytes);
        assert!(
            pdf_text.contains("JetBrainsMono"),
            "шрифт JetBrains Mono не встроен — кириллица пропадёт при печати"
        );
        let _ = std::fs::remove_file(&output);
    }
}
