use crate::{config, generator, llm, manifest, parser::common::ExtractedImage, tree};
use anyhow::Result;
use colored::*;
use indicatif::{ProgressBar, ProgressStyle};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Parsed file result from parallel processing
struct ParsedFile {
    relative_path: String,
    hash: String,
    nodes: Vec<tree::Node>,
    /// Embedded images extracted for vision-based description (only populated
    /// when `vision` is enabled, and only for PDF/DOCX).
    images: Vec<ExtractedImage>,
}

pub async fn run_index(
    path: PathBuf,
    force: bool,
    enrich: bool,
    dry_run: bool,
    vision: bool,
    config: config::Config,
) -> Result<()> {
    let config_dir = config::get_config_dir();
    let manifest = manifest::Manifest::load(&config_dir)?;

    // Collect all indexable files
    let entries: Vec<_> = WalkDir::new(&path)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let ext = e.path().extension().and_then(|s| s.to_str()).unwrap_or("");
            matches!(ext, "pdf" | "md" | "docx" | "odt" | "doc")
        })
        .map(|e| e.path().to_path_buf())
        .collect();

    if dry_run {
        println!("{}", "🔍 Dry Run: Checking files...".bold().yellow());
        for file_path in &entries {
            let relative_path = file_path
                .strip_prefix(&path)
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

    println!(
        "{} Parsing {} files in parallel...",
        "🚀".green(),
        entries.len().to_string().bold()
    );

    // Phase 1: Parallel file parsing (CPU-bound, use Rayon)
    let pb = ProgressBar::new(entries.len() as u64);
    pb.set_style(
        ProgressStyle::default_bar()
            .template(
                "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} {msg}",
            )?
            .progress_chars("#>-"),
    );

    let parsed_files: Vec<ParsedFile> = entries
        .par_iter()
        .filter_map(|file_path| {
            let relative_path = file_path
                .strip_prefix(&path)
                .unwrap_or(file_path)
                .to_string_lossy()
                .to_string();

            // Compute hash
            let current_hash = match manifest::Manifest::compute_hash(file_path) {
                Ok(h) => h,
                Err(_) => {
                    pb.inc(1);
                    return None;
                }
            };

            // Skip if cached and not forced
            if !force
                && manifest
                    .files
                    .get(&relative_path)
                    .is_some_and(|meta| meta.hash == current_hash)
            {
                pb.inc(1);
                return None; // Cached, skip parsing
            }

            // Parse file content (CPU-bound)
            let nodes = match parse_file_sync(file_path) {
                Ok(n) => n,
                Err(e) => {
                    eprintln!("\n{} Failed to parse {:?}: {}", "⚠".yellow(), file_path, e);
                    pb.inc(1);
                    return None;
                }
            };

            // Extract embedded images when vision is enabled (PDF/DOCX only).
            let images = if vision {
                match extract_images_for(file_path) {
                    Ok(imgs) => {
                        if !imgs.is_empty() {
                            tracing::info!(
                                "Extracted {} image(s) from {}",
                                imgs.len(),
                                file_path.display()
                            );
                        }
                        imgs
                    }
                    Err(e) => {
                        tracing::warn!(
                            "Image extraction failed for {}: {}",
                            file_path.display(),
                            e
                        );
                        Vec::new()
                    }
                }
            } else {
                Vec::new()
            };

            pb.inc(1);
            Some(ParsedFile {
                relative_path,
                hash: current_hash,
                nodes,
                images,
            })
        })
        .collect();

    pb.finish_with_message("Parsing complete!");

    // Phase 2: Build unified folder tree
    println!("{} Building folder tree...", "🌲".green());
    let root_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| ".".to_string());

    let mut root = tree::Node::new_folder(root_name.clone(), ".".to_string(), "0000".to_string());
    let mut node_counter = 1u32;

    // Build folder structure and insert parsed files
    for parsed in &parsed_files {
        insert_file_into_tree(
            &mut root,
            &parsed.relative_path,
            &parsed.nodes,
            &mut node_counter,
        );
    }

    // Phase 2.5: Vision-based image descriptions (if enabled).
    // For each file with extracted images, ask the vision model to describe
    // them, then attach the descriptions as a child section so they flow into
    // the same enrich/search pipeline as the body text.
    let vision_model = config.vision_model.clone().or_else(|| {
        std::env::var("RINDEX_VISION_MODEL")
            .ok()
            .filter(|s| !s.is_empty())
    });

    if vision {
        let Some(model) = vision_model.as_deref() else {
            anyhow::bail!(
                "{} Vision enabled but no model set. \
                 Configure with --vision-model <NAME>, RINDEX_VISION_MODEL, or config.toml.",
                "❌".red()
            );
        };

        let files_with_images: Vec<&ParsedFile> = parsed_files
            .iter()
            .filter(|p| !p.images.is_empty())
            .collect();
        if !files_with_images.is_empty() {
            println!(
                "{} Describing {} image group(s) with {}...",
                "🖼️".green(),
                files_with_images.len().to_string().bold(),
                model.cyan()
            );

            if config.openai_api_key.is_empty() {
                anyhow::bail!(
                    "{} Vision requires an API key — run `auth` first.",
                    "❌".red()
                );
            }

            let vision_client = llm::LlmClient::new(
                config.openai_api_key.clone(),
                config.openai_api_base.clone(),
                config::LlmSettings::from_config(&config),
            );

            let vpb = ProgressBar::new(files_with_images.len() as u64);
            vpb.set_style(
                ProgressStyle::default_bar()
                    .template("{spinner:.cyan} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} {msg}")?
                    .progress_chars("#>-"),
            );
            vpb.set_message("Describing images...");

            // Build a lookup so we can attach descriptions to the right file node
            // after the tree is built. Keyed by relative_path.
            let mut descriptions_by_path: std::collections::HashMap<String, String> =
                std::collections::HashMap::new();

            for parsed in &files_with_images {
                vpb.set_message(parsed.relative_path.clone());
                let desc = vision_client
                    .query_vision(
                        model,
                        "You describe images for a document index. Be concise and factual.",
                        "Describe this image for a document index. Focus on charts, diagrams, \
                         tables, visible text, and key visual content. 1-2 sentences.",
                        &parsed.images,
                    )
                    .await;
                match desc {
                    Ok(text) if !text.trim().is_empty() => {
                        descriptions_by_path.insert(parsed.relative_path.clone(), text);
                    }
                    Ok(_) => {
                        tracing::warn!("Empty vision description for {}", parsed.relative_path);
                    }
                    Err(e) => {
                        eprintln!(
                            "\n{} Vision failed for {}: {}",
                            "⚠".yellow(),
                            parsed.relative_path,
                            e
                        );
                    }
                }
                vpb.inc(1);
            }
            vpb.finish_with_message("Image descriptions done");

            // Report vision token usage.
            let (p, c, t, r) = vision_client.usage_summary();
            if r > 0 {
                eprintln!(
                    "{} Vision usage: {} prompt + {} completion = {} tokens across {} requests",
                    "📊".green(),
                    p.to_string().bold(),
                    c.to_string().bold(),
                    t.to_string().bold(),
                    r.to_string().bold(),
                );
            }

            // Attach each description as a child section under its file node.
            attach_image_descriptions(&mut root, &descriptions_by_path, &mut node_counter);
        } else {
            println!("{} No embedded images found to describe.", "🖼️".green());
        }
    }

    // Phase 3: LLM enrichment (if enabled) - async for I/O bound operations
    if enrich && !parsed_files.is_empty() {
        tracing::info!("Starting LLM enrichment for tree: {}", root_name);
        let total_nodes = root.count_nodes();

        let epb = ProgressBar::new(total_nodes as u64);
        epb.set_style(
            ProgressStyle::default_bar()
                .template("{spinner:.magenta} [{elapsed_precise}] [{bar:40.magenta/blue}] {pos}/{len} {msg}")?
                .progress_chars("#>-"),
        );
        epb.set_message("Summarizing nodes...");

        let llm_client = llm::LlmClient::new(
            config.openai_api_key.clone(),
            config.openai_api_base.clone(),
            config::LlmSettings::from_config(&config),
        );
        let generator = generator::TreeGenerator::new(llm_client.clone());

        // Enrich all nodes in the tree
        let mut nodes_vec = vec![root];
        generator
            .enrich_tree(&mut nodes_vec, &config.default_model, Some(&epb))
            .await?;
        root = nodes_vec.into_iter().next().unwrap();
        epb.finish_with_message("Enrichment complete!");

        // Report token usage from the enrichment run.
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
    } else {
        tracing::info!("Skipping enrichment (disabled or no new files)");
    }

    // Phase 4: Save unified tree index
    let index_dir = config_dir.join("indices");
    std::fs::create_dir_all(&index_dir)?;

    // Compute root hash from all file hashes
    let root_hash = compute_tree_hash(&parsed_files);
    let index_path = index_dir.join(format!("{}.json", root_hash));

    // Use streaming write for large trees
    let file = std::fs::File::create(&index_path)?;
    let writer = std::io::BufWriter::new(file);
    serde_json::to_writer_pretty(writer, &vec![root.clone()])?;

    // Phase 5: Update manifest
    let files_indexed = parsed_files.len();
    let mut final_manifest = manifest;

    // Get absolute path for index key
    let abs_path = path.canonicalize().unwrap_or_else(|_| path.clone());
    let abs_path_str = abs_path.to_string_lossy().to_string();

    for parsed in parsed_files {
        // Store files with absolute path prefix for uniqueness across repos
        let full_path = format!("{}:{}", abs_path_str, parsed.relative_path);
        final_manifest.files.insert(
            full_path,
            manifest::FileMetadata {
                hash: parsed.hash,
                summary: None, // Summary is now in the tree
            },
        );
    }

    // Store index entry keyed by absolute path
    final_manifest.indices.insert(
        abs_path_str.clone(),
        manifest::IndexEntry::new(root_hash, root_name.clone()),
    );
    final_manifest.save(&config_dir)?;

    println!("{}", "✨ Indexing complete!".bold().green());
    println!("   {} files indexed in {}", files_indexed, root_name.bold());
    println!("   Tree saved to: {}", index_path.display());

    Ok(())
}

