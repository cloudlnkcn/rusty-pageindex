# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **DOCX indexing**: Native Microsoft Word (`.docx`) parsing with no external tools. Heading styles (`Heading 1/2/...`, including localised names like `标题 1`, `Titre 1`) and `outlineLvl` produce a real Folder → File → Section hierarchy; heading-less documents fall back to a single root node.
- **ODT indexing**: LibreOffice / OpenOffice Writer (`.odt`) documents are parsed from `content.xml`, with `text:h` outline levels mapped to the same hierarchical tree.
- **Legacy `.doc` handling**: Binary Word 97–2003 files get a best-effort text extraction; CFB-container files emit a clear warning recommending conversion to `.docx` instead of being silently skipped.
- **Shared paragraph→tree builder** (`src/parser/common.rs`) so structured-document formats share one hierarchy builder.
- **Self-install subcommand**: `rusty-page-indexer self-install` installs the binary to `~/.local/bin` and the bundled agent skill to `~/.agents/skills/` in one step — no network required (the `SKILL.md` is embedded at build time). Flags: `--force`, `--no-skill`.
- New `quick-xml` and `zip` dependencies; `docx` added to crate keywords.

## [0.5.5] - 2026-01-24

### Fixed
- **Release Stability**: Synchronized local and remote lockfiles to ensure clean publishing to crates.io.

## [0.5.4] - 2026-01-24

### Added
- **`version` Subcommand**: New command to display detailed build info. Use `version --verbose` for a full project report.
- **Verbose Output**: Added `-v` / `--verbose` flag as a global alias to enable debug-level logging without necessarily recording a report file.

## [0.5.3] - 2026-01-24

### Added
- **Global `--debug` Flag**: Added a new CLI flag to enable detailed logging. When active, it records a diagnostic report to `rusty-page-indexer-report.log` for troubleshooting and issue reporting.

## [0.5.2] - 2026-01-24

### Added
- **Parallel Enrichment**: Tree summarization now runs in parallel for sibling nodes, drastically reducing time for large datasets.
- **Deep Recursive Search**: Querying now explores matching sub-branches in parallel.
- **Multi-Index Search**: Queries across multiple repositories are now parallelized.
- **Debug Log Support**: Automatically creates `~/.rusty-page-indexer/debug.log` to track LLM calls and system events.
- **Enrichment Progress Bar**: Added visual feedback for the LLM enrichment phase.

### Changed
- **Concurrency Control**: Added a semaphore to limit concurrent LLM requests (max 10) to prevent rate limit issues.
- **Search Results**: Improved output formatting for multi-index search results.

### Fixed
- **Borrow Checker**: Resolved mutable borrow issues in async recursive functions.

## [0.5.0] - 2026-01-24

### Changed
- **CLI Brand Refresh**: Renamed CLI to **RustyPageIndex** with updated brand icons (🦀).
- **Metadata Sync**: Fixed version reporting mismatch (CLI now correctly shows 0.5.0).
- **Project Info**: Enhanced `--help` output with historical context and credits.

### Fixed
- **Indexing Stability**: Resolved `missing field children` error during tree enrichment by adding field aliases and robust defaults.
- **Path Normalization**: Improved cross-platform compatibility for indexing paths on Windows and macOS.

## [0.4.0] - 2025-01-24

### Added
- **Multi-repository support**: Index multiple folders/repos independently
- **`list` command**: View all indexed repositories with sizes and paths
- **`clean` command**: Remove specific indices or all at once
- **Parallel indexing**: Uses Rayon for parallel file parsing (~238 files in 0.04s)
- **Unified tree architecture**: Folder → File → Section hierarchy
- **Smart folder search**: Shows child file names for better LLM context
- **Request timeouts**: Prevent hanging on slow LLM responses
- **CI workflow**: Automated tests, clippy, and format checks on PR/push

### Changed
- Query now searches across ALL indexed repositories by default
- `--path` flag filters to specific repository by name
- Tree structure now uses `NodeType` enum (Section, File, Folder)
- Manifest stores `indices` map instead of single `merkle_root`
- File paths in manifest include absolute path prefix for uniqueness
- Improved error messages for API and network failures

### Fixed
- Headerless markdown files now create "Document" node instead of empty tree
- Single-folder roots auto-unwrap for better search results
- Install script now properly detects OS and architecture

## [0.3.0] - 2025-01-23

### Added
- LLM-powered enrichment with `--enrich` flag
- Model compatibility testing (gemma3, llama3.2, qwen2.5, gpt-4o)
- Numbered prompt format for better small model compatibility
- Text preview in search when no summary available

### Changed
- Search prompts simplified for small models
- Path filter uses `starts_with` instead of `contains`

### Fixed
- Headerless markdown parsing

## [0.2.0] - 2025-01-22

### Added
- Initial public release
- PDF and Markdown indexing
- Semantic search with LLM reasoning
- OpenAI and Ollama support
- Shell completions
- Cross-platform install scripts

[Unreleased]: https://github.com/Algiras/rusty-pageindex/compare/v0.5.5...HEAD
[0.5.5]: https://github.com/Algiras/rusty-pageindex/compare/v0.5.4...v0.5.5
[0.5.4]: https://github.com/Algiras/rusty-pageindex/compare/v0.5.3...v0.5.4
[0.5.3]: https://github.com/Algiras/rusty-pageindex/compare/v0.5.2...v0.5.3
[0.5.2]: https://github.com/Algiras/rusty-pageindex/compare/v0.5.0...v0.5.2
[0.5.0]: https://github.com/Algiras/rusty-pageindex/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/Algiras/rusty-pageindex/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/Algiras/rusty-pageindex/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Algiras/rusty-pageindex/releases/tag/v0.2.0
