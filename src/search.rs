use crate::tree::{Node, NodeType};
use anyhow::Result;

impl crate::generator::TreeGenerator {
    pub async fn search(&self, tree: &[Node], query: &str, model: &str) -> Result<Vec<Node>> {
        // Unwrap single-folder roots to start search at file level
        let search_nodes = if tree.len() == 1
            && tree[0].node_type == NodeType::Folder
            && !tree[0].nodes.is_empty()
        {
            &tree[0].nodes
        } else {
            tree
        };

        self.recursive_search(search_nodes, query, model).await
    }

    async fn recursive_search(
        &self,
        nodes: &[Node],
        query: &str,
        model: &str,
    ) -> Result<Vec<Node>> {
        use futures::future::join_all;

        if nodes.is_empty() {
            return Ok(Vec::new());
        }

        // Build numbered list for LLM
        let level_summary: Vec<_> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                if let Some(ref summary) = n.summary {
                    format!("{}. {} - {}", i + 1, n.title, summary)
                } else if let Some(ref text) = n.text {
                    let preview: String = text.chars().take(150).collect();
                    let preview = preview.replace('\n', " ");
                    format!("{}. {} - {}...", i + 1, n.title, preview)
                } else if n.node_type == NodeType::Folder && !n.nodes.is_empty() {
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

        // Parse response
        let selected_indices: Vec<usize> = response
            .split(|c: char| c == ',' || c.is_whitespace() || c == '.')
            .filter_map(|s| s.trim().parse::<usize>().ok())
            .filter(|&i| i >= 1 && i <= nodes.len())
            .map(|i| i - 1)
            .collect();

        let mut futures = Vec::new();
        let mut leaf_results = Vec::new();

        for idx in selected_indices {
            let node = &nodes[idx];
            if node.nodes.is_empty() {
                leaf_results.push(node.clone());
            } else {
                // Explore subtrees in parallel
                futures.push(Box::pin(self.recursive_search(&node.nodes, query, model)));
            }
        }

        if !futures.is_empty() {
            let subtree_results = join_all(futures).await;
            for res in subtree_results {
                leaf_results.extend(res?);
            }
        }

        Ok(leaf_results)
    }
}
