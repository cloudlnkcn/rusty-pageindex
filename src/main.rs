use anyhow::{Context, Result};
use clap::{Command, CommandFactory, Parser, Subcommand};
use clap_complete::{generate, Generator, Shell};
use colored::*;
use dialoguer::{theme::ColorfulTheme, Password};
use std::path::PathBuf;

// Import from the library crate
use rusty_page_indexer::{config, generator, indexer, llm, manifest, tree};

#[derive(Parser, Debug)]
#[command(
    name = "rusty-page-indexer",
    author = "Algimantas Krasuaskas",
    version = "0.1.0",
    about = "📑 A high-performance, reasoning-based RAG indexer in Rust",
    long_about = "Rusty Page Indexer transforms PDFs and Markdown files into hierarchical semantic trees. \
                  It uses LLMs to reason over document structures, providing vectorless retrieval \
                  that maintains logical flow and context."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    /// 🎨 Disable colored output
    #[arg(long, global = true, default_value_t = false)]
    no_color: bool,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// 🔑 Authenticate and set API credentials
    Auth {
        /// OpenAI or compatible API Key
        #[arg(short = 'k', long)]
        api_key: Option<String>,
        /// Custom API base URL (e.g., https://api.openai.com/v1 or local endpoint)
        #[arg(short = 'b', long)]
        api_base: Option<String>,
        /// Default model to use for summarization and traversal
        #[arg(short, long, default_value = "gpt-4o")]
        model: String,
    },
    /// ⚙️ Update or view configuration (non-auth settings)
    Config {
        /// Set the default model for indexing
        #[arg(short, long)]
        model: Option<String>,
    },
    /// 🌲 Index files or folders recursively
    Index {
        /// Path to the folder or file to index
        path: PathBuf,
        /// Force re-indexing of all files (ignores cache)
        #[arg(short, long)]
        force: bool,
        /// Enable LLM-powered summarization for each node
        #[arg(short, long)]
        enrich: bool,
        /// Show what would be indexed without performing LLM operations
        #[arg(long)]
        dry_run: bool,
    },
    /// 🔍 Query the index (reasoning-based search)
    Query {
        /// The search query
        query: String,
        /// Optional: Limit search to a specific path
        #[arg(short, long)]
        path: Option<PathBuf>,
    },
    /// ℹ️ Show current system status and config locations
    Info,
    /// 🐚 Generate shell completions
    Completions {
        /// The shell to generate completions for
        #[arg(value_enum)]
        shell: Shell,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    
    if cli.no_color {
        control::set_override(false);
    }

    let config = config::load_config().unwrap_or_default();

    match cli.command {
        Commands::Auth {
            api_key,
            api_base,
            model,
        } => handle_auth(api_key, api_base, model, config).await?,
        Commands::Config { model } => handle_config(model, config).await?,
        Commands::Info => handle_info(config).await?,
        Commands::Index {
            path,
            force,
            enrich,
            dry_run,
        } => handle_index(path, force, enrich, dry_run, config).await?,
        Commands::Query { query, path } => handle_query(query, path, config).await?,
        Commands::Completions { shell } => handle_completions(shell).await?,
    }

    Ok(())
}

async fn handle_auth(
    api_key: Option<String>,
    api_base: Option<String>,
    model: String,
    mut config: config::Config,
) -> Result<()> {
    let final_key = if let Some(key) = api_key {
        key
    } else {
        Password::with_theme(&ColorfulTheme::default())
            .with_prompt("Enter OpenAI API Key")
            .interact()?
    };

    config.openai_api_key = final_key;
    config.openai_api_base = api_base;
    config.default_model = model;
    config::save_config(&config).context("Failed to save configuration")?;

    println!(
        "{} Authentication details saved to {:?}",
        "✅".green(),
        config::get_config_dir()
    );
    Ok(())
}

async fn handle_config(model: Option<String>, mut config: config::Config) -> Result<()> {
    if let Some(m) = model {
        config.default_model = m;
    }
    config::save_config(&config).context("Failed to update configuration")?;
    println!("{} Configuration updated.", "✅".green());
    Ok(())
}

async fn handle_info(config: config::Config) -> Result<()> {
    let config_dir = config::get_config_dir();
    let manifest = manifest::Manifest::load(&config_dir).unwrap_or_default();
    let total_size = manifest.get_total_index_size(&config_dir).unwrap_or(0);

    println!("{}", "📑 RustyPageIndex System Information".bold().blue());
    println!("{}", "------------------------------------".blue());
    println!("{:<15} {}", "API Base:".bold(), config.openai_api_base.as_deref().unwrap_or("https://api.openai.com/v1 (Default)"));
    println!("{:<15} {}", "Default Model:".bold(), config.default_model.cyan());
    println!("{:<15} {:?}", "Config Dir:".bold(), config_dir);
    println!(
        "{:<15} {}",
        "Auth Status:".bold(),
        if config.openai_api_key.is_empty() {
            "❌ Missing Key".red()
        } else {
            "✅ Key Set".green()
        }
    );
    println!("{:<15} {}", "Indexed Files:".bold(), manifest.files.len().to_string().yellow());
    println!("{:<15} {}", "Index Size:".bold(), format!("{:.2} MB", total_size as f64 / 1_048_576.0).yellow());

    Ok(())
}

