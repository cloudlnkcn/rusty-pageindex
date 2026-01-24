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

    // Optimization: Create a pseudo-tree of files to filter which indices to search
    let mut file_nodes = Vec::new();
    for (file_path, meta) in &manifest.files {
        // If path filter is provided, skip files not in that path
        if let Some(ref p) = path {
            if !file_path.starts_with(&p.to_string_lossy().to_string()) {
                continue;
            }
        }
        
        let mut node = tree::Node::new(file_path.clone(), meta.hash.clone());
        node.summary = meta.summary.clone();
        file_nodes.push(node);
    }

    let relevant_files = generator
        .search(&file_nodes, &query, &config.default_model)
        .await?;

    if relevant_files.is_empty() {
        println!("{}", "No relevant files found.".yellow());
        return Ok(());
    }

    println!("{} Relevant files found: {}", "📂".green(), relevant_files.len().to_string().bold());

    for file_node in relevant_files {
        let index_path = config_dir
            .join("indices")
            .join(format!("{}.json", file_node.node_id));
        if !index_path.exists() {
            continue;
        }

        let content = std::fs::read_to_string(index_path)?;
        let tree: Vec<tree::Node> = serde_json::from_str(&content)?;

        let matches = generator
            .search(&tree, &query, &config.default_model)
            .await?;
        for m in matches {
            println!(
                "\n{} Found in [{}]: {}",
                "📍".magenta(),
                file_node.title.bold().cyan(),
                m.title.bold()
            );
            if let Some(txt) = m.text {
                println!("{}", "---".dimmed());
                println!("{}", txt);
                println!("{}", "---".dimmed());
            }
        }
    }

    Ok(())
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
