# 🦀 RustyPageIndex

![Rusty Page Indexer Cover](assets/cover.png)

**RustyPageIndex** is a high-performance Rust implementation of the PageIndex pattern. It transforms complex documents into hierarchical "Table-of-Contents" (TOC) trees for vectorless, reasoning-based RAG.

This project is inspired by and compatible with the concepts introduced by [VectifyAI/PageIndex](https://github.com/VectifyAI/PageIndex).

## 🚀 Key Optimizations

### 1. High-Performance Parsing
- **Supported Formats**: Natively indexes **Markdown (`.md`)** and **PDF (`.pdf`)** files.
- **Rust-Native Extractions**: Uses `pdf-extract` and `pulldown-cmark` for extremely fast, low-level access to document structures.
- **Zero-Copy Logic**: Leverages Rust's ownership model to build the tree structure efficiently without unnecessary memory allocations.
- **Async Processing**: Powered by `tokio`, allowing parallel LLM calls for node summarization and tree refinement.

### 2. OpenAI Compatible & Flexible
- **Custom Base URL**: Fully supports OpenAI-compatible APIs (e.g., LocalAI, vLLM, Ollama) by allowing custom `OPENAI_API_BASE` configuration.
- **Async SDK**: Built on top of the `async-openai` crate for reliable, async-first LLM interactions.

### 3. Dynamic Tree Insertion (RATI Logic)
Inspired by **Recursive Abstractive Tree Insertion (RATI)** and **MCTS**, RustyPageIndex goes beyond static indexing:

- **LLM-Guided Tree Walk**: When adding new content, the system performs a top-down "walk" from the root. The LLM identifies the most semantically relevant branch at each level.
- **Path-Based Backpropagation**: Once a leaf or insertion point is found:
  1. The new content is attached.
  2. The system **backpropagates** updates by re-summarizing only the parent nodes along that specific path.
  3. This ensures the hierarchy stays consistent without needing a full rebuild of the corpus.

---

## 🛠️ Getting Started

### Prerequisites
- [Rust](https://www.rust-lang.org/) (Cargo)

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

### 🧙 Use as an Agent Skill
RustyPageIndex provides a standard Vercel Skill for AI coding assistants (like Cursor, Windsurf, or Claude Code).

**Installation:**
```bash
npx skills add https://github.com/Algiras/rusty-pageindex --skill rusty-page-indexer
```

This skill gives your agent the ability to:
- **Install & Configure** the indexer automatically.
- **Index** your local codebase with LLM-enriched summaries.
- **Reason** over your project structure using semantic search.

**Build from Source:**
```bash
git clone https://github.com/Algiras/rusty-pageindex
cd rusty-pageindex
cargo build --release
```

### 🔑 Authentication & Setup

Before indexing, you need to set your API credentials. This configuration is stored persistently in `~/.rusty-page-indexer/`.

**For OpenAI:**
```bash
rusty-page-indexer auth --api-key "your-key-here"
```

**For Ollama (Local LLM):**
Ollama provides an OpenAI-compatible API at port 11434.
```bash
# 1. Ensure Ollama is running
# 2. Set the base URL and specify a local model (e.g., llama3)
rusty-page-indexer auth --api-key "ollama" --api-base "http://localhost:11434/v1" --model "llama3"
```

---

## 🌲 Usage

### 1. Indexing Documents
Index a single file or an entire directory of PDFs and Markdown files.
```bash
# Basic index (fast, no LLM calls)
rusty-page-indexer index ./documents

# Index with LLM enrichment (generates summaries for better search)
rusty-page-indexer index ./documents --enrich

# Force re-index (ignores cache)
rusty-page-indexer index ./documents --force

# Preview what would be indexed
rusty-page-indexer index ./documents --dry-run
```

### 2. Querying the Index
Search across your indexed documents using natural language.
```bash
# Search all indexed files
rusty-page-indexer query "how does error handling work"

# Search within a specific path
rusty-page-indexer query "authentication flow" --path ./docs/security
```

### 3. Status Information
Check your current configuration and storage paths.
```bash
rusty-page-indexer info
```

---

## 🤖 Model Compatibility

RustyPageIndex uses LLMs for reasoning-based search. The search quality depends on the model's ability to follow instructions and match queries to document sections.

### Tested Models

| Model | Size | Works | Notes |
|-------|------|-------|-------|
| `gemma3:1b` | 1B | ✅ | Minimum recommended for local use |
| `llama3.2:latest` | 3B | ✅ | Good balance of speed and accuracy |
| `qwen2.5:7b` | 7B | ✅ | Reliable, slightly conservative |
| `llama3.1:latest` | 8B | ✅ | Excellent accuracy |
| `gemma3:12b` | 12B | ✅ | Best local accuracy |
| `gpt-4o` | - | ✅ | Best overall (requires API key) |
| `qwen2.5:0.5b` | 0.5B | ❌ | Too small, unreliable responses |
| `tinyllama:1.1b` | 1.1B | ❌ | Doesn't follow output format |

### Recommendations

- **Local/Ollama**: Use `gemma3:1b` for speed or `llama3.2` for better accuracy
- **API**: Use `gpt-4o` or `claude-3-sonnet` for best results
- **Enrichment**: Use `--enrich` flag during indexing to generate summaries, which significantly improves search quality

```bash
# Recommended local setup
rusty-page-indexer auth --api-key "ollama" --api-base "http://localhost:11434/v1" --model "llama3.2"

# Index with enrichment for better search
rusty-page-indexer index ./documents --enrich
```

---

## 🔍 Why Vectorless?
Traditional RAG relies on "vibe-based" similarity search which often loses the logical flow of professional documents. RustyPageIndex preserves the **document hierarchy**, allowing LLMs to reason like humans:
1. **Explore** the TOC.
2. **Select** the relevant section.
3. **Reason** over the context.

### How Search Works

1. **File-Level Search**: The LLM reviews all indexed files and selects those likely to contain the answer based on filename and summary
2. **Tree Navigation**: For each selected file, the LLM navigates the document's hierarchical tree structure
3. **Content Retrieval**: Leaf nodes matching the query are returned with their full text content

This two-stage approach efficiently searches large document collections without loading everything into context.

---

## 📁 Supported Document Types

### Markdown (`.md`)
- Parses heading structure (`#`, `##`, `###`, etc.) into a hierarchical tree
- Content under each heading becomes a searchable node
- **Headerless files**: Automatically creates a single "Document" node with full content

### PDF (`.pdf`)
- Extracts text content using `pdf-extract`
- Creates a single root node with the full document text
- Works best with text-based PDFs (not scanned images)

---

## 📄 License
MIT
