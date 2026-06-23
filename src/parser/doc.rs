//! Legacy `.doc` (Word 97–2003) handling.
//!
//! The `.doc` format is an opaque binary Compound File Binary (CFB) container
//! with no stable, dependency-light Rust parser available. Rather than silently
//! skipping these files, we detect them explicitly and surface a clear error so
//! the indexer logs a useful warning. Users are nudged toward converting to
//! `.docx`, which is fully supported.
//!
//! If the `.doc` file actually contains a flat text stream (some tools produce
//! this), we extract the printable ASCII/UTF-8 run as a best-effort fallback.

use anyhow::{Result, anyhow};
use std::path::Path;

use crate::tree::Node;

pub struct DocParser;

impl DocParser {
    pub fn parse_to_tree<P: AsRef<Path>>(path: P) -> Result<Vec<Node>> {
        let bytes = std::fs::read(path.as_ref())?;

        // Heuristic: real Word .doc files start with the CFB magic
        // D0 CF 11 E0 A1 B1 1A E1 (Compound File Binary header).
        let is_cfb =
            bytes.len() >= 8 && bytes[0..8] == [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

        // Best-effort text extraction: pull long runs of printable chars.
        if let Some(text) = extract_printable_runs(&bytes)
            && !text.trim().is_empty()
        {
            let mut root = Node::new(
                path.as_ref()
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into(),
                "root".to_string(),
            );
            root.text = Some(text);
            return Ok(vec![root]);
        }

        if is_cfb {
            Err(anyhow!(
                "Legacy binary .doc not fully supported (Compound File Binary). \
                 Please convert '{}' to .docx for full indexing.",
                path.as_ref().display()
            ))
        } else {
            Err(anyhow!(
                "Could not extract text from '{}' (unrecognized .doc format).",
                path.as_ref().display()
            ))
        }
    }
}

/// Extract runs of printable characters (ASCII >= 0x20 plus common whitespace),
/// collapsing them into a single string. Good enough for plain-text-stored
/// .doc files; returns None if nothing usable was found.
fn extract_printable_runs(bytes: &[u8]) -> Option<String> {
    let mut out = String::new();
    let mut run = String::new();

    let flush = |run: &mut String, out: &mut String| {
        if run.chars().count() >= 4 {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(run);
        }
        run.clear();
    };

    for &b in bytes {
        match b {
            0x20..=0x7E => run.push(b as char),
            0x09 | 0x0A | 0x0D => run.push(b as char),
            0xC2..=0xEF if !run.is_empty() => {
                // Possible start of a UTF-8 multi-byte sequence; keep raw bytes.
                // (Best-effort: we accept that some runs may break on multi-byte
                // boundaries, but printable ASCII runs dominate real text.)
                run.push(b as char);
            }
            _ => {
                flush(&mut run, &mut out);
            }
        }
    }
    flush(&mut run, &mut out);

    if out.is_empty() { None } else { Some(out) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printable_runs_extracts_text() {
        let bytes = b"\x00\x00Hello World\x00\x00\x00More text here\x00";
        let text = extract_printable_runs(bytes).unwrap();
        assert!(text.contains("Hello World"));
        assert!(text.contains("More text here"));
    }

    #[test]
    fn printable_runs_ignores_short_noise() {
        let bytes = b"\x01\x02ab\x00\x01\x02";
        assert!(extract_printable_runs(bytes).is_none());
    }

    #[test]
    fn cfb_magic_detected() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(
            tmp.path(),
            [0xD0u8, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0x00, 0x00],
        )
        .unwrap();
        let res = DocParser::parse_to_tree(tmp.path());
        // No extractable text -> should error with the CFB message.
        assert!(res.is_err());
        let msg = res.unwrap_err().to_string();
        assert!(msg.contains("Compound File Binary"));
    }
}
