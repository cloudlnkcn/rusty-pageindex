//! Integration tests for the office-document parsers (DOCX, ODT, legacy .doc).
//!
//! Fixtures are built programmatically by writing real OOXML / OpenDocument
//! XML into a minimal ZIP archive, so no binary sample files need to live in
//! the repo. This also exercises the full path used by the indexer: ZIP open
//! -> XML parse -> paragraph extraction -> tree builder.

use rusty_page_indexer::parser::doc::DocParser;
use rusty_page_indexer::parser::docx::DocxParser;
use rusty_page_indexer::parser::odt::OdtParser;
use std::io::Write;
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Write a ZIP archive with the given (name, contents) entries to `path`.
fn write_zip(path: &std::path::Path, entries: &[(&str, &[u8])]) {
    let file = std::fs::File::create(path).unwrap();
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, bytes) in entries {
        zip.start_file(name, opts).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

// ---------------------------------------------------------------------------
// DOCX
// ---------------------------------------------------------------------------

const DOCX_WITH_HEADINGS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Introduction</w:t></w:r></w:p>
    <w:p><w:r><w:t>Welcome to the project.</w:t></w:r></w:p>
    <w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Setup</w:t></w:r></w:p>
    <w:p><w:r><w:t>Install dependencies first.</w:t></w:r></w:p>
    <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Usage</w:t></w:r></w:p>
    <w:p><w:r><w:t>Run the tool.</w:t></w:r></w:p>
  </w:body>
</w:document>"#;

const DOCX_NO_HEADINGS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Just a flat paragraph.</w:t></w:r></w:p>
    <w:p><w:r><w:t>Another line of text.</w:t></w:r></w:p>
  </w:body>
</w:document>"#;

const DOCX_OUTLINE_LEVEL: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:r><w:t>Title</w:t></w:r></w:p>
    <w:p><w:r><w:t>Body under title.</w:t></w:r></w:p>
  </w:body>
</w:document>"#;

#[test]
fn docx_builds_hierarchical_tree_from_headings() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("doc.docx");
    write_zip(
        &path,
        &[("word/document.xml", DOCX_WITH_HEADINGS.as_bytes())],
    );

    let tree = DocxParser::parse_to_tree(&path).unwrap();

    // Two top-level Heading1 nodes: "Introduction" and "Usage".
    assert_eq!(tree.len(), 2);
    let intro = &tree[0];
    assert_eq!(intro.title, "Introduction");
    assert_eq!(intro.text.as_deref(), Some("Welcome to the project."));
    // "Setup" (Heading2) nests under "Introduction".
    assert_eq!(intro.nodes.len(), 1);
    assert_eq!(intro.nodes[0].title, "Setup");
    assert_eq!(
        intro.nodes[0].text.as_deref(),
        Some("Install dependencies first.")
    );

    let usage = &tree[1];
    assert_eq!(usage.title, "Usage");
    assert_eq!(usage.text.as_deref(), Some("Run the tool."));
}

#[test]
fn docx_falls_back_to_single_document_node() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("flat.docx");
    write_zip(&path, &[("word/document.xml", DOCX_NO_HEADINGS.as_bytes())]);

    let tree = DocxParser::parse_to_tree(&path).unwrap();
    assert_eq!(tree.len(), 1);
    assert_eq!(tree[0].title, "Document");
    let text = tree[0].text.as_deref().unwrap();
    assert!(text.contains("Just a flat paragraph."));
    assert!(text.contains("Another line of text."));
}

#[test]
fn docx_recognises_outline_level() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("outline.docx");
    write_zip(
        &path,
        &[("word/document.xml", DOCX_OUTLINE_LEVEL.as_bytes())],
    );

    let tree = DocxParser::parse_to_tree(&path).unwrap();
    assert_eq!(tree.len(), 1);
    assert_eq!(tree[0].title, "Title");
    assert_eq!(tree[0].text.as_deref(), Some("Body under title."));
}

const DOCX_WITH_PRINTED_TOC: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Introduction .......... 1</w:t></w:r></w:p>
    <w:p><w:r><w:t>Background ............ 5</w:t></w:r></w:p>
    <w:p><w:r><w:t>Methods ............... 12</w:t></w:r></w:p>
    <w:p><w:r><w:t>Conclusion ............ 20</w:t></w:r></w:p>
    <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Introduction</w:t></w:r></w:p>
    <w:p><w:r><w:t>This is the real first chapter body.</w:t></w:r></w:p>
  </w:body>
