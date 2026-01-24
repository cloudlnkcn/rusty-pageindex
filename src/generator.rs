use crate::llm::LlmClient;
use crate::parser::md::MarkdownParser;
use crate::parser::pdf::PdfParser;
use crate::tree::Node;
use anyhow::{Result, bail};
use std::path::Path;

#[derive(Clone)]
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

    pub async fn enrich_tree(
        &self,
        nodes: &mut [Node],
        model: &str,
        pb: Option<&indicatif::ProgressBar>,
    ) -> Result<()> {
        use futures::future::join_all;

        tracing::debug!("Enriching level with {} nodes", nodes.len());

        let futures = nodes.iter_mut().map(|node| {
            async move {
                // 1. Recurse into children first (bottom-up)
                if !node.nodes.is_empty() {
                    Box::pin(self.enrich_tree(&mut node.nodes, model, pb)).await?;
                }
                
                // 2. Summarize this node
                self.summarize_node(node, model).await?;
                
                if let Some(p) = pb {
                    p.inc(1);
                }
                Ok::<(), anyhow::Error>(())
            }
        });

        // Execute all sibling nodes in parallel
        let results = join_all(futures).await;
        for res in results {
            res?;
        }

        Ok(())
    }

    async fn summarize_node(&self, node: &mut Node, model: &str) -> Result<()> {
        let span = tracing::info_span!("summarize_node", title = %node.title, id = %node.node_id);
        let _enter = span.enter();
        
        if let Some(ref text) = node.text {
            tracing::debug!("Summarizing leaf node with text ({} chars)", text.len());
            let prompt = format!(
                "Summarize the following section briefly for a document index. Focus on key topics and purpose:\n\n{}",
                text
            );
            node.summary = Some(self.llm.query(model, prompt).await?);
            tracing::info!("Summarized leaf node: {}", node.title);
        } else if !node.nodes.is_empty() {
            tracing::debug!("Summarizing branch node with {} children", node.nodes.len());
            let child_info: Vec<_> = node
                .nodes
                .iter()
                .map(|n| format!("- {}: {:?}", n.title, n.summary))
                .collect();
            let prompt = format!(
                "Provide a very brief 1-sentence high-level summary of the section '{}' based on these subsections:\n{}",
                node.title,
                child_info.join("\n")
            );
            node.summary = Some(self.llm.query(model, prompt).await?);
            tracing::info!("Summarized branch node: {}", node.title);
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
        tracing::debug!("Backpropagating summary for target_id: {}", target_id);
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
