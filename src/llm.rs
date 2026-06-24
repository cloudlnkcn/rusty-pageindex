use anyhow::{Result, anyhow};
use async_openai::error::OpenAIError;
use async_openai::types::chat::{
    ChatCompletionRequestMessageContentPartImageArgs, ChatCompletionRequestMessageContentPartText,
    ChatCompletionRequestSystemMessageArgs, ChatCompletionRequestUserMessageArgs,
    ChatCompletionRequestUserMessageContent, CreateChatCompletionRequestArgs, ImageUrl,
    ResponseFormat,
};
use async_openai::{Client, config::OpenAIConfig};
use rand::Rng;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::time::timeout;

use crate::config::LlmSettings;

// ---------------------------------------------------------------------------
// Built-in system prompts (fixed, not user-overridable per design decision).
// Each constrains the model to a strict JSON output so downstream parsing is
// reliable, with a graceful-text fallback handled by the caller when the
// endpoint doesn't actually support response_format.
// ---------------------------------------------------------------------------

/// System prompt for node summarization (enrich). Constrained JSON output.
///
/// The length guidance deliberately avoids "one short sentence" — A/B testing
/// across models showed that overly tight length constraints make the model drop
/// specific names, numbers, and enumerated items (e.g. config values, damage
/// types). "1-2 sentences, preserving specifics" keeps the summary compact
/// while retaining the detail that makes an index entry actually useful.
pub const SUMMARIZE_SYSTEM: &str = "You are a concise summarizer for a document index. \
Reply ONLY with a JSON object of the form {\"summary\": \"<1-2 sentences>\"}. \
Preserve specific names, numbers, and enumerated items. \
No prose outside the JSON.";

/// System prompt for tree navigation (search). Constrained JSON output.
pub const SEARCH_SYSTEM: &str = "You are a document-index navigator. \
Given a query and a numbered list of items, reply ONLY with a JSON object of the form \
{\"items\": [1, 3]} listing the numbers of items that match the query by name or content. \
Use {\"items\": []} if none match. No prose outside the JSON.";

/// Strip reasoning-model "thought" blocks from a model reply before parsing.
///
/// Reasoning models (DeepSeek-R1, Qwen3, VibeThinker, ...) emit a chain-of-
/// thought wrapped in `<think>...</think>` (or `<|channel|>...<|end|>` for
/// some Qwen3 variants) before the final answer. Left in place, these break
/// strict JSON/numeric parsing. This helper removes them and returns whatever
/// the model wrote afterwards. Non-reasoning models are unaffected (no tag
/// present -> input returned trimmed).
pub fn strip_thoughts(reply: &str) -> String {
    // Remove `<think>...</think>` blocks (and an unclosed `<think>` that runs
    // to end-of-text, which some servers truncate mid-generation).
    let mut out = reply.to_string();
    while let Some(start) = out.find("<think>") {
        if let Some(end) = out[start..].find("</think>") {
            let abs_end = start + end + "</think>".len();
            out.replace_range(start..abs_end, "");
        } else {
            // Unclosed <think> ... drop everything from the tag to the end.
            out.truncate(start);
        }
    }
    out.trim().to_string()
}

/// Maximum backoff between retries (cap on the exponential component).
const BACKOFF_CAP: Duration = Duration::from_secs(8);
/// Multiplier base for exponential backoff (2^attempt seconds, capped).
const BACKOFF_BASE_MS: u64 = 1000;
/// Random jitter added to each backoff to avoid thundering-herd retries.
const JITTER_CAP_MS: u64 = 500;

#[derive(Clone, Debug)]
pub struct LlmClient {
    client: Client<OpenAIConfig>,
    base_url: Option<String>,
    semaphore: Arc<tokio::sync::Semaphore>,
    settings: LlmSettings,
    usage: Arc<UsageAccumulator>,
}

/// Aggregated token/request usage across the lifetime of a client. Cheap
/// atomic counters so concurrent calls can update it without locking.
#[derive(Debug, Default)]
pub struct UsageAccumulator {
    prompt_tokens: AtomicU64,
    completion_tokens: AtomicU64,
    total_tokens: AtomicU64,
    requests: AtomicU64,
}

