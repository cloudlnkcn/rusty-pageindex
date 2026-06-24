//! Prompt A/B comparison harness — old (no system prompt, free text) vs new
//! (built-in system prompt + JSON response_format).
//!
//! Usage:
//!   OPENAI_API_KEY=sk-... cargo run --release --example compare_prompts -- --model gpt-4o-mini
//!   # or local Ollama:
//!   OPENAI_API_KEY=ollama OPENAI_BASE_URL=http://localhost:11434/v1 \
//!     cargo run --release --example compare_prompts -- --model llama3.2
//!
//! Prints a side-by-side table of the raw model output for each sample, then a
//! JSON-parse status for the new mode, so you can judge quality + robustness.

use anyhow::{Context, Result};
use async_openai::config::OpenAIConfig;
use async_openai::types::chat::{
    ChatCompletionRequestSystemMessageArgs, ChatCompletionRequestUserMessageArgs,
    CreateChatCompletionRequestArgs, ResponseFormat,
};
use async_openai::{Client, types::chat::CreateChatCompletionResponse};
use clap::Parser;
use colored::*;
use serde::Deserialize;
use std::time::Duration;

/// Old (pre-hardening) user-only prompt — no system message, free-text output.
const OLD_USER_PROMPT_TEMPLATE: &str = "Summarize the following section briefly for a document index. \
     Focus on key topics and purpose:\n\n{DOC}";

const NEW_SYSTEM_PROMPT: &str = "You are a concise summarizer for a document index. \
     Reply ONLY with a JSON object of the form {\"summary\": \"<1-2 sentences>\"}. \
     Preserve specific names, numbers, and enumerated items. \
     No prose outside the JSON.";

const NEW_USER_PROMPT_TEMPLATE: &str = "Summarize the following section briefly for a document index. \
     Focus on key topics and purpose:\n\n{DOC}";

#[derive(Parser)]
struct Args {
    /// Model to test (same model for both modes — the only variable is the prompt).
    #[arg(long, default_value = "gpt-4o-mini")]
    model: String,
    /// Per-request timeout in seconds.
    #[arg(long, default_value_t = 60)]
    timeout: u64,
}

/// Representative sample documents — mixed types so we can see where the
/// "technical summarizer" framing helps or hurts.
const SAMPLES: &[(&str, &str)] = &[
    (
        "technical-api",
        "## Authentication\n\
         All API requests require a Bearer token obtained via POST /oauth/token \
         with client_id and client_secret. Tokens expire after 3600 seconds and \
         must be refreshed using the refresh_token grant. Rate limits are 1000 \
         requests/minute per token; 429 responses include a Retry-After header.",
    ),
    (
        "legal-tos",
        "## Limitation of Liability\n\
         To the maximum extent permitted by applicable law, in no event shall the \
         Provider be liable for any indirect, incidental, special, consequential \
         or punitive damages, or any loss of profits or revenues, whether incurred \
         directly or indirectly, arising out of your use of the Service.",
    ),
    (
        "dense-detail",
        "## Database Configuration\n\
         PostgreSQL 15 with the pgvector extension is required. Set \
         shared_buffers=4GB, work_mem=64MB, maintenance_work_mem=512MB, and \
         max_connections=200. Enable the 'vector' extension via CREATE EXTENSION. \
         The embeddings table uses an ivfflat index with lists=100 on the \
         embedding column (dimension 1536). Connection pooling uses PgBouncer \
         in transaction mode on port 6432.",
    ),
    (
        "narrative",
        "## Chapter 3: The Departure\n\
         The morning mist clung to the harbour as Elena checked her father's old \
         compass one last time. The ship's bell rang out — a sound that would \
         carry her beyond the only world she had ever known. She did not look back \
         at the shrinking coastline, afraid that if she did, her resolve would \
         break like a wave against the rocks.",
    ),
    (
        "list-heavy",
        "## Prerequisites\n\
         - Rust 1.75 or later (edition 2021)\n\
         - PostgreSQL client libraries (libpq-dev on Debian/Ubuntu)\n\
         - OpenSSL development headers\n\
         - 4GB RAM minimum, 8GB recommended\n\
         - Network access to api.openai.com on port 443",
    ),
];

#[derive(Deserialize)]
struct SummaryAnswer {
    summary: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    // Resolve credentials from env (mirrors config.rs's env layer).
    let api_key = std::env::var("OPENAI_API_KEY")
        .context("Set OPENAI_API_KEY (use any value like 'ollama' for Ollama)")?;
    let api_base = std::env::var("OPENAI_BASE_URL")
        .ok()
        .filter(|s| !s.is_empty());
    let endpoint_label = api_base
        .clone()
        .unwrap_or_else(|| "api.openai.com".to_string());

    let mut config = OpenAIConfig::default().with_api_key(api_key);
    if let Some(url) = api_base {
        config = config.with_api_base(url);
    }
    let client = Client::with_config(config);
    let timeout_dur = Duration::from_secs(args.timeout);

