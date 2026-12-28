from collections.abc import Sequence
from datetime import datetime
from os import PathLike
from typing import Literal, final

__all__ = [
    "ConfigError",
    "GreenTestsError",
    "IndexNotReadyError",
    "IndexReport",
    "IndexStatus",
    "ProjectNotFoundError",
    "SearchResult",
    "Symbol",
    "__version__",
    "index",
    "init",
    "search",
    "status",
    "supported_languages",
    "symbols",
]

__version__: str

class GreenTestsError(Exception):
    """Base class of the errors raised by the engine."""

class ConfigError(GreenTestsError):
    """The configuration file is invalid."""

class ProjectNotFoundError(GreenTestsError):
    """No `.greentests/` directory in the given path or its parents."""

class IndexNotReadyError(GreenTestsError):
    """The project was never indexed."""

@final
class Symbol:
    """A function, class, method... found in the code base."""

    @property
    def id(self) -> str: ...
    @property
    def name(self) -> str: ...
    @property
    def qualified_name(self) -> str: ...
    @property
    def kind(self) -> str: ...
    @property
    def language(self) -> str: ...
    @property
    def file_path(self) -> str:
        """Path relative to the project root, with `/` on every platform."""
    @property
    def start_line(self) -> int:
        """First line, starting at 1."""
    @property
    def end_line(self) -> int:
        """Last line, included."""
    @property
    def source(self) -> str: ...
    @property
    def signature(self) -> str | None: ...
    @property
    def docstring(self) -> str | None: ...
    @property
    def dependencies(self) -> list[str]:
        """Names called by this symbol."""
    @property
    def parent(self) -> str | None: ...
    @property
    def visibility(self) -> str: ...
    @property
    def content_hash(self) -> str: ...

@final
class SearchResult:
    """A symbol matching a query. Scores only compare within one search."""

    @property
    def symbol(self) -> Symbol: ...
    @property
    def score(self) -> float: ...
    @property
    def match_source(self) -> Literal["full_text", "semantic", "hybrid"]: ...

@final
class IndexReport:
    """What `index` did."""

    @property
    def files_indexed(self) -> int:
        """Files in the index after this run, unchanged ones included."""
    @property
    def files_skipped(self) -> int:
        """Files that had not changed."""
    @property
    def files_failed(self) -> int: ...
    @property
    def symbols_extracted(self) -> int:
        """Symbols found in new and changed files."""
    @property
    def errors(self) -> list[tuple[str, str]]:
        """Path and message for each failed file."""

@final
class IndexStatus:
    """State of the index. Counters are zero when it was never built."""

    @property
    def root(self) -> str: ...
    @property
    def file_count(self) -> int: ...
    @property
    def symbol_count(self) -> int: ...
    @property
    def embedding_count(self) -> int: ...
    @property
    def languages(self) -> list[str]: ...
    @property
    def last_indexed(self) -> datetime | None: ...

def init(
    root: str | PathLike[str],
    *,
    name: str | None = None,
    languages: Sequence[str] | None = None,
) -> str:
    """Create `.greentests/` in `root` and return the configuration file path.

    An existing configuration is kept; only `languages` is updated when given.
    """

def index(path: str | PathLike[str], *, clean: bool = False) -> IndexReport:
    """Index new and changed files, or everything again with `clean`.

    `clean` also removes the vectors computed by `greentests-ai embed`.

    Searches can run meanwhile and use the old index. If the project is already
    being indexed, wait for that run to finish first.
    """

def search(
    path: str | PathLike[str],
    query: str,
    *,
    limit: int = 10,
    language: str | None = None,
    kind: str | None = None,
    path_prefix: str | None = None,
) -> list[SearchResult]:
    """Search symbols by keywords, best results first.

    `limit` goes from 1 to 1000. At most 5 results come from the same file.
    """

def symbols(
    path: str | PathLike[str],
    *,
    language: str | None = None,
    kind: str | None = None,
    path_prefix: str | None = None,
) -> list[Symbol]:
    """List indexed symbols, ordered by file and line."""

def status(path: str | PathLike[str]) -> IndexStatus:
    """Describe the index of the project."""

def supported_languages() -> list[str]:
    """Names of the languages that can be indexed."""
