//! Shared helpers for structured-document parsers (DOCX, ODT, ...).
//!
//! These formats expose two things in common: a sequence of paragraphs, each of
//! which is either a heading (with an integer level) or body text. The helpers
//! here turn that flat list into the same hierarchical `Node` tree that the
//! Markdown parser produces, so DOCX/ODT flow through the indexer unchanged.

use crate::tree::Node;

/// A single paragraph extracted from a structured document.
#[derive(Debug, Clone)]
pub struct Paragraph {
    /// `Some(level)` marks a heading (1 = top level). `None` is body text.
    pub heading_level: Option<usize>,
    pub text: String,
}

/// An embedded image extracted from a document, ready to send to a vision LLM.
///
/// `b64` is the raw base64-encoded image bytes (no `data:` prefix); `mime` is
/// the MIME type (`"image/jpeg"` or `"image/png"`). Callers assemble the full
/// `data:{mime};base64,{b64}` data URI when building the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedImage {
    pub mime: String,
    pub b64: String,
}

impl ExtractedImage {
    /// Build the full data URI suitable for an OpenAI-compatible `image_url`.
    pub fn data_uri(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.b64)
    }
}

impl Paragraph {
    pub fn heading(level: usize, text: impl Into<String>) -> Self {
        Self {
            heading_level: Some(level),
            text: text.into(),
        }
    }

    pub fn body(text: impl Into<String>) -> Self {
        Self {
            heading_level: None,
            text: text.into(),
        }
    }
}

/// Build a hierarchical tree from an ordered list of paragraphs.
///
/// Headings become parent nodes (nested by level), body paragraphs accumulate
/// as the `text` of the innermost enclosing heading. If no headings are present
/// at all, the entire content is wrapped into a single "Document" root node —
/// matching the existing PDF / headerless-Markdown behaviour.
pub fn build_tree_from_paragraphs(paragraphs: &[Paragraph]) -> Vec<Node> {
    let has_headings = paragraphs.iter().any(|p| p.heading_level.is_some());

    // No headings -> single root node with the full body text (PDF-style).
    if !has_headings {
        let body = join_body(paragraphs);
        if body.trim().is_empty() {
            return Vec::new();
        }
        let mut node = Node::new("Document".to_string(), "0001".to_string());
        node.text = Some(body);
        return vec![node];
    }

    let mut root_nodes: Vec<Node> = Vec::new();
    // Stack of (level, node). The node holds the heading content; body text is
    // appended to the deepest node currently on the stack.
    let mut stack: Vec<(usize, Node)> = Vec::new();
    let mut id_counter = 0u32;
    // Body text that appears before the first heading has no enclosing section.
    // Collect it into a preamble rather than panicking; it becomes a leading
    // root node titled after the document (e.g. an abstract / introduction).
    let mut preamble: Vec<String> = Vec::new();

    // Seed an implicit root so body text before the first heading has a home.
    let push_node = |level: usize,
                     title: String,
                     counter: &mut u32,
                     stack: &mut Vec<(usize, Node)>,
                     roots: &mut Vec<Node>| {
        *counter += 1;
        let node = Node::new(title, format!("{:04}", counter));
        // Pop any siblings/deeper nodes before attaching under the right parent.
        while let Some((top_level, _)) = stack.last() {
            if *top_level >= level {
                let (_, finished) = stack.pop().unwrap();
                if let Some((_, parent)) = stack.last_mut() {
                    parent.nodes.push(finished);
                } else {
                    roots.push(finished);
                }
            } else {
                break;
            }
        }
        stack.push((level, node));
    };

    for para in paragraphs {
        match para.heading_level {
            Some(level) => {
                let level = level.max(1);
                push_node(
                    level,
                    para.text.trim().to_string(),
                    &mut id_counter,
                    &mut stack,
                    &mut root_nodes,
                );
            }
            None => {
                let line = &para.text;
                if line.trim().is_empty() {
                    continue;
                }
                match stack.last_mut() {
                    Some((_, target)) => {
                        let buf = target.text.get_or_insert_with(String::new);
                        if !buf.is_empty() {
                            buf.push('\n');
                        }
                        buf.push_str(line);
                    }
                    // Body before the first heading: collect as a preamble
                    // instead of panicking (a document may start with an
                    // abstract/introduction before any heading).
                    None => preamble.push(line.clone()),
                }
            }
        }
    }

    // Flush remaining stack.
    while let Some((_, finished)) = stack.pop() {
        if let Some((_, parent)) = stack.last_mut() {
            parent.nodes.push(finished);
        } else {
            root_nodes.push(finished);
        }
    }

    // If body text preceded the first heading, emit it as a leading section so
    // it isn't lost (abstracts, document purpose statements, etc.).
    if !preamble.is_empty() {
        id_counter += 1;
        let mut node = Node::new("Document".to_string(), format!("{:04}", id_counter));
        node.text = Some(preamble.join("\n"));
        root_nodes.insert(0, node);
    }

    root_nodes
}