</w:document>"#;

#[test]
fn docx_strips_printed_table_of_contents() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("with_toc.docx");
    write_zip(
        &path,
        &[("word/document.xml", DOCX_WITH_PRINTED_TOC.as_bytes())],
    );

    let tree = DocxParser::parse_to_tree(&path).unwrap();
    // The 4 TOC lines (dot-leader + page number) must be dropped; only the
    // "Introduction" heading and its real body remain.
    assert_eq!(tree.len(), 1, "one heading after TOC strip");
    assert_eq!(tree[0].title, "Introduction");
    let text = tree[0].text.as_deref().unwrap();
    assert!(text.contains("real first chapter body"));
    // The TOC page numbers must NOT appear anywhere in the tree.
    let whole = serde_json::to_string(&tree).unwrap();
    assert!(
        !whole.contains("..........") && !whole.contains("Conclusion ............"),
        "TOC entries leaked into tree: {whole}"
    );
}

#[test]
fn docx_invalid_zip_errors() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("broken.docx");
    std::fs::write(&path, b"not a zip file at all").unwrap();

    let result = DocxParser::parse_to_tree(&path);
    assert!(result.is_err());
}

#[test]
fn docx_missing_document_xml_errors() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("empty.docx");
    // Valid ZIP but no word/document.xml inside.
    write_zip(&path, &[("unrelated.txt", b"hello")]);

    let result = DocxParser::parse_to_tree(&path);
    assert!(result.is_err());
}

// ---------------------------------------------------------------------------
// ODT
// ---------------------------------------------------------------------------

const ODT_WITH_HEADINGS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
                         xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
  <office:body>
    <office:text>
      <text:h text:outline-level="1">Architecture</text:h>
      <text:p>The system has three layers.</text:p>
      <text:h text:outline-level="2">Frontend</text:h>
      <text:p>Built with web tech.</text:p>
      <text:h text:outline-level="1">Deployment</text:h>
      <text:p>Use containers.</text:p>
    </office:text>
  </office:body>
</office:document-content>"#;

#[test]
fn odt_builds_hierarchical_tree_from_headings() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("doc.odt");
    write_zip(&path, &[("content.xml", ODT_WITH_HEADINGS.as_bytes())]);

    let tree = OdtParser::parse_to_tree(&path).unwrap();
    assert_eq!(tree.len(), 2);

    let arch = &tree[0];
    assert_eq!(arch.title, "Architecture");
    assert_eq!(arch.text.as_deref(), Some("The system has three layers."));
    assert_eq!(arch.nodes.len(), 1);
    assert_eq!(arch.nodes[0].title, "Frontend");
    assert_eq!(arch.nodes[0].text.as_deref(), Some("Built with web tech."));

    let deploy = &tree[1];
    assert_eq!(deploy.title, "Deployment");
    assert_eq!(deploy.text.as_deref(), Some("Use containers."));
}

#[test]
fn odt_invalid_zip_errors() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("broken.odt");
    std::fs::write(&path, b"garbage").unwrap();

    let result = OdtParser::parse_to_tree(&path);
    assert!(result.is_err());
}

// ---------------------------------------------------------------------------
// DOCX image extraction
// ---------------------------------------------------------------------------

// A minimal 1x1 transparent PNG (67 bytes) — valid PNG the vision path must
// accept. Generated once; hardcoded so the test has no image-tool dependency.
const MIN_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG signature
    0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, // IHDR chunk header
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, // 1x1
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, // RGBA, CRC
    0x89, 0x00, 0x00, 0x00, 0x0B, 0x49, 0x44, 0x41, // IDAT
    0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
    0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

#[test]
fn docx_extracts_embedded_images() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("with_image.docx");
    // A DOCX is a ZIP; put a minimal document.xml plus a media part.
    write_zip(
        &path,
        &[
            ("word/document.xml", DOCX_NO_HEADINGS.as_bytes()),
            ("word/media/image1.png", MIN_PNG),
            ("word/media/image2.png", MIN_PNG),
            // Non-image media must be skipped without error.
            ("word/media/diagram.emf", b"emf-bytes"),
        ],
    );

    let images = DocxParser::extract_images(&path).unwrap();
    // Two PNGs extracted, EMF skipped.
    assert_eq!(images.len(), 2, "expected 2 images, got {}", images.len());
    assert!(images.iter().all(|i| i.mime == "image/png"));
    // Each data URI must be a valid base64 data URL.
    for img in &images {
        let uri = img.data_uri();
        assert!(uri.starts_with("data:image/png;base64,"));
        assert!(uri.len() > "data:image/png;base64,".len());
    }
}

