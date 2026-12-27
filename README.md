<h1 align="center">GreenTests</h1>

<p align="center">
  <strong>AI-powered semantic code search &amp; intelligent test generation.</strong><br/>
  Understand your codebase. Generate tests that actually make sense.
</p>

<p align="center">
  <a href="#quickstart">Quickstart</a> ·
  <a href="#how-it-works">How It Works</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#cli-reference">CLI</a> ·
  <a href="#api">API</a> ·
  <a href="#contributing">Contributing</a>
</p>

---

> [!IMPORTANT]
> **Project status: alpha, under active rework.** The current focus is the **CLI and CI workflow** for **Python and TypeScript**.
>
> | Area | Status |
> |------|--------|
> | Indexing (`init`, `index`, `status`) | Works |
> | Keyword search (`search`, BM25) | Works |
> | Semantic / hybrid search | Experimental, not wired end to end yet |
> | Test generation (`gen-tests`) | Experimental: generated tests are not executed or validated yet |
> | `ci` coverage report | Experimental: name-based heuristic, not real coverage |
> | REST server, VS Code extension | **Frozen** until the CLI is solid |
>
> GreenTests was previously named **TestForge**. It is not published on PyPI yet: install it from source (see [Quickstart](#quickstart)).

## Why GreenTests?

Most AI test generators work **function-by-function** in isolation — they see a signature, guess what the function does, and spit out generic assertions. The result? Shallow tests full of wrong mocks, missing edge cases, and zero awareness of how the code fits into the bigger picture.

**GreenTests is different.** It indexes your codebase _before_ generating a single test, so that the generator can use the surrounding code and not just one function. The goal is tests that mock the right things, cover real edge cases, and **pass**. The project is not there yet: the lists below separate what works today from what is planned.

### What Works Today

- **Indexing** — tree-sitter parsing of Python, TypeScript, JavaScript, Rust, Java and Go into a local SQLite index. Unchanged files are skipped.
- **Keyword Search** — full-text search (BM25) over names, signatures, docstrings and source.
- **Test Generation** _(experimental)_ — tests written by Claude from the target's source and the context found in the index. They are not executed yet: review them before use.

### What Is Planned

- **Semantic search** — plain-English questions such as _"where do we handle JWT refresh?"_, combined with keyword search.
- **Tests that pass** — run the generated tests, fix the wrong ones, and report probable bugs.
- **`pip install greentests`** — no Rust toolchain needed.

See the [Roadmap](#roadmap) for the order of work.

---

## Architecture

GreenTests is a **Rust + Python** hybrid:

| Layer | Language | Responsibility |
|-------|----------|----------------|
| Core engine | Rust | AST parsing, indexing, search, CLI, API server |
| AI layer | Python | Embeddings, LLM prompts, test generation |
| Bridge | PyO3 | Rust ↔ Python interop (`greentests-core`; the AI layer still reads the SQLite index until step 1B of the roadmap) |

See [docs/architecture.md](docs/architecture.md) for the full design.

---

## Documentation

- [Getting Started](docs/getting-started.md) — Installation and first run
- [Architecture](docs/architecture.md) — System design and data flows
- [Configuration](docs/configuration.md) — All config options explained
- [API Reference](docs/api-reference.md) — REST API endpoints
- [Contributing](docs/contributing.md) — How to contribute

---

## Quickstart

### Prerequisites

| Tool | Version | Purpose |
|------|---------|---------|
| Rust | 1.80+ | Core engine |
| Python | 3.10+ | AI layer |
| Maturin | 1.5+ | Rust ↔ Python bridge |

### Installation

```bash
# Clone the repository
git clone https://github.com/cyrus937/greentests.git
cd greentests

# Build the Rust engine
cargo build --release

# Install the Python package (compiles the PyO3 bridge)
pip install maturin
maturin develop --release

# Install Python dependencies
pip install -e ".[dev]"
```

### First Run

```bash
# Initialize GreenTests in your project
cd /path/to/your/project
greentests init

# Index the codebase
greentests index .

# Search by keywords
greentests search "authentication logic"

# Generate tests for a file
greentests gen-tests src/auth/login.py
```

---

## How It Works

GreenTests operates in three stages:

### 1. Index

The Rust engine walks your project, parses every source file into an AST using [tree-sitter](https://tree-sitter.github.io/), and extracts symbols (functions, classes, methods). Symbols go to a SQLite database and to a full-text index.

```
Source Files → tree-sitter AST → Symbol Extraction → SQLite + full-text index
                                                   → Embedding vectors (planned)
```

### 2. Search

Today, queries are matched by keywords (BM25, powered by [Tantivy](https://github.com/quickwit-oss/tantivy)). Vector search and hybrid ranking exist in the engine, but queries are not embedded yet, so they have no effect on results.

```
"verify permissions"
        │
        ├─→ Full-text search (keyword matching)
        ├─→ Vector search (planned)
        └─→ Ranking → Top-K results
```

### 3. Generate

When you request tests, GreenTests gathers context for the target symbol from the index and sends it to Claude with a dedicated prompt. The Python output is checked for syntax, then written to the output directory.

```
Target Function
    ├─→ Source, signature, docstring
    ├─→ Context from the index
    └─→ Prompt → Claude → Post-processing → Test file to review

Planned: run the tests → fix the failing ones → keep the passing ones
```

---

## Architecture

GreenTests is a **Rust + Python hybrid** — each language does what it does best.

```
┌─────────────────────────────────────────────────────────┐
│                     INTERFACES                          │
│   CLI (Rust/Clap)  ·  REST API (Axum)  ·  VS Code      │
├─────────────────────────────────────────────────────────┤
│                   CORE ENGINE (Rust)                    │
│                                                         │
│   Indexer          Search Engine       File Watcher     │
│   (tree-sitter)    (HNSW + Tantivy)    (notify-rs)      │
│                                                         │
│   ┌─────────────────────────────────────────────────┐   │
│   │         Vector Store · SQLite · Graph            │   │
│   └─────────────────────────────────────────────────┘   │
├──────────────────── PyO3 Bridge ────────────────────────┤
│                   AI LAYER (Python)                      │
│                                                         │
│   Embeddings            Test Generator     Prompt       │
│   (sentence-transformers  (Claude / GPT /   Engine      │
│    or OpenAI)              Ollama)                       │
└─────────────────────────────────────────────────────────┘
```

### Project Layout

```
greentests/
├── Cargo.toml                  # Rust workspace root
├── pyproject.toml              # Python package (maturin)
│
├── crates/
│   ├── greentests-core/        # Shared types, config, errors
│   ├── greentests-indexer/     # AST parsing, symbol extraction, graph
│   ├── greentests-engine/      # Project-level API shared by the CLI and Python
│   ├── greentests-python/      # PyO3 bridge (PyPI package `greentests-core`)
│   ├── greentests-cli/         # CLI interface
│   └── greentests-server/      # REST API (frozen, build with --features server)
│
├── python/
│   └── greentests/
│       ├── embeddings/         # Embedding providers (local, OpenAI)
│       ├── generator/          # LLM-based test generation
│       └── analysis/           # Context enrichment, complexity analysis
│
├── vscode-extension/           # VS Code integration (frozen)
├── tests/                      # End-to-end tests
└── docs/                       # Documentation
```

### Rust Crates

| Crate | Role |
|-------|------|
| `greentests-core` | Shared types (`CodeSymbol`, `Language`, `Config`), error handling, configuration |
| `greentests-indexer` | File discovery, tree-sitter parsing, symbol extraction, dependency graph |
| `greentests-engine` | Project-level operations (`init`, `index`, `search`, `symbols`, `status`) shared by the CLI and Python |
| `greentests-python` | PyO3 bindings of the engine, packaged as [`greentests-core`](crates/greentests-python/README.md) |

### Key Dependencies

**Rust side:**

| Crate | Purpose |
|-------|---------|
| `tree-sitter` + grammars | Multi-language AST parsing |
| `rayon` | Parallel file indexing |
| `ignore` | `.gitignore`-aware file walking |
| `sha2` | Content hashing for incremental indexing |
| `pyo3` | Python ↔ Rust bridge |
| `serde` / `serde_json` | Serialization |
| `tracing` | Structured logging |

**Python side:**

| Package | Purpose |
|---------|---------|
| `sentence-transformers` | Local embedding generation |
| `anthropic` | Claude API for test generation |
| `numpy` | Vector operations |
| `pydantic` | Data validation |
| `rich` | Terminal output formatting |

---

## CLI Reference

```bash
greentests <command> [options]
```

### Commands

#### `init`

Initialize GreenTests in the current project. Creates a `.greentests/` directory with a default `config.toml`.

```bash
greentests init
greentests init --languages python,rust,typescript
```

#### `index`

Parse and index the codebase: extracts symbols and builds the search index.

```bash
greentests index .                    # Index current directory
greentests index /path/to/project     # Index a specific path
greentests index --watch              # Print file changes (re-indexing is planned)
```

#### `search`

Search the indexed codebase by keywords.

```bash
greentests search "error handling"
greentests search "database connection pooling" --limit 10
greentests search "JWT validation" --format json
```

#### `gen-tests`

Generate tests for a file, class, or function.

```bash
greentests gen-tests src/auth/login.py              # Entire file
greentests gen-tests src/auth/ --recursive           # Entire directory
greentests gen-tests src/api.py::UserService         # Specific class
greentests gen-tests src/utils.py --framework pytest # Specify framework
greentests gen-tests src/utils.py --no-edge-cases    # Skip edge-case analysis
greentests gen-tests src/utils.py --effort medium    # Cheaper, faster generation
greentests gen-tests src/main.rs --dry-run           # Preview only
```

#### `status`

Show the current state of the index.

```bash
greentests status
```

---

## API

### REST Endpoints (frozen)

The server is not part of the default build. Build it with `cargo build -p greentests-cli --features server`, then run `greentests serve`.

| Method | Endpoint | Description |
|--------|----------|-------------|
| `POST` | `/api/index` | Trigger indexation |
| `GET` | `/api/status` | Index status |
| `POST` | `/api/search` | Semantic search |
| `POST` | `/api/generate-tests` | Generate tests |
| `GET` | `/api/generate-tests/:id` | Generation job status |
| `WS` | `/ws/progress` | Real-time progress |
| `GET` | `/api/health` | Health check |

### Python (read-only)

The engine has its own Python package, [`greentests-core`](crates/greentests-python/README.md), not published yet. Until the AI layer uses it, a bridge reads the index of a project already indexed with `greentests index`:

```python
from pathlib import Path

from greentests.bridge import GreenTestsBridge

bridge = GreenTestsBridge(Path("/path/to/project"))
print(bridge.get_status().symbol_count)

# Case-insensitive match on symbol names
for symbol in bridge.search_symbols("user"):
    print(f"{symbol.qualified_name} ({symbol.file_path}:{symbol.start_line})")
```

It will be replaced by `greentests-core` (see [Roadmap](#roadmap)).

### Rust

```rust
use greentests_core::models::SymbolKind;
use greentests_core::Config;
use greentests_indexer::Indexer;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Finds `.greentests/config.toml` in this directory or a parent
    let (config, project_root) = Config::discover(&std::env::current_dir()?)?;

    let mut indexer = Indexer::new(config, &project_root)?;
    let report = indexer.index_full()?;
    println!("{}", report.summary());

    for sym in indexer.all_symbols()? {
        if sym.kind == SymbolKind::Function {
            println!("{} ({}:{})", sym.qualified_name, sym.file_path.display(), sym.start_line);
        }
    }
    Ok(())
}
```

---

## Configuration

GreenTests reads from `.greentests/config.toml` in your project root. Every field is optional and falls back to sensible defaults.

```toml
[project]
name = "my-app"
languages = ["python", "typescript"]       # empty = all supported
exclude = ["node_modules", ".venv", "dist", "__pycache__"]

[indexer]
max_file_size_kb = 500        # Skip files larger than this
watch = false                 # Watch for changes (does not re-index yet)
parallelism = 8               # Indexing worker threads

[embeddings]
provider = "local"            # "openai" is planned
model = "all-MiniLM-L6-v2"   # Model for local embeddings
batch_size = 64               # Embedding batch size

[llm]
provider = "claude"                   # Only "claude" for now
model = "claude-opus-5-5"             # Model identifier
api_key_env = "ANTHROPIC_API_KEY"     # Env var holding the API key
max_tokens = 16000                    # Output budget, thinking included
effort = "high"                       # "low" | "medium" | "high" | "xhigh" | "max"

[generation]
test_framework = "pytest"     # "pytest" | "jest" | "cargo-test" (vitest support is planned)
include_edge_cases = true
include_mocks = true
auto_run = false              # Planned: has no effect yet
output_dir = "tests/generated/"

[server]
host = "127.0.0.1"
port = 7654
```

---

## Supported Languages

| Language | Extensions | Indexing and search | Priority |
|----------|-----------|---------------------|----------|
| Python | `.py` | ✅ | **First** |
| TypeScript | `.ts`, `.tsx` | ✅ basic (JSX syntax and interfaces are planned) | **First** |
| JavaScript | `.js`, `.jsx` | ✅ | Later |
| Rust, Java, Go | `.rs`, `.java`, `.go` | ✅ | Later |
| C# | `.cs` | 🔜 | Later |

Test generation is experimental for every language. Python is the main target today; TypeScript with vitest comes next.

---

## Roadmap

The focus is Python and TypeScript, from the command line and in CI. Steps are done in this order:

- [x] **0. Cleanup** — reliable CI, up-to-date LLM settings, server and VS Code extension frozen, project renamed to GreenTests
- [ ] **1. Packaging** — `pip install greentests` without a Rust toolchain
  - [ ] **1A. `greentests-core`** — the Rust engine as a Python module (`index`, `search`, `symbols`, `status`), shipped as prebuilt wheels
  - [ ] **1B. `greentests`** — a pure-Python package on top of it: command line, test generation, LLM providers
- [ ] **2. Reliable index** — stable symbol identifiers, deleted files, full TypeScript and TSX support
- [ ] **3. Hybrid search** — embeddings combined with keywords, measured on an evaluation set
- [ ] **4. Tests that pass** — generate, run and fix tests with pytest and vitest
- [ ] **5. CI mode** — real coverage reports, GitHub annotations, a GitHub Action
- [ ] **6. Comparisons** — reproducible benchmarks against existing tools, in `comparisons/`

**Later:** REST server, VS Code extension, other languages.

---

## Development

### Building from Source

```bash
# Rust
cargo build                     # Debug build
cargo build --release           # Optimized build
cargo test                      # Run all Rust tests

# Python bridge
maturin develop                 # Build + install in current venv
maturin develop --release       # Optimized Python extension

# Python tests
pytest tests/ -v

# Linting
cargo clippy --workspace        # Rust linting
ruff check python/              # Python linting
mypy python/                    # Type checking
```

### Running Tests

```bash
# Full test suite
cargo test --workspace && pytest tests/

# Specific crate
cargo test -p greentests-indexer

# With logging
RUST_LOG=debug cargo test -p greentests-indexer -- --nocapture
```

### Project Conventions

- **Rust:** follow standard Rust idioms, use `thiserror` for errors, `tracing` for logs
- **Python:** type hints everywhere, Pydantic for validation, Ruff for formatting
- **Commits:** conventional commits (`feat:`, `fix:`, `docs:`, `refactor:`)
- **Branches:** `main` is stable, feature branches off `main`

---

## Contributing

Contributions are welcome! Please see [CONTRIBUTING.md](docs/contributing.md) for guidelines.

1. Fork the repository
2. Create a feature branch: `git checkout -b feat/my-feature`
3. Write tests for your changes
4. Ensure all tests pass: `cargo test --workspace && pytest`
5. Submit a pull request

---

## License

MIT — see [LICENSE](LICENSE) for details.

---

<p align="center">
  Built with 🦀 Rust + 🐍 Python
</p>