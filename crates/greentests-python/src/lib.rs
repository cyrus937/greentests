//! Python bindings for the GreenTests engine, imported as
//! `greentests_core._native` and re-exported by the `greentests_core` package.
//!
//! The logic lives in `greentests-engine`; this crate only converts types and
//! errors. Signatures are documented in `python/greentests_core/_native.pyi`:
//! keep both in sync (`stubtest` checks it in CI).

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use greentests_core::models::{self, Language, MatchSource, SymbolKind, Visibility};
use greentests_core::GreenTestsError as EngineError;
use greentests_engine::{parse_language, Project, SymbolFilter};
use greentests_search::SearchQuery;
use pyo3::exceptions::{PyException, PyFileNotFoundError, PyValueError};
use pyo3::prelude::*;

const MAX_LIMIT: usize = 1000;

// ── Errors ───────────────────────────────────────────────────────────

pyo3::create_exception!(
    greentests_core,
    GreenTestsError,
    PyException,
    "Base class of the errors raised by the engine."
);
pyo3::create_exception!(
    greentests_core,
    ConfigError,
    GreenTestsError,
    "The configuration file is invalid."
);
pyo3::create_exception!(
    greentests_core,
    ProjectNotFoundError,
    GreenTestsError,
    "No `.greentests/` directory in the given path or its parents."
);
pyo3::create_exception!(
    greentests_core,
    IndexNotReadyError,
    GreenTestsError,
    "The project was never indexed."
);

fn to_py_err(error: EngineError) -> PyErr {
    let message = error.to_string();
    match error {
        EngineError::ConfigNotFound { .. } => ProjectNotFoundError::new_err(message),
        EngineError::ConfigInvalid { .. } | EngineError::ConfigParse { .. } => {
            ConfigError::new_err(message)
        }
        EngineError::FileNotFound { .. } => PyFileNotFoundError::new_err(message),
        EngineError::IndexNotReady => IndexNotReadyError::new_err(message),
        EngineError::EmptyQuery | EngineError::UnsupportedLanguage { .. } => {
            PyValueError::new_err(message)
        }
        // Becomes the matching OSError, e.g. FileNotFoundError
        EngineError::Io { source } => source.into(),
        _ => GreenTestsError::new_err(message),
    }
}

// ── Types ────────────────────────────────────────────────────────────

#[pyclass(frozen, get_all, module = "greentests_core")]
struct Symbol {
    id: String,
    name: String,
    qualified_name: String,
    kind: String,
    language: String,
    file_path: String,
    start_line: usize,
    end_line: usize,
    source: String,
    signature: Option<String>,
    docstring: Option<String>,
    dependencies: Vec<String>,
    parent: Option<String>,
    visibility: &'static str,
    content_hash: String,
}

impl From<models::Symbol> for Symbol {
    fn from(symbol: models::Symbol) -> Self {
        Self {
            id: symbol.id.to_string(),
            name: symbol.name,
            qualified_name: symbol.qualified_name,
            kind: symbol.kind.to_string(),
            language: symbol.language.to_string(),
            file_path: symbol.file_path.to_string_lossy().into_owned(),
            start_line: symbol.start_line,
            end_line: symbol.end_line,
            source: symbol.source,
            signature: symbol.signature,
            docstring: symbol.docstring,
            dependencies: symbol.dependencies,
            parent: symbol.parent,
            visibility: match symbol.visibility {
                Visibility::Public => "public",
                Visibility::Private => "private",
                Visibility::Protected => "protected",
                Visibility::Internal => "internal",
            },
            content_hash: symbol.content_hash,
        }
    }
}

#[pymethods]
impl Symbol {
    fn __repr__(&self) -> String {
        format!(
            "<Symbol {} {} ({}:{})>",
            self.kind, self.qualified_name, self.file_path, self.start_line
        )
    }
}

#[pyclass(frozen, get_all, module = "greentests_core")]
struct SearchResult {
    symbol: Py<Symbol>,
    score: f64,
    match_source: &'static str,
}

#[pymethods]
impl SearchResult {
    fn __repr__(&self) -> String {
        let symbol = self.symbol.get();
        format!("<SearchResult {} {:.4}>", symbol.qualified_name, self.score)
    }
}

#[pyclass(frozen, get_all, module = "greentests_core")]
struct IndexReport {
    files_indexed: usize,
    files_skipped: usize,
    files_failed: usize,
    symbols_extracted: usize,
    errors: Vec<(String, String)>,
}

#[pymethods]
impl IndexReport {
    fn __repr__(&self) -> String {
        format!(
            "<IndexReport files={} skipped={} failed={} symbols={}>",
            self.files_indexed, self.files_skipped, self.files_failed, self.symbols_extracted
        )
    }
}

#[pyclass(frozen, get_all, module = "greentests_core")]
struct IndexStatus {
    root: String,
    file_count: usize,
    symbol_count: usize,
    embedding_count: usize,
    languages: Vec<String>,
    last_indexed: Option<DateTime<Utc>>,
}

#[pymethods]
impl IndexStatus {
    fn __repr__(&self) -> String {
        format!(
            "<IndexStatus files={} symbols={}>",
            self.file_count, self.symbol_count
        )
    }
}

// ── Functions ────────────────────────────────────────────────────────

// The GIL is released (`py.detach`) while the engine works, so other Python
// threads keep running.

