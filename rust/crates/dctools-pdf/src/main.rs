//! CLI: распознать коды DataMatrix в PDF и вывести их построчно.

use std::path::PathBuf;
use std::process::ExitCode;

use dctools_pdf::codes::{bind_pdfium, decode_pdf_codes};

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(file) = args.next() else {
        eprintln!("использование: dctools-pdf <файл.pdf> [--dpi 300] [--pdfium путь]");
        return ExitCode::from(2);
    };

    let mut dpi = 300u32;
    let mut library = std::env::var_os("DCTOOLS_PDFIUM")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("pdfium.dll"));

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dpi" => {
                if let Some(value) = args.next() {
                    dpi = value.parse().unwrap_or(300);
                }
            }
            "--pdfium" => {
                if let Some(value) = args.next() {
                    library = PathBuf::from(value);
                }
            }
            other => {
                eprintln!("неизвестный аргумент: {other}");
                return ExitCode::from(2);
            }
        }
    }

    let pdfium = match bind_pdfium(&library) {
        Ok(bound) => bound,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };

    match decode_pdf_codes(&pdfium, PathBuf::from(&file).as_path(), dpi) {
        Ok(pages) => {
            let mut total = 0usize;
            for page in pages {
                for code in page.codes {
                    println!("{code}");
                    total += 1;
                }
            }
            eprintln!("кодов найдено: {total}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