async fn handle_index(
    path: PathBuf,
    force: bool,
    enrich: bool,
    dry_run: bool,
    config: config::Config,
) -> Result<()> {
    if config.openai_api_key.is_empty() {
        anyhow::bail!(
            "{} API Key missing! Run {} first.",
            "❌".red(),
            "auth".bold().cyan()
        );
    }

    if dry_run {
        println!("{}", "🔍 Dry Run: Checking files...".bold().yellow());
    } else {
        println!("{} Starting batch index for: {}", "🚀".green(), path.display().to_string().bold());
    }

    indexer::run_index(path, force, enrich, dry_run, config).await?;
    Ok(())
}

async fn handle_query(query: String, path: Option<PathBuf>, config: config::Config) -> Result<()> {
    if config.openai_api_key.is_empty() {
        anyhow::bail!("{} API Key missing! Run `auth` first.", "❌".red());
    }

    let config_dir = config::get_config_dir();
    let manifest = manifest::Manifest::load(&config_dir)?;
    let llm_client = llm::LlmClient::new(config.openai_api_key, config.openai_api_base);
    let generator = generator::TreeGenerator::new(llm_client);

    println!("{} Searching for: \"{}\"...", "🔍".blue(), query.bold().cyan());

    // Load the unified tree from merkle_root
    let merkle_root = manifest.merkle_root.as_ref()
        .ok_or_else(|| anyhow::anyhow!("No index found. Run `index` first."))?;

    let index_path = config_dir
        .join("indices")
        .join(format!("{}.json", merkle_root.hash));

    if !index_path.exists() {
        anyhow::bail!("Index file not found: {}. Run `index` to rebuild.", index_path.display());
    }

    let content = std::fs::read_to_string(&index_path)?;
    let tree: Vec<tree::Node> = serde_json::from_str(&content)?;

    // If path filter provided, find the subtree at that path
    let search_tree = if let Some(ref p) = path {
        let path_str = p.to_string_lossy().to_string();
        find_subtree(&tree, &path_str).unwrap_or_else(|| tree.clone())
    } else {
        tree
    };

    // Search through the unified tree
    let matches = generator
        .search(&search_tree, &query, &config.default_model)
        .await?;

    if matches.is_empty() {
        println!("{}", "No relevant content found.".yellow());
        return Ok(());
    }

    println!("{} Relevant files found: {}", "📂".green(), matches.len().to_string().bold());

    for m in matches {
        let file_path = m.path.as_deref().unwrap_or(&m.title);
        println!(
            "\n{} Found in [{}]: {}",
            "📍".magenta(),
            file_path.bold().cyan(),
            m.title.bold()
        );
        if let Some(txt) = m.text {
            println!("{}", "---".dimmed());
            println!("{}", txt);
            println!("{}", "---".dimmed());
        }
    }

    Ok(())
}

/// Find a subtree at the given path within the unified tree
fn find_subtree(nodes: &[tree::Node], path: &str) -> Option<Vec<tree::Node>> {
    for node in nodes {
        // Check if this node matches the path prefix
        if let Some(ref node_path) = node.path {
            if node_path == path || path.starts_with(&format!("{}/", node_path)) {
                if node_path == path {
                    // Exact match - return this node's children (or the node itself if leaf)
                    if node.nodes.is_empty() {
                        return Some(vec![node.clone()]);
                    }
                    return Some(node.nodes.clone());
                }
                // Path is deeper - recurse into children
                if let Some(found) = find_subtree(&node.nodes, path) {
                    return Some(found);
                }
            }
        }
        // Also check by title for folder names
        if node.title == path || path.starts_with(&format!("{}/", node.title)) {
            if node.title == path {
                if node.nodes.is_empty() {
                    return Some(vec![node.clone()]);
                }
                return Some(node.nodes.clone());
            }
            if let Some(found) = find_subtree(&node.nodes, path) {
                return Some(found);
            }
        }
        // Recurse into children anyway to find nested matches
        if let Some(found) = find_subtree(&node.nodes, path) {
            return Some(found);
        }
    }
    None
}

async fn handle_completions(shell: Shell) -> Result<()> {
    let mut cmd = Cli::command();
    let name = cmd.get_name().to_string();
    print_completions(shell, &mut cmd, name);
    Ok(())
}

fn print_completions<G: Generator>(generator: G, cmd: &mut Command, name: String) {
    generate(generator, cmd, name, &mut std::io::stdout());
}
