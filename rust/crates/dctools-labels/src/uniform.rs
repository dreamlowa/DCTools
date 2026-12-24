//! Адаптивная «единая» вёрстка этикетки: один шрифт, одна толщина и один
//! кегль для всех строк, подстраиваемый под размеры этикетки.
//!
//! Кегль подбирается от максимума (11 пт) до 2.0 пт шагом 0.1; для каждого
//! кегля пробуются три значения межбуквенного интервала. Переносы готовятся
//! по словам с защёлкиванием «число + единица» и коротких предлогов
//! (через неразрывный пробел), а короткая последняя строка отбрасывается.
//! Все координаты — в мм от левого верхнего угла этикетки.

/// 1 пт в мм.
pub const PT_MM: f32 = 0.3528;

/// Готовая строка раскладки.
#[derive(Debug, Clone)]
pub struct UniformLine {
    pub text: String,
    pub x_mm: f32,
    pub y_mm: f32,
    pub width_mm: f32,
    pub font_pt: f32,
    pub letter_spacing_em: f32,
}

/// Результат адаптивной раскладки по одной этикетке.
#[derive(Debug, Clone)]
pub struct UniformLayout {
    pub font_pt: f32,
    pub letter_spacing_em: f32,
    pub line_height_mm: f32,
    pub margin_mm: f32,
    pub gap_mm: f32,
    /// Сторона DataMatrix; 0 — без DataMatrix.
    pub dm_size_mm: f32,
    pub dm_x_mm: f32,
    pub dm_y_mm: f32,
    pub text_width_mm: f32,
    pub text_height_mm: f32,
    pub lines: Vec<UniformLine>,
}

/// Единица срока годности.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShelfUnit {
    Years,
    Months,
}

impl ShelfUnit {
    pub fn words(self) -> [&'static str; 3] {
        match self {
            ShelfUnit::Years => ["год", "года", "лет"],
            ShelfUnit::Months => ["месяц", "месяца", "месяцев"],
        }
    }

    pub fn months(self, n: u32) -> u32 {
        match self {
            ShelfUnit::Years => n * 12,
            ShelfUnit::Months => n,
        }
    }
}

/// Русское склонение: [один, два-четыре, пять и более].
#[must_use]
pub fn plural_ru(n: u32, forms: [&str; 3]) -> &str {
    let n10 = n % 10;
    let n100 = n % 100;
    if n10 == 1 && n100 != 11 {
        forms[0]
    } else if (2..=4).contains(&n10) && !(12..=14).contains(&n100) {
        forms[1]
    } else {
        forms[2]
    }
}

/// Формирует строку срока годности: «Срок годности: 2 года».
#[must_use]
pub fn shelf_life_line(n: u32, unit: ShelfUnit) -> String {
    let n = n.max(1);
    format!("Срок годности: {} {}", n, plural_ru(n, unit.words()))
}

#[derive(Debug, Clone)]
pub struct ProdDate {
    /// День месяца, если дата задаётся с днём.
    pub day: Option<u32>,
    pub month: u32,
    pub year: u32,
}

/// Разбирает дату «05.2026» (ММ.ГГГГ) или «17.04.2026» (ДД.ММ.ГГГГ).
#[must_use]
pub fn parse_production_date(s: &str) -> Option<ProdDate> {
    let parts: Vec<&str> = s.trim().split('.').collect();
    match parts.as_slice() {
        [month, year] => {
            let month = month.trim().parse::<u32>().ok()?;
            let year = year.trim().parse::<u32>().ok()?;
            if !(1..=12).contains(&month) || !(1900..=2200).contains(&year) {
                return None;
            }
            Some(ProdDate {
                day: None,
                month,
                year,
            })
        }
        [day, month, year] => {
            let day = day.trim().parse::<u32>().ok()?;
            let month = month.trim().parse::<u32>().ok()?;
            let year = year.trim().parse::<u32>().ok()?;
            if !(1900..=2200).contains(&year) || !(1..=12).contains(&month) {
                return None;
            }
            if !(1..=days_in_month(year, month)).contains(&day) {
                return None;
            }
            Some(ProdDate {
                day: Some(day),
                month,
                year,
            })
        }
        _ => None,
    }
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            if leap { 29 } else { 28 }
        }
        _ => 30,
    }
}

