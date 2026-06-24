use crate::llm::SEARCH_SYSTEM;
use crate::tree::{Node, NodeType};
use anyhow::Result;
use serde::Deserialize;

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

        let response: String = self.llm.query(model, SEARCH_SYSTEM, prompt, true).await?;

        // Prefer the JSON reply shape {"items": [1, 3]}; fall back to the
        // legacy numeric-split parser for endpoints that ignore response_format.
        let selected_indices = parse_selection(&response, nodes.len());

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

/// Expected JSON shape from the search navigator: `{"items": [1, 3]}`.
#[derive(Deserialize)]
struct SearchAnswer {
    items: Vec<usize>,
}

/// Turn the LLM's reply into 0-based node indices, clamped to `[0, len)`.
///
/// Tries the strict JSON shape first; if that fails (provider ignored
/// `response_format`, or the model added prose), falls back to scanning the
/// raw text for numbers — the original parser behaviour.
fn parse_selection(response: &str, len: usize) -> Vec<usize> {
    // Note: reasoning-model <think>...</think> blocks are already stripped at
    // the LlmClient::query() exit point, so `response` here is clean.
    let from_json: Option<Vec<usize>> = serde_json::from_str::<SearchAnswer>(response.trim())
        .ok()
        .map(|a| a.items);

    let raw_numbers = match from_json {
        Some(items) if !items.is_empty() => items,
        // Either JSON parsed to empty, or JSON failed -> scan text.
        _ => scan_numbers(response),
    };

    raw_numbers
        .into_iter()
        .filter(|&i| i >= 1 && i <= len)
        .map(|i| i - 1)
        .collect()
}

/// Legacy numeric scanner: split on commas, whitespace, and dots, keep tokens
/// that parse as integers. Robust to "1, 3" / "1 and 3" / "Items 1,3 match".
fn scan_numbers(response: &str) -> Vec<usize> {
    response
        .split(|c: char| c == ',' || c.is_whitespace() || c == '.')
        .filter_map(|s| s.trim().parse::<usize>().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_selection_from_json() {
        let got = parse_selection(r#"{"items": [2, 4]}"#, 5);
        assert_eq!(got, vec![1, 3]); // 0-based
    }

    #[test]
    fn parse_selection_empty_json_items() {
        let got = parse_selection(r#"{"items": []}"#, 5);
        assert!(got.is_empty());
    }

    #[test]
    fn parse_selection_falls_back_to_text_scan() {
        // Endpoint ignored response_format and replied with prose.
        let got = parse_selection("The matching items are 1 and 3.", 5);
        assert_eq!(got, vec![0, 2]);
    }

    #[test]
    fn parse_selection_legacy_numeric_only() {
        let got = parse_selection("1, 3", 5);
        assert_eq!(got, vec![0, 2]);
    }

    #[test]
    fn parse_selection_clamps_out_of_range() {
        let got = parse_selection(r#"{"items": [1, 9, 0]}"#, 5);
        assert_eq!(got, vec![0]); // 9 and 0 filtered out
    }

    #[test]
    fn parse_selection_handles_none_reply() {
        let got = parse_selection("NONE", 5);
        assert!(got.is_empty());
    }

    #[test]
    fn parse_selection_handles_think_block_via_query_strip() {
        // Reasoning model emits chain-of-thought before the JSON answer.
        // Stripping happens at LlmClient::query() exit; mirror it here.
        let raw = "<think>Query is about auth. Items 2 and 4 mention tokens/login. \
                   So answer is 2,4.</think>{\"items\": [2, 4]}";
        let cleaned = crate::llm::strip_thoughts(raw);
        let got = parse_selection(&cleaned, 5);
        assert_eq!(got, vec![1, 3]); // 0-based
    }

    #[test]
    fn parse_selection_think_block_then_prose_falls_back_to_scan() {
        // Reasoning model + endpoint that ignored response_format -> prose.
        // After query() strips <think>, the prose remains for numeric scan.
        let raw = "<think>items 1 and 3 match</think>The answer is 1, 3.";
        let cleaned = crate::llm::strip_thoughts(raw);
        let got = parse_selection(&cleaned, 5);
        assert_eq!(got, vec![0, 2]);
    }
}
