---
name: rusty-page-indexer
description: High-performance semantic indexing and retrieval of local PDF and Markdown files with multi-repo support.
version: 0.4.0
author: Algiras
license: MIT
---

# Rusty Page Indexer Skill

This skill allows agents to index and semantically query local documentation using `rusty-page-indexer`. It supports multiple repositories, parallel processing, and unified tree-based search.

## Key Capabilities

- **Multi-repo indexing**: Index multiple projects independently
- **Cross-repo search**: Query across all indexed repositories
- **Parallel processing**: Fast indexing with Rayon
- **Unified tree structure**: Folder → File → Section hierarchy

## Commands

### 1. Install Tool
Install the `rusty-page-indexer` binary (Linux/macOS).

```bash
curl -fsSL https://raw.githubusercontent.com/Algiras/rusty-pageindex/main/install.sh | bash
```

### 2. Configure Authentication
Set the API key for LLM operations.

```bash
# OpenAI
rusty-page-indexer auth --api-key <YOUR_API_KEY>

# Ollama (local)
rusty-page-indexer auth --api-key "ollama" --api-base "http://localhost:11434/v1" --model "llama3.2"
```

### 3. Index Documents
Recursively index a directory of documents (`.md`, `.pdf`).

```bash
# Fast index (no LLM calls)
rusty-page-indexer index <path>

# With LLM-generated summaries (better search quality)
rusty-page-indexer index <path> --enrich

# Force re-index (ignores cache)
rusty-page-indexer index <path> --force

# Preview without indexing
rusty-page-indexer index <path> --dry-run
```

### 4. List Indexed Repositories
View all indexed repositories with their sizes and paths.

```bash
rusty-page-indexer list
```

### 5. Query Index
Perform semantic search over indexed documents.

```bash
# Search all repositories
rusty-page-indexer query "<natural language query>"

# Search specific repository
rusty-page-indexer query "<query>" --path <repo-name>
```

### 6. Clean Up Indices
Remove indexed repositories.

```bash
# Remove specific index
rusty-page-indexer clean <repo-name>

# Remove all indices
rusty-page-indexer clean --all
```

### 7. Check Status
Verify installation and configuration.

```bash
rusty-page-indexer info
```

## Typical Workflow

```bash
# 1. Install (if needed)
curl -fsSL https://raw.githubusercontent.com/Algiras/rusty-pageindex/main/install.sh | bash

# 2. Configure for Ollama
rusty-page-indexer auth --api-key "ollama" --api-base "http://localhost:11434/v1" --model "llama3.2"

# 3. Index your project
rusty-page-indexer index ./docs --enrich

# 4. Search
rusty-page-indexer query "how does authentication work"

# 5. View indexed repos
rusty-page-indexer list
```

## Storage Location

All data is stored in `~/.rusty-page-indexer/`:
- `config.toml` - API credentials
- `manifest.json` - Index registry
- `indices/` - Tree index files