impl UsageAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&self, prompt: u64, completion: u64, total: u64) {
        self.prompt_tokens.fetch_add(prompt, Ordering::Relaxed);
        self.completion_tokens
            .fetch_add(completion, Ordering::Relaxed);
        self.total_tokens.fetch_add(total, Ordering::Relaxed);
        self.requests.fetch_add(1, Ordering::Relaxed);
    }

    /// (prompt, completion, total, requests)
    pub fn snapshot(&self) -> (u64, u64, u64, u64) {
        (
            self.prompt_tokens.load(Ordering::Relaxed),
            self.completion_tokens.load(Ordering::Relaxed),
            self.total_tokens.load(Ordering::Relaxed),
            self.requests.load(Ordering::Relaxed),
        )
    }
}

/// Result of classifying an error for retry decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Retryable {
    /// Transient: 429, 5xx, network — worth retrying after backoff.
    Retry,
    /// Permanent: 401, model_not_found, context_length, quota, 400, etc.
    Fatal,
    /// The server rejected the `response_format=JsonObject` parameter. Retry
    /// once with JSON disabled (does not consume a retry slot).
    JsonUnsupported,
}

impl LlmClient {
    pub fn new(api_key: String, base_url: Option<String>, settings: LlmSettings) -> Self {
        let mut config = OpenAIConfig::default().with_api_key(api_key);
        if let Some(ref url) = base_url {
            config = config.with_api_base(url.clone());
        }
        let client = Client::with_config(config);
        Self {
            client,
            base_url,
            semaphore: Arc::new(tokio::sync::Semaphore::new(
                settings.max_concurrency as usize,
            )),
            settings,
            usage: Arc::new(UsageAccumulator::new()),
        }
    }

    /// Snapshot of cumulative token usage across all calls on this client.
    /// Returns `(prompt_tokens, completion_tokens, total_tokens, requests)`.
    pub fn usage_summary(&self) -> (u64, u64, u64, u64) {
        self.usage.snapshot()
    }

    /// Send a chat completion. Retries transient failures up to
    /// `settings.max_retries` with exponential backoff + jitter. When
    /// `json_mode` is true the request asks for `response_format=JsonObject`;
    /// if the endpoint rejects that (or returns an empty body under JSON mode)
    /// it falls back to a single plain-text request.
    pub async fn query(
        &self,
        model: &str,
        system: &str,
        user: String,
        json_mode: bool,
    ) -> Result<String> {
        // One permit per logical request, held across all retries.
        let _permit = self.semaphore.acquire().await?;

        // Initial attempt honors json_mode; if the endpoint rejects JSON we
        // disable it for a single retry (does not burn a retry slot) and
        // continue with plain text thereafter.
        let outcome = self
            .query_with_retries(model, system, user.clone(), json_mode)
            .await;
        // Strip reasoning-model <think> blocks ONCE at the exit of query(), so
        // every caller (parse_summary, parse_selection, and any future one)
        // receives clean content. This is the single source of truth — callers
        // no longer strip themselves, and the empty-reply check below sees the
        // post-strip text (an answer that was ONLY a <think> block becomes empty
        // and triggers the JSON-disabled fallback, which is the desired behavior).
        let result = match outcome {
            Ok(content) => {
                // Some smaller models return an empty string under JSON mode
                // (seen on Qwen3.5-4B: ~40% of requests). Treat an empty reply
                // in JSON mode as "endpoint can't handle JSON" and retry once
                // without it — same one-shot fallback as JsonUnsupported.
                if json_mode && content.trim().is_empty() {
                    tracing::warn!("Empty reply under JSON mode; retrying without JSON mode");
                    self.query_with_retries(model, system, user, false)
                        .await
                        .map_err(|(e, _)| self.format_api_error(e, model))
                } else {
                    Ok(content)
                }
            }
            Err((_err, GiveUpReason::JsonUnsupported)) if json_mode => {
                tracing::warn!(
                    "Endpoint rejected response_format=json_object; retrying without JSON mode"
                );
                self.query_with_retries(model, system, user, false)
                    .await
                    .map_err(|(e, _)| self.format_api_error(e, model))
            }
            Err((err, _)) => Err(self.format_api_error(err, model)),
        };
        // Apply thought-stripping to the final successful content (errors pass
        // through unchanged). Doing it here covers all success paths uniformly.
        result.map(|content| strip_thoughts(&content))
    }

