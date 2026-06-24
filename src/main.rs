use anyhow::{Context, Result};
use clap::{Command, CommandFactory, Parser, Subcommand};
use clap_complete::{Generator, Shell, generate};
use colored::*;
use dialoguer::{Password, theme::ColorfulTheme};
use std::path::PathBuf;

// Import from the library crate
use rusty_page_indexer::{config, generator, indexer, install, llm, manifest, tree};
use tracing_subscriber::{EnvFilter, fmt, prelude::*};

#[derive(Parser, Debug)]
#[command(
    name = "RustyPageIndex",
    author = "Algimantas Krasuaskas",
    version = env!("CARGO_PKG_VERSION"),
    about = "🦀 RustyPageIndex - High-performance, reasoning-based RAG indexer in Rust",
    long_about = concat!(
        "RustyPageIndex (v", env!("CARGO_PKG_VERSION"), ") transforms PDFs and Markdown files into hierarchical semantic trees. ",
        "It uses LLMs to reason over document structures, providing vectorless retrieval ",
        "that maintains logical flow and context. Inspired by VectifyAI/PageIndex."
    )
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    /// 🎨 Disable colored output
    #[arg(long, global = true, default_value_t = false)]
    no_color: bool,

    /// 🐛 Enable debug logging and record to file
    #[arg(short, long, global = true, default_value_t = false)]
    debug: bool,

    /// 📢 Enable verbose output
    #[arg(short, long, global = true, default_value_t = false)]
    verbose: bool,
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
        /// Describe embedded images (PDF/DOCX) with a vision LLM at index time
        #[arg(long)]
        vision: bool,
        /// Vision model to use for --vision (overrides config / RINDEX_VISION_MODEL)
        #[arg(long)]
        vision_model: Option<String>,
    },
    /// 🔍 Query the index (reasoning-based search)
    Query {
        /// The search query
        query: String,
        /// Optional: Limit search to a specific indexed repo/folder
        #[arg(short, long)]
        path: Option<PathBuf>,
        /// Override the default model for this query
        #[arg(short, long)]
        model: Option<String>,
    },
    /// 📋 List all indexed repositories/folders
    List,
    /// 🗑️ Remove an indexed repository/folder
    Clean {
        /// Path or name of the index to remove (use 'list' to see options)
        target: Option<String>,
        /// Remove all indices
        #[arg(long)]
        all: bool,
    },
    /// ℹ️ Show current system status and config locations
    Info,
    /// 🐚 Generate shell completions
    Completions {
        /// The shell to generate completions for
        #[arg(value_enum)]
        shell: Shell,
    },
    /// 🏷️ Show detailed version information
    Version {
        /// Show extra build metadata
        #[arg(short, long)]
        verbose: bool,
    },
    /// 🔧 Install this binary to PATH and the rusty-page-indexer agent skill
    SelfInstall {
        /// Reinstall even if the files are already up to date
        #[arg(short, long)]
        force: bool,
        /// Install only the binary, skip the agent skill
        #[arg(long)]
        no_skill: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    if cli.no_color {
        control::set_override(false);
    }

    // Initialize logging
    let config_dir = config::get_config_dir();
    std::fs::create_dir_all(&config_dir)?;

    // Internal persistent log
    let log_file = std::fs::File::create(config_dir.join("debug.log"))?;

    let level = if cli.debug || cli.verbose {
        tracing::Level::DEBUG
    } else {
        tracing::Level::INFO
    };

    let registry = tracing_subscriber::registry()
        .with(EnvFilter::from_default_env().add_directive(level.into()))
        .with(
            fmt::layer()
                .with_writer(std::io::stderr)
                .with_ansi(!cli.no_color),
        )
        .with(fmt::layer().with_writer(log_file).with_ansi(false));

    // If --debug is set, also create a local report file for the user to share
    if cli.debug {
        let report_file = std::fs::File::create("rusty-page-indexer-report.log")?;
        registry
            .with(fmt::layer().with_writer(report_file).with_ansi(false))
            .init();
        tracing::info!("Debug mode enabled. Recording report to: rusty-page-indexer-report.log");
    } else {
        registry.init();
    }

    if cli.verbose && !cli.debug {
        tracing::info!("Verbose mode enabled.");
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
            vision,
            vision_model,
        } => handle_index(path, force, enrich, dry_run, vision, vision_model, config).await?,
        Commands::Query { query, path, model } => handle_query(query, path, model, config).await?,
        Commands::List => handle_list().await?,
        Commands::Clean { target, all } => handle_clean(target, all).await?,
        Commands::Completions { shell } => handle_completions(shell).await?,
        Commands::Version { verbose } => handle_version(verbose).await?,
        Commands::SelfInstall { force, no_skill } => handle_self_install(force, no_skill).await?,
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
    println!(
        "{:<15} {}",
        "API Base:".bold(),
        config
            .openai_api_base
            .as_deref()
            .unwrap_or("https://api.openai.com/v1 (Default)")
    );
    println!(
        "{:<15} {}",
        "Default Model:".bold(),
        config.default_model.cyan()
    );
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
    println!(
        "{:<15} {}",
        "Indexed Files:".bold(),
        manifest.files.len().to_string().yellow()
    );
    println!(
        "{:<15} {}",
        "Index Size:".bold(),
        format!("{:.2} MB", total_size as f64 / 1_048_576.0).yellow()
    );

    Ok(())
}