#[pyfunction]
#[pyo3(signature = (root, *, name=None, languages=None))]
fn init(
    py: Python<'_>,
    root: PathBuf,
    name: Option<String>,
    languages: Option<Vec<String>>,
) -> PyResult<String> {
    py.detach(|| Project::init(&root, name.as_deref(), languages.as_deref()))
        .map(|path| path.to_string_lossy().into_owned())
        .map_err(to_py_err)
}

#[pyfunction]
#[pyo3(signature = (path, *, clean=false))]
fn index(py: Python<'_>, path: PathBuf, clean: bool) -> PyResult<IndexReport> {
    // Run the Python signal handlers while waiting for another run, so that
    // Ctrl+C works.
    let mut raised = None;
    let result = py.detach(|| {
        Project::discover(&path)?.index_unless(clean, || {
            raised = Python::attach(|py| py.check_signals()).err();
            raised.is_some()
        })
    });
    if let Some(exception) = raised {
        return Err(exception);
    }
    let report = result.map_err(to_py_err)?.report;
    Ok(IndexReport {
        files_indexed: report.files_indexed,
        files_skipped: report.files_skipped,
        files_failed: report.files_failed,
        symbols_extracted: report.symbols_extracted,
        errors: report
            .errors
            .into_iter()
            .map(|(path, message)| (path.to_string_lossy().into_owned(), message))
            .collect(),
    })
}

#[pyfunction]
#[pyo3(signature = (path, query, *, limit=10, language=None, kind=None, path_prefix=None))]
fn search(
    py: Python<'_>,
    path: PathBuf,
    query: &str,
    limit: usize,
    language: Option<&str>,
    kind: Option<&str>,
    path_prefix: Option<String>,
) -> PyResult<Vec<SearchResult>> {
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(PyValueError::new_err(format!(
            "limit must be between 1 and {MAX_LIMIT} (got {limit})"
        )));
    }
    let filter = symbol_filter(language, kind, path_prefix)?;
    let mut request = SearchQuery::new(query).with_limit(limit);
    request.language = filter.language;
    request.kind_filter = filter.kind.map(|kind| kind.to_string());
    request.path_prefix = filter.path_prefix;

    py.detach(|| Project::discover(&path)?.search(&request))
        .map_err(to_py_err)?
        .into_iter()
        .map(|result| {
            Ok(SearchResult {
                symbol: Py::new(py, Symbol::from(result.symbol))?,
                score: result.score,
                match_source: match result.match_source {
                    MatchSource::Semantic => "semantic",
                    MatchSource::FullText => "full_text",
                    MatchSource::Hybrid => "hybrid",
                },
            })
        })
        .collect()
}

#[pyfunction]
#[pyo3(signature = (path, *, language=None, kind=None, path_prefix=None))]
fn symbols(
    py: Python<'_>,
    path: PathBuf,
    language: Option<&str>,
    kind: Option<&str>,
    path_prefix: Option<String>,
) -> PyResult<Vec<Symbol>> {
    let filter = symbol_filter(language, kind, path_prefix)?;
    let symbols = py
        .detach(|| Project::discover(&path)?.symbols(&filter))
        .map_err(to_py_err)?;
    Ok(symbols.into_iter().map(Symbol::from).collect())
}

#[pyfunction]
fn status(py: Python<'_>, path: PathBuf) -> PyResult<IndexStatus> {
    let (root, status) = py
        .detach(|| {
            let project = Project::discover(&path)?;
            Ok((project.root().to_path_buf(), project.status()?))
        })
        .map_err(to_py_err)?;
    Ok(IndexStatus {
        root: root.to_string_lossy().into_owned(),
        file_count: status.file_count,
        symbol_count: status.symbol_count,
        embedding_count: status.embedding_count,
        languages: status.languages.iter().map(Language::to_string).collect(),
        last_indexed: status.last_indexed,
    })
}

#[pyfunction]
fn supported_languages() -> Vec<String> {
    greentests_indexer::languages::supported_languages()
        .into_iter()
        .map(|language| language.to_string())
        .collect()
}

fn symbol_filter(
    language: Option<&str>,
    kind: Option<&str>,
    path_prefix: Option<String>,
) -> PyResult<SymbolFilter> {
    let kind = kind
        .map(|name| {
            SymbolKind::from_name(name).ok_or_else(|| {
                let valid = SymbolKind::ALL.map(|kind| kind.to_string()).join(", ");
                PyValueError::new_err(format!("Unknown symbol kind: {name}. Valid: {valid}"))
            })
        })
        .transpose()?;
    Ok(SymbolFilter {
        language: language
            .map(parse_language)
            .transpose()
            .map_err(to_py_err)?,
        kind,
        path_prefix,
    })
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = m.py();
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add("GreenTestsError", py.get_type::<GreenTestsError>())?;
    m.add("ConfigError", py.get_type::<ConfigError>())?;
    m.add(
        "ProjectNotFoundError",
        py.get_type::<ProjectNotFoundError>(),
    )?;
    m.add("IndexNotReadyError", py.get_type::<IndexNotReadyError>())?;
    m.add_class::<Symbol>()?;
    m.add_class::<SearchResult>()?;
    m.add_class::<IndexReport>()?;
    m.add_class::<IndexStatus>()?;
    m.add_function(wrap_pyfunction!(init, m)?)?;
    m.add_function(wrap_pyfunction!(index, m)?)?;
    m.add_function(wrap_pyfunction!(search, m)?)?;
    m.add_function(wrap_pyfunction!(symbols, m)?)?;
    m.add_function(wrap_pyfunction!(status, m)?)?;
    m.add_function(wrap_pyfunction!(supported_languages, m)?)?;
    Ok(())
}
