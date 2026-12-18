//! Чистая логика DCTools без UI и без побочных эффектов.
//!
//! Перенесена из Python-модулей `converter_utils` и `label_dates`,
//! чтобы одинаковые правила работали и в Rust-версии, и в тестах.

pub mod codes;
pub mod convert;
pub mod csv;
pub mod dates;
pub mod gs1;
pub mod gs1_ai;

pub use codes::{
    CodeReport, is_zint_compatible, parse_csv_codes, split_zint_compatible,
    validate_code_structure, validate_codes,
};
pub use convert::{
    csv_to_html, csv_to_text, html_to_text, markdown_to_text, parse_csv_rows, txt_to_html,
};
pub use csv::{CsvError, Separator, write_codes_csv};
pub use dates::{
    DateFormat, DateProblem, normalize_date, parse_date, validate_date, validate_date_today,
};
pub use gs1::{Gs1Error, check_digit, with_check_digit};
pub use gs1_ai::{
    FULL_CODE_MIN_SIDE_MM, GS, code_identification, describe_ais, is_code_truncated,
    normalize_separators, to_zint_data, zint_data_for_label, zint_data_problem, zint_from_short,
};
