use rusty_page_indexer::{config, indexer};
use std::env;
use std::path::PathBuf;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("🚀 Rusty Page Indexer - API Example");

    // 1. Load configuration (from environment or default). load_config() now
    //    also picks up OPENAI_API_KEY / OPENAI_BASE_URL / RINDEX_MODEL from the
    //    environment automatically.
    let config = config::load_config().unwrap_or_else(|_| {
        println!("⚠️  Config not found, using defaults");
        config::Config {
            openai_api_key: env::var("OPENAI_API_KEY").unwrap_or_default(),
            openai_api_base: None,
            default_model: "gpt-4o".to_string(),
            ..Default::default()
        }
    });

    if config.openai_api_key.is_empty() {
        eprintln!(
            "❌ API Key missing. Please set OPENAI_API_KEY env var or run 'rusty-page-indexer auth'."
        );
        return Ok(());
    }

    // 2. Define path to index (use current directory for demo)
    let path = PathBuf::from(".");

    println!("Attempting dry-run index of: {:?}", path);

    // 3. Call the indexer API
    // dry_run = true, force = false, enrich = false, vision = false
    indexer::run_index(path, false, false, true, false, config).await?;

    println!("✅ API call completed successfully.");
    Ok(())
}