/// Parse a file synchronously (for Rayon parallel execution)
fn parse_file_sync(path: &Path) -> Result<Vec<tree::Node>> {
    let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("");

    match extension {
        "pdf" => crate::parser::pdf::PdfParser::parse_to_tree(path),
        "md" => {
            let content = std::fs::read_to_string(path)?;
            let tree = crate::parser::md::MarkdownParser::parse_to_tree(&content);
            Ok(tree)
        }
        "docx" => crate::parser::docx::DocxParser::parse_to_tree(path),
        "odt" => crate::parser::odt::OdtParser::parse_to_tree(path),
        "doc" => crate::parser::doc::DocParser::parse_to_tree(path),
        _ => anyhow::bail!("Unsupported file type: {}", extension),
    }
}

/// Extract embedded images from a file, dispatching by extension. Returns an
/// empty vec for formats with no image support (md/odt/doc) — only PDF/DOCX
/// carry extractable embedded images today.
fn extract_images_for(path: &Path) -> Result<Vec<ExtractedImage>> {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    match ext {
        "pdf" => crate::parser::pdf::PdfParser::extract_images(path),
        "docx" => crate::parser::docx::DocxParser::extract_images(path),
        _ => Ok(Vec::new()),
    }
}

/// Recursively walk the tree and, for every File node whose `path` matches a
/// key in `descriptions`, add a child Section holding the image description.
/// This lets the description flow through enrich/search like body text.
fn attach_image_descriptions(
    node: &mut tree::Node,
    descriptions: &std::collections::HashMap<String, String>,
    counter: &mut u32,
) {
    // File nodes carry their relative path in `path`; match it against the
    // description map. (insert_file_into_tree stores relative_path there.)
    if node.node_type == tree::NodeType::File
        && let Some(rel_path) = &node.path
        && let Some(desc) = descriptions.get(rel_path)
    {
        *counter += 1;
        let mut section =
            tree::Node::new("Image descriptions".to_string(), format!("{:04}", counter));
        section.text = Some(desc.clone());
        node.nodes.push(section);
    }
    for child in &mut node.nodes {
        attach_image_descriptions(child, descriptions, counter);
    }
}

