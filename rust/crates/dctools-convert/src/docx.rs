//! Чтение текста из DOCX и простая генерация DOCX-документа.

use std::io::{Cursor, Seek, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::ConvertError;

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;

const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

/// Читает текст из DOCX-файла.
pub fn read_text(path: &Path) -> Result<String, ConvertError> {
    let bytes = std::fs::read(path).map_err(|err| ConvertError::Read(err.to_string()))?;
    read_text_bytes(&bytes)
}

/// Читает текст из байтов DOCX.
pub fn read_text_bytes(bytes: &[u8]) -> Result<String, ConvertError> {
    use std::io::Read;
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).map_err(|err| ConvertError::Docx(err.to_string()))?;
    let mut file = archive
        .by_name("word/document.xml")
        .map_err(|err| ConvertError::Docx(format!("нет word/document.xml: {err}")))?;
    let mut xml = String::new();
    file.read_to_string(&mut xml)
        .map_err(|err| ConvertError::Docx(err.to_string()))?;
    Ok(xml_to_text(&xml))
}

/// Собирает DOCX из обычного текста (по абзацу на строку).
pub fn write_text(text: &str) -> Result<Vec<u8>, ConvertError> {
    let mut buffer = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buffer);
        write_part(&mut zip, "[Content_Types].xml", CONTENT_TYPES)?;
        write_part(&mut zip, "_rels/.rels", RELS)?;
        write_part(&mut zip, "word/document.xml", &document_xml(text))?;
        zip.finish()
            .map_err(|err| ConvertError::Docx(err.to_string()))?;
    }
    Ok(buffer.into_inner())
}

fn write_part<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    name: &str,
    body: &str,
) -> Result<(), ConvertError> {
    zip.start_file(name, SimpleFileOptions::default())
        .map_err(|err| ConvertError::Docx(err.to_string()))?;
    zip.write_all(body.as_bytes())
        .map_err(|err| ConvertError::Docx(err.to_string()))
}

fn document_xml(text: &str) -> String {
    let mut body = String::new();
    for line in text.lines() {
        body.push_str("<w:p><w:r><w:t xml:space=\"preserve\">");
        escape_xml(&mut body, line);
        body.push_str("</w:t></w:r></w:p>");
    }
    if body.is_empty() {
        body.push_str("<w:p/>");
    }
    format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
            "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">",
            "<w:body>{body}<w:sectPr/></w:body></w:document>"
        ),
        body = body
    )
}

fn escape_xml(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
}

fn xml_to_text(xml: &str) -> String {
    let mut out = String::new();
    let mut index = 0;
    while index < xml.len() {
        if xml.as_bytes()[index] == b'<' {
            let Some(end) = xml[index..].find('>') else {
                break;
            };
            let tag = &xml[index + 1..index + end];
            if tag.starts_with("/w:p") {
                out.push('\n');
            } else if tag.starts_with("w:tab") {
                out.push('\t');
            } else if tag.starts_with("w:br") {
                out.push('\n');
            }
            index += end + 1;
        } else {
            let end = xml[index..]
                .find('<')
                .map_or(xml.len(), |position| index + position);
            push_unescaped(&mut out, &xml[index..end]);
            index = end;
        }
    }
    out
}

fn push_unescaped(out: &mut String, text: &str) {
    let mut rest = text;
    while let Some(position) = rest.find('&') {
        out.push_str(&rest[..position]);
        let Some(end) = rest[position..].find(';') else {
            out.push_str(&rest[position..]);
            return;
        };
        let entity = &rest[position + 1..position + end];
        out.push(match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => ' ',
        });
        rest = &rest[position + end + 1..];
    }
    out.push_str(rest);
}
