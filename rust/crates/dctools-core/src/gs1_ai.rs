//! Разбор кодов маркировки «Честного знака» и подготовка данных для Zint.
//!
//! Порт `converter._split_gs1_ais`, `gs1data_to_zint_data`,
//! `code_identification`, `is_code_truncated` и `gs1data_to_zint_from_short`.

/// Разделитель групп (GS, U+001D) в сыром коде.
pub const GS: char = '\u{1d}';

/// Длины значений по AI: `Some(n)` — фиксированная, `None` — до разделителя.
fn ai_fixed_len(ai: &str) -> Option<Option<usize>> {
    let bytes = ai.as_bytes();
    let fixed = match ai {
        "00" => Some(18),
        "01" | "02" => Some(14),
        "10" | "21" | "22" | "30" | "37" => None,
        "11" | "12" | "13" | "15" | "16" | "17" => Some(6),
        "20" => Some(2),
        _ if bytes.len() == 2 && bytes[0] == b'9' && bytes[1].is_ascii_digit() => None,
        _ => return None,
    };
    Some(fixed)
}

fn starts_with_known_ai(text: &str) -> bool {
    [4usize, 3, 2].into_iter().any(|len| {
        let prefix: String = text.chars().take(len).collect();
        prefix.chars().count() == len && ai_fixed_len(&prefix).is_some()
    })
}