fn join_body(paragraphs: &[Paragraph]) -> String {
    paragraphs
        .iter()
        .map(|p| p.text.as_str())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Minimum number of consecutive TOC-style lines required to treat a block as
/// a printed table of contents (and drop it). 3 is high enough to avoid
/// dropping a stray "see page 12" reference, low enough to catch short TOCs.
const TOC_MIN_RUN: usize = 3;

/// Remove printed tables of contents from a paragraph list, in place.
///
/// A printed TOC is a run of consecutive paragraphs shaped like
/// `Title .... page` (dot leaders, tab-aligned, or "Title - page"). We detect
/// runs of `>= TOC_MIN_RUN` such paragraphs and drop them. Real headings are
/// safe — they have no trailing page number, so they don't match the pattern.
///
/// This runs *before* `build_tree_from_paragraphs` and is shared by the PDF
/// and DOCX parsers (both can carry a printed TOC in the body text).
pub fn strip_printed_toc(paragraphs: &mut Vec<Paragraph>) {
    if paragraphs.len() < TOC_MIN_RUN {
        return;
    }

    // First, find which indices look like TOC lines. A TOC line is a body
    // paragraph (no heading level) whose trimmed text matches the leader+page
    // pattern. We deliberately exclude heading paragraphs so a sequence of
    // real headings is never mistaken for a TOC.
    let looks_like_toc: Vec<bool> = paragraphs
        .iter()
        .map(|p| p.heading_level.is_none() && is_toc_line(&p.text))
        .collect();

    // Collect index ranges that are runs of >= TOC_MIN_RUN consecutive TOC
    // lines, then drop them (highest index first to keep indices stable).
    let mut to_remove: Vec<usize> = Vec::new();
    let mut run_start: Option<usize> = None;
    let mut run_len = 0usize;

    let flush_run = |start: Option<usize>, len: usize, to_remove: &mut Vec<usize>| {
        if len >= TOC_MIN_RUN
            && let Some(s) = start
        {
            for i in s..s + len {
                to_remove.push(i);
            }
        }
    };

    for (i, &is_toc) in looks_like_toc.iter().enumerate() {
        if is_toc {
            if run_start.is_none() {
                run_start = Some(i);
                run_len = 0;
            }
            run_len += 1;
        } else {
            flush_run(run_start, run_len, &mut to_remove);
            run_start = None;
            run_len = 0;
        }
    }
    flush_run(run_start, run_len, &mut to_remove);

    // Remove in reverse so earlier indices stay valid.
    for i in to_remove.into_iter().rev() {
        paragraphs.remove(i);
    }
}

/// Does this line look like a printed-TOC entry? Matches:
///   "Title ........ 12"   (dot leaders)
///   "Title\t\t12"         (tab-aligned)
///   "Title - 12"          (dash separator)
///   "Title 12"            (whitespace + page number, but only if the title
///                          part has enough content to avoid matching every
///                          short numeric line)
fn is_toc_line(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }

    // Must END with a 1-4 digit page number (TOC entries always do).
    // Split off the trailing number.
    let last_tok = t.rsplit(|c: char| c.is_whitespace() || c == '.' || c == '\t');
    let page_num = last_tok.clone().next();
    let Some(num) = page_num else { return false };
    if num.len() > 4 || !num.chars().all(|c| c.is_ascii_digit()) || num.is_empty() {
        return false;
    }

    // Require a leader/separator between the title and the number:
    //   - runs of dots (....), tabs (\t+), or a dash surrounded by spaces
    //     -> classic TOC alignment
    //   - OR the remainder before the number is "long enough" (>= 3 chars)
    //     to be a real title, to avoid matching stray "see 12" lines.
    let before_num_len = t.len() - num.len();
    let before = t[..before_num_len].trim_end_matches([' ', '.', '\t', '-']);
    if before.len() < 3 {
        return false;
    }

    // Strong signal: explicit leader (dots or tabs) right before the number.
    // Trim trailing whitespace first so "Title......... 12" (trailing space
    // before the page number) is still recognised as dot-led.
    let leader_region = t[..before_num_len].trim_end_matches(' ');
    leader_region.ends_with("...")
        || leader_region.ends_with('\t')
        || leader_region.ends_with(" -")
        || leader_region.ends_with(" —")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::NodeType;

    #[test]
    fn extracted_image_data_uri() {
        let img = ExtractedImage {
            mime: "image/jpeg".into(),
            b64: "abc123".into(),
        };
        assert_eq!(img.data_uri(), "data:image/jpeg;base64,abc123");

        let png = ExtractedImage {
            mime: "image/png".into(),
            b64: "".into(),
        };
        assert_eq!(png.data_uri(), "data:image/png;base64,");
    }

    #[test]
    fn no_headings_single_document_node() {
        let paras = vec![Paragraph::body("Hello"), Paragraph::body("World")];
        let tree = build_tree_from_paragraphs(&paras);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].title, "Document");
        assert_eq!(tree[0].text.as_deref(), Some("Hello\nWorld"));
    }

    #[test]
    fn headings_nest_by_level() {
        let paras = vec![
            Paragraph::heading(1, "Intro"),
            Paragraph::body("welcome"),
            Paragraph::heading(2, "Details"),
            Paragraph::body("deep info"),
            Paragraph::heading(1, "End"),
            Paragraph::body("bye"),
        ];
        let tree = build_tree_from_paragraphs(&paras);
        assert_eq!(tree.len(), 2);
        assert_eq!(tree[0].title, "Intro");
        assert_eq!(tree[0].text.as_deref(), Some("welcome"));
        assert_eq!(tree[0].nodes.len(), 1);
        assert_eq!(tree[0].nodes[0].title, "Details");
        assert_eq!(tree[0].nodes[0].text.as_deref(), Some("deep info"));
        assert_eq!(tree[1].title, "End");
        assert_eq!(tree[1].text.as_deref(), Some("bye"));
    }

    #[test]
    fn preserves_node_type_section() {
        let paras = vec![Paragraph::heading(1, "T"), Paragraph::body("x")];
        let tree = build_tree_from_paragraphs(&paras);
        assert_eq!(tree[0].node_type, NodeType::Section);
    }

    #[test]
    fn body_before_first_heading_does_not_panic() {
        // Regression: a document that starts with body text (abstract /
        // introduction) BEFORE the first heading used to panic with
        // "stack is seeded with a root before body text". The preamble must
        // be collected into a leading "Document" node instead.
        let paras = vec![
            Paragraph::body("This document defines the policy."),
            Paragraph::body("It applies to all teams."),
            Paragraph::heading(1, "Scope"),
            Paragraph::body("scope body"),
        ];
        let tree = build_tree_from_paragraphs(&paras);
        // Preamble becomes a leading "Document" node, then the Scope heading.
        assert_eq!(tree.len(), 2);
        assert_eq!(tree[0].title, "Document");
        assert_eq!(
            tree[0].text.as_deref(),
            Some("This document defines the policy.\nIt applies to all teams.")
        );
        assert_eq!(tree[1].title, "Scope");
        assert_eq!(tree[1].text.as_deref(), Some("scope body"));
    }

    #[test]
    fn body_before_first_heading_preserved_content() {
        // Preamble content must not be silently dropped.
        let paras = vec![
            Paragraph::body("abstract line one"),
            Paragraph::heading(1, "Chapter"),
        ];
        let tree = build_tree_from_paragraphs(&paras);
        assert_eq!(tree.len(), 2);
        let doc_text = tree[0].text.as_deref().unwrap_or("");
        assert!(doc_text.contains("abstract line one"), "preamble lost");
    }

    // --- strip_printed_toc tests ---

    #[test]
    fn toc_detection_dot_leaders() {
        let mut paras = vec![
            Paragraph::body("Introduction .......... 1"),
            Paragraph::body("Background ............ 5"),
            Paragraph::body("Methods ............... 12"),
            Paragraph::body("Conclusion ............ 20"),
            Paragraph::heading(1, "Introduction"),
            Paragraph::body("Real body text here."),
        ];
        strip_printed_toc(&mut paras);
        // 4 TOC lines dropped, heading + body kept.
        assert_eq!(paras.len(), 2);
        assert_eq!(paras[0].text, "Introduction");
        assert_eq!(paras[0].heading_level, Some(1));
        assert_eq!(paras[1].text, "Real body text here.");
    }

    #[test]
    fn toc_detection_tab_aligned() {
        let mut paras = vec![
            Paragraph::body("Chapter 1\t3"),
            Paragraph::body("Chapter 2\t8"),
            Paragraph::body("Chapter 3\t15"),
        ];
        strip_printed_toc(&mut paras);
        assert!(paras.is_empty(), "tab-aligned TOC should be dropped");
    }

    #[test]
    fn toc_detection_dash_separator() {
        let mut paras = vec![
            Paragraph::body("Setup - 4"),
            Paragraph::body("Usage - 9"),
            Paragraph::body("Troubleshooting - 17"),
        ];
        strip_printed_toc(&mut paras);
        assert!(paras.is_empty(), "dash TOC should be dropped");
    }

    #[test]
    fn toc_not_dropped_when_too_few_lines() {
        // Only 2 matching lines — below TOC_MIN_RUN, so kept.
        let mut paras = vec![
            Paragraph::body("Intro .......... 1"),
            Paragraph::body("Methods ....... 12"),
            Paragraph::body("This is real content."),
        ];
        strip_printed_toc(&mut paras);
        assert_eq!(paras.len(), 3, "short run must not be dropped");
    }

    #[test]
    fn toc_real_headings_preserved() {
        // Headings have no trailing page number -> never match.
        let mut paras = vec![
            Paragraph::heading(1, "Chapter One"),
            Paragraph::heading(1, "Chapter Two"),
            Paragraph::heading(1, "Chapter Three"),
            Paragraph::body("body"),
        ];
        strip_printed_toc(&mut paras);
        assert_eq!(paras.len(), 4, "headings must never be dropped");
    }

    #[test]
    fn toc_preserves_surrounding_content() {
        let mut paras = vec![
            Paragraph::body("Preface text."),
            Paragraph::body("Chapter 1 .......... 1"),
            Paragraph::body("Chapter 2 .......... 5"),
            Paragraph::body("Chapter 3 .......... 12"),
            Paragraph::heading(1, "Chapter 1"),
            Paragraph::body("First chapter body."),
        ];
        strip_printed_toc(&mut paras);
        assert_eq!(paras.len(), 3);
        assert_eq!(paras[0].text, "Preface text.");
        assert_eq!(paras[1].text, "Chapter 1");
        assert_eq!(paras[2].text, "First chapter body.");
    }

    #[test]
    fn toc_is_toc_line_false_positives() {
        // Lines that should NOT be treated as TOC entries.
        assert!(!is_toc_line("See section 3 for details.")); // number not at end
        assert!(!is_toc_line("12")); // too short, no title
        assert!(!is_toc_line("Chapter")); // no number
        assert!(!is_toc_line("The answer is 42")); // no leader
    }
}
