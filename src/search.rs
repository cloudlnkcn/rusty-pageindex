use crate::tree::{Node, NodeType};
use anyhow::Result;

impl crate::generator::TreeGenerator {
    pub async fn search(&self, tree: &[Node], query: &str, model: &str) -> Result<Vec<Node>> {
        let mut relevant_nodes = Vec::new();

        // Unwrap single-folder roots to start search at file level
        let search_nodes = if tree.len() == 1
            && tree[0].node_type == NodeType::Folder
            && !tree[0].nodes.is_empty()
        {
            &tree[0].nodes
        } else {
            tree
        };

        self.recursive_search(search_nodes, query, model, &mut relevant_nodes)
            .await?;
        Ok(relevant_nodes)
    }

    async fn recursive_search(
        &self,
        nodes: &[Node],
        query: &str,
        model: &str,
        results: &mut Vec<Node>,
    ) -> Result<()> {
        // Build numbered list for LLM - simpler format works better with small models
        // For folders, include child file names so LLM knows what's inside
        let level_summary: Vec<_> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                if let Some(ref summary) = n.summary {
                    format!("{}. {} - {}", i + 1, n.title, summary)
                } else if let Some(ref text) = n.text {
                    // Use first 150 chars of text as preview
                    let preview: String = text.chars().take(150).collect();
                    let preview = preview.replace('\n', " ");
                    format!("{}. {} - {}...", i + 1, n.title, preview)
                } else if n.node_type == NodeType::Folder && !n.nodes.is_empty() {
                    // For folders, list child names
                    let child_names: Vec<_> =
                        n.nodes.iter().take(10).map(|c| c.title.as_str()).collect();
                    let suffix = if n.nodes.len() > 10 { "..." } else { "" };
                    format!(
                        "{}. {} (contains: {}{})",
                        i + 1,
                        n.title,
                        child_names.join(", "),
                        suffix
                    )
                } else {
                    format!("{}. {}", i + 1, n.title)
                }
            })
            .collect();

        let prompt = format!(
            "Task: Find items that match the query by name or content.\n\n\
            Query: {}\n\n\
            Items:\n{}\n\n\
            Which items match? Reply with numbers only (e.g., 1, 3) or NONE.",
            query,
            level_summary.join("\n")
        );

        let response: String = self.llm.query(model, prompt).await?;

        // Parse response - extract numbers from the response
        let selected_indices: Vec<usize> = response
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter_map(|s| s.trim().parse::<usize>().ok())
            .filter(|&i| i >= 1 && i <= nodes.len())
            .map(|i| i - 1) // Convert to 0-indexed
            .collect();

        for idx in selected_indices {
            let node = &nodes[idx];
            if node.nodes.is_empty() {
                // It's a leaf, add to final results
                results.push(node.clone());
            } else {
                // Dive deeper
                Box::pin(self.recursive_search(&node.nodes, query, model, results)).await?;
            }
        }

        Ok(())
    }
}
