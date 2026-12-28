# Changelog

All notable changes to GreenTests (formerly TestForge) will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **`greentests-core`** Python package (not published yet): the Rust engine as
  a typed module with `init`, `index`, `search`, `symbols` and `status`. One
  abi3 wheel per platform covers Python 3.10 and newer, without a Rust toolchain.
- `greentests-engine` crate: project-level operations shared by the command
  line and the Python package, so both return the same results.

### Changed
- **Breaking:** the project is renamed from TestForge to **GreenTests**, because
  `testforge` is taken on PyPI. The command is now `greentests` (and
  `greentests-ai`), the Python package `greentests` (was `testforge_ai`), the
  crates `greentests-*` and the project folder `.greentests/` (was
  `.testforge/`). There is no automatic migration:
  rename `.testforge/` to `.greentests/` to keep your config, delete the old
  `.greentests/index/testforge.db*` files, then run `greentests index --clean`
  (without `--clean`, old entries stay in the search index). Entries below use the names of their time.
- Default LLM is now `claude-opus-5-5`. `llm.temperature` is replaced by
  `llm.effort` (`low` | `medium` | `high` | `xhigh` | `max`, default `high`)
  because current Claude models no longer accept sampling parameters; an old
  `temperature` key is ignored. `llm.max_tokens` defaults to 16000.
- `gen-tests` now uses `llm.model`, `llm.effort` and `llm.max_tokens` from the
  config (overridable with `--model`, `--effort`, `--max-tokens`), and honours
  `generation.include_edge_cases` / `include_mocks`.
- `gen-tests --edge-cases` / `--mocks` (always on, impossible to disable) are
  replaced by `--no-edge-cases` / `--no-mocks`.
- `gen-tests` no longer overwrites the user's `PYTHONPATH` (the REST server
  route neither); both forward `llm.model`, `llm.effort`, `llm.max_tokens`
  and `llm.api_key_env` to the Python layer.
- Configs written by `testforge init` up to v0.1.0 are upgraded when loaded:
  the old default model `claude-sonnet-4-20250514` (which rejects adaptive
  thinking and `effort`) becomes `claude-opus-5-5`, and the old default
  `max_tokens = 4096` becomes 16000, with a warning. The file is not
  rewritten. A `max_tokens` below 8192 with a current model only warns.
- Missing Anthropic credentials are reported once, up front, with a clear
  message; `gen-tests` then stops instead of failing every symbol.
- A response cut off at `max_tokens` (or with no text left after thinking)
  is now reported as a failure instead of writing an empty or partial test
  file.
- The REST server and the VS Code extension are frozen: the server is behind
  the `server` cargo feature of `testforge-cli` and out of the default build.
- Minimum Rust version is 1.80. Lighter `dev` profile (line tables only).

### Fixed
- Re-indexing a changed file no longer leaves its old symbols in the search
  index.
- `greentests ci` updates the search index too, and `greentests index` rebuilds
  it whenever it does not match the symbol database, e.g. after an interrupted
  run. Deleted code could stay searchable until `index --clean`.
- Indexing is atomic: searches use the old index until the new one is ready,
  and an interrupted `index --clean` no longer leaves an empty index. Two
  `index` runs on the same project wait for each other instead of failing.
- The REST server searches and indexes with the same engine as the command line:
  same results, the two can index the same project, and a search index that
  could not be updated is reported instead of "Indexing complete".
- On Windows, searching while the project is being indexed no longer fails with
  "Access is denied".
- A path that does not exist is an error. `index typo --clean` erased the index
  of the project in the current directory.
- Searches return up to `--limit` results when one file has many matches, and
  no longer hide symbols that share their name with one in another file.
- Keyword searches no longer load the vectors, so they are faster and work even
  if `vectors.bin` is damaged.
- `index --clean` repairs a damaged search index. It also removes the vectors:
  run `greentests-ai embed` again if you use them.
- A database error (full disk) while indexing keeps the old index.
- Searching a project that was never indexed is always an error; it could look
  like an empty result after `gen-tests` or a failed `index`.
- Several searches can run at the same time: searching no longer takes the
  write lock of the index.
- Search filters (`--language`, `--kind`, `--path`) look beyond the best-ranked
  results instead of missing matches ranked lower.