/// В выгрузках ЧЗ разделитель GS показывают как «/».
///
/// Возвращает код с настоящими GS (невидимыми), чтобы «/» не попал в
/// DataMatrix как обычный символ. Слэш внутри значения (например, в серийном
/// номере) сохраняется, если после него не начинается известный AI.
#[must_use]
pub fn normalize_separators(code: &str) -> String {
    if !code.starts_with("01") || !code.contains('/') {
        return code.to_string();
    }
    let chars: Vec<char> = code.chars().collect();
    let mut out = String::with_capacity(code.len());
    for (index, &ch) in chars.iter().enumerate() {
        if ch == '/' {
            let rest: String = chars[index + 1..].iter().collect();
            if starts_with_known_ai(&rest) {
                out.push(GS);
            } else {
                out.push('/');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Разбирает сырой GS1-код на пары «AI — значение».
///
/// `None`, если структуру распознать не удалось.
pub fn split_ais(full_code: &str) -> Option<Vec<(String, String)>> {
    let full_code = normalize_separators(full_code);
    let full_code = full_code.as_str();
    if !full_code.starts_with("01") || full_code.len() < 16 {
        return None;
    }

    let chars: Vec<char> = full_code.chars().collect();
    let mut parts = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        if chars[index] == GS {
            index += 1;
            continue;
        }

        let mut ai = String::new();
        for size in [4usize, 3, 2] {
            if index + size > chars.len() {
                continue;
            }
            let candidate: String = chars[index..index + size].iter().collect();
            if ai_fixed_len(&candidate).is_some() {
                ai = candidate;
                break;
            }
        }
        if ai.is_empty() {
            return None;
        }
        index += ai.len();

        let value = match ai_fixed_len(&ai).flatten() {
            Some(fixed) => {
                if index + fixed > chars.len() {
                    return None;
                }
                let value: String = chars[index..index + fixed].iter().collect();
                index += fixed;
                value
            }
            None => {
                let end = chars[index..].iter().position(|c| *c == GS);
                let stop = end.map_or(chars.len(), |pos| index + pos);
                let value: String = chars[index..stop].iter().collect();
                index = stop;
                value
            }
        };

        if value.is_empty() {
            return None;
        }
        parts.push((ai, value));
    }

    if parts.is_empty() { None } else { Some(parts) }
}

fn ai_label(ai: &str) -> &'static str {
    match ai {
        "01" => "GTIN",
        "00" => "SSCC",
        "10" => "Партия",
        "21" => "Серия",
        "11" => "Дата произв.",
        "13" => "Упаковано",
        "15" => "Годен до",
        "17" => "Годен до",
        "91" => "Ключ",
        "92" => "Подпись",
        _ => "AI",
    }
}

/// Краткое описание кода по AI для подписи под этикеткой.
#[must_use]
pub fn describe_ais(full_code: &str) -> String {
    let Some(parts) = split_ais(full_code) else {
        return full_code.replace('\u{1d}', " / ");
    };
    parts
        .iter()
        .map(|(ai, value)| format!("{} {}:", ai_label(ai), value))
        .collect::<Vec<_>>()
        .join("  ")
}

/// Данные для Zint: `[01]GTIN[21]SER[91]KEY[92]SIG`.
///
/// Набор AI берётся из кода как есть — неизвестные (например 93) сохраняются.
pub fn to_zint_data(full_code: &str) -> String {
    if let Some(parsed) = split_ais(full_code) {
        return parsed
            .into_iter()
            .map(|(ai, value)| format!("[{ai}]{value}"))
            .collect();
    }
    legacy_zint_data(full_code)
}

fn legacy_zint_data(full_code: &str) -> String {
    let parts: Vec<&str> = full_code.split(GS).collect();
    let mut rest = full_code;
    let mut gtin = "";
    if let Some(stripped) = rest.strip_prefix("01") {
        gtin = stripped.get(0..14).unwrap_or("");
        rest = &stripped[14.min(stripped.len())..];
    }

    let mut serial = "";
    if let Some(stripped) = rest.strip_prefix("21") {
        serial = stripped.split(GS).next().unwrap_or("");
    }

    let key91 = parts
        .iter()
        .find_map(|p| p.strip_prefix("91"))
        .unwrap_or("");
    let sig92 = parts
        .iter()
        .find_map(|p| p.strip_prefix("92"))
        .unwrap_or("");

    if gtin.is_empty() {
        let joined: String = full_code
            .split(GS)
            .map(|part| {
                let mut chars = part.chars();
                match (chars.next(), chars.next()) {
                    (Some(a), Some(b)) if part.chars().count() > 2 => {
                        format!("[{a}{b}]{}", chars.as_str())
                    }
                    _ => part.to_string(),
                }
            })
            .collect();
        return joined;
    }

    let mut out = format!("[01]{gtin}");
    if !serial.is_empty() {
        out.push_str(&format!("[21]{serial}"));
    }
    if !key91.is_empty() {
        out.push_str(&format!("[91]{key91}"));
    }
    if !sig92.is_empty() {
        out.push_str(&format!("[92]{sig92}"));
    }
    out
}

/// Проверяет строку, подготовленную для zint в режиме `--gs1`: не пустая,
/// состоит из полей `[AI]значение`, у каждого поля есть AI и непустое значение.
#[must_use]
pub fn zint_data_problem(data: &str) -> Option<String> {
    if data.trim().is_empty() {
        return Some("пустые данные после разбора кода GS1".to_string());
    }
    if data.chars().any(|c| {
        let value = c as u32;
        value != 0x1d && !(0x20..=0x7e).contains(&value)
    }) {
        return Some("код содержит символы, недопустимые для zint (не ASCII)".to_string());
    }
    if !data.starts_with('[') {
        return Some("данные не начинаются с идентификатора AI в квадратных скобках".to_string());
    }
    let mut rest = data;
    while !rest.is_empty() {
        if !rest.starts_with('[') {
            return Some("нарушена структура полей GS1: символы вне поля [AI]значение".to_string());
        }
        let Some(end) = rest.find(']') else {
            return Some("не закрыта скобка идентификатора AI".to_string());
        };
        let ai = &rest[1..end];
        if ai.len() < 2 || ai.len() > 4 || !ai.chars().all(|c| c.is_ascii_digit()) {
            return Some(format!("некорректный идентификатор AI: [{ai}]"));
        }
        let after = &rest[end + 1..];
        let next = after.find('[').unwrap_or(after.len());
        if after[..next].is_empty() {
            return Some(format!("пустое значение для AI [{ai}]"));
        }
        rest = &after[next..];
    }
    None
}

/// Укороченный код: `01+GTIN+21+серия[GS]91+ключ` (криптоблок 92 отбрасывается).
pub fn code_identification(full_code: &str) -> String {
    let parts: Vec<&str> = full_code.split(GS).collect();
    let mut rest = full_code;
    let mut gtin = "";
    if let Some(stripped) = rest.strip_prefix("01") {
        gtin = stripped.get(0..14).unwrap_or("");
        rest = &stripped[14.min(stripped.len())..];
    }

    let mut serial = "";
    if let Some(stripped) = rest.strip_prefix("21") {
        serial = stripped.split(GS).next().unwrap_or("");
    }

    let key91 = parts
        .get(1)
        .and_then(|p| p.strip_prefix("91"))
        .unwrap_or("");

    if key91.is_empty() {
        format!("01{gtin}21{serial}")
    } else {
        format!("01{gtin}21{serial}{GS}91{key91}")
    }
}

/// Усечённый код: нет криптохвоста `91` после GS.
pub fn is_code_truncated(code: &str) -> bool {
    let mut text = code;
    if let Some(stripped) = text.strip_prefix("01") {
        text = stripped.get(14..).unwrap_or("");
    }
    if let Some(stripped) = text.strip_prefix("21") {
        text = stripped;
    }
    let marker = format!("{GS}91");
    !text.contains(&marker)
}

/// Zint-данные для укороченного кода: блок 91 как есть, 92 отбрасывается.
pub fn zint_from_short(short_code: &str) -> String {
    let parts: Vec<&str> = short_code.split(GS).collect();
    let mut rest = short_code;
    let mut gtin = "";
    if let Some(stripped) = rest.strip_prefix("01") {
        gtin = stripped.get(0..14).unwrap_or("");
        rest = &stripped[14.min(stripped.len())..];
    }
    let mut serial = "";
    if let Some(stripped) = rest.strip_prefix("21") {
        serial = stripped.split(GS).next().unwrap_or("");
    }
    let key91 = parts
        .get(1)
        .and_then(|p| p.strip_prefix("91"))
        .unwrap_or("");
    format!("[01]{gtin}[21]{serial}[91]{key91}")
}

/// Минимальная сторона этикетки, на которой помещается полный код (с AI 92).
pub const FULL_CODE_MIN_SIDE_MM: f32 = 20.0;

/// Данные для Zint: код печатается как есть — полный (с AI 92) остаётся полным.
///
/// На этикетке меньше 20×20 мм полный код физически помещается, но для
/// надёжного считывания рекомендуется размер от 20×20 мм — об этом
/// предупреждает интерфейс.
pub fn zint_data_for_label(full_code: &str, _width_mm: f32, _height_mm: f32) -> String {
    to_zint_data(full_code)
}

#[test]
fn describe_ais_readable() {
    let code = format!("0108803348035718{GS}21ABC123{GS}91KEY{GS}92SIG");
    let text = describe_ais(&code);
    assert!(text.contains("GTIN 08803348035718"), "{text}");
    assert!(text.contains("Серия ABC123"), "{text}");
    assert!(text.contains("Ключ KEY"), "{text}");
}

#[cfg(test)]
mod tests {
    use super::*;

    const GTIN: &str = "08803348035718";

    fn full_code() -> String {
        format!("01{GTIN}21ABC123{GS}91KEY{GS}92SIG")
    }

    #[test]
    fn splits_known_ais() {
        let parts = split_ais(&full_code()).expect("должно разобраться");
        assert_eq!(parts[0], ("01".to_string(), GTIN.to_string()));
        assert_eq!(parts[1], ("21".to_string(), "ABC123".to_string()));
        assert_eq!(parts[2], ("91".to_string(), "KEY".to_string()));
        assert_eq!(parts[3], ("92".to_string(), "SIG".to_string()));
    }

    #[test]
    fn keeps_unknown_ai_93() {
        let code = format!("01{GTIN}21ABC{GS}93XYZ");
        assert_eq!(to_zint_data(&code), format!("[01]{GTIN}[21]ABC[93]XYZ"));
    }

    #[test]
    fn zint_brackets() {
        assert_eq!(
            to_zint_data(&full_code()),
            format!("[01]{GTIN}[21]ABC123[91]KEY[92]SIG")
        );
    }

    #[test]
    fn short_code_without_crypto() {
        let short = format!("01{GTIN}21ABC123{GS}91KEY");
        assert_eq!(to_zint_data(&short), format!("[01]{GTIN}[21]ABC123[91]KEY"));
    }

    #[test]
    fn truncated_detection() {
        assert!(is_code_truncated(&format!("01{GTIN}21ABC123")));
        assert!(!is_code_truncated(&full_code()));
    }

    #[test]
    fn identification_drops_92() {
        assert_eq!(
            code_identification(&full_code()),
            format!("01{GTIN}21ABC123{GS}91KEY")
        );
    }

    #[test]
    fn zint_from_short_keeps_91() {
        let short = format!("01{GTIN}21ABC123{GS}91KEY");
        assert_eq!(
            zint_from_short(&short),
            format!("[01]{GTIN}[21]ABC123[91]KEY")
        );
    }

    #[test]
    fn full_code_kept_any_size() {
        for (w, h) in [(15.0, 15.0), (20.0, 20.0), (30.0, 20.0)] {
            let data = zint_data_for_label(&full_code(), w, h);
            assert_eq!(
                data,
                format!("[01]{GTIN}[21]ABC123[91]KEY[92]SIG"),
                "{w}×{h}"
            );
        }
    }

    #[test]
    fn small_label_keeps_short_code_with_93() {
        let code = format!("01{GTIN}21ABC{GS}93XYZ");
        assert_eq!(
            zint_data_for_label(&code, 15.0, 15.0),
            format!("[01]{GTIN}[21]ABC[93]XYZ")
        );
    }

    #[test]
    fn slashes_are_gs_separators() {
        let code = format!("01{GTIN}21ABC/91KEY/92SIG");
        assert_eq!(
            to_zint_data(&code),
            format!("[01]{GTIN}[21]ABC[91]KEY[92]SIG")
        );
    }

    #[test]
    fn slash_inside_serial_is_kept() {
        let code = format!("01{GTIN}21A/B{GS}91KEY{GS}92SIG");
        assert_eq!(
            to_zint_data(&code),
            format!("[01]{GTIN}[21]A/B[91]KEY[92]SIG")
        );
    }

    #[test]
    fn legacy_does_not_create_empty_ai_fields() {
        let code = format!("01{GTIN}21");
        assert_eq!(to_zint_data(&code), format!("[01]{GTIN}"));
        assert!(zint_data_problem(&to_zint_data(&code)).is_none());
    }

    #[test]
    fn zint_data_problem_finds_empty_and_bad_fields() {
        assert!(zint_data_problem("").is_some());
        assert!(zint_data_problem("[01]").is_some());
        assert!(zint_data_problem(&format!("[01]{GTIN}[21][91]KEY")).is_some());
        assert!(zint_data_problem(&format!("[01]{GTIN}[21]ABC[91]KEY[92]SIG")).is_none());
    }
}
