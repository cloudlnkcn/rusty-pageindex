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
        // Build a breadcrumb or summary of current level for LLM
        let level_summary: Vec<_> = nodes.iter()
            .map(|n| format!("ID: {}, Title: {}, Summary: {:?}", n.node_id, n.title, n.summary))
            .collect();
        
        let prompt = format!(
            "Query: {}\n\n\
            I will provide several document sections. You MUST choose which ones are most likely to contain the answer.\n\n\
            Sections:\n{}\n\n\
            REPLY ONLY with a comma-separated list of IDs (e.g., 0001, 0003) or 'NONE'. \
            Do not provide any explanation.",
            query, level_summary.join("\n")
        );

        let response: String = self.llm.query(model, prompt).await?;
        let selected_ids: Vec<&str> = response.split(',')
            .map(|s: &str| s.trim())
            .filter(|s: &&str| !s.is_empty() && *s != "NONE")
            .collect();

        for node in nodes {
            if selected_ids.contains(&node.node_id.as_str()) {
                if node.nodes.is_empty() {
                    // It's a leaf, add to final results
                    results.push(node.clone());
                } else {
                    // Dive deeper
                    Box::pin(self.recursive_search(&node.nodes, query, model, results)).await?;
                }
            }
        }

        Ok(())
    }
}
