---
name: rusty-page-indexer
description: Semantic indexing and retrieval of local PDF and Markdown files.
version: 0.2.0
author: Algiras
license: MIT
---

# Rusty Page Indexer Skill

This skill allows agents to index and semantically query local documentation using `rusty-page-indexer`.

## Capabilities

### 1. Install Tool
Install the `rusty-page-indexer` binary if not present.

```bash
cargo install rusty-page-indexer
# Or from source:
# cargo install --git https://github.com/Algiras/rusty-pageindex
```

### 2. Configure Authentication
Set the API key required for LLM operations.

```bash
rusty-page-indexer auth --api-key <YOUR_OPENAI_API_KEY> [--api-base <OPTIONAL_URL>]
```

### 3. Index Documents
Recursively index a directory of documents (`.md`, `.pdf`).

```bash
rusty-page-indexer index <path> [--enrich] [--force]
```
- NO enrichment (Fast): `rusty-page-indexer index .`
- WITH enrichment (Deep): `rusty-page-indexer index . --enrich` (Generates summaries)

### 4. Query Index
Perform a semantic, reasoning-based search over the indexed documents.

```bash
rusty-page-indexer query "<natural language query>" [--path <limit_path>]
```

### 5. Check Status
Verify installation and configuration.

```bash
rusty-page-indexer info
```
