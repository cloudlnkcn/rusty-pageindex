# Rusty Page Indexer Skill

This skill provides procedural knowledge for AI agents to interface with the `rusty-page-indexer` CLI tool. It enables agents to index local repositories and perform semantic queries directly from their environment.

## Installation

To add this skill to your agent:

```bash
npx skills add https://github.com/Algiras/rusty-pageindex --skill rusty-page-indexer
```

## Prerequisites

The skill requires the `rusty-page-indexer` binary to be available. The agent can install it using the skill's capabilities, but you can also pre-install it:

```bash
curl -fsSL https://raw.githubusercontent.com/Algiras/rusty-pageindex/main/install.sh | bash
```

## Usage Patterns

Once installed, your agent will be able to:

1.  **Install & Update**: "Check if rusty-page-indexer is installed" or "Install the indexer tool".
2.  **Configure**: "Set my OpenAI API key to sk-..."
3.  **Index**: "Index this credentials folder" or "Re-index with summaries".
4.  **Search**: "Search for 'rate limiting' in the docs".

## Detailed Capabilities

- **`install`**: Installs via `cargo install`.
- **`auth`**: Sets API key used for caching and enrichment.
- **`index`**: Recursively scans directories, computes Merkle trees, and caches embeddings.
- **`query`**: Uses LLM reasoning to traverse the index and find answers.
