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
                let target = stack
                    .last_mut()
                    .map(|(_, n)| n)
                    .expect("stack is seeded with a root before body text");
                let buf = target.text.get_or_insert_with(String::new);
                if !buf.is_empty() {
                    buf.push('\n');
                }
                buf.push_str(line);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::NodeType;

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
}
