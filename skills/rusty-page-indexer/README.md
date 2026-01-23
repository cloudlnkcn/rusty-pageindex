# Rusty Page Indexer Skill

This skill provides procedural knowledge for AI agents to interface with the `rusty-page-indexer` CLI tool. It enables agents to index local repositories and perform semantic queries directly from their environment.

## What This Skill Does

- **Indexing**: Teaches the agent how to scan and index local folders (Markdown/PDF).
- **Querying**: Provides patterns for running semantic queries against the index.
- **Management**: Instructions for authentication and configuration.

## Installation

To add this skill to your agent:

```bash
npx skills add Algiras/rusty-pageindex/skills
```

(Note: Ensure `rusty-page-indexer` binary is installed on the host system)

## Requirements

1.  **Binary**: `rusty-page-indexer` must be installed.
    ```bash
    cargo install --path .
    # or install from release
    ```
2.  **Auth**: `rusty-page-indexer auth` must be run to set the OpenAI API key.

## Usage

Once installed, your agent will be aware of the `rusty-page-indexer` commands. You can ask it to:

- "Index the current directory"
- "Search the docs for 'concurrent indexing'"
- "Check the index status"
