use crate::llm::{LlmClient, SUMMARIZE_SYSTEM};
use crate::parser::md::MarkdownParser;
use crate::parser::pdf::PdfParser;
use crate::tree::Node;
use anyhow::{Result, bail};
use serde::Deserialize;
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

        let prompt = if let Some(ref text) = node.text {
            tracing::debug!("Summarizing leaf node with text ({} chars)", text.len());
            format!(
                "Summarize the following section briefly for a document index. Focus on key topics and purpose:\n\n{}",
                text
            )
        } else if !node.nodes.is_empty() {
            tracing::debug!("Summarizing branch node with {} children", node.nodes.len());
            let child_info: Vec<_> = node
                .nodes
                .iter()
                .map(|n| format!("- {}: {:?}", n.title, n.summary))
                .collect();
            format!(
                "Provide a very brief 1-sentence high-level summary of the section '{}' based on these subsections:\n{}",
                node.title,
                child_info.join("\n")
            )
        } else {
            // Nothing to summarize (no text and no children) — skip.
            return Ok(());
        };

        // Request JSON; gracefully degrade to raw text if the model didn't
        // return valid JSON (older endpoints ignore response_format entirely).
        let raw = self
            .llm
            .query(model, SUMMARIZE_SYSTEM, prompt, true)
            .await?;
        let summary = parse_summary(&raw).unwrap_or_else(|| {
            tracing::debug!("Summary response was not valid JSON; using raw text");
            raw
        });
        node.summary = Some(summary);
        tracing::info!("Summarized node: {}", node.title);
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

/// Expected JSON shape from the summarizer: `{"summary": "..."}`.
#[derive(Deserialize)]
struct SummaryAnswer {
    summary: String,
}

/// Parse a summary out of the model's JSON reply. Returns None on any parse
/// failure so the caller can fall back to the raw text.
///
/// Note: reasoning-model `<think>...</think>` blocks are already stripped at
/// the `LlmClient::query()` exit point, so the input here is clean. We do not
/// strip again to keep this parser focused purely on JSON.
fn parse_summary(raw: &str) -> Option<String> {
    let parsed: SummaryAnswer = serde_json::from_str(raw.trim()).ok()?;
    let trimmed = parsed.summary.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_summary_valid_json() {
        let s = parse_summary(r#"{"summary": "Covers auth flow and tokens."}"#);
        assert_eq!(s.as_deref(), Some("Covers auth flow and tokens."));
    }

    #[test]
    fn parse_summary_strips_whitespace() {
        let s = parse_summary(r#"  {"summary": "  trimmed  "}  "#);
        assert_eq!(s.as_deref(), Some("trimmed"));
    }

    #[test]
    fn parse_summary_rejects_empty() {
        assert!(parse_summary(r#"{"summary": ""}"#).is_none());
        assert!(parse_summary(r#"{"summary": "   "}"#).is_none());
    }

    #[test]
    fn parse_summary_rejects_non_json() {
        // Free-text reply (endpoint ignored response_format) -> None, caller
        // falls back to the raw string.
        assert!(parse_summary("This section is about caching.").is_none());
        assert!(parse_summary("{not valid json}").is_none());
    }

    #[test]
    fn parse_summary_handles_think_block_via_query_strip() {
        // Reasoning model (VibeThinker / Qwen3 / DeepSeek-R1) wraps the answer
        // in <think>...</think>. Stripping now happens at the LlmClient::query()
        // exit point, so we mirror that pipeline here: strip first, then parse.
        let raw = "<think>The user wants a summary of the auth section. \
                   Key points: bearer token, oauth, 3600s expiry, refresh, rate limit. \
                   I'll write one sentence.</think>\
                   {\"summary\": \"Auth uses Bearer tokens via OAuth, expiring after 3600s, with refresh and 1000 req/min limit.\"}";
        let cleaned = crate::llm::strip_thoughts(raw);
        let s = parse_summary(&cleaned);
        assert!(
            s.as_ref()
                .map(|x| x.as_str())
                .unwrap_or("")
                .contains("Bearer tokens"),
            "expected Bearer tokens in summary, got: {:?}",
            s
        );
        assert!(
            s.map(|x| !x.contains("<think>")).unwrap_or(true),
            "<think> must not leak into the summary"
        );
    }
}