#[test]
fn docx_no_images_returns_empty() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("no_image.docx");
    write_zip(&path, &[("word/document.xml", DOCX_NO_HEADINGS.as_bytes())]);

    let images = DocxParser::extract_images(&path).unwrap();
    assert!(images.is_empty(), "expected no images");
}

// ---------------------------------------------------------------------------
// Legacy .doc
// ---------------------------------------------------------------------------

#[test]
fn doc_cfb_magic_errors_with_helpful_message() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("legacy.doc");
    // CFB magic + no extractable text.
    let mut bytes = vec![0xD0u8, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    bytes.extend_from_slice(&[0u8; 64]);
    std::fs::write(&path, &bytes).unwrap();

    let result = DocParser::parse_to_tree(&path);
    assert!(result.is_err());
    let msg = result.unwrap_err().to_string();
    assert!(
        msg.contains("Compound File Binary") || msg.contains(".docx"),
        "unexpected error message: {msg}"
    );
}

#[test]
fn doc_plain_text_fallback_extracts_runs() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("plaintext.doc");
    // No CFB magic, but contains readable text -> best-effort extraction.
    let mut bytes = vec![0u8; 8];
    bytes.extend_from_slice(b"\x00\x00The quick brown fox\x00\x00jumps over\x00");
    std::fs::write(&path, &bytes).unwrap();

    let tree = DocParser::parse_to_tree(&path).unwrap();
    assert_eq!(tree.len(), 1);
    let text = tree[0].text.as_deref().unwrap();
    assert!(text.contains("The quick brown fox"));
    assert!(text.contains("jumps over"));
}

#[test]
fn doc_unrecognized_garbage_errors() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("noise.doc");
    std::fs::write(&path, b"\x01\x02\x03\x04").unwrap();

    let result = DocParser::parse_to_tree(&path);
    assert!(result.is_err());
}

// ---------------------------------------------------------------------------
// Indexer integration: new extensions are picked up end-to-end
// ---------------------------------------------------------------------------

#[test]
fn indexer_picks_up_docx_and_odt() {
    // Build a real DOCX and ODT, run the binary `index`, and confirm both
    // appear as File nodes in the resulting tree.
    let config_dir = tempdir().unwrap();
    let data_dir = tempdir().unwrap();

    let docx_path = data_dir.path().join("note.docx");
    write_zip(
        &docx_path,
        &[("word/document.xml", DOCX_WITH_HEADINGS.as_bytes())],
    );

    let odt_path = data_dir.path().join("spec.odt");
    write_zip(&odt_path, &[("content.xml", ODT_WITH_HEADINGS.as_bytes())]);

    std::fs::write(
        config_dir.path().join("config.toml"),
        "openai_api_key = 'dummy'\ndefault_model = 'gpt-4o'",
    )
    .unwrap();

    use assert_cmd::Command;
    let mut cmd = Command::cargo_bin("rusty-page-indexer").unwrap();
    cmd.env("RINDEX_CONFIG_DIR", config_dir.path())
        .arg("index")
        .arg(data_dir.path())
        .arg("--no-color")
        .assert()
        .success();

    // Find the produced index tree and verify both files were parsed.
    let manifest_path = config_dir.path().join("manifest.json");
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    let hash = manifest["indices"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap()["hash"]
        .as_str()
        .unwrap()
        .to_string();

    let tree_path = config_dir
        .path()
        .join("indices")
        .join(format!("{hash}.json"));
    let tree: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&tree_path).unwrap()).unwrap();
    let titles: Vec<&str> = tree[0]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["title"].as_str().unwrap())
        .collect();
    assert!(
        titles.contains(&"note.docx"),
        "docx not indexed: {titles:?}"
    );
    assert!(titles.contains(&"spec.odt"), "odt not indexed: {titles:?}");

    // The DOCX "Introduction" heading must have survived as a child section.
    let docx_node = tree[0]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["title"] == "note.docx")
        .unwrap();
    let has_intro = docx_node["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["title"] == "Introduction");
    assert!(has_intro, "DOCX heading not preserved as section");
}
