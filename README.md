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

### 1. Indexing a Document
Index a single file or an entire directory of PDFs and Markdown files.
```bash
# Basic index
rusty-page-indexer index ./documents

# Index with LLM enrichment (summaries)
rusty-page-indexer index ./documents --enrich
```

### 2. Status Information
Check your current configuration and storage paths.
```bash
rusty-page-indexer info
```

---

## 🔍 Why Vectorless?
Traditional RAG relies on "vibe-based" similarity search which often loses the logical flow of professional documents. RustyPageIndex preserves the **document hierarchy**, allowing LLMs to reason like humans:
1. **Explore** the TOC.
2. **Select** the relevant section.
3. **Reason** over the context.

## 📄 License
MIT
