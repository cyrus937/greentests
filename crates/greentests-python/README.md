# greentests-core

The Rust engine of [GreenTests](https://github.com/cyrus937/greentests), as a
Python module: it indexes a code base with tree-sitter and searches it by
keywords. Prebuilt wheels do not need a Rust toolchain.

```python
import greentests_core as core

core.init("my-project")            # creates my-project/.greentests/
report = core.index("my-project")
print(report.symbols_extracted)

for result in core.search("my-project", "login", limit=5):
    symbol = result.symbol
    print(f"{symbol.qualified_name} ({symbol.file_path}:{symbol.start_line})")

core.symbols("my-project", kind="class")
core.status("my-project")
```

Every function takes a path inside the project; parent directories are searched
for `.greentests/`. Errors derive from `greentests_core.GreenTestsError`.

Semantic search is not available yet: `search` matches keywords.

## Development

From the root of the repository (needs Rust 1.85 or newer):

```bash
pip install ./crates/greentests-python
pytest crates/greentests-python/tests
```
