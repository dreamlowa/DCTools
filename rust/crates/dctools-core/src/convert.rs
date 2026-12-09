//! Чистые текстовые конверсии без AGPL-зависимостей.
//!
//! Порт текстовых веток `converter_utils.convert`: TXT ↔ HTML,
//! Markdown → TXT, CSV → TXT/HTML. Бинарные (PDF, DOCX, XLSX, изображения)
//! в этом модуле не трогаем — там свои крейты.

/// Экранирует текст для вставки в HTML-разметку.
fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Текст → полный HTML-документ: каждая непустая строка как `<p>`.
/// Совпадает с поведением Python-версии `TXT → HTML (.html)`.
pub fn txt_to_html(text: &str) -> String {
    let mut paras = String::new();
    for line in text.lines() {
        if !line.trim().is_empty() {
            paras.push_str("<p>");
            paras.push_str(&html_escape(line));
            paras.push_str("</p>");
        }
    }
    format!("<html><body>{paras}</body></html>")
}

/// HTML → простой текст: вырезает теги и разворачивает HTML-сущности.
/// Совпадает с `HTML → TXT (.txt)`.
pub fn html_to_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut chars = html.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<' {
            while let Some(&next) = chars.peek() {
                chars.next();
                if next == '>' {
                    break;
                }
            }
        } else if ch == '&' {
            // Ближайшая сущность до ';' (максимум 8 символов).
            let mut entity = String::new();
            while let Some(&next) = chars.peek() {
                if next == ';' || entity.len() >= 8 {
                    break;
                }
                entity.push(next);
                chars.next();
            }
            if chars.peek() == Some(&';') {
                chars.next();
            }
            text.push_str(&unescape_entity(&entity));
        } else {
            text.push(ch);
        }
    }
    text
}

fn unescape_entity(entity: &str) -> String {
    match entity {
        "amp" => "&".to_string(),
        "lt" => "<".to_string(),
        "gt" => ">".to_string(),
        "quot" => "\"".to_string(),
        "apos" | "#39" => "'".to_string(),
        "nbsp" => " ".to_string(),
        _ => {
            if let Some(num) = entity.strip_prefix('#') {
                let code = num.parse::<u32>().ok();
                if let Some(code) = code {
                    if let Some(ch) = char::from_u32(code) {
                        return ch.to_string();
                    }
                }
            }
            format!("&{entity};")
        }
    }
}

/// Markdown → текст: убирает синтаксис разметки. Совпадает с
/// `Markdown → TXT (.txt)` (строки с убранными хешами/звёздочками/ссылками).
pub fn markdown_to_text(markdown: &str) -> String {
    let mut lines = Vec::new();
    for raw in markdown.lines() {
        let mut t = raw.trim().to_string();
        // Заголовки: любые символы '#' в начале.
        while let Some(rest) = t.strip_prefix('#') {
            t = rest.trim_start().to_string();
        }
        t = strip_all(&t, &["**", "*", "`"]);
        t = strip_links(&t);
        t = strip_image(&t);
        t = strip_list(&t);
        if !t.is_empty() {
            lines.push(t);
        }
    }
    lines.join("\n")
}