/// Insert a file's nodes into the folder tree at the correct path
fn insert_file_into_tree(
    root: &mut tree::Node,
    relative_path: &str,
    file_nodes: &[tree::Node],
    counter: &mut u32,
) {
    // Normalize path separators for cross-platform compatibility
    let normalized_path = relative_path.replace('\\', "/");
    let parts: Vec<&str> = normalized_path.split('/').collect();
    let mut current = root;

    // Navigate/create folder structure
    for (i, part) in parts.iter().enumerate() {
        let is_file = i == parts.len() - 1;

        if is_file {
            // Create file node with parsed content as children
            *counter += 1;
            let mut file_node = tree::Node::new_file(
                part.to_string(),
                relative_path.to_string(),
                format!("{:04}", counter),
            );

            // Add parsed content as children
            for node in file_nodes {
                let mut child = node.clone();
                *counter += 1;
                child.node_id = format!("{:04}", counter);
                renumber_children(&mut child, counter);
                file_node.nodes.push(child);
            }

            current.nodes.push(file_node);
        } else {
            // Find or create folder node
            let folder_path = parts[..=i].join("/");
            let existing_idx = current
                .nodes
                .iter()
                .position(|n| n.node_type == tree::NodeType::Folder && n.title == *part);

            if let Some(idx) = existing_idx {
                current = &mut current.nodes[idx];
            } else {
                *counter += 1;
                let folder_node = tree::Node::new_folder(
                    part.to_string(),
                    folder_path,
                    format!("{:04}", counter),
                );
                current.nodes.push(folder_node);
                let last_idx = current.nodes.len() - 1;
                current = &mut current.nodes[last_idx];
            }
        }
    }
}

/// Renumber all children recursively
fn renumber_children(node: &mut tree::Node, counter: &mut u32) {
    for child in &mut node.nodes {
        *counter += 1;
        child.node_id = format!("{:04}", counter);
        renumber_children(child, counter);
    }
}

/// Compute a hash representing the entire tree
fn compute_tree_hash(files: &[ParsedFile]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    for f in files {
        hasher.update(f.relative_path.as_bytes());
        hasher.update(f.hash.as_bytes());
    }
    format!("{:x}", hasher.finalize())
}
