# 🦀 RustyPageIndex

![Rusty Page Indexer Cover](assets/cover.png)

**RustyPageIndex** is a high-performance Rust implementation of the PageIndex pattern. It transforms complex documents into hierarchical "Table-of-Contents" (TOC) trees for vectorless, reasoning-based RAG.

This project is inspired by [VectifyAI/PageIndex](https://github.com/VectifyAI/PageIndex) but has diverged significantly with multi-repo support, parallel processing, and a unified tree architecture.

## 🚀 Key Features

### Performance
- **Parallel Indexing**: Uses Rayon for parallel file parsing (238 files in ~0.04s)
- **Rust-Native Parsing**: `pdf-extract` and `pulldown-cmark` for fast document processing
- **Incremental Updates**: Hash-based caching skips unchanged files

### Multi-Repository Support
- **Index multiple repos**: Each indexed folder is tracked separately
- **Query across all**: Search spans all indexed repositories by default
- **Manage indices**: List, filter, and clean up indices easily

### Unified Tree Architecture
- **Folder → File → Section** hierarchy preserves document structure
- **Single tree per repo**: Efficient storage and navigation
- **Smart search**: Auto-unwraps folder roots for better LLM context

---

## 🔄 Divergence from Original PageIndex

| Feature | Original PageIndex | RustyPageIndex |
|---------|-------------------|----------------|
| Language | Python | Rust |
| Indexing | Per-file indices | Unified folder tree |
| Multi-repo | Not supported | Full support with `list`/`clean` |
| Parallelism | Sequential | Rayon parallel processing |
| Storage | Cloud-based (MCP) | Local filesystem |
| Tree Structure | Flat sections | Folder → File → Section hierarchy |
| Headerless Markdown | Empty tree | Auto-creates "Document" node |

---

## 🛠️ Getting Started

### Installation

**One-liner Install (Unix/macOS):**
```bash
curl -fsSL https://raw.githubusercontent.com/Algiras/rusty-pageindex/main/install.sh | bash
```

**One-liner Install (Windows PowerShell):**
```powershell
irm https://raw.githubusercontent.com/Algiras/rusty-pageindex/main/install.ps1 | iex
```

**Via Cargo:**
```bash
cargo install rusty-page-indexer
```

**Self-Install (binary + agent skill, no network):** once the binary is on your machine, install both the CLI to `~/.local/bin` and the bundled `rusty-page-indexer` agent skill to `~/.agents/skills/` in one step. This replaces the separate `npx skills add` step.
```bash
rusty-page-indexer self-install           # binary + skill
rusty-page-indexer self-install --force   # reinstall even if up to date
rusty-page-indexer self-install --no-skill # binary only
```

### 🧙 Use as an Agent Skill
```bash
npx skills add https://github.com/Algiras/rusty-pageindex --skill rusty-page-indexer
```

### 🔑 Authentication

```bash
# For OpenAI
rusty-page-indexer auth --api-key "your-key-here"

# For Ollama (local LLM)
rusty-page-indexer auth --api-key "ollama" --api-base "http://localhost:11434/v1" --model "llama3.2"
```

---

## 🌲 Usage

### Indexing Documents
```bash
# Index a repository
rusty-page-indexer index ./my-project

# Index with LLM-generated summaries
rusty-page-indexer index ./my-project --enrich

# Force re-index (ignores cache)
rusty-page-indexer index ./my-project --force

# Preview what would be indexed
rusty-page-indexer index ./my-project --dry-run

# Describe embedded images (PDF/DOCX) with a vision LLM at index time
rusty-page-indexer index ./my-project --vision --vision-model qwen2.5vl:7b
```

### Managing Multiple Repositories
```bash
# Index multiple repos
rusty-page-indexer index ./repo-a
rusty-page-indexer index ./repo-b

# List all indexed repositories
rusty-page-indexer list

# Example output:
# 📋 Indexed Repositories
# ────────────────────────────────────────────────────────────
#   📁 repo-a (125.3 KB)
#      /Users/you/projects/repo-a
#   📁 repo-b (89.7 KB)
#      /Users/you/projects/repo-b
# ────────────────────────────────────────────────────────────
# Total: 2 indices
```

### Querying
```bash
# Search across ALL indexed repositories
rusty-page-indexer query "how does authentication work"

# Search within a specific repository
rusty-page-indexer query "kafka messaging" --path repo-a
```

### Cleanup
```bash
# Remove a specific index
rusty-page-indexer clean repo-a

# Remove all indices
rusty-page-indexer clean --all
```

### Status Information
```bash
rusty-page-indexer info
```

---

## 🤖 Model Compatibility

### OpenAI Models (Remote)

| Model | Cost | Speed | Notes |
|-------|------|-------|-------|
| `gpt-4o` | $$$ | Fast | Best accuracy, recommended for complex queries |
| `gpt-4o-mini` | $ | Very Fast | Great balance of cost and quality ⭐ |
| `gpt-4.1-mini` | $ | Very Fast | Latest mini variant |
| `gpt-4-turbo` | $$ | Fast | Good for detailed reasoning |
| `gpt-3.5-turbo` | ¢ | Very Fast | Budget option, decent accuracy |

```bash
# Configure for OpenAI
rusty-page-indexer auth --api-key "sk-..." --model "gpt-4o-mini"

# Override model per query
rusty-page-indexer query "question" --model gpt-4o
```

### Local Models (Ollama)

| Model | Size | Works | Notes |
|-------|------|-------|-------|
| `gemma3:1b` | 1B | ✅ | Minimum recommended for local use |
| `llama3.2:latest` | 3B | ✅ | Good balance of speed and accuracy ⭐ |
| `qwen2.5:7b` | 7B | ✅ | Reliable, slightly conservative |
| `llama3.1:latest` | 8B | ✅ | Excellent accuracy |
| `mistral:7b` | 7B | ✅ | Fast and capable |
| `phi3:mini` | 3.8B | ✅ | Microsoft's compact model |
| `qwen2.5:0.5b` | 0.5B | ❌ | Too small, unreliable responses |
| `tinyllama:1.1b` | 1.1B | ❌ | Doesn't follow output format |

```bash
# Configure for Ollama
rusty-page-indexer auth --api-key "ollama" --api-base "http://localhost:11434/v1" --model "llama3.2"

# Make sure Ollama is running
ollama serve
```

### OpenAI-Compatible APIs

Works with any OpenAI-compatible endpoint:

```bash
# Azure OpenAI
rusty-page-indexer auth --api-key "your-key" --api-base "https://your-resource.openai.azure.com/v1" --model "gpt-4"

# Together AI
rusty-page-indexer auth --api-key "your-key" --api-base "https://api.together.xyz/v1" --model "meta-llama/Llama-3-70b-chat-hf"

# Groq
rusty-page-indexer auth --api-key "your-key" --api-base "https://api.groq.com/openai/v1" --model "llama3-70b-8192"
```

**Recommendation**: Use `gpt-4o-mini` for remote or `llama3.2` for local. Add `--enrich` during indexing for better search quality.

### 🖼️ Image Recognition (vision models)

`--vision` extracts embedded images from PDF/DOCX files and describes each with a vision-capable LLM at index time, so charts, diagrams, and figures become searchable text. Descriptions are stored as a section under the file — they flow through the same enrichment and search pipeline as body text, so queries like "sales chart" or "ER diagram" can match them.

```bash
# Local via Ollama (recommended for free, private runs)
ollama pull qwen2.5vl:7b
rusty-page-indexer auth --api-key "ollama" --api-base "http://localhost:11434/v1"
rusty-page-indexer index ./docs --vision --vision-model qwen2.5vl:7b

# Or via any OpenAI-compatible vision endpoint (DashScope, GPT-4o, ...)
RINDEX_VISION_MODEL="gpt-4o" rusty-page-indexer index ./docs --vision
```

Vision is **off by default** (it costs tokens and needs a vision model). Configure the model with `--vision-model`, `RINDEX_VISION_MODEL`, or the `vision_model` config field.

**Supported**: JPEG images and DeviceRGB/DeviceGray 8-bit PNG images embedded in PDFs; PNG/JPEG media parts in DOCX. **Not supported in this release**: whole-page rendering of scanned PDFs, CMYK images, and JPEG2000 (most vision models reject these) — unsupported images are skipped with a log line. Scanned PDFs still need an OCR/render step (e.g. `pdftoppm` + a vision pass) which is out of scope here.

---

## 🔍 How Search Works

1. **Repository Selection**: Query matches against all indexed repos (or filtered by `--path`)
2. **Tree Navigation**: LLM navigates the Folder → File → Section hierarchy
3. **Content Retrieval**: Matching leaf nodes return full text content

The unified tree structure allows the LLM to see file names within folders, making navigation more accurate than flat file lists.

---

## 📁 Storage Structure

```
~/.rusty-page-indexer/
├── config.toml           # API credentials and settings
├── manifest.json         # Index registry with all repos
└── indices/
    ├── {hash-a}.json     # Unified tree for repo-a
    └── {hash-b}.json     # Unified tree for repo-b
```

---

## 📁 Supported Document Types

### Markdown (`.md`)
- Parses heading structure (`#`, `##`, `###`) into hierarchical tree
- Headerless files auto-create a "Document" node with full content

### PDF (`.pdf`)
- Extracts text per-page using `pdf-extract`; reads the embedded outline
  (bookmarks) via `lopdf` to build a real Folder → File → Section hierarchy when
  one exists — same structure as Markdown/DOCX
- PDFs without an outline fall back to a single root node
- **Header/footer denoising**: lines that repeat across ≥50% of pages (page
  numbers, running headers, copyright strings) are detected and stripped, since
  `pdf-extract` mixes them into the body
- **Printed TOC removal**: a printed table-of-contents page (lines like
  `Introduction .......... 1`) is detected and dropped before indexing
- Works best with text-based PDFs (not scanned images)

### DOCX (`.docx`)
- Parses Microsoft Word documents directly (no external tools needed)
- Recognizes heading styles (`Heading 1`, `Heading 2`, ... and localised names
  like `标题 1`, `Titre 1`) plus `outlineLvl`, producing a real
  Folder → File → Section hierarchy — same as Markdown
- Documents without heading styles fall back to a single root node with full text
- Headers and footers are naturally excluded (they live in separate ZIP parts
  the parser never reads), so they never pollute the index
- Printed tables of contents are detected and dropped, same as PDF

### ODT (`.odt`)
- Parses LibreOffice / OpenOffice Writer documents (`content.xml`)
- Maps `text:h` outline levels to a hierarchical section tree
- Same fallback behaviour as DOCX for heading-less files

### Legacy DOC (`.doc`)
- Binary Word 97–2003 format is not fully supported (no dependency-light Rust parser)
- Best-effort text extraction is attempted; files using the CFB binary container
  emit a clear warning recommending conversion to `.docx`

---

## 📄 License
MIT