- On Windows, indexed paths use `/`, so path filters behave as on other
  platforms, and project paths no longer start with `\\?\`. Run
  `greentests index --clean` once on an existing Windows index, otherwise files
  in subfolders are listed twice.
- The docs no longer list `TESTFORGE_LOG`, which was never read; use `RUST_LOG`.
- Clone and install URLs point to the project's actual GitHub repository.
- Search queries containing query-syntax characters (`login(`, `a:b`, `"`)
  no longer fail; they are parsed leniently.
- Python CI is now blocking (ruff, mypy, pytest) and runs the CLI end-to-end
  tests against a freshly built binary.
- `Cargo.lock` is no longer listed in `.gitignore`.
- The Docker image builds the `server` feature again, so
  `docker compose` can run `testforge serve`.
- Search queries with query-syntax characters now search their words
  (`user:login` finds `login`) instead of silently matching nothing.
- API errors that would hit every symbol (invalid key, unknown model, a model
  that rejects adaptive thinking or effort) now stop `gen-tests` after the
  first symbol with a clear message.
- `TestGenerator` checks credentials when it is created and no longer turns
  configuration errors into an empty result list.
- A configured `llm.api_key_env` that is empty is now an error instead of
  silently falling back to other credentials.
- `max_tokens = 0` is rejected (CLI and server) instead of silently using
  the default budget.
- The small-`max_tokens` and upgraded-defaults warnings are only shown by
  commands that generate tests, not by `index`, `search` or `status`.
- The REST generate route forwards `llm.provider`.
- CI lints and tests the frozen server crate and runs a release build.
- `gen-tests` exits with a non-zero code when generation fails for at least
  one symbol or stops early (missing credentials, Python not found), so
  scripts and CI notice it.

## [0.1.0] — 2025-01-15

### Added

#### Phase 1 — Foundations
- **testforge-core**: Configuration management with TOML, directory discovery,
  unified error types with user-facing suggestions, domain models (Symbol,
  Language, SymbolKind, SearchResult, CodeContext)
- **testforge-indexer**: Tree-sitter AST parsing for Python, JavaScript, Rust;
  symbol extraction (functions, classes, methods, structs, enums, traits);
  `.gitignore`-aware file walking; SHA-256 content hashing for incremental
  re-indexing; SQLite persistence with WAL mode; cross-platform file watcher
  with debouncing
- **testforge-cli**: `init`, `index`, `search`, `status` commands with colored
  output, progress bars, and JSON output mode
- **Python AI layer**: Embedding provider interface, local sentence-transformers
  provider, disk-backed embedding cache, PyO3 bridge with subprocess fallback
- Documentation: architecture, getting-started, configuration, API reference,
  contributing guides

#### Phase 2 — Search
- **testforge-search**: In-memory vector store with cosine similarity,
  tantivy full-text index with multi-field BM25, Reciprocal Rank Fusion (RRF)
  for hybrid search, post-retrieval re-ranking, deduplication, diversity filter
- **Embedding pipeline**: Full symbol→chunk→embedding→vector file pipeline,
  Python CLI (`testforge-ai embed/search/stats`)
- `testforge index` now builds the tantivy search index automatically

#### Phase 3 — Test Generation
- **`testforge gen-tests`**: Generate tests by file, symbol name, or file::symbol
  notation; supports `--recursive`, `--dry-run`, `--framework`, `--provider`
- **Post-processor**: Code extraction from markdown fences, missing import
  injection, syntax validation (AST parse for Python), tab→space fixing,
  placeholder detection, file header generation
- **Prompt templates**: Unit tests, edge cases (heuristic analysis of
  signature + body), mock builder (strategy per dependency type: DB, HTTP,
  file I/O, cache), integration scenarios (happy path, error propagation,
  state consistency)
- **Complexity analyzer**: Cyclomatic complexity estimation, risk scoring,
  symbol prioritization for testing

#### Phase 4 — API & Extension
- **testforge-server**: Axum REST API with 7 endpoints (`/health`, `/status`,
  `/search`, `/index`, `/generate-tests`, `/symbols`, `/symbols/:name`);
  WebSocket progress streaming; CORS support; async job management
- **`testforge serve`**: CLI command to start the API server
- **VS Code Extension**: Command Palette search with QuickPick navigation,
  right-click "Generate Tests" with live progress and save dialog, sidebar
  tree view for search results, status bar with connectivity indicator,
  auto-index on save option

#### Phase 5 — Polish
- **Extended language support**: TypeScript, Java, Go extractors with
  full symbol extraction (classes, methods, interfaces, structs, enums,
  Go receiver methods, Java visibility modifiers, Go exported/unexported)
- **`testforge ci`**: CI/CD analysis with coverage gap detection,
  per-file coverage breakdown, JSON report generation, `--strict` mode
  with configurable threshold, visual progress bars
- **Release automation**: Multi-platform GitHub Actions workflow
  (Linux x86/ARM/musl, macOS x86/ARM, Windows), Python wheel build,
  Docker multi-arch image, automated GitHub Release creation

[0.1.0]: https://github.com/cyrus937/greentests/releases/tag/v0.1.0
