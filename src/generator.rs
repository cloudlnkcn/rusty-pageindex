use crate::llm::LlmClient;
use crate::parser::md::MarkdownParser;
use crate::parser::pdf::PdfParser;
use crate::tree::Node;
use anyhow::{Result, bail};
use std::path::Path;

pub struct TreeGenerator {
    pub llm: LlmClient,
}

impl TreeGenerator {
    pub fn new(llm: LlmClient) -> Self {
        Self { llm }
    }

    pub async fn generate_from_file<P: AsRef<Path>>(&self, path: P) -> Result<Vec<Node>> {
        let path = path.as_ref();
        let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("");

        match extension {
            "pdf" => {
                let text = PdfParser::extract_text(path)?;
                // PDF to tree logic: In PageIndex, this involves LLM checking TOC.
                // For the MVP, we'll return a single node with all text.
                let mut root = Node::new(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into(),
                    "root".to_string(),
                );
                root.text = Some(text);
                Ok(vec![root])
            }
            "md" => {
                let content = std::fs::read_to_string(path)?;
                let tree = MarkdownParser::parse_to_tree(&content);
                Ok(tree)
            }
            _ => bail!("Unsupported file type: {}", extension),
        }
    }

    pub async fn enrich_tree(&self, nodes: &mut Vec<Node>, model: &str) -> Result<()> {
        for node in nodes {
            // Recurse first to get child summaries
            Box::pin(self.enrich_tree(&mut node.nodes, model)).await?;
            self.summarize_node(node, model).await?;
        }
        Ok(())
    }

    async fn summarize_node(&self, node: &mut Node, model: &str) -> Result<()> {
        if let Some(ref text) = node.text {
            let prompt = format!(
                "Summarize the following section for a document index:\n\n{}",
                text
            );
            node.summary = Some(self.llm.query(model, prompt).await?);
        } else if !node.nodes.is_empty() {
            let child_info: Vec<_> = node
                .nodes
                .iter()
                .map(|n| format!("- {}: {:?}", n.title, n.summary))
                .collect();
            let prompt = format!(
                "Provide a high-level summary of the section '{}' based on these subsections:\n{}",
                node.title,
                child_info.join("\n")
            );
            node.summary = Some(self.llm.query(model, prompt).await?);
        }
        Ok(())
    }

    /// Recursively updates parent summaries when a child node starts containing new information.
    /// This is the 'backpropagation' described in PageIndex.
    pub async fn backpropagate_summary(
        &self,
        root_nodes: &mut Vec<Node>,
        target_id: &str,
        model: &str,
    ) -> Result<bool> {
        for node in root_nodes {
            if node.node_id == target_id {
                self.summarize_node(node, model).await?;
                return Ok(true);
            }
            if Box::pin(self.backpropagate_summary(&mut node.nodes, target_id, model)).await? {
                self.summarize_node(node, model).await?;
                return Ok(true);
            }
        }
        Ok(false)
    }
}
