# Rusty Page Indexer Skill

This skill provides procedural knowledge for AI agents to interface with the `rusty-page-indexer` CLI tool. It enables agents to index multiple local repositories and perform semantic queries across all indexed content.

## Installation

To add this skill to your agent:

```bash
npx skills add https://github.com/Algiras/rusty-pageindex --skill rusty-page-indexer
```

## Prerequisites

The skill requires the `rusty-page-indexer` binary. The agent can install it using the skill's capabilities, or pre-install:

```bash
curl -fsSL https://raw.githubusercontent.com/Algiras/rusty-pageindex/main/install.sh | bash
```

## Usage Patterns

Once installed, your agent will be able to:

1. **Install & Update**: "Install the indexer tool"
2. **Configure**: "Set my API key" or "Configure for Ollama"
3. **Index**: "Index this docs folder" or "Re-index with summaries"
4. **List**: "Show all indexed repositories"
5. **Search**: "Search for 'rate limiting' in the docs"
6. **Clean**: "Remove the old-project index"

## Capabilities

| Command | Description |
|---------|-------------|
| `auth` | Configure API credentials (OpenAI or Ollama) |
| `index` | Recursively index directories with parallel processing |
| `list` | Show all indexed repositories with sizes |
| `query` | Semantic search across all or specific repos |
| `clean` | Remove specific or all indices |
| `info` | Check configuration and status |

## Key Features

- **Multi-repo support**: Index multiple projects independently
- **Cross-repo search**: Query spans all indexed repositories
- **Parallel processing**: Fast indexing with Rayon
- **Unified tree**: Folder → File → Section hierarchy for accurate navigation
