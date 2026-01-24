use crate::tree::Node;
use anyhow::Result;

impl crate::generator::TreeGenerator {
    pub async fn search(&self, tree: &[Node], query: &str, model: &str) -> Result<Vec<Node>> {
        let mut relevant_nodes = Vec::new();
        self.recursive_search(tree, query, model, &mut relevant_nodes).await?;
        Ok(relevant_nodes)
    }

    async fn recursive_search<'a>(
        &self,
        nodes: &'a [Node],
        query: &str,
        model: &str,
        results: &mut Vec<Node>,
    ) -> Result<()> {
        // Build numbered list for LLM - simpler format works better with small models
        // Include text preview when no summary is available
        let level_summary: Vec<_> = nodes.iter()
            .enumerate()
            .map(|(i, n)| {
                if let Some(ref summary) = n.summary {
                    format!("{}. {} - {}", i + 1, n.title, summary)
                } else if let Some(ref text) = n.text {
                    // Use first 150 chars of text as preview
                    let preview: String = text.chars().take(150).collect();
                    let preview = preview.replace('\n', " ");
                    format!("{}. {} - {}...", i + 1, n.title, preview)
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
            query, level_summary.join("\n")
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
