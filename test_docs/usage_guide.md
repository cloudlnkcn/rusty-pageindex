# Usage Guide for RustyPageIndex

## Installation
Run `cargo build --release` to compile the binary.

## Configuration
Use the `auth` command to set your API keys. For Ollama, use:
`rusty-page-indexer auth --api-key ollama --api-base http://localhost:11434/v1 --model llama3.2`

## Indexing
Index documents with:
`rusty-page-indexer index ./test_docs --enrich`