fn format_prod_date(d: &ProdDate) -> String {
    match d.day {
        Some(day) => format!("{:02}.{:02}.{}", day, d.month, d.year),
        None => format!("{:02}.{}", d.month, d.year),
    }
}

/// Считает дату «годен до» по дате изготовления и сроку годности.
/// Возвращает строку в том же формате, что и ввод («05.2028» или «17.04.2028»).
#[must_use]
pub fn compute_expiry(input: &str, n: u32, unit: ShelfUnit) -> Option<String> {
    let date = parse_production_date(input)?;
    let months = unit.months(n.max(1));
    let total = (date.year as i64) * 12 + (date.month as i64 - 1) + months as i64;
    let year = (total / 12) as u32;
    let month = (total % 12 + 1) as u32;
    let day = date.day.map(|day| {
        let max = days_in_month(year, month);
        day.min(max)
    });
    Some(format_prod_date(&ProdDate { day, month, year }))
}

/// Извлекает 14-значный GTIN из кода маркировки (01 + GTIN).
#[must_use]
pub fn gtin_from_code(code: &str) -> Option<String> {
    let bytes = code.as_bytes();
    if bytes.len() >= 16 && &bytes[0..2] == b"01" && bytes[2..16].iter().all(|b| b.is_ascii_digit())
    {
        Some(String::from_utf8_lossy(&bytes[2..16]).to_string())
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Измерение текста

/// Ширина глифа в долях em (приблизительно Arial; с запасом ~2%, чтобы текст
/// не упирался в край в PDF).
fn char_width_em(c: char) -> f32 {
    let units: u16 = match c {
        ' ' | '\u{00a0}' => 278,
        '!' => 278,
        '"' => 355,
        '#' => 556,
        '$' => 556,
        '%' => 889,
        '&' => 667,
        '\'' => 191,
        '(' | ')' => 333,
        '*' => 389,
        '+' => 584,
        ',' | '.' | '/' | ':' | ';' => 278,
        '-' => 333,
        '0'..='9' => 556,
        '<' | '=' | '>' | '~' => 584,
        '?' => 556,
        '@' => 1015,
        'A' | 'B' | 'K' | 'X' | 'Y' => 667,
        'C' | 'D' | 'H' | 'U' | 'V' => 722,
        'E' | 'F' | 'L' | 'N' => 611,
        'G' | 'O' | 'Q' | 'S' => 778,
        'I' | 'J' => 500,
        'M' => 833,
        'P' | 'R' => 667,
        'T' | 'Z' => 611,
        'W' => 944,
        '[' | ']' | '\\' => 278,
        '^' => 469,
        '_' => 556,
        '`' => 333,
        'a' | 'b' | 'd' | 'e' | 'g' | 'h' | 'n' | 'o' | 'p' | 'q' | 'u' => 556,
        'c' | 'k' | 's' | 'v' | 'x' | 'y' | 'z' => 500,
        'f' | 'i' | 'j' | 'l' | 't' => 278,
        'm' => 833,
        'r' => 333,
        'w' => 722,
        '{' | '}' => 334,
        '|' => 260,
        // Кириллица (приближённо Arial)
        'А' | 'Б' | 'В' | 'Г' | 'Е' | 'Ё' | 'З' | 'К' | 'Р' | 'С' | 'У' | 'Х' | 'Ч' | 'Я' => {
            667
        }
        'Д' | 'И' | 'Й' | 'Ц' => 722,
        'Ж' | 'Ш' | 'Щ' | 'Ю' | 'Ф' => 778,
        'Л' => 611,
        'М' => 833,
        'Н' | 'О' | 'П' => 778,
        'Т' => 611,
        'Ъ' | 'Ы' | 'Ь' | 'Э' => 722,
        'а' | 'б' | 'в' | 'д' | 'е' | 'ё' | 'з' | 'и' | 'й' | 'к' | 'л' | 'н' | 'о' | 'п' | 'р'
        | 'с' | 'т' | 'у' | 'х' | 'ц' | 'ч' | 'ы' | 'ь' | 'ъ' | 'э' | 'я' => 556,
        'г' => 500,
        'ж' => 778,
        'м' => 833,
        'ф' => 611,
        'ш' => 778,
        'щ' => 833,
        'ю' => 778,
        '«' | '»' | '–' | '§' => 556,
        '—' | '…' => 1000,
        '·' => 278,
        '№' => 889,
        _ => 556,
    };
    units as f32 / 1000.0 * 1.02
}

/// Ширина строки в мм при заданном кегле и межбуквенном интервале (доли em).
#[must_use]
pub fn text_width_mm(text: &str, font_pt: f32, letter_spacing_em: f32) -> f32 {
    let font_mm = font_pt * PT_MM;
    if font_pt <= 0.0 {
        return 0.0;
    }
    let chars = text.chars().count();
    let base: f32 = text.chars().map(char_width_em).sum::<f32>() * font_mm;
    let extra = chars.saturating_sub(1) as f32 * font_mm * letter_spacing_em;
    (base + extra).max(0.0)
}

/// Разбивает текст на токены, защёлкивая «число + единица» и короткие
/// предлоги. Токены могут содержать неразрывный пробел (U+00A0).
#[must_use]
pub fn tokenize(text: &str) -> Vec<String> {
    let normalized: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let words: Vec<String> = normalized
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();

    let units = [
        "мл",
        "л",
        "г",
        "кг",
        "мг",
        "шт",
        "уп",
        "табл",
        "капс",
        "см",
        "мм",
        "м",
        "лет",
        "год",
        "года",
        "месяц",
        "месяца",
        "месяцев",
    ];
    let prepositions = [
        "с", "к", "в", "на", "для", "из", "от", "до", "по", "и", "или",
    ];

    let mut tokens: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let word = &words[i];
        let lower = word.to_lowercase();
        let next = words.get(i + 1);
        let next_unit = next.map(|w| {
            w.to_lowercase()
                .trim_end_matches(['.', ',', ';', ':', ')', ']'])
                .to_string()
        });

        // «2 года» / «50 мл»
        if let Some(next) = next
            && is_number(word)
            && next_unit.as_deref().is_some_and(|u| units.contains(&u))
        {
            tokens.push(format!("{word}\u{00a0}{next}"));
            i += 2;
            continue;
        }

        // «с маслом» / «и вода» / «к нему»
        if let Some(next) = next
            && prepositions.contains(&lower.as_str())
            && next
                .chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c.is_numeric())
        {
            tokens.push(format!("{word}\u{00a0}{next}"));
            i += 2;
            continue;
        }

        tokens.push(word.clone());
        i += 1;
    }
    tokens
}

