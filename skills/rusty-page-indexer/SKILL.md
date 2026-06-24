---
name: rusty-page-indexer
description: High-performance semantic indexing and retrieval of local PDF, Markdown, DOCX, and ODT files with multi-repo support, PDF outline hierarchy, header/footer denoising, and optional vision-based image recognition.
version: 0.7.0
author: Algiras
license: MIT
---

# Rusty Page Indexer Skill

This skill allows agents to index and query local documentation using `rusty-page-indexer`. Unlike standard vector databases, it focuses on **Structural Context**, preserving the document's hierarchical tree for more logical retrieval.

## Why Structure Matters

Standard RAG often slices documents into arbitrary chunks, losing context. `rusty-page-indexer` maintains a **Folder → File → Section** hierarchy. 
- **Logical Retrieval**: Instead of just matching a sentence, you match a logical section (e.g., an entire API endpoint description).
- **Project Awareness**: The LLM understands where a file lives (e.g., `src/auth`) giving it contextual cues about the code's purpose.

## Key Capabilities

- **Multi-repo indexing**: Index multiple projects independently
- **Cross-repo search**: Query across all indexed repositories
- **Parallel processing**: Fast indexing with Rayon
- **Unified tree structure**: Folder -> File -> Section hierarchy
- **Multi-format support**: PDF, Markdown, DOCX, ODT (plus best-effort legacy .doc)
- **PDF intelligence**: Builds hierarchy from embedded outline (bookmarks); strips repeated headers/footers and printed tables of contents automatically
- **Vision image recognition**: Describe embedded PDF/DOCX images (charts, diagrams) with a vision LLM at index time (`--vision`), making figures searchable
- **Resilient LLM layer**: Built-in system prompts + JSON response mode, retry with exponential backoff on transient errors, reasoning-model `<think>` stripping, token-usage reporting
- **Env-var config**: `OPENAI_API_KEY` / `OPENAI_BASE_URL` / `RINDEX_MODEL` / `RINDEX_VISION_MODEL` (and tuning: `RINDEX_MAX_RETRIES`, `RINDEX_REQUEST_TIMEOUT`, `RINDEX_MAX_CONCURRENCY`)
- **Model flexibility**: Works with OpenAI, Ollama, and OpenAI-compatible APIs

## Commands

### 1. Install Tool

**Self-install (recommended):** if you already have the binary (e.g. via `cargo install`), install both the binary to PATH and this agent skill in one step — no network needed:

```bash
rusty-page-indexer self-install
```

Flags: `--force` (reinstall even if up to date), `--no-skill` (binary only).

**Other install methods:**

```bash
# Via Cargo
cargo install rusty-page-indexer

# Via the install script (Linux/macOS, downloads a pre-built binary)
curl -fsSL https://raw.githubusercontent.com/Algiras/rusty-pageindex/main/install.sh | bash
```

### 2. Configure Authentication

**OpenAI (remote):**
```bash
rusty-page-indexer auth --api-key "sk-..." --model "gpt-4o-mini"
```

**Ollama (local):**
```bash
rusty-page-indexer auth --api-key "ollama" --api-base "http://localhost:11434/v1" --model "llama3.2"
```

**Other OpenAI-compatible APIs:**
```bash
# Groq
rusty-page-indexer auth --api-key "your-key" --api-base "https://api.groq.com/openai/v1" --model "llama3-70b-8192"

# Together AI
rusty-page-indexer auth --api-key "your-key" --api-base "https://api.together.xyz/v1" --model "meta-llama/Llama-3-70b-chat-hf"
```

### 3. Index Documents
Recursively index a directory of documents (`.md`, `.pdf`, `.docx`, `.odt`; legacy `.doc` best-effort).

```bash
# Fast index (no LLM calls, instant)
rusty-page-indexer index <path>

# With LLM-generated summaries (higher quality, slower)
rusty-page-indexer index <path> --enrich

# Describe embedded images (PDF/DOCX) with a vision LLM at index time
rusty-page-indexer index <path> --vision --vision-model qwen2.5vl:7b

# Two-Phase Strategy (Recommended)
# 1. Index the whole folder quickly for structure
rusty-page-indexer index ./projects
# 2. Enrich only the critical "Holy Grail" docs (specs/manuals)
rusty-page-indexer index ./projects/docs/architecture_spec.md --enrich
```

