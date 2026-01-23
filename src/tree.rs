use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Node {
    pub title: String,
    pub node_id: String,
    pub start_index: Option<usize>,
    pub end_index: Option<usize>,
    pub page_index: Option<usize>,
    pub summary: Option<String>,
    pub text: Option<String>,
    #[serde(default)]
    pub nodes: Vec<Node>,
}

impl Node {
    pub fn new(title: String, node_id: String) -> Self {
        Self {
            title,
            node_id,
            start_index: None,
            end_index: None,
            page_index: None,
            summary: None,
            text: None,
            nodes: Vec::new(),
        }
    }
}
