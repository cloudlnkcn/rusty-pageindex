---
name: rusty-page-indexer
description: Semantic indexing and retrieval of local PDF and Markdown files.
version: 0.1.0
author: Algiras
license: MIT
---

# Rusty Page Indexer Skill

This skill allows agents to index and semantically query local documentation using `rusty-page-indexer`.

## Capabilities

### Index Documents
Recursively index a directory of documents (`.md`, `.pdf`).

```bash
rusty-page-indexer index <path> [--enrich] [--force]
```

- `path`: The directory or file to index.
- `--enrich`: (Optional) Use LLM to generate summaries for better retrieval.
- `--force`: (Optional) Force re-indexing even if files haven't changed.

### Query Index
Perform a semantic, reasoning-based search over the indexed documents.

```bash
rusty-page-indexer query "<query>" [--path <limit_path>]
```

- `query`: The natural language question or search term.
- `--path`: (Optional) Limit search to a specific subdirectory.

### System Info
Check the status of the index and configuration.

```bash
rusty-page-indexer info
```

## System Requirements
- `rusty-page-indexer` binary must be installed and available in PATH.
- OpenAI API Key configured via `rusty-page-indexer auth`.
