use std::path::PathBuf;
use std::sync::Arc;
use futures::stream::{self, StreamExt};
use colored::*;
use anyhow::Result;
use indicatif::{ProgressBar, ProgressStyle};
use walkdir::WalkDir;
use crate::{config, generator, llm, manifest};

pub async fn run_index(
    path: PathBuf,
    force: bool,
    enrich: bool,
    dry_run: bool,
    config: config::Config,
) -> Result<()> {

    let config_dir = config::get_config_dir();
    // Use Arc for shared read access in async tasks
    let manifest = Arc::new(manifest::Manifest::load(&config_dir)?);
    let llm_client = Arc::new(llm::LlmClient::new(
        config.openai_api_key.clone(),
        config.openai_api_base.clone(),
    ));
    
    let entries: Vec<_> = WalkDir::new(&path)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let ext = e.path().extension().and_then(|s| s.to_str()).unwrap_or("");
            ext == "pdf" || ext == "md"
        })
        .collect();

    if dry_run {
        for entry in entries {
            let file_path = entry.path();
            let relative_path = file_path.strip_prefix(&path)
                .unwrap_or(file_path)
                .to_string_lossy()
                .to_string();
            let current_hash = manifest::Manifest::compute_hash(file_path)?;
            
            let status = if let Some(meta) = manifest.files.get(&relative_path) {
                if meta.hash == current_hash && !force {
                    "Cached".green()
                } else {
                    "Update needed".yellow()
                }
            } else {
                "New file".cyan()
            };
            
            println!("{:<15} {}", status, relative_path);
        }
        println!("\n{}", "Dry run complete. No changes made.".bold().yellow());
        return Ok(());
    }

    let pb = ProgressBar::new(entries.len() as u64);
    pb.set_style(
        ProgressStyle::default_bar()
            .template(
                "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} ({eta}) {msg}",
            )?
            .progress_chars("#>-"),
    );
    let pb = Arc::new(pb);

    // Limit concurrency to avoid hitting file handle limits or API rate limits
    const CONCURRENCY: usize = 5;

    let mut updates = std::collections::HashMap::new();

    {
        let results = stream::iter(entries)
            .map(|entry| {
                let manifest = Arc::clone(&manifest);
                let llm_client = Arc::clone(&llm_client);
                let config_dir = config_dir.clone();
                let model = config.default_model.clone();
                let root_path = path.clone();
                let pb = Arc::clone(&pb);

                async move {
                    let file_path = entry.path().to_path_buf();
                    let relative_path = file_path.strip_prefix(&root_path)
                        .unwrap_or(&file_path)
                        .to_string_lossy()
                        .to_string();
                    
                    // Compute hash (CPU bound, but fast enough for this mix)
                    let current_hash = match manifest::Manifest::compute_hash(&file_path) {
                        Ok(h) => h,
                        Err(e) => return Err(anyhow::anyhow!("Failed to hash {:?}: {}", file_path, e)),
                    };

                    if !force {
                        if let Some(meta) = manifest.files.get(&relative_path) {
                            if meta.hash == current_hash {
                                pb.set_message(format!(
                                    "Skipping {}",
                                    file_path.file_name().unwrap_or_default().to_string_lossy().dimmed()
                                ));
                                pb.inc(1);
                                return Ok(None); // Skipped
                            }
                        }
                    }

                    pb.set_message(format!(
                        "Indexing {}",
                        file_path.file_name().unwrap_or_default().to_string_lossy().bold().cyan()
                    ));

                    let generator = generator::TreeGenerator::new(
                         (*llm_client).clone()
                    );

                    let mut tree = generator.generate_from_file(&file_path).await
                        .map_err(|e| anyhow::anyhow!("Failed to generate tree for {:?}: {}", file_path, e))?;

                    if enrich {
                        pb.set_message(format!(
                            "Summarizing {}",
                            file_path.file_name().unwrap_or_default().to_string_lossy().italic().magenta()
                        ));
                        generator.enrich_tree(&mut tree, &model).await
                            .map_err(|e| anyhow::anyhow!("Failed to enrich {:?}: {}", file_path, e))?;
                    }

                    let index_dir = config_dir.join("indices");
                    std::fs::create_dir_all(&index_dir)?;
                    let index_name = format!("{}.json", current_hash);
                    let index_path = index_dir.join(index_name);
                    let json = serde_json::to_string_pretty(&tree)?;
                    std::fs::write(index_path, json)?;

                    let root_summary = tree.get(0).and_then(|n| n.summary.clone());
                    
                    pb.inc(1);
                    Ok(Some((relative_path, current_hash, root_summary)))
                }
            })
            .buffer_unordered(CONCURRENCY);

        let mut results = std::pin::pin!(results);

        while let Some(res) = results.next().await {
            match res {
                Ok(Some((path, hash, summary))) => {
                    updates.insert(path, manifest::FileMetadata { hash, summary });
                }
                Ok(None) => {} // Skipped
                Err(e) => {
                    eprintln!("\n{} {}", "Error:".red(), e);
                }
            }
        }
    }

    pb.finish_with_message("✨ Indexing complete!");

    let mut final_manifest = match Arc::try_unwrap(manifest) {
        Ok(m) => m,
        Err(arc) => (*arc).clone(),
    };

    final_manifest.files.extend(updates);
    final_manifest.build_merkle_tree();
    final_manifest.save(&config_dir)?;

    Ok(())
}
