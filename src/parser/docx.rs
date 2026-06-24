//! DOCX (Microsoft Word) parser.
//!
//! DOCX is a ZIP container whose `word/document.xml` holds the document body as
//! a sequence of `<w:p>` paragraphs. Each paragraph may carry a `<w:pStyle>`
//! whose `val` identifies a heading level (`Heading1`, `标题 1`, ...). We turn
//! those paragraphs into the shared [`Paragraph`] list and reuse the generic
//! tree builder, so DOCX documents get a real Folder→Section hierarchy when
//! they use Word heading styles, and fall back to a single-root node otherwise.

use anyhow::{Context, Result};
use base64::Engine as _;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use std::io::{BufReader, Cursor, Read};
use std::path::Path;
use zip::ZipArchive;

use super::common::{ExtractedImage, Paragraph, build_tree_from_paragraphs, strip_printed_toc};
use crate::tree::Node;

pub struct DocxParser;

impl DocxParser {
    /// Parse a DOCX file into a hierarchical node tree.
    pub fn parse_to_tree<P: AsRef<Path>>(path: P) -> Result<Vec<Node>> {
        let xml = extract_document_xml(path.as_ref())?;
        let mut paragraphs = parse_document_xml(&xml)?;
        // Drop printed tables of contents (a DOCX can carry a TOC page as normal
        // paragraphs in the body, separate from the heading-based structure).
        strip_printed_toc(&mut paragraphs);
        Ok(build_tree_from_paragraphs(&paragraphs))
    }

    /// Flat text extraction (useful for fallback / debugging).
    pub fn extract_text<P: AsRef<Path>>(path: P) -> Result<String> {
        let xml = extract_document_xml(path.as_ref())?;
        let paragraphs = parse_document_xml(&xml)?;
        Ok(paragraphs
            .into_iter()
            .map(|p| p.text)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"))
    }

    /// Extract embedded images from a DOCX, ready to send to a vision LLM.
    ///
    /// DOCX stores images as separate parts under `word/media/` (image1.png,
    /// image2.jpeg, ...). We enumerate those, read their bytes, and base64-
    /// encode them with the MIME type inferred from the extension. No position
    /// mapping to `<w:drawing>` is performed — every image is returned, in
    /// archive order. Vector/unsupported formats (emf, wmf, tiff) are skipped
    /// with a log line; only png/jpeg are supported (the formats vision models
    /// reliably accept).
    pub fn extract_images<P: AsRef<Path>>(path: P) -> Result<Vec<ExtractedImage>> {
        let file = std::fs::File::open(path.as_ref())
            .with_context(|| format!("Failed to open DOCX: {}", path.as_ref().display()))?;
        let mut archive = ZipArchive::new(file).with_context(|| {
            format!("Not a valid DOCX/ZIP archive: {}", path.as_ref().display())
        })?;

        let mut out: Vec<ExtractedImage> = Vec::new();
        for i in 0..archive.len() {
            let mut entry = match archive.by_index(i) {
                Ok(e) => e,
                Err(_) => continue,
            };
            let name = entry.name().to_string();
            if !name.starts_with("word/media/") {
                continue;
            }
            let mime = match name
                .rsplit('.')
                .next()
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("png") => "image/png",
                Some("jpg") | Some("jpeg") => "image/jpeg",
                other => {
                    tracing::debug!("Skipping non-raster DOCX media part {name} ({other:?})");
                    continue;
                }
            };
            let mut bytes = Vec::new();
            if entry.read_to_end(&mut bytes).is_err() {
                continue;
            }
            out.push(ExtractedImage {
                mime: mime.to_string(),
                b64: base64::engine::general_purpose::STANDARD.encode(&bytes),
            });
        }
        Ok(out)
    }
}

/// Read `word/document.xml` out of the DOCX ZIP container.
fn extract_document_xml(path: &Path) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path)
        .with_context(|| format!("Failed to open DOCX: {}", path.display()))?;
    let mut archive = ZipArchive::new(file)
        .with_context(|| format!("Not a valid DOCX/ZIP archive: {}", path.display()))?;

    let mut out = Vec::new();
    let mut reader = archive
        .by_name("word/document.xml")
        .context("DOCX archive is missing word/document.xml")?;
    reader.read_to_end(&mut out)?;
    Ok(out)
}

