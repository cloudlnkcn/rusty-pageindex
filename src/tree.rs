use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Default)]
pub enum NodeType {
    #[default]
    Section, // Content section within a file
    File,   // A file node
    Folder, // A folder node
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Node {
    pub title: String,
    pub node_id: String,
    #[serde(default)]
    pub node_type: NodeType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>, // Relative path for file/folder nodes
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", alias = "children")]
    pub nodes: Vec<Node>,
}

impl Node {
    pub fn new(title: String, node_id: String) -> Self {
        Self {
            title,
            node_id,
            node_type: NodeType::Section,
            path: None,
            start_index: None,
            end_index: None,
            page_index: None,
            summary: None,
            text: None,
            nodes: Vec::new(),
        }
    }

    pub fn new_folder(title: String, path: String, node_id: String) -> Self {
        Self {
            title,
            node_id,
            node_type: NodeType::Folder,
            path: Some(path),
            start_index: None,
            end_index: None,
            page_index: None,
            summary: None,
            text: None,
            nodes: Vec::new(),
        }
    }

    pub fn new_file(title: String, path: String, node_id: String) -> Self {
        Self {
            title,
            node_id,
            node_type: NodeType::File,
            path: Some(path),
            start_index: None,
            end_index: None,
            page_index: None,
            summary: None,
            text: None,
            nodes: Vec::new(),
        }
    }

    pub fn count_nodes(&self) -> usize {
        1 + self.nodes.iter().map(|n| n.count_nodes()).sum::<usize>()
    }

    pub fn is_leaf(&self) -> bool {
        self.nodes.is_empty()
    }
}