    println!("{}", "Prompt A/B Comparison".bold(),);
    println!(
        "Model: {} | Endpoint: {} | Samples: {}",
        args.model,
        endpoint_label,
        SAMPLES.len()
    );
    println!("{}", "═".repeat(78).dimmed());

    let mut old_total_tokens = 0u64;
    let mut new_total_tokens = 0u64;
    let mut new_json_ok = 0usize;

    for (name, doc) in SAMPLES {
        println!("\n{} {}", "▸".cyan(), name.bold());
        println!("{}", "─".repeat(78).dimmed());

        // --- OLD mode: user-only prompt, no response_format ---
        let old_user = OLD_USER_PROMPT_TEMPLATE.replace("{DOC}", doc);
        let old_resp = call(&client, &args.model, None, &old_user, false, timeout_dur)
            .await
            .context("OLD mode request failed")?;
        old_total_tokens += old_resp
            .usage
            .as_ref()
            .map(|u| u.total_tokens as u64)
            .unwrap_or(0);
        let old_text = extract_content(&old_resp);

        // --- NEW mode: system prompt + JSON response_format ---
        let new_user = NEW_USER_PROMPT_TEMPLATE.replace("{DOC}", doc);
        let new_resp = call(
            &client,
            &args.model,
            Some(NEW_SYSTEM_PROMPT),
            &new_user,
            true,
            timeout_dur,
        )
        .await
        .context("NEW mode request failed")?;
        new_total_tokens += new_resp
            .usage
            .as_ref()
            .map(|u| u.total_tokens as u64)
            .unwrap_or(0);
        let new_text = extract_content(&new_resp);
        // Mirror the production parser: strip reasoning-model <think> blocks
        // before attempting JSON parse (so VibeThinker / Qwen3 / DeepSeek-R1
        // succeed instead of showing a spurious parse failure).
        let cleaned_new = rusty_page_indexer::llm::strip_thoughts(&new_text);
        let (parsed_summary, parse_ok) =
            match serde_json::from_str::<SummaryAnswer>(cleaned_new.trim()) {
                Ok(a) => (Some(a.summary), true),
                Err(_) => (None, false),
            };
        if parse_ok {
            new_json_ok += 1;
        }

        // Side-by-side print.
        println!("  {} OLD (no system prompt):", "1)".dimmed());
        println!("     {}", old_text.trim().replace('\n', "\n     "));
        println!("  {} NEW (system + JSON):", "2)".green().bold());
        if parse_ok {
            println!(
                "     {} [parsed] {}",
                "✓".green(),
                parsed_summary.unwrap().trim()
            );
        } else {
            // Show raw text so you can see what the model returned.
            println!(
                "     {} [parse failed, raw:] {}",
                "✗".yellow(),
                new_text.trim()
            );
        }
    }

    // Summary.
    println!("\n{}", "═".repeat(78).dimmed());
    println!("{}", "Summary".bold());
    println!("  OLD total tokens: {}", old_total_tokens);
    println!("  NEW total tokens: {}", new_total_tokens);
    println!(
        "  NEW JSON parse success: {}/{}",
        new_json_ok,
        SAMPLES.len()
    );
    if old_total_tokens > 0 {
        println!(
            "  Token delta: {:+}%",
            ((new_total_tokens as i64 - old_total_tokens as i64) * 100) / old_total_tokens as i64
        );
    }
    println!("\n{}", "Judge by:".dimmed());
    println!("  • Did NEW summaries lose important details vs OLD?");
    println!("  • Did the 'technical summarizer' framing distort non-tech docs (legal/narrative)?");
    println!("  • Did JSON parse succeed everywhere (robustness)?");

    Ok(())
}

/// One raw chat completion call. `system` is None for the old mode.
async fn call(
    client: &Client<OpenAIConfig>,
    model: &str,
    system: Option<&str>,
    user: &str,
    json_mode: bool,
    timeout_dur: Duration,
) -> Result<CreateChatCompletionResponse> {
    let _builder = CreateChatCompletionRequestArgs::default().model(model);

    let mut messages = Vec::new();
    if let Some(sys) = system {
        messages.push(
            ChatCompletionRequestSystemMessageArgs::default()
                .content(sys)
                .build()?
                .into(),
        );
    }
    messages.push(
        ChatCompletionRequestUserMessageArgs::default()
            .content(user)
            .build()?
            .into(),
    );

    let mut builder = CreateChatCompletionRequestArgs::default();
    builder.model(model).messages(messages);
    if json_mode {
        builder.response_format(ResponseFormat::JsonObject);
    }
    let request = builder.build()?;
    let resp = tokio::time::timeout(timeout_dur, client.chat().create(request))
        .await
        .context("request timed out")??;
    Ok(resp)
}

fn extract_content(resp: &CreateChatCompletionResponse) -> String {
    resp.choices
        .iter()
        .next()
        .and_then(|c| c.message.content.clone())
        .unwrap_or_default()
}
