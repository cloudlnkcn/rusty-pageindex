//! ODT (OpenDocument Text) parser — used by LibreOffice / OpenOffice Writer.
//!
//! ODT is a ZIP archive whose `content.xml` carries the body as a flat list of
//! `text:h` (headings, with `text:outline-level`) and `text:p` (paragraphs).
//! We collapse that into the shared [`Paragraph`] model and reuse the generic
//! tree builder, so ODT documents get the same hierarchy as DOCX/Markdown.

use anyhow::{Context, Result};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use std::io::{BufReader, Cursor, Read};
use std::path::Path;
use zip::ZipArchive;

use super::common::{Paragraph, build_tree_from_paragraphs};
use crate::tree::Node;

pub struct OdtParser;

impl OdtParser {
    pub fn parse_to_tree<P: AsRef<Path>>(path: P) -> Result<Vec<Node>> {
        let xml = extract_content_xml(path.as_ref())?;
        let paragraphs = parse_content_xml(&xml)?;
        Ok(build_tree_from_paragraphs(&paragraphs))
    }
}

fn extract_content_xml(path: &Path) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path)
        .with_context(|| format!("Failed to open ODT: {}", path.display()))?;
    let mut archive = ZipArchive::new(file)
        .with_context(|| format!("Not a valid ODT/ZIP archive: {}", path.display()))?;

    let mut out = Vec::new();
    let mut reader = archive
        .by_name("content.xml")
        .context("ODT archive is missing content.xml")?;
    reader.read_to_end(&mut out)?;
    Ok(out)
}

fn parse_content_xml(xml: &[u8]) -> Result<Vec<Paragraph>> {
    let mut reader = Reader::from_reader(BufReader::new(Cursor::new(xml)));
    reader.config_mut().trim_text(true);

    let mut buf = Vec::new();
    let mut paragraphs: Vec<Paragraph> = Vec::new();
    let mut current_text = String::new();
    let mut heading_level: Option<usize> = None;
    let mut in_heading = false;
    let mut in_paragraph = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = local_name(e.name().as_ref());
                match local.as_str() {
                    "h" => {
                        flush(&mut paragraphs, &mut current_text, heading_level.take());
                        in_heading = true;
                        in_paragraph = false;
                        heading_level = read_outline_level(&e).or(Some(1));
                    }
                    "p" => {
                        flush(&mut paragraphs, &mut current_text, heading_level.take());
                        in_paragraph = true;
                        in_heading = false;
                        heading_level = None;
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let local = local_name(e.name().as_ref());
                if in_heading || in_paragraph {
                    match local.as_str() {
                        "tab" => current_text.push('\t'),
                        "line-break" => current_text.push('\n'),
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                let local = local_name(e.name().as_ref());
                if local == "h" || local == "p" {
                    flush(&mut paragraphs, &mut current_text, heading_level.take());
                    in_heading = false;
                    in_paragraph = false;
                }
            }
            Ok(Event::Text(t)) => {
                let active = in_heading || in_paragraph;
                if active && let Ok(s) = t.decode() {
                    current_text.push_str(&s);
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(anyhow::anyhow!("XML parse error: {}", e)),
        }
        buf.clear();
    }

    Ok(paragraphs)
}

fn flush(out: &mut Vec<Paragraph>, text: &mut String, level: Option<usize>) {
    if text.trim().is_empty() && level.is_none() {
        text.clear();
        return;
    }
    let taken = std::mem::take(text);
    out.push(Paragraph {
        heading_level: level,
        text: taken,
    });
}

/// Strip the XML namespace prefix from an element name (e.g. `text:h` -> `h`).
fn local_name(name: &[u8]) -> String {
    let s = std::str::from_utf8(name).unwrap_or("");
    s.rsplit_once(':')
        .map(|(_, local)| local)
        .unwrap_or(s)
        .to_string()
}

/// Read `text:outline-level` attribute (1-based).
fn read_outline_level(e: &BytesStart<'_>) -> Option<usize> {
    for attr in e.attributes().with_checks(true).flatten() {
        let key = attr.key.as_ref();
        if key == b"text:outline-level" || key == b"outline-level" {
            let bytes = attr.value.as_ref();
            if let Ok(val) = std::str::from_utf8(bytes)
                && let Ok(n) = val.parse::<usize>()
            {
                return Some(n.max(1));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_name_strips_namespace() {
        assert_eq!(local_name(b"text:h"), "h");
        assert_eq!(local_name(b"office:body"), "body");
        assert_eq!(local_name(b"h"), "h");
    }
}
