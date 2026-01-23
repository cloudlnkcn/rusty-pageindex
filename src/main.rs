use clap::{Parser, Subcommand};
use std::path::PathBuf;
use anyhow::Result;

mod tree;
mod parser;
mod llm;
mod generator;
mod config;
mod manifest;
mod search;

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
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// 🔑 Authenticate and set API credentials
    Auth {
        /// OpenAI or compatible API Key
        #[arg(short = 'k', long)]
        api_key: String,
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
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut config = config::load_config().unwrap_or_default();

    match cli.command {
        Commands::Auth { api_key, api_base, model } => {
            config.openai_api_key = api_key;
            config.openai_api_base = api_base;
            config.default_model = model;
            config::save_config(&config)?;
            println!("✅ Authentication details saved to {:?}", config::get_config_dir());
        }
        Commands::Config { model } => {
            if let Some(m) = model { config.default_model = m; }
            config::save_config(&config)?;
            println!("✅ Configuration updated.");
        }
        Commands::Info => {
            println!("📑 RustyPageIndex System Information");
            println!("------------------------------------");
            println!("API Base:      {}", config.openai_api_base.as_deref().unwrap_or("https://api.openai.com/v1 (Default)"));
            println!("Default Model: {}", config.default_model);
            println!("Config Dir:    {:?}", config::get_config_dir());
            println!("Auth Status:   {}", if config.openai_api_key.is_empty() { "❌ Missing Key" } else { "✅ Key Set" });
        }
        Commands::Index { path, force, enrich } => {
            if config.openai_api_key.is_empty() {
                anyhow::bail!("❌ API Key missing! Run `auth --api-key <KEY>` first.");
            }
            println!("🚀 Starting batch index for: {:?}", path);
            run_index(path, force, enrich, config).await?;
        }
        Commands::Query { query, .. } => {
            if config.openai_api_key.is_empty() {
                anyhow::bail!("❌ API Key missing! Run `auth` first.");
            }
            
            let config_dir = config::get_config_dir();
            let manifest = manifest::Manifest::load(&config_dir)?;
            let llm_client = llm::LlmClient::new(config.openai_api_key, config.openai_api_base);
            let generator = generator::TreeGenerator::new(llm_client);
            
            println!("🔍 Searching for: \"{}\"...", query);
            
            // Optimization: Create a pseudo-tree of files to filter which indices to search
            let mut file_nodes = Vec::new();
            for (path, meta) in &manifest.files {
                let mut node = tree::Node::new(path.clone(), meta.hash.clone());
                node.summary = meta.summary.clone();
                file_nodes.push(node);
            }

            let relevant_files = generator.search(&file_nodes, &query, &config.default_model).await?;
            
            if relevant_files.is_empty() {
                println!("No relevant files found.");
                return Ok(());
            }

            println!("📂 Relevant files: {}", relevant_files.len());

            for file_node in relevant_files {
                let index_path = config_dir.join("indices").join(format!("{}.json", file_node.node_id));
                if !index_path.exists() { continue; }

                let content = std::fs::read_to_string(index_path)?;
                let tree: Vec<tree::Node> = serde_json::from_str(&content)?;
                
                let matches = generator.search(&tree, &query, &config.default_model).await?;
                for m in matches {
                    println!("\n📍 Found in [{}]: {}", file_node.title, m.title);
                    if let Some(txt) = m.text {
                        println!("---\n{}\n---", txt);
                    }
                }
            }
        }
    }

    Ok(())
}

async fn run_index(path: PathBuf, force: bool, enrich: bool, config: config::Config) -> Result<()> {
    use walkdir::WalkDir;
    use indicatif::{ProgressBar, ProgressStyle};
    
    let config_dir = config::get_config_dir();
    let mut manifest = manifest::Manifest::load(&config_dir)?;
    let llm_client = llm::LlmClient::new(config.openai_api_key, config.openai_api_base);
    let generator = generator::TreeGenerator::new(llm_client);

    let entries: Vec<_> = WalkDir::new(&path)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let ext = e.path().extension().and_then(|s| s.to_str()).unwrap_or("");
            ext == "pdf" || ext == "md"
        })
        .collect();

    let pb = ProgressBar::new(entries.len() as u64);
    pb.set_style(ProgressStyle::default_bar()
        .template("{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} ({eta}) {msg}")?
        .progress_chars("#>-"));

    for entry in entries {
        let file_path = entry.path();
        let relative_path = file_path.to_string_lossy().to_string();
        let current_hash = manifest::Manifest::compute_hash(file_path)?;

        if !force {
            if let Some(meta) = manifest.files.get(&relative_path) {
                if meta.hash == current_hash {
                    pb.set_message(format!("Skipping {}", file_path.file_name().unwrap_or_default().to_string_lossy()));
                    pb.inc(1);
                    continue;
                }
            }
        }

        pb.set_message(format!("Indexing {}", file_path.file_name().unwrap_or_default().to_string_lossy()));
        
        // Generate tree
        let mut tree = generator.generate_from_file(file_path).await?;
        
        if enrich {
            pb.set_message(format!("Summarizing {}", file_path.file_name().unwrap_or_default().to_string_lossy()));
            generator.enrich_tree(&mut tree, &config.default_model).await?;
        }
        
        // Save individual tree index
        let index_dir = config_dir.join("indices");
        std::fs::create_dir_all(&index_dir)?;
        let index_name = format!("{}.json", current_hash);
        let index_path = index_dir.join(index_name);
        let json = serde_json::to_string_pretty(&tree)?;
        std::fs::write(index_path, json)?;

        // Update manifest with hash and the root's summary if enriched
        let root_summary = tree.get(0).and_then(|n| n.summary.clone());
        manifest.files.insert(relative_path, manifest::FileMetadata {
            hash: current_hash,
            summary: root_summary,
        });
        pb.inc(1);
    }

    manifest.save(&config_dir)?;
    pb.finish_with_message("Indexing complete!");
    
    Ok(())
}