fn strip_all(text: &str, marks: &[&str]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest: &str = text;
    while !rest.is_empty() {
        let mut matched = false;
        for mark in marks {
            if let Some(after) = rest.strip_prefix(mark) {
                rest = after;
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

fn strip_links(text: &str) -> String {
    // [label](url) → label
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' {
            // найти ']('
            if let Some(close) = chars[i + 1..].iter().position(|&c| c == ']') {
                let after = i + 1 + close;
                if after + 1 < chars.len() && chars[after + 1] == '(' {
                    if let Some(paren) = chars[after + 2..].iter().position(|&c| c == ')') {
                        let label: String = chars[i + 1..i + 1 + close].iter().collect();
                        out.push_str(&label);
                        i = after + 2 + paren + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn strip_image(text: &str) -> String {
    // ![](url) — изображение целиком опускаем.
    let Some(rest) = text.strip_prefix("![") else {
        return text.to_string();
    };
    // до '](' — alt-текст, далее до ')' — url; всё это удаляем.
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    while i < chars.len() && chars[i] != ']' {
        i += 1;
    }
    if i < chars.len() && i + 1 < chars.len() && chars[i + 1] == '(' {
        let mut j = i + 2;
        while j < chars.len() && chars[j] != ')' {
            j += 1;
        }
        if j < chars.len() {
            return String::new();
        }
    }
    text.to_string()
}

fn strip_list(text: &str) -> String {
    let cleaned = text
        .strip_prefix("- ")
        .or_else(|| text.strip_prefix("* "))
        .unwrap_or(text);
    // Нумерованные списки вида "1. " или "10. ".
    let chars: Vec<char> = cleaned.chars().collect();
    let mut i = 0;
    while i < chars.len() && chars[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i < chars.len() && chars[i] == '.' {
        let after = &cleaned[i + 1..];
        after.trim_start().to_string()
    } else {
        cleaned.to_string()
    }
}

/// Разбирает CSV по RFC 4180: кавычки, удвоенные кавычки, запятые и
/// переводы строк внутри полей.
#[must_use]
pub fn parse_csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' => in_quotes = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(ch),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    // Пустые строки файла не превращаем в строки таблицы.
    rows.retain(|row| !(row.len() == 1 && row[0].is_empty()));
    rows
}

/// CSV → текст: строки таблицы через табуляцию. Как `CSV → TXT` в Python.
#[must_use]
pub fn csv_to_text(text: &str) -> String {
    parse_csv_rows(text)
        .into_iter()
        .map(|row| row.join("\t"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// CSV → HTML-таблица. Как `CSV → HTML` в Python.
#[must_use]
pub fn csv_to_html(text: &str) -> String {
    let mut body = String::new();
    for row in parse_csv_rows(text) {
        body.push_str("<tr>");
        for cell in row {
            body.push_str("<td>");
            body.push_str(&html_escape(&cell));
            body.push_str("</td>");
        }
        body.push_str("</tr>");
    }
    format!("<html><body><table>{body}</table></body></html>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn txt_to_html_escapes_and_wraps() {
        let html = txt_to_html("Привет <b>мир\n\nСтрока &");
        assert!(html.contains("<p>Привет &lt;b&gt;мир</p>"));
        assert!(html.contains("<p>Строка &amp;</p>"));
        assert_eq!(
            html,
            "<html><body><p>Привет &lt;b&gt;мир</p><p>Строка &amp;</p></body></html>"
        );
    }

    #[test]
    fn txt_to_html_skips_blank_lines() {
        let html = txt_to_html("a\n\n\nb");
        assert_eq!(html, "<html><body><p>a</p><p>b</p></body></html>");
    }

    #[test]
    fn html_to_text_strips_tags_and_unescapes() {
        let text = html_to_text("<p>Привет &amp; мир</p><div>Конец</div>");
        assert_eq!(text, "Привет & мирКонец");
    }

    #[test]
    fn html_to_text_numeric_entity() {
        assert_eq!(html_to_text("&#1042;&#38;"), "В&");
    }

    #[test]
    fn markdown_to_text_plain() {
        let text = markdown_to_text("# Заголовок\n\n**Жирный** и *курсив*");
        assert_eq!(text, "Заголовок\nЖирный и курсив");
    }

    #[test]
    fn markdown_to_text_links_and_lists() {
        let text = markdown_to_text("- первый\n- [ссылка](https://x)\n- `код`");
        assert_eq!(text, "первый\nссылка\nкод");
    }

    #[test]
    fn parse_csv_rows_handles_quotes() {
        let rows = parse_csv_rows("a,\"b,c\",\"d\"\"e\"\n1,2,3\n");
        assert_eq!(
            rows,
            vec![
                vec!["a".to_string(), "b,c".to_string(), "d\"e".to_string()],
                vec!["1".to_string(), "2".to_string(), "3".to_string()],
            ]
        );
    }

    #[test]
    fn parse_csv_rows_keeps_newline_inside_quotes() {
        let rows = parse_csv_rows("x,\"строка\nс переносом\",z");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0][1], "строка\nс переносом");
    }

    #[test]
    fn parse_csv_rows_skips_blank_lines() {
        let rows = parse_csv_rows("a,b\n\n\nc,d\n");
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn csv_to_text_joins_with_tabs() {
        assert_eq!(csv_to_text("a,b\n1,2"), "a\tb\n1\t2");
    }

    #[test]
    fn csv_to_html_escapes_cells() {
        let html = csv_to_html("a,<b>\n1,2");
        assert_eq!(
            html,
            "<html><body><table><tr><td>a</td><td>&lt;b&gt;</td></tr>\
             <tr><td>1</td><td>2</td></tr></table></body></html>"
        );
    }
}
