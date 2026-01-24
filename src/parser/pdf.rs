use anyhow::{Context, Result};
use std::path::Path;

pub struct PdfParser;

impl PdfParser {
    pub fn extract_text<P: AsRef<Path>>(path: P) -> Result<String> {
        let content = pdf_extract::extract_text(path).context("Failed to extract text from PDF")?;
        Ok(content)
    }
}