async fn handle_index(
    path: PathBuf,
    force: bool,
    enrich: bool,
    dry_run: bool,
    vision: bool,
    vision_model: Option<String>,
    mut config: config::Config,
) -> Result<()> {
    // Only require API key if enriching (needs LLM calls)
    if enrich && config.openai_api_key.is_empty() {
        anyhow::bail!(
            "{} API Key missing! Run {} first.",
            "❌".red(),
            "auth".bold().cyan()
        );
    }
    // --vision-model flag overrides config (and the RINDEX_VISION_MODEL env
    // var, which load_config already folded in).
    if let Some(m) = vision_model {
        config.vision_model = Some(m);
    }

    if dry_run {
        println!("{}", "🔍 Dry Run: Checking files...".bold().yellow());
    } else {
        println!(
            "{} Starting batch index for: {}",
            "🚀".green(),
            path.display().to_string().bold()
        );
    }

    indexer::run_index(path, force, enrich, dry_run, vision, config).await?;
    Ok(())
}

async fn handle_query(
    query: String,
    path: Option<PathBuf>,
    model_override: Option<String>,
    config: config::Config,
) -> Result<()> {
    if config.openai_api_key.is_empty() {
        anyhow::bail!("{} API Key missing! Run `auth` first.", "❌".red());
    }

    let model = model_override.unwrap_or(config.default_model.clone());
    let config_dir = config::get_config_dir();
    let manifest = manifest::Manifest::load(&config_dir)?;
    let llm_client = llm::LlmClient::new(
        config.openai_api_key.clone(),
        config.openai_api_base.clone(),
        config::LlmSettings::from_config(&config),
    );
    let generator = generator::TreeGenerator::new(llm_client.clone());

    println!(
        "{} Searching for: \"{}\"...",
        "🔍".blue(),
        query.bold().cyan()
    );

    // Determine which indices to search
    let indices_to_search: Vec<(&String, &manifest::IndexEntry)> = if let Some(ref p) = path {
        let path_str = p.to_string_lossy().to_string();
        // Find matching index by path or name
        manifest
            .indices
            .iter()
            .filter(|(abs_path, entry)| {
                abs_path.ends_with(&path_str)
                    || entry.name == path_str
                    || abs_path.contains(&path_str)
            })
            .collect()
    } else {
        // Search all indices
        manifest.indices.iter().collect()
    };

    if indices_to_search.is_empty() {
        // Fallback to legacy merkle_root for backward compatibility
        if let Some(ref merkle_root) = manifest.merkle_root {
            let index_path = config_dir
                .join("indices")
                .join(format!("{}.json", merkle_root.hash));
            if index_path.exists() {
                return search_single_index(&generator, &index_path, &query, &model, "legacy")
                    .await;
            }
        }
        anyhow::bail!("No indices found. Run `index <path>` first.");
    }

    let mut search_futures = Vec::new();
    for (_abs_path, entry) in indices_to_search {
        let entry = entry.clone();
        let generator = generator.clone();
        let query = query.clone();
        let model = model.clone();
        let config_dir = config_dir.clone();

        search_futures.push(async move {
            let index_path = config_dir
                .join("indices")
                .join(format!("{}.json", entry.hash));

            if !index_path.exists() {
                return Ok::<Option<(String, Vec<tree::Node>)>, anyhow::Error>(None);
            }

            let content = std::fs::read_to_string(&index_path)?;
            let tree: Vec<tree::Node> = serde_json::from_str(&content)?;
            let matches = generator.search(&tree, &query, &model).await?;

            Ok(Some((entry.name, matches)))
        });
    }

    let results = futures::future::join_all(search_futures).await;
    let mut total_matches = 0;

    for res in results {
        if let Some((name, matches)) = res? {
            if matches.is_empty() {
                continue;
            }

            println!("\n{} Results from {}...", "📁".blue(), name.bold());
            total_matches += matches.len();
            println!(
                "  {} Found {} matches",
                "📂".green(),
                matches.len().to_string().bold()
            );

            for m in matches {
                let file_path = m.path.as_deref().unwrap_or(&m.title);
                println!(
                    "\n  {} [{}]: {}",
                    "📍".magenta(),
                    file_path.bold().cyan(),
                    m.title.bold()
                );
                if let Some(txt) = m.text {
                    println!("  {}", "---".dimmed());
                    for line in txt.lines() {
                        println!("  {}", line);
                    }
                    println!("  {}", "---".dimmed());
                }
            }
        }
    }

    if total_matches == 0 {
        println!(
            "\n{}",
            "No relevant content found across all indices.".yellow()
        );
    } else {
        println!(
            "\n{} Total matches: {}",
            "✨".green(),
            total_matches.to_string().bold()
        );
    }

    // Report token usage from the query run.
    let (p, c, t, r) = llm_client.usage_summary();
    if r > 0 {
        eprintln!(
            "{} LLM usage: {} prompt + {} completion = {} tokens across {} requests",
            "📊".green(),
            p.to_string().bold(),
            c.to_string().bold(),
            t.to_string().bold(),
            r.to_string().bold(),
        );
    }

    Ok(())
}