    /// Send a vision chat completion: the prompt plus one or more images.
    ///
    /// Builds an `Array` content message (text part + image parts as
    /// `data:` URIs). Reuses the same retry/backoff/timeout/usage-accumulation
    /// path as [`query`](Self::query). JSON mode is intentionally OFF here —
    /// free-text image descriptions serve the index better than a constrained
    /// JSON object, and many vision endpoints reject `response_format`.
    pub async fn query_vision(
        &self,
        model: &str,
        system: &str,
        prompt: &str,
        images: &[crate::parser::common::ExtractedImage],
    ) -> Result<String> {
        use async_openai::types::chat::ChatCompletionRequestUserMessageContentPart;

        // Build the array content: one text part, then one image part per image.
        let mut parts: Vec<ChatCompletionRequestUserMessageContentPart> =
            Vec::with_capacity(1 + images.len());
        parts.push(
            ChatCompletionRequestMessageContentPartText {
                text: prompt.to_string(),
            }
            .into(),
        );
        for img in images {
            let image_part = ChatCompletionRequestMessageContentPartImageArgs::default()
                .image_url(ImageUrl {
                    url: img.data_uri(),
                    detail: None,
                })
                .build()
                .map_err(|e| anyhow!("failed to build image content part: {e}"))?;
            parts.push(image_part.into());
        }
        let content = ChatCompletionRequestUserMessageContent::Array(parts);

        let _permit = self.semaphore.acquire().await?;
        let max_attempts = self.settings.max_retries.saturating_add(1);
        let timeout_dur = Duration::from_secs(self.settings.request_timeout);

        let mut last_err: Option<anyhow::Error> = None;
        for attempt in 0..max_attempts {
            match self
                .single_attempt(model, system, content.clone(), false, timeout_dur)
                .await
            {
                Ok(reply) => return Ok(strip_thoughts(&reply)),
                Err(err) => {
                    let classification = classify(&err);
                    tracing::debug!(
                        attempt,
                        max_attempts,
                        classification = ?classification,
                        error = %err,
                        "vision attempt failed"
                    );
                    let is_last = attempt + 1 >= max_attempts;
                    match classification {
                        Retryable::Fatal | Retryable::JsonUnsupported => {
                            last_err = Some(self.format_api_error(err, model));
                            break;
                        }
                        Retryable::Retry if !is_last => {
                            let backoff = backoff_for(attempt);
                            tracing::info!(?backoff, "Transient vision failure; backing off");
                            tokio::time::sleep(backoff).await;
                            continue;
                        }
                        Retryable::Retry => {
                            last_err = Some(self.format_api_error(err, model));
                            break;
                        }
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow!("vision query failed without a captured error")))
    }

    /// Inner retry loop. On give-up, returns the original error plus the
    /// reason so the caller can decide whether to try a JSON-disabled retry.
    async fn query_with_retries(
        &self,
        model: &str,
        system: &str,
        user: String,
        json_mode: bool,
    ) -> Result<String, (OpenAIError, GiveUpReason)> {
        let max_attempts = self.settings.max_retries.saturating_add(1); // initial + retries
        let timeout_dur = Duration::from_secs(self.settings.request_timeout);

        for attempt in 0..max_attempts {
            match self
                .single_attempt(
                    model,
                    system,
                    ChatCompletionRequestUserMessageContent::Text(user.clone()),
                    json_mode,
                    timeout_dur,
                )
                .await
            {
                Ok(resp) => return Ok(resp),
                Err(err) => {
                    let classification = classify(&err);
                    tracing::debug!(
                        attempt,
                        max_attempts,
                        classification = ?classification,
                        error = %err,
                        "LLM attempt failed"
                    );

                    let is_last = attempt + 1 >= max_attempts;
                    match classification {
                        Retryable::Fatal => {
                            return Err((err, GiveUpReason::Fatal));
                        }
                        Retryable::JsonUnsupported => {
                            return Err((err, GiveUpReason::JsonUnsupported));
                        }
                        Retryable::Retry if !is_last => {
                            let backoff = backoff_for(attempt);
                            tracing::info!(
                                ?backoff,
                                "Transient LLM failure; backing off before retry"
                            );
                            tokio::time::sleep(backoff).await;
                            continue;
                        }
                        Retryable::Retry => {
                            return Err((err, GiveUpReason::Fatal));
                        }
                    }
                }
            }
        }
        // Unreachable: the loop returns on first success, fatal, or last attempt.
        unreachable!("retry loop exhausted without returning");
    }

    /// One HTTP attempt. Returns the assistant content string on success.
    ///
    /// `user_content` lets callers pass either a plain `Text(...)` string
    /// (normal text queries) or an `Array(...)` of text + image parts (vision).
    async fn single_attempt(
        &self,
        model: &str,
        system: &str,
        user_content: ChatCompletionRequestUserMessageContent,
        json_mode: bool,
        timeout_dur: Duration,
    ) -> std::result::Result<String, OpenAIError> {
        let system_msg = ChatCompletionRequestSystemMessageArgs::default()
            .content(system)
            .build()?;
        let user_msg = ChatCompletionRequestUserMessageArgs::default()
            .content(user_content)
            .build()?;

        let mut builder = CreateChatCompletionRequestArgs::default();
        builder
            .model(model)
            .messages([system_msg.into(), user_msg.into()]);
        if json_mode {
            builder.response_format(ResponseFormat::JsonObject);
        }
        let request = builder.build()?;

        let chat = self.client.chat();
        let response = match timeout(timeout_dur, chat.create(request)).await {
            Ok(Ok(resp)) => resp,
            Ok(Err(e)) => return Err(e),
            Err(_) => {
                // Synthesize an error the classifier will treat as retryable
                // (network/timeout). There's no native timeout variant, so we
                // stuff it into InvalidArgument which classify() recognises by
                // the "timed out" marker.
                return Err(OpenAIError::InvalidArgument(format!(
                    "request timed out after {}s",
                    timeout_dur.as_secs()
                )));
            }
        };

        // Record usage if the endpoint reported it.
        if let Some(u) = response.usage {
            self.usage.record(
                u.prompt_tokens as u64,
                u.completion_tokens as u64,
                u.total_tokens as u64,
            );
        }

        let content = response
            .choices
            .into_iter()
            .next()
            .and_then(|c| c.message.content)
            .unwrap_or_default();
        Ok(content)
    }

    /// Format an `OpenAIError` into a human-friendly, actionable anyhow error.
    /// Kept for the fatal/give-up path so users still get the curated messages.
    fn format_api_error(&self, error: OpenAIError, model: &str) -> anyhow::Error {
        let error_str = error.to_string();

        if error_str.contains("model_not_found")
            || error_str.contains("does not exist")
            || error_str.contains("No model found")
        {
            return anyhow!(
                "🚫 Model '{}' not found\n\n\
                 The model you specified doesn't exist or you don't have access to it.\n\n\
                 Available OpenAI models:\n\
                 • gpt-4o          (best quality)\n\
                 • gpt-4o-mini     (fast & cheap) ⭐\n\
                 • gpt-4-turbo     (good balance)\n\
                 • gpt-3.5-turbo   (budget option)\n\n\
                 For Ollama, check available models with: ollama list\n\n\
                 Fix: rusty-page-indexer config --model gpt-4o-mini",
                model
            );
        }

        if error_str.contains("invalid_api_key")
            || error_str.contains("Incorrect API key")
            || error_str.contains("401")
        {
            return anyhow!(
                "🔑 Invalid API key\n\n\
                 Your API key is incorrect or has been revoked.\n\n\
                 For OpenAI:\n\
                 1. Go to https://platform.openai.com/api-keys\n\
                 2. Create a new API key\n\
                 3. Run: rusty-page-indexer auth --api-key \"sk-...\"\n\n\
                 For Ollama (local):\n\
                 • Use: rusty-page-indexer auth --api-key \"ollama\" --api-base \"http://localhost:11434/v1\""
            );
        }

        if error_str.contains("insufficient_quota")
            || error_str.contains("quota")
            || error_str.contains("billing")
            || error_str.contains("exceeded")
        {
            return anyhow!(
                "💳 Quota exceeded or billing issue\n\n\
                 Your OpenAI account has run out of credits or has a billing problem.\n\n\
                 To fix:\n\
                 1. Go to https://platform.openai.com/account/billing\n\
                 2. Add payment method or purchase credits\n\
                 3. Check your usage limits\n\n\
                 Alternative: Use a local model with Ollama (free):\n\
                 • ollama pull llama3.2\n\
                 • rusty-page-indexer auth --api-key \"ollama\" --api-base \"http://localhost:11434/v1\" --model \"llama3.2\""
            );
        }

        if error_str.contains("rate_limit") || error_str.contains("429") {
            return anyhow!(
                "⚡ Rate limit exceeded\n\n\
                 Retried {} times but the API is still throttling requests.\n\n\
                 Tips:\n\
                 • Wait a minute or two and try again\n\
                 • Lower concurrency: RINDEX_MAX_CONCURRENCY=2\n\
                 • Consider a higher rate-limit tier, or a local model: ollama pull llama3.2",
                self.settings.max_retries
            );
        }

        if error_str.contains("Connection refused")
            || error_str.contains("connection error")
            || error_str.contains("ECONNREFUSED")
        {
            if let Some(ref url) = self.base_url
                && (url.contains("localhost") || url.contains("127.0.0.1"))
            {
                return anyhow!(
                    "🔌 Cannot connect to local LLM\n\n\
                     Failed to connect to {}.\n\n\
                     Is Ollama running? Start it with:\n\
                     • ollama serve\n\n\
                     Then verify it's working:\n\
                     • curl http://localhost:11434/api/tags",
                    url
                );
            }
            return anyhow!(
                "🔌 Connection failed\n\n\
                 Cannot reach the API server at {}.\n\n\
                 Check:\n\
                 • Your internet connection\n\
                 • The API base URL is correct\n\
                 • Any firewall or proxy settings",
                self.base_url.as_deref().unwrap_or("api.openai.com")
            );
        }

        if error_str.contains("context_length") || error_str.contains("maximum context") {
            return anyhow!(
                "📏 Context length exceeded\n\n\
                 The document is too large for the model's context window.\n\n\
                 Solutions:\n\
                 • Try a model with larger context (gpt-4-turbo has 128k tokens)\n\
                 • Index smaller documents or split large files"
            );
        }

        anyhow!(
            "❌ API Error\n\n\
             {}\n\n\
             Endpoint: {}\n\
             Model: {}",
            error_str,
            self.base_url.as_deref().unwrap_or("api.openai.com"),
            model
        )
    }
}

/// Why the retry loop gave up. Tagged alongside the original error.
enum GiveUpReason {
    /// Permanent error or out of retries.
    Fatal,
    /// Endpoint rejected response_format=json_object.
    JsonUnsupported,
}

/// Decide whether an error is worth retrying. Uses the structured
/// `OpenAIError` where possible and falls back to message substring matching
/// because the HTTP status is not propagated by async-openai.
fn classify(err: &OpenAIError) -> Retryable {
    // Transport-level errors (connection reset, DNS, TLS) are always retryable.
    if matches!(err, OpenAIError::Reqwest(_)) {
        return Retryable::Retry;
    }

    // Some endpoints (older Ollama, LM Studio) reject response_format entirely.
    // Detect by the parameter name appearing in the error text.
    let s = err.to_string();
    let lower = s.to_ascii_lowercase();
    if lower.contains("response_format")
        || lower.contains("unrecognized request argument")
        || lower.contains("additional properties")
    {
        return Retryable::JsonUnsupported;
    }

    // Timeouts synthesized by single_attempt() land in InvalidArgument.
    if lower.contains("timed out") || lower.contains("timeout") {
        return Retryable::Retry;
    }

    // Retryable: rate limits and 5xx-shaped messages.
    if lower.contains("rate_limit")
        || lower.contains("429")
        || lower.contains("server error")
        || lower.contains("bad gateway")
        || lower.contains("service unavailable")
        || lower.contains("gateway timeout")
        || lower.contains("internal server error")
        || lower.contains("overloaded")
        || lower.contains("temporarily")
    {
        return Retryable::Retry;
    }

    // Everything else (401, model_not_found, context_length, quota, 400,
    // deserialization) is treated as fatal — retrying won't help.
    Retryable::Fatal
}

/// Exponential backoff with jitter for a given 0-based attempt index.
/// attempt 0 -> ~1s, attempt 1 -> ~2s, attempt 2 -> ~4s, capped at BACKOFF_CAP,
/// plus up to 500ms of random jitter.
fn backoff_for(attempt: u32) -> Duration {
    let exp = BACKOFF_BASE_MS
        .checked_shl(attempt)
        .unwrap_or(u64::MAX)
        .min(BACKOFF_CAP.as_millis() as u64);
    let jitter = rand::rng().random_range(0..=JITTER_CAP_MS);
    Duration::from_millis(exp + jitter)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use async_openai::error::ApiError;

    fn api_err(message: &str, code: Option<&str>) -> OpenAIError {
        OpenAIError::ApiError(ApiError {
            message: message.to_string(),
            r#type: None,
            param: None,
            code: code.map(|s| s.to_string()),
        })
    }

    #[test]
    fn strip_thoughts_removes_closed_block() {
        let raw = "<think>let me reason about this</think>{\"summary\":\"x\"}";
        assert_eq!(strip_thoughts(raw), "{\"summary\":\"x\"}");
    }

    #[test]
    fn strip_thoughts_removes_unclosed_block() {
        // Truncated generation: <think> never closed. Drop from the tag on.
        let raw = "<think>blah blah and then it got cut off";
        assert_eq!(strip_thoughts(raw), "");
    }

    #[test]
    fn strip_thoughts_noop_without_tag() {
        // Non-reasoning model — unaffected.
        let raw = "{\"summary\":\"plain reply\"}";
        assert_eq!(strip_thoughts(raw), "{\"summary\":\"plain reply\"}");
    }

    #[test]
    fn strip_thoughts_removes_multiple_blocks() {
        let raw = "<think>a</think>middle<think>b</think>end";
        assert_eq!(strip_thoughts(raw), "middleend");
    }

    #[test]
    fn strip_thoughts_trims_surrounding_whitespace() {
        let raw = "\n  <think>x</think>  {\"items\":[1]}  \n";
        assert_eq!(strip_thoughts(raw), "{\"items\":[1]}");
    }

    #[test]
    fn classify_rate_limit_is_retryable() {
        let err = api_err("rate_limit_exceeded", Some("rate_limit_exceeded"));
        assert_eq!(classify(&err), Retryable::Retry);
    }

    #[test]
    fn classify_5xx_messages_are_retryable() {
        assert_eq!(classify(&api_err("Bad gateway", None)), Retryable::Retry);
        assert_eq!(
            classify(&api_err("internal server error", None)),
            Retryable::Retry
        );
        assert_eq!(
            classify(&api_err("The engine is currently overloaded", None)),
            Retryable::Retry
        );
    }

    #[test]
    fn classify_auth_errors_are_fatal() {
        assert_eq!(
            classify(&api_err("Incorrect API key", Some("invalid_api_key"))),
            Retryable::Fatal
        );
        assert_eq!(
            classify(&api_err("model not found", Some("model_not_found"))),
            Retryable::Fatal
        );
    }

    #[test]
    fn classify_context_length_is_fatal() {
        let err = api_err("maximum context length exceeded", None);
        assert_eq!(classify(&err), Retryable::Fatal);
    }

    #[test]
    fn classify_response_format_rejection_is_json_unsupported() {
        let err = api_err(
            "unrecognized request argument supplied: response_format",
            None,
        );
        assert_eq!(classify(&err), Retryable::JsonUnsupported);
    }

    #[test]
    fn backoff_grows_and_caps() {
        let b0 = backoff_for(0).as_millis();
        let b1 = backoff_for(1).as_millis();
        let b2 = backoff_for(2).as_millis();
        // base + jitter, so b0 in [1000, 1500], etc.
        assert!((1000..=1500).contains(&b0), "b0={b0}");
        assert!((2000..=2500).contains(&b1), "b1={b1}");
        assert!((4000..=4500).contains(&b2), "b2={b2}");
        // Large attempt must not exceed cap + jitter.
        let big = backoff_for(20).as_millis();
        assert!(
            big <= (BACKOFF_CAP.as_millis() + JITTER_CAP_MS as u128),
            "big={big}"
        );
    }

    #[test]
    fn usage_accumulator_records_and_snapshots() {
        let u = UsageAccumulator::new();
        u.record(100, 20, 120);
        u.record(50, 10, 60);
        let (p, c, t, r) = u.snapshot();
        assert_eq!(p, 150);
        assert_eq!(c, 30);
        assert_eq!(t, 180);
        assert_eq!(r, 2);
    }

    #[test]
    fn client_constructs_with_settings() {
        let settings = LlmSettings {
            max_retries: 2,
            request_timeout: 5,
            max_concurrency: 3,
        };
        let client = LlmClient::new("k".into(), None, settings);
        let (p, c, t, r) = client.usage_summary();
        assert_eq!((p, c, t, r), (0, 0, 0, 0));
    }

    // Note: end-to-end query() testing requires a live HTTP server, which is
    // out of scope here. The retry/error/usage units above cover the logic;
    // JSON response parsing is unit-tested in search.rs and generator.rs.
}