/// Walk the document body and emit one [`Paragraph`] per `<w:p>`.
fn parse_document_xml(xml: &[u8]) -> Result<Vec<Paragraph>> {
    let mut reader = Reader::from_reader(BufReader::new(Cursor::new(xml)));
    reader.config_mut().trim_text(true);

    let mut paragraphs: Vec<Paragraph> = Vec::new();
    let mut buf = Vec::new();

    // Paragraph-scoped state.
    let mut in_paragraph = false;
    let mut in_run = false;
    let mut current_text = String::new();
    let mut pending_pstyle: Option<String> = None;
    let mut collected_pstyles: Vec<String> = Vec::new();
    let mut heading_level: Option<usize> = None;
    // Break state inside a run (w:br) and tab state (w:tab).
    let mut pending_break = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                match e.name().as_ref() {
                    b"w:p" => {
                        in_paragraph = true;
                        current_text.clear();
                        pending_pstyle = None;
                        collected_pstyles.clear();
                        heading_level = None;
                    }
                    b"w:r" => in_run = true,
                    b"w:pStyle" => {
                        if let Some(val) = read_w_val(&e) {
                            pending_pstyle = Some(val);
                        }
                    }
                    b"w:outlineLvl" => {
                        if let Some(val) = read_w_val(&e)
                            && let Ok(n) = val.parse::<usize>()
                        {
                            // outlineLvl val is 0-based: 0 == Heading 1.
                            heading_level = Some(n + 1);
                        }
                    }
                    b"w:tab" if in_run => {
                        current_text.push('\t');
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => match e.name().as_ref() {
                b"w:pStyle" => {
                    if let Some(val) = read_w_val(&e) {
                        pending_pstyle = Some(val);
                    }
                }
                b"w:outlineLvl" => {
                    if let Some(val) = read_w_val(&e)
                        && let Ok(n) = val.parse::<usize>()
                    {
                        heading_level = Some(n + 1);
                    }
                }
                b"w:tab" if in_run => {
                    current_text.push('\t');
                }
                b"w:br" | b"w:cr" => {
                    pending_break = true;
                }
                _ => {}
            },
            Ok(Event::End(e)) => {
                match e.name().as_ref() {
                    b"w:p" => {
                        // Finalize paragraph.
                        if let Some(style) = pending_pstyle.take() {
                            collected_pstyles.push(style);
                        }
                        let level = heading_level.or_else(|| {
                            collected_pstyles
                                .iter()
                                .find_map(|s| style_to_heading_level(s))
                        });
                        let text = std::mem::take(&mut current_text);
                        if !text.trim().is_empty() || level.is_some() {
                            paragraphs.push(Paragraph {
                                heading_level: level,
                                text,
                            });
                        }
                        in_paragraph = false;
                        in_run = false;
                        pending_break = false;
                    }
                    b"w:r" => {
                        in_run = false;
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(t)) => {
                if in_run && in_paragraph {
                    if pending_break {
                        current_text.push('\n');
                        pending_break = false;
                    }
                    if let Ok(s) = t.decode() {
                        current_text.push_str(&s);
                    }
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

/// Read the `w:val` attribute off a `<w:pStyle w:val="..."/>`-style element.
fn read_w_val(e: &BytesStart<'_>) -> Option<String> {
    for attr in e.attributes().with_checks(true).flatten() {
        if attr.key.as_ref() == b"w:val" || attr.key.as_ref() == b"val" {
            let bytes = attr.value.as_ref();
            return Some(String::from_utf8_lossy(bytes).into_owned());
        }
    }
    None
}

/// Recognise a `pStyle` value as a Word heading and return its level (1-based).
///
/// Word ships with English (`Heading1`), localised (`标题 1`, `Titre 1`), and
/// numeric (`1`) style names. We match the common variants loosely.
fn style_to_heading_level(style: &str) -> Option<usize> {
    let lower = style.to_ascii_lowercase();

    // English "Heading1" / "heading 1".
    if let Some(rest) = lower.strip_prefix("heading") {
        let rest = rest.trim();
        if let Ok(n) = rest.parse::<usize>() {
            return Some(n.max(1));
        }
    }

    // "标题 1" (zh), "Titre 1" (fr), "Überschrift 1" (de), "Nagłówek 1" (pl), ...
    // Pull the trailing run of ASCII digits off the (Unicode-aware) end. If the
    // remainder is non-empty and non-numeric, treat it as a localised heading
    // prefix and use those digits as the level.
    let chars: Vec<char> = lower.chars().collect();
    let mut split = chars.len();
    while split > 0 && chars[split - 1].is_ascii_digit() {
        split -= 1;
    }
    if split < chars.len() && split > 0 {
        let num: String = chars[split..].iter().collect();
        let prefix: String = chars[..split].iter().collect();
        if let Ok(n) = num.parse::<usize>() {
            // Reject pure-digit input (already handled above as English, or it
            // is just a stray number style name).
            return Some(n.max(1));
        }
        let _ = prefix; // prefix presence guarantees it's not a bare number
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_recognition_english() {
        assert_eq!(style_to_heading_level("Heading1"), Some(1));
        assert_eq!(style_to_heading_level("Heading2"), Some(2));
        assert_eq!(style_to_heading_level("heading 3"), Some(3));
    }

    #[test]
    fn style_recognition_localised() {
        assert_eq!(style_to_heading_level("标题 1"), Some(1));
        assert_eq!(style_to_heading_level("标题1"), Some(1));
        assert_eq!(style_to_heading_level("Titre 2"), Some(2));
    }

    #[test]
    fn style_recognition_non_heading() {
        assert_eq!(style_to_heading_level("Normal"), None);
        assert_eq!(style_to_heading_level("Title"), None);
        assert_eq!(style_to_heading_level("BodyText"), None);
    }
}
