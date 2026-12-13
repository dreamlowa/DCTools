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

/// Разбирает сырой GS1-код на пары «AI — значение».
///
/// `None`, если структуру распознать не удалось.
pub fn split_ais(full_code: &str) -> Option<Vec<(String, String)>> {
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
        .get(1)
        .and_then(|p| p.strip_prefix("91"))
        .unwrap_or("");
    let sig92 = parts
        .get(2)
        .and_then(|p| p.strip_prefix("92"))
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

    format!("[01]{gtin}[21]{serial}[91]{key91}[92]{sig92}")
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

/// Почему код нельзя напечатать на этикетке выбранного размера.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelCodeError {
    /// Полный код (с AI 92) не помещается на этикетке меньше 20×20 мм.
    ///
    /// Укороченный код из полного не получается: у «Честного знака»
    /// стандартная структура `01+21+91+92`, укороченная — `01+21+93`,
    /// и код проверки 93 выдаётся системой отдельно.
    FullCodeOnSmallLabel,
}

impl std::fmt::Display for LabelCodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FullCodeOnSmallLabel => f.write_str(
                "полный код (AI 92) не помещается на этикетке меньше 20×20 мм, \
                 а укороченный из него не получается — нужен код «Честного знака» \
                 с AI 93 (укороченный шаблон)",
            ),
        }
    }
}

impl std::error::Error for LabelCodeError {}

/// Данные для Zint с учётом размера этикетки.
///
/// На этикетке меньше 20×20 мм полный код с AI 92 не помещается: печатать
/// можно только уже укороченный код (с AI 93). Если пришёл полный код —
/// возвращается ошибка: вырезать 92 нельзя, такой код невалиден.
pub fn zint_data_for_label(
    full_code: &str,
    width_mm: f32,
    height_mm: f32,
) -> Result<String, LabelCodeError> {
    if width_mm.min(height_mm) >= FULL_CODE_MIN_SIDE_MM {
        return Ok(to_zint_data(full_code));
    }
    let Some(parts) = split_ais(full_code) else {
        return Ok(to_zint_data(full_code));
    };
    // Укороченный код ЧЗ — с AI 93; он печатается как есть.
    if parts.iter().any(|(ai, _)| ai == "93") {
        return Ok(to_zint_data(full_code));
    }
    if parts.iter().any(|(ai, _)| ai == "92") {
        return Err(LabelCodeError::FullCodeOnSmallLabel);
    }
    Ok(to_zint_data(full_code))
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
    fn small_label_rejects_full_code() {
        assert_eq!(
            zint_data_for_label(&full_code(), 15.0, 15.0),
            Err(LabelCodeError::FullCodeOnSmallLabel)
        );
    }

    #[test]
    fn full_code_kept_from_20_mm() {
        for (w, h) in [(20.0, 20.0), (25.0, 25.0), (30.0, 20.0)] {
            let data = zint_data_for_label(&full_code(), w, h).expect("полный код");
            assert!(data.contains("[92]SIG"), "{w}×{h}: {data}");
        }
    }

    #[test]
    fn small_label_keeps_short_code_with_93() {
        let code = format!("01{GTIN}21ABC{GS}93XYZ");
        assert_eq!(
            zint_data_for_label(&code, 15.0, 15.0),
            Ok(format!("[01]{GTIN}[21]ABC[93]XYZ"))
        );
    }
}
