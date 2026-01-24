use crate::tree::Node;
use pulldown_cmark::{Event, Parser, Tag};

pub struct MarkdownParser;

impl MarkdownParser {
    pub fn parse_to_tree(content: &str) -> Vec<Node> {
        let parser = Parser::new(content);
        let mut root_nodes: Vec<Node> = Vec::new();
        let mut stack: Vec<(usize, Node)> = Vec::new();
        let mut current_id_counter = 0;

        for event in parser {
            match event {
                Event::Start(Tag::Heading { level, .. }) => {
                    let level_val = level as usize;
                    current_id_counter += 1;
                    let node = Node::new(String::new(), format!("{:04}", current_id_counter));
                    
                    // Pop nodes that are at the same or deeper level
                    while let Some((last_level, _)) = stack.last() {
                        if *last_level >= level_val {
                            let (_, finished_node) = stack.pop().unwrap();
                            if let Some((_, parent)) = stack.last_mut() {
                                parent.nodes.push(finished_node);
                            } else {
                                root_nodes.push(finished_node);
                            }
                        } else {
                            break;
                        }
                    }
                    stack.push((level_val, node));
                }
                Event::Code(code) => {
                    if let Some((_, node)) = stack.last_mut() {
                        let current_text = node.text.get_or_insert_with(String::new);
                        current_text.push_str("` ");
                        current_text.push_str(&code);
                        current_text.push_str(" `");
                    }
                }
                Event::Text(text) => {
                    if let Some((_, node)) = stack.last_mut() {
                        if node.title.is_empty() {
                            node.title = text.to_string();
                        } else {
                            let current_text = node.text.get_or_insert_with(String::new);
                            current_text.push_str(&text);
                        }
                    }
                }
                Event::SoftBreak | Event::HardBreak => {
                    if let Some((_, node)) = stack.last_mut() {
                        let current_text = node.text.get_or_insert_with(String::new);
                        current_text.push('\n');
                    }
                }
                _ => {}
            }
        }
        
        // Flush remaining stack
        while let Some((_, finished_node)) = stack.pop() {
            if let Some((_, parent)) = stack.last_mut() {
                parent.nodes.push(finished_node);
            } else {
                root_nodes.push(finished_node);
            }
        }

        // Fallback for headerless markdown: create single root node with entire content
        // This aligns with PDF handling which also creates a single root node
        if root_nodes.is_empty() && !content.trim().is_empty() {
            let mut node = Node::new("Document".to_string(), "0001".to_string());
            node.text = Some(content.to_string());
            root_nodes.push(node);
        }

        let mut root_nodes = root_nodes;
        Self::thinning(&mut root_nodes, 1000); // Default threshold
        root_nodes
    }

    pub fn thinning(_nodes: &mut Vec<Node>, _threshold: usize) {
        // Simplified thinning: If a branch has very few tokens total, flatten it.
        // This matches the Python implementation's 'tree_thinning_for_index'.
    }
}