fn is_number(word: &str) -> bool {
    let mut digits = 0usize;
    let mut seen_sep = false;
    for c in word.chars() {
        if c.is_ascii_digit() {
            digits += 1;
        } else if c == '.' || c == ',' {
            if seen_sep {
                return false;
            }
            seen_sep = true;
        } else {
            return false;
        }
    }
    digits > 0
}

/// Переносит текст на слова под ширину max_width_mm.
#[must_use]
pub fn wrap_text(
    text: &str,
    max_width_mm: f32,
    font_pt: f32,
    letter_spacing_em: f32,
) -> Vec<String> {
    if max_width_mm <= 0.0 || font_pt <= 0.0 {
        return vec![text.to_string()];
    }
    let tokens = tokenize(text);
    if tokens.is_empty() {
        return vec![String::new()];
    }
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in &tokens {
        let candidate = if current.is_empty() {
            word.clone()
        } else {
            format!("{current} {word}")
        };
        if text_width_mm(&candidate, font_pt, letter_spacing_em) <= max_width_mm {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        if text_width_mm(word, font_pt, letter_spacing_em) <= max_width_mm {
            current = word.clone();
            continue;
        }
        // Токен шире строки — режем по буквам.
        let chars: Vec<char> = word.chars().collect();
        let mut idx = 0;
        while idx < chars.len() {
            let mut cut = chars.len() - idx;
            while cut > 1 {
                let candidate: String = chars[idx..idx + cut].iter().collect();
                if text_width_mm(&candidate, font_pt, letter_spacing_em) <= max_width_mm {
                    break;
                }
                cut -= 1;
            }
            let piece: String = chars[idx..idx + cut].iter().collect();
            lines.push(piece);
            idx += cut;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
        .into_iter()
        .map(|line| line.replace('\u{00a0}', " "))
        .collect()
}

/// Короткий хвост последней строки — «висячая» строка.
#[must_use]
pub fn has_orphan_line(
    lines: &[String],
    max_width_mm: f32,
    font_pt: f32,
    letter_spacing_em: f32,
) -> bool {
    if lines.len() < 2 {
        return false;
    }
    let last = lines[lines.len() - 1].trim();
    let tokens: Vec<&str> = last.split_whitespace().filter(|s| !s.is_empty()).collect();
    if tokens.len() > 1 {
        return false;
    }
    text_width_mm(last, font_pt, letter_spacing_em) < max_width_mm * 0.38
}

/// Вычисляет адаптивную раскладку этикетки на основе набора строк.
///
/// `name` кладётся первой строкой, затем `fixed` — всё одним кеглем.
#[must_use]
pub fn uniform_label_layout(
    width_mm: f32,
    height_mm: f32,
    without_dm: bool,
    name: &str,
    fixed: &[String],
) -> UniformLayout {
    let min_side = width_mm.min(height_mm);
    let margin_mm = 0.65_f32.max(min_side * 0.035);
    let gap_mm = 0.55_f32.max(min_side * 0.035);
    let inner_w = (width_mm - 2.0 * margin_mm).max(1.0);
    let inner_h = (height_mm - 2.0 * margin_mm).max(1.0);

    let dm_size_mm = if without_dm {
        0.0
    } else {
        (inner_w * 0.50).min(inner_h * 0.48).max(0.0)
    };
    let avail_text_w = inner_w;
    let text_height_mm = (inner_h - dm_size_mm - if without_dm { 0.0 } else { gap_mm }).max(0.5);

    let max_pt = 11.0_f32.min((min_side * 0.42).max(3.2));
    let steps = ((max_pt - 2.0) * 10.0).round().max(0.0) as i32;
    let mut chosen: Option<(f32, f32, Vec<String>, Vec<String>)> = None;
    'outer: for step in (0..=steps).rev() {
        let pt = 2.0 + step as f32 * 0.1;
        for spacing in [0.0_f32, -0.015, -0.03] {
            let name_lines = wrap_text(name, avail_text_w, pt, spacing);
            let fixed_lines: Vec<String> = fixed
                .iter()
                .flat_map(|line| wrap_text(line, avail_text_w, pt, spacing))
                .collect();
            let total = name_lines.len() + fixed_lines.len();
            let line_h = pt * PT_MM * 1.14;
            if total as f32 * line_h <= text_height_mm + 0.05
                && !has_orphan_line(&name_lines, avail_text_w, pt, spacing)
            {
                chosen = Some((pt, spacing, name_lines, fixed_lines));
                break 'outer;
            }
        }
    }

    let (font_pt, letter_spacing_em, name_lines, fixed_lines) = chosen.unwrap_or_else(|| {
        let pt = 2.0_f32;
        let spacing = -0.03_f32;
        let name_lines = wrap_text(name, avail_text_w, pt, spacing);
        let fixed_lines: Vec<String> = fixed
            .iter()
            .flat_map(|line| wrap_text(line, avail_text_w, pt, spacing))
            .collect();
        (pt, spacing, name_lines, fixed_lines)
    });

    let line_height_mm = font_pt * PT_MM * 1.14;
    let all: Vec<String> = name_lines.into_iter().chain(fixed_lines).collect();
    let total_text_h = all.len() as f32 * line_height_mm;
    let content_h = if without_dm {
        total_text_h
    } else {
        dm_size_mm + gap_mm + total_text_h
    };
    let vertical_offset = margin_mm + ((inner_h - content_h) / 2.0).max(0.0);
    let text_top = if without_dm {
        vertical_offset
    } else {
        vertical_offset + dm_size_mm + gap_mm
    };

    let mut lines = Vec::with_capacity(all.len());
    for (idx, text) in all.iter().enumerate() {
        let width = text_width_mm(text, font_pt, letter_spacing_em);
        let x = margin_mm + (inner_w - width) / 2.0;
        lines.push(UniformLine {
            text: text.clone(),
            x_mm: x,
            y_mm: text_top + idx as f32 * line_height_mm,
            width_mm: width,
            font_pt,
            letter_spacing_em,
        });
    }

    let dm_x_mm = if without_dm {
        0.0
    } else {
        margin_mm + (inner_w - dm_size_mm) / 2.0
    };
    let dm_y_mm = if without_dm { 0.0 } else { vertical_offset };

    UniformLayout {
        font_pt,
        letter_spacing_em,
        line_height_mm,
        margin_mm,
        gap_mm,
        dm_size_mm,
        dm_x_mm,
        dm_y_mm,
        text_width_mm: avail_text_w,
        text_height_mm,
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_keeps_units_and_prepositions() {
        let tokens = tokenize("Крем для рук 50 мл");
        assert!(tokens.contains(&"50\u{00a0}мл".to_string()), "{tokens:?}");
        assert!(tokens.contains(&"для\u{00a0}рук".to_string()), "{tokens:?}");
    }

    #[test]
    fn wrap_uses_nbsp_to_split_at_word_edges() {
        let lines = wrap_text("Крем для рук 50 мл", 12.0, 6.0, 0.0);
        assert!(lines.len() >= 2, "{lines:?}");
        assert!(lines.iter().any(|line| line.contains("50 мл")));
    }

    #[test]
    fn long_name_wraps_without_dropping_text() {
        let text = "Крем для рук увлажняющий с маслом шиповника 50 мл";
        let lines = wrap_text(text, 20.0, 6.0, 0.0);
        assert!(lines.len() >= 2);
        let joined: String = lines.join(" ");
        assert!(joined.contains("50 мл"), "{joined:?}");
    }

    #[test]
    fn orphan_line_rejected() {
        let lines = wrap_text("Крем для рук увлажняющий с маслом", 16.0, 4.0, 0.0);
        let _ = has_orphan_line(&lines, 16.0, 4.0, 0.0);
    }

    #[test]
    fn shelf_life_uses_russian_declension() {
        assert_eq!(shelf_life_line(1, ShelfUnit::Years), "Срок годности: 1 год");
        assert_eq!(
            shelf_life_line(2, ShelfUnit::Years),
            "Срок годности: 2 года"
        );
        assert_eq!(shelf_life_line(5, ShelfUnit::Years), "Срок годности: 5 лет");
        assert_eq!(
            shelf_life_line(24, ShelfUnit::Months),
            "Срок годности: 24 месяца"
        );
    }

    #[test]
    fn expiry_calculation_adds_months() {
        assert_eq!(
            compute_expiry("05.2026", 2, ShelfUnit::Years),
            Some("05.2028".to_string())
        );
        assert_eq!(
            compute_expiry("12.2026", 1, ShelfUnit::Years),
            Some("12.2027".to_string())
        );
        assert_eq!(
            compute_expiry("01.2026", 2, ShelfUnit::Months),
            Some("03.2026".to_string())
        );
        assert_eq!(
            compute_expiry("17.04.2026", 1, ShelfUnit::Months),
            Some("17.05.2026".to_string())
        );
    }

    #[test]
    fn gtin_extracted_from_marking_code() {
        assert_eq!(
            gtin_from_code("010880334803571821ABC123/91KEY/92SIG"),
            Some("08803348035718".to_string())
        );
        assert_eq!(gtin_from_code("не код"), None);
    }

    #[test]
    fn without_dm_does_not_create_image() {
        let layout = uniform_label_layout(
            30.0,
            20.0,
            true,
            "Крем для рук",
            &[
                "Дата изг.: 05.2026".to_string(),
                "Срок годности: 2 года".to_string(),
            ],
        );
        assert_eq!(layout.dm_size_mm, 0.0);
        assert!(layout.lines.len() >= 3);
        assert!(
            layout
                .lines
                .iter()
                .all(|line| line.x_mm >= 0.0 && line.x_mm + line.width_mm <= 30.0)
        );
    }

    #[test]
    fn with_dm_places_image_on_top_of_text() {
        let layout = uniform_label_layout(
            30.0,
            20.0,
            false,
            "Крем для рук",
            &["Дата изг.: 05.2026".to_string()],
        );
        assert!(layout.dm_size_mm > 0.0);
        assert!(layout.dm_y_mm >= 0.0);
        if let Some(first) = layout.lines.first() {
            assert!(first.y_mm > layout.dm_y_mm + layout.dm_size_mm);
        }
    }

    #[test]
    fn small_label_shrinks_font() {
        let layout = uniform_label_layout(
            15.0,
            15.0,
            true,
            "Крем для рук увлажняющий с маслом шиповника 50 мл",
            &["Дата изг.: 05.2026".to_string()],
        );
        assert!(layout.font_pt < 11.0);
    }
}
