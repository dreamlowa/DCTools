//! Чтение списка кодов из CSV-текста и проверка структуры кодов.
//!
//! Порт `converter.parse_csv_codes`, `validate_code_structure`, `validate_codes`.

use crate::gs1::check_digit;
use crate::gs1_ai::{GS, normalize_separators};

/// Достаёт полные коды маркировки: одна строка — один код.
///
/// Запятая разделителем не считается (в серийных номерах она допустима),
/// обрамляющие кавычки снимаются, разделители GS нормализуются.
pub fn parse_csv_codes(csv_text: &str) -> Vec<String> {
    csv_text
        .lines()
        .filter_map(|raw| {
            let mut cell = raw.trim().to_string();
            if cell.is_empty() {
                return None;
            }
            if cell.len() >= 2 && cell.starts_with('"') && cell.ends_with('"') {
                cell = cell[1..cell.len() - 1].to_string();
            }
            let cell = cell.replace("\\x1d", &GS.to_string());
            let cell = normalize_separators(&cell);
            if cell.trim().is_empty() {
                None
            } else {
                Some(cell)
            }
        })
        .collect()
}

/// Код, который zint примет в режиме GS1: печатный ASCII и разделитель GS.
///
/// Строки с кириллицей (например, заголовок CSV «Код маркировки») zint
/// отклоняет с ошибкой 250, поэтому их отбрасываем до генерации.
#[must_use]
pub fn is_zint_compatible(code: &str) -> bool {
    !code.is_empty()
        && code.chars().all(|c| {
            let value = c as u32;
            value == 0x1d || (0x20..=0x7e).contains(&value)
        })
}

/// Делит коды на пригодные для zint и отброшенные.
#[must_use]
pub fn split_zint_compatible(codes: Vec<String>) -> (Vec<String>, Vec<String>) {
    let mut valid = Vec::new();
    let mut skipped = Vec::new();
    for code in codes {
        if is_zint_compatible(&code) {
            valid.push(code);
        } else {
            skipped.push(code);
        }
    }
    (valid, skipped)
}

/// Проблемы структуры одного кода (пустой список — код корректен).
pub fn validate_code_structure(code: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if code.is_empty() {
        return vec!["пустой код".to_string()];
    }

    let parts: Vec<&str> = code.split(GS).collect();

    let (gtin, rest) = match code.strip_prefix("01") {
        Some(stripped) => {
            let take = stripped.chars().take(14).collect::<String>();
            let rest: String = stripped.chars().skip(14).collect();
            (take, rest)
        }
        None => (String::new(), code.to_string()),
    };

    if gtin.chars().count() != 14 || !gtin.chars().all(|c| c.is_ascii_digit()) {
        problems.push(format!(
            "GTIN должен быть 14 цифр, получено {}: {gtin:?}",
            gtin.chars().count()
        ));
    } else if !gtin_checksum_ok(&gtin) {
        problems.push(format!("неверная контрольная цифра GTIN: {gtin}"));
    }

    match rest.strip_prefix("21") {
        Some(after_serial) => {
            let serial = after_serial.split(GS).next().unwrap_or("");
            if serial.is_empty() {
                problems.push("пустой серийный номер (AI 21)".to_string());
            } else if serial.chars().count() > 20 {
                problems.push(format!(
                    "серийный номер слишком длинный: {} симв. (макс. 20)",
                    serial.chars().count()
                ));
            }
        }
        None => problems.push("нет серийного номера (AI 21)".to_string()),
    }

    let has91 = parts.iter().any(|p| p.starts_with("91"));
    let has92 = parts.iter().any(|p| p.starts_with("92"));
    if !has91 {
        problems.push("нет криптоключа (AI 91)".to_string());
    }
    if !has92 {
        problems.push("нет цифровой подписи (AI 92)".to_string());
    }

    problems
}

/// Отчёт по коду: позиция, сам код, проблемы и признак повтора.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeReport {
    pub index: usize,
    pub code: String,
    pub problems: Vec<String>,
    pub is_duplicate: bool,
}

/// Проверяет список кодов; дубликат отмечается отдельной проблемой.
pub fn validate_codes(codes: &[String]) -> Vec<CodeReport> {
    let mut seen = std::collections::HashSet::new();
    codes
        .iter()
        .enumerate()
        .map(|(pos, code)| {
            let mut problems = validate_code_structure(code);
            let is_duplicate = !seen.insert(code.as_str());
            if is_duplicate {
                problems.insert(0, "дубликат кода".to_string());
            }
            CodeReport {
                index: pos + 1,
                code: code.clone(),
                problems,
                is_duplicate,
            }
        })
        .collect()
}

fn gtin_checksum_ok(gtin: &str) -> bool {
    let body: String = gtin.chars().take(13).collect();
    let check = gtin.chars().nth(13).and_then(|c| c.to_digit(10));
    match (check_digit(&body), check) {
        (Ok(expected), Some(actual)) => u32::from(expected) == actual,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GTIN: &str = "08803348035718";

    fn full_code() -> String {
        format!("01{GTIN}21ABC123{GS}91KEY{GS}92SIG")
    }

    #[test]
    fn csv_lines_and_quotes() {
        let codes = parse_csv_codes(&format!("\"{}\"\r\n\r\n {}\n", full_code(), full_code()));
        assert_eq!(codes.len(), 2);
        assert_eq!(codes[0], full_code());
        assert_eq!(codes[1], full_code());
    }

    #[test]
    fn csv_gs_escape_normalised() {
        let codes = parse_csv_codes("01ABC\\x1d91KEY");
        assert_eq!(codes[0], format!("01ABC{GS}91KEY"));
    }

    #[test]
    fn cyrillic_rows_are_not_zint_compatible() {
        assert!(is_zint_compatible("010880334803571821ABC123"));
        assert!(is_zint_compatible(&full_code()));
        assert!(!is_zint_compatible("Код маркировки"));
        assert!(!is_zint_compatible("01ABC\u{00e9}21SER"));
        let (valid, skipped) = split_zint_compatible(vec![
            "Код маркировки".to_string(),
            full_code(),
            "".to_string(),
        ]);
        assert_eq!(valid, vec![full_code()]);
        assert_eq!(skipped.len(), 2);
    }

    #[test]
    fn valid_code_has_no_problems() {
        assert!(validate_code_structure(&full_code()).is_empty());
    }

    #[test]
    fn bad_gtin_detected() {
        let code = format!("01{}21ABC{GS}91K{GS}92S", "08803348035719");
        let problems = validate_code_structure(&code);
        assert!(problems.iter().any(|p| p.contains("контрольная цифра")));
    }

    #[test]
    fn missing_serial_and_crypto() {
        let code = format!("01{GTIN}");
        let problems = validate_code_structure(&code);
        assert!(problems.iter().any(|p| p.contains("нет серийного номера")));
        assert!(problems.iter().any(|p| p.contains("AI 91")));
        assert!(problems.iter().any(|p| p.contains("AI 92")));
    }

    #[test]
    fn duplicate_flagged() {
        let codes = vec![full_code(), full_code()];
        let reports = validate_codes(&codes);
        assert!(!reports[0].is_duplicate);
        assert!(reports[1].is_duplicate);
        assert_eq!(reports[1].problems[0], "дубликат кода");
        assert_eq!(reports[1].index, 2);
    }

    #[test]
    fn csv_slashes_become_gs() {
        let codes = parse_csv_codes("010463005606435821ABC/91KEY\n");
        assert_eq!(codes.len(), 1);
        assert_eq!(codes[0], format!("010463005606435821ABC{GS}91KEY"));
    }
}
