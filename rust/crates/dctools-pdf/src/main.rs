//! CLI: распознать коды DataMatrix в PDF и вывести их построчно.

use std::path::PathBuf;
use std::process::ExitCode;

use dctools_pdf::recognize::{bind_pdfium, decode_pdf_codes};

const HELP: &str = "\
dctools-pdf <файл.pdf> [--dpi 300] [--pdfium путь] [--csv]

Распознаёт DataMatrix-коды на страницах PDF через pdfium + rxing.
--csv      вывод в формате CSV (колонка `Код`)
--dpi N    плотность рендера страниц (по умолчанию 300)
--pdfium   путь к pdfium.dll (или переменная DCTOOLS_PDFIUM)

Код возврата: 0 — коды найдены, 1 — кодов нет, 2 — ошибка аргументов,
3 — ошибка чтения PDF/библиотеки.";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(file) = args.next() else {
        eprintln!("{HELP}");
        return ExitCode::from(2);
    };

    let mut dpi = 300u32;
    let mut csv = false;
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
            "--csv" => csv = true,
            other => {
                eprintln!("неизвестный аргумент: {other}\n\n{HELP}");
                return ExitCode::from(2);
            }
        }
    }

    let pdfium = match bind_pdfium(&library) {
        Ok(bound) => bound,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(3);
        }
    };

    let pages = match decode_pdf_codes(&pdfium, PathBuf::from(&file).as_path(), dpi) {
        Ok(pages) => pages,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::from(3);
        }
    };

    let mut total = 0usize;
    if csv {
        println!("Код");
    }
    for page in pages {
        for code in page.codes {
            println!("{code}");
            total += 1;
        }
    }
    eprintln!("кодов найдено: {total}");
    if total == 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