**Vision (`--vision`)**: extracts embedded images from PDF/DOCX files and describes each with a vision-capable LLM at index time, so charts/diagrams/figures become searchable text. Descriptions are stored as a section under the file and flow through the normal enrich/search pipeline. Off by default (costs tokens + needs a vision model). Set the model with `--vision-model`, `RINDEX_VISION_MODEL`, or the `vision_model` config field. Supports JPEG and DeviceRGB/DeviceGray 8-bit PNG; CMYK/JPEG2000/EMF and whole-page scanned-PDF rendering are skipped (documented limits).

> [!TIP]
> Use `--enrich` sparingly on large folders. Index generally first, then enrich specific key files for deep reasoning.
```

### 4. List Indexed Repositories
View all indexed repositories with their sizes and paths.

```bash
rusty-page-indexer list
```

### 5. Query Index
Perform semantic search over indexed documents. **Each query calls the LLM** to navigate the Folder → File → Section tree, so a working model must be configured (`auth`) and the index must already exist (`index` ran on the target).

```bash
# Search all repositories (requires having run `index` first)
rusty-page-indexer query "How does authentication work"

# Path-Scoped Query (Search only specific component/folder)
# Useful for multi-repo work or filtering to 'backend' only.
rusty-page-indexer query "auth" --path backend

# Override the model for this query (direct flag, no `--` separator needed)
rusty-page-indexer query "Explain API" --model gpt-4o
```

**Query output**: matching sections are printed with their file path, section title, and full text — cite the path+title when referring the user to a source.

**Search quality**: queries work without `--enrich`, but nodes lack summaries and the LLM navigates by title/preview only. Indexing with `--enrich` first (even on a subset of key docs) measurably improves retrieval accuracy.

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

## Model Compatibility

### OpenAI Models (Remote)
| Model | Cost | Recommended For |
|-------|------|-----------------|
| `gpt-4o-mini` | $ | General use (fast & cheap) |
| `gpt-4o` | $$$ | Complex queries |
| `gpt-4-turbo` | $$ | Large documents |
| `gpt-3.5-turbo` | cents | Budget option |

### Local Models (Ollama)
| Model | Size | Notes |
|-------|------|-------|
| `llama3.2` | 3B | Recommended for local use |
| `gemma3` | 4B | Highly efficient reasoning model ⭐ |
| `mistral:7b` | 7B | Fast and capable |
| `qwen2.5:7b` | 7B | Reliable |

### Vision Models (for `--vision`)
| Model | Via | Notes |
|-------|-----|-------|
| `qwen2.5vl:7b` | Ollama (`ollama pull qwen2.5vl:7b`) | Recommended for local image description ⭐ |
| `gpt-4o` | OpenAI / compatible | High quality, paid |
| `qwen2.5-vl-7b-instruct` | DashScope compatible-mode | Aliyun-hosted |

Vision calls go through the same OpenAI-compatible `/v1/chat/completions` endpoint using `image_url` data-URI content parts, so any endpoint supporting that works.

## Troubleshooting

The tool provides detailed error messages:

| Error | Meaning | Fix |
|-------|---------|-----|
| Model not found | Invalid model name | Use `rusty-page-indexer config --model gpt-4o-mini` |
| Invalid API key | Wrong or expired key | Re-run `auth` with valid key |
| Quota exceeded | Out of credits | Add billing at platform.openai.com or use Ollama |
| Rate limit | Too many requests | Wait 30-60s and retry |
| Connection refused | Ollama not running | Run `ollama serve` |
| Invalid children | Corrupted state | **Nuke & Pave**: `rm -rf ~/.rusty-page-indexer/manifest.json ~/.rusty-page-indexer/indices && rusty-page-indexer info` |

## Typical Workflow

```bash
# 1. Install (if needed)
curl -fsSL https://raw.githubusercontent.com/Algiras/rusty-pageindex/main/install.sh | bash

# 2. Configure for Ollama (free, local)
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
- `config.toml` - API credentials, default/vision model, retry/concurrency tuning
- `manifest.json` - Index registry
- `indices/` - Tree index files

**Environment variables** override `config.toml` (a `.env` file is also loaded automatically): `OPENAI_API_KEY`, `OPENAI_BASE_URL`, `RINDEX_MODEL`, `RINDEX_VISION_MODEL`, `RINDEX_MAX_RETRIES`, `RINDEX_REQUEST_TIMEOUT`, `RINDEX_MAX_CONCURRENCY`.