async fn search_single_index(
    generator: &generator::TreeGenerator,
    index_path: &std::path::Path,
    query: &str,
    model: &str,
    name: &str,
) -> Result<()> {
    let content = std::fs::read_to_string(index_path)?;
    let tree: Vec<tree::Node> = serde_json::from_str(&content)?;

    let matches = generator.search(&tree, query, model).await?;

    if matches.is_empty() {
        println!("{}", "No relevant content found.".yellow());
        return Ok(());
    }

    println!(
        "{} Found {} matches in {}",
        "📂".green(),
        matches.len().to_string().bold(),
        name
    );

    for m in matches {
        let file_path = m.path.as_deref().unwrap_or(&m.title);
        println!(
            "\n{} [{}]: {}",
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

async fn handle_list() -> Result<()> {
    let config_dir = config::get_config_dir();
    let manifest = manifest::Manifest::load(&config_dir)?;

    if manifest.indices.is_empty() {
        println!(
            "{}",
            "No indices found. Run `index <path>` to create one.".yellow()
        );
        return Ok(());
    }

    println!("{}", "📋 Indexed Repositories".bold().blue());
    println!("{}", "─".repeat(60).dimmed());

    for (abs_path, entry) in &manifest.indices {
        let index_path = config_dir
            .join("indices")
            .join(format!("{}.json", entry.hash));
        let size = std::fs::metadata(&index_path)
            .map(|m| format!("{:.1} KB", m.len() as f64 / 1024.0))
            .unwrap_or_else(|_| "missing".red().to_string());

        println!(
            "  {} {} {}",
            "📁".green(),
            entry.name.bold(),
            format!("({})", size).dimmed()
        );
        println!("     {}", abs_path.dimmed());
        if let Some(ref ts) = entry.indexed_at {
            println!("     Indexed: {}", ts.dimmed());
        }
    }

    println!("{}", "─".repeat(60).dimmed());
    println!(
        "Total: {} indices",
        manifest.indices.len().to_string().bold()
    );

    Ok(())
}

async fn handle_clean(target: Option<String>, all: bool) -> Result<()> {
    let config_dir = config::get_config_dir();
    let mut manifest = manifest::Manifest::load(&config_dir)?;

    if all {
        // Remove all indices
        let count = manifest.indices.len();
        for entry in manifest.indices.values() {
            let index_path = config_dir
                .join("indices")
                .join(format!("{}.json", entry.hash));
            if index_path.exists() {
                std::fs::remove_file(&index_path)?;
            }
        }
        manifest.indices.clear();
        manifest.files.clear();
        manifest.merkle_root = None;
        manifest.save(&config_dir)?;

        println!("{} Removed {} indices.", "🗑️".green(), count);
        return Ok(());
    }

    let target = target.ok_or_else(|| anyhow::anyhow!(
        "Please specify a target to remove. Use `list` to see indices or `--all` to remove everything."
    ))?;

    // Find matching index
    let matching: Vec<String> = manifest
        .indices
        .keys()
        .filter(|k| {
            k.ends_with(&target)
                || k.contains(&target)
                || manifest
                    .indices
                    .get(*k)
                    .map(|e| e.name == target)
                    .unwrap_or(false)
        })
        .cloned()
        .collect();

    if matching.is_empty() {
        anyhow::bail!(
            "No index found matching '{}'. Use `list` to see available indices.",
            target
        );
    }

    if matching.len() > 1 {
        println!("{} Multiple matches found:", "⚠".yellow());
        for m in &matching {
            println!("  - {}", m);
        }
        anyhow::bail!("Please be more specific.");
    }

    let key = &matching[0];
    if let Some(entry) = manifest.indices.remove(key) {
        // Remove index file
        let index_path = config_dir
            .join("indices")
            .join(format!("{}.json", entry.hash));
        if index_path.exists() {
            std::fs::remove_file(&index_path)?;
        }

        // Remove associated files from manifest
        let prefix = format!("{}:", key);
        manifest.files.retain(|k, _| !k.starts_with(&prefix));

        manifest.save(&config_dir)?;
        println!(
            "{} Removed index: {} ({})",
            "🗑️".green(),
            entry.name.bold(),
            key
        );
    }

    Ok(())
}

/// Find a subtree at the given path within the unified tree
#[allow(dead_code)]
fn find_subtree(nodes: &[tree::Node], path: &str) -> Option<Vec<tree::Node>> {
    for node in nodes {
        // Check if this node matches the path prefix
        if let Some(ref node_path) = node.path {
            let matches_prefix = node_path == path || path.starts_with(&format!("{}/", node_path));
            if matches_prefix {
                if node_path == path {
                    // Exact match - return this node's children (or the node itself if leaf)
                    return if node.nodes.is_empty() {
                        Some(vec![node.clone()])
                    } else {
                        Some(node.nodes.clone())
                    };
                }
                // Path is deeper - recurse into children
                if let Some(found) = find_subtree(&node.nodes, path) {
                    return Some(found);
                }
            }
        }
        // Also check by title for folder names
        let title_matches = node.title == path || path.starts_with(&format!("{}/", node.title));
        if title_matches {
            if node.title == path {
                return if node.nodes.is_empty() {
                    Some(vec![node.clone()])
                } else {
                    Some(node.nodes.clone())
                };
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

async fn handle_version(verbose: bool) -> Result<()> {
    println!("{} {}", "🏷️".green(), "RustyPageIndex".bold());
    println!("Version:  {}", env!("CARGO_PKG_VERSION").cyan());

    if verbose {
        println!("Author:   Algimantas Krasuaskas");
        println!("License:  MIT");
        println!(
            "GitHub:   {}",
            "https://github.com/Algiras/rusty-pageindex".blue()
        );
        println!(
            "About:    A high-performance, reasoning-based RAG indexer Ported to Rust from VectifyAI/PageIndex."
        );
    }

    Ok(())
}

async fn handle_self_install(force: bool, no_skill: bool) -> Result<()> {
    let paths = install::resolve_install_paths()?;

    println!("{}", "🔧 RustyPageIndex Self-Install".bold().blue());
    println!("{}", "────────────────────────────".blue());
    println!(
        "  {} Binary:  {}",
        "📦".green(),
        paths.bin_path.display().to_string().bold()
    );
    if !no_skill {
        println!(
            "  {} Skill:   {}",
            "🧩".green(),
            paths.skill_path.display().to_string().bold()
        );
    }
    println!();

    // --- Binary ---
    let bin_changed = if force {
        // On --force, blow away any existing copy so install_binary can't treat
        // it as already-up-to-date.
        let _ = std::fs::remove_file(&paths.bin_path);
        install::install_binary(&paths.bin_path)
    } else {
        install::install_binary(&paths.bin_path)
    }
    .context("Failed to install binary")?;

    if bin_changed {
        println!(
            "{} Installed binary to {}",
            "✅".green(),
            paths.bin_path.display().to_string().bold()
        );
    } else {
        println!(
            "{} Binary already up to date at {}",
            "✓".green(),
            paths.bin_path.display().to_string().dimmed()
        );
    }

    // --- Skill ---
    if !no_skill {
        let skill_changed =
            install::install_skill(&paths.skill_dir).context("Failed to install agent skill")?;
        if skill_changed {
            println!(
                "{} Installed agent skill to {}",
                "✅".green(),
                paths.skill_path.display().to_string().bold()
            );
        } else {
            println!(
                "{} Skill already up to date at {}",
                "✓".green(),
                paths.skill_path.display().to_string().dimmed()
            );
        }
    }

    // --- PATH warning (mirrors install.sh, never edits shell rc) ---
    if !install::is_on_path(&paths.bin_dir) {
        println!();
        println!(
            "{} {} is not on your PATH.",
            "⚠️".yellow(),
            paths.bin_dir.display().to_string().bold()
        );
        println!("Add it to your shell config:");
        println!(
            "    {}",
            format!("export PATH=\"{}:$PATH\"", paths.bin_dir.display()).cyan()
        );
    }

    println!();
    println!(
        "{} Done! Try running: {}",
        "🎉".green(),
        "rusty-page-indexer --help".bold()
    );

    Ok(())
}
