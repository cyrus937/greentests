//! # GreenTests Engine
//!
//! Project-level operations built on the indexer and the search engine.
//!
//! The CLI and the Python bindings both go through [`Project`], so that they
//! index, filter and rank in exactly the same way.

use std::fs::File;
use std::path::{Path, PathBuf};

use greentests_core::config::CONFIG_DIR;
use greentests_core::models::{
    IndexStatus, Language, MatchSource, SearchResult, Symbol, SymbolKind,
};
use greentests_core::{Config, GreenTestsError, Result};
use greentests_indexer::{IndexReport, Indexer};
use greentests_search::{ranking, SearchEngine, SearchQuery};

/// Candidates fetched when filters are set. Filters run after ranking, so
/// fetching only `limit` candidates would miss matches ranked lower.
const FILTERED_CANDIDATES: usize = 1000;

/// Maximum results from a single file, to keep results diverse.
const MAX_RESULTS_PER_FILE: usize = 5;

/// A project initialized with `greentests init`.
#[derive(Debug, Clone)]
pub struct Project {
    config: Config,
    root: PathBuf,
}

/// Result of [`Project::index`].
#[derive(Debug)]
pub struct IndexOutcome {
    /// What the indexer did, file by file.
    pub report: IndexReport,
    /// Size of the search index, or `None` when it was already up to date.
    pub search_index: Option<SearchIndexSize>,
}

/// Number of entries in the search index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchIndexSize {
    pub documents: usize,
    pub vectors: usize,
}

/// Filters for [`Project::symbols`]. An empty filter matches everything.
#[derive(Debug, Clone, Default)]
pub struct SymbolFilter {
    pub language: Option<Language>,
    pub kind: Option<SymbolKind>,
    /// Prefix of the path relative to the project root.
    pub path_prefix: Option<String>,
}

impl Project {
    /// Create `.greentests/` in `root`, which must exist.
    ///
    /// An existing configuration is kept; only `languages` is updated when
    /// given. Returns the path of the configuration file.
    pub fn init(root: &Path, name: Option<&str>, languages: Option<&[String]>) -> Result<PathBuf> {
        let languages = languages
            .map(|names| {
                names
                    .iter()
                    .map(|name| Ok(parse_language(name)?.to_string()))
                    .collect::<Result<Vec<_>>>()
            })
            .transpose()?;

        let root = dunce::canonicalize(root)?;
        let config_path = Config::init(&root, name)?;

        if let Some(languages) = languages {
            let mut config = Config::load(&config_path)?;
            config.project.languages = languages;
            config.save(&config_path)?;
        }
        Ok(config_path)
    }

    /// Open the project that contains `path`, looking in parent directories.
    pub fn discover(path: &Path) -> Result<Self> {
        let (config, root) = Config::discover(path)?;
        Ok(Self { config, root })
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Index the project: parse changed files, then update the search index.
    ///
    /// With `clean`, every file is parsed again. Searches can run meanwhile and
    /// use the old index; another `index` waits for this one to finish.
    pub fn index(&self, clean: bool) -> Result<IndexOutcome> {
        let _lock = self.lock_for_indexing()?;
        let mut indexer = self.indexer()?;
        let report = if clean {
            indexer.reindex_full()?
        } else {
            indexer.index_full()?
        };

        let mut engine = SearchEngine::open(&self.search_dir(), &self.config)?;
        if clean {
            engine.clear_vectors()?;
        }

        // The search index is out of date when files changed in this run, but
        // also when an earlier run stopped before updating it.
        let generation = indexer.generation()?.unwrap_or_default();
        let search_index = if engine.text_generation()?.as_deref() == Some(&*generation) {
            None
        } else {
            // Symbols get new identifiers when their file is parsed again, so
            // adding them would leave the old versions searchable.
            engine.rebuild_text(&indexer.all_symbols()?, &generation)?;
            Some(SearchIndexSize {
                documents: engine.text_doc_count()?,
                vectors: engine.vector_count(),
            })
        };

        Ok(IndexOutcome {
            report,
            search_index,
        })
    }

    /// Search the index and rank the results, best first.
    ///
    /// Falls back to a substring search when the full-text index finds nothing.
    pub fn search(&self, query: &SearchQuery) -> Result<Vec<SearchResult>> {
        if query.query.trim().is_empty() {
            return Err(GreenTestsError::EmptyQuery);
        }
        self.require_index()?;
        if query.limit == 0 {
            return Ok(Vec::new());
        }

        let mut results = if self.has_search_index() {
            let engine = SearchEngine::open(&self.search_dir(), &self.config)?;
            let mut candidates = query.clone();
            if query.language.is_some()
                || query.kind_filter.is_some()
                || query.path_prefix.is_some()
            {
                candidates.limit = query.limit.max(FILTERED_CANDIDATES);
            }
            // Queries are not embedded yet: full-text search only.
            let mut results = engine.search(&candidates, None)?;
            rank(&mut results, &query.query);
            ranking::deduplicate(&mut results);
            ranking::diversify(&mut results, MAX_RESULTS_PER_FILE);
            results
        } else {
            Vec::new()
        };

        if results.is_empty() {
            results = self.search_substring(query)?;
        }
        results.truncate(query.limit);
        Ok(results)
    }

    /// List indexed symbols, ordered by file and line.
    pub fn symbols(&self, filter: &SymbolFilter) -> Result<Vec<Symbol>> {
        self.require_index()?;
        let mut symbols = self.indexer()?.all_symbols()?;
        symbols.retain(|symbol| {
            filter.language.map_or(true, |l| l == symbol.language)
                && filter.kind.map_or(true, |k| k == symbol.kind)
                && has_prefix(symbol, filter.path_prefix.as_deref())
        });
        Ok(symbols)
    }

    /// State of the index. All counters are zero when it was never built.
    pub fn status(&self) -> Result<IndexStatus> {
        if !self.has_index() {
            return Ok(IndexStatus {
                file_count: 0,
                symbol_count: 0,
                embedding_count: 0,
                languages: Vec::new(),
                last_indexed: None,
                watcher_active: false,
            });
        }
        self.indexer()?.status()
    }

    fn search_substring(&self, query: &SearchQuery) -> Result<Vec<SearchResult>> {
        let needle = query.query.to_lowercase();
        let contains = |text: &str| text.to_lowercase().contains(&needle);

        let mut results: Vec<_> = self
            .indexer()?
            .all_symbols()?
            .into_iter()
            .filter(|s| {
                contains(&s.name)
                    || contains(&s.qualified_name)
                    || s.docstring.as_deref().is_some_and(contains)
                    || contains(&s.source)
            })
            .filter(|s| {
                query.language.map_or(true, |l| l == s.language)
                    && query
                        .kind_filter
                        .as_ref()
                        .map_or(true, |k| *k == s.kind.to_string())
                    && has_prefix(s, query.path_prefix.as_deref())
            })
            .map(|symbol| SearchResult {
                symbol,
                score: 0.5,
                match_source: MatchSource::FullText,
            })
            .collect();
        rank(&mut results, &query.query);
        Ok(results)
    }

    /// Wait until no other thread or process indexes this project. The lock is
    /// released when the returned file is closed, even if the process dies.
    fn lock_for_indexing(&self) -> Result<File> {
        let path = self.root.join(CONFIG_DIR).join("index").join("index.lock");
        std::fs::create_dir_all(path.parent().expect("path has a parent"))?;
        let file = File::create(path)?;
        fs4::FileExt::lock_exclusive(&file)?;
        Ok(file)
    }

    fn indexer(&self) -> Result<Indexer> {
        Indexer::new(self.config.clone(), &self.root)
    }

    fn search_dir(&self) -> PathBuf {
        self.root.join(CONFIG_DIR).join("search")
    }

    fn has_search_index(&self) -> bool {
        self.search_dir().join("tantivy").join("meta.json").exists()
    }

    fn has_index(&self) -> bool {
        Indexer::db_path(&self.root).exists()
    }

    fn require_index(&self) -> Result<()> {
        if self.has_index() {
            Ok(())
        } else {
            Err(GreenTestsError::IndexNotReady)
        }
    }
}

/// Parse a language name or file extension, e.g. `"python"` or `"py"`.
pub fn parse_language(name: &str) -> Result<Language> {
    Language::from_name(name).ok_or_else(|| GreenTestsError::UnsupportedLanguage {
        language: name.to_string(),
    })
}

fn has_prefix(symbol: &Symbol, prefix: Option<&str>) -> bool {
    prefix.map_or(true, |p| symbol.file_path.to_string_lossy().starts_with(p))
}

/// Apply the ranking boosts, then sort by score, best first.
fn rank(results: &mut [SearchResult], query: &str) {
    ranking::rerank(results);
    boost_name_matches(results, query);
    results.sort_by(|a, b| b.score.total_cmp(&a.score));
}

/// Favour symbols whose name matches the query.
fn boost_name_matches(results: &mut [SearchResult], query: &str) {
    let query = query.to_lowercase();
    for result in results {
        let name = result.symbol.name.to_lowercase();
        let qualified = result.symbol.qualified_name.to_lowercase();

        result.score *= if name == query || qualified == query {
            3.0
        } else if qualified.ends_with(&format!(".{query}")) {
            2.5
        } else if name.starts_with(&query) {
            1.8
        } else if name.contains(&query) || qualified.contains(&query) {
            1.2
        } else {
            1.0
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const AUTH: &str = "class AuthService:\n    def login(self, user):\n        return user\n\ndef logout():\n    pass\n";

    fn project(files: &[(&str, &str)]) -> (TempDir, Project) {
        let dir = TempDir::new().unwrap();
        for (path, source) in files {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, source).unwrap();
        }
        Project::init(dir.path(), None, None).unwrap();
        let project = Project::discover(dir.path()).unwrap();
        (dir, project)
    }

    fn names(results: &[SearchResult]) -> Vec<&str> {
        results.iter().map(|r| r.symbol.name.as_str()).collect()
    }

    #[test]
    fn index_then_search_finds_the_symbol_first() {
        let (_dir, project) = project(&[("src/auth.py", AUTH)]);
        let outcome = project.index(false).unwrap();
        assert_eq!(outcome.report.symbols_extracted, 3);
        assert_eq!(outcome.search_index.unwrap().documents, 3);

        let results = project.search(&SearchQuery::new("login")).unwrap();
        assert_eq!(names(&results)[0], "login");
    }

    #[test]
    fn reindexing_does_not_leave_old_versions_searchable() {
        let (dir, project) = project(&[("auth.py", AUTH)]);
        project.index(false).unwrap();

        std::fs::write(dir.path().join("auth.py"), "def renamed():\n    pass\n").unwrap();
        let outcome = project.index(false).unwrap();
        assert_eq!(outcome.search_index.unwrap().documents, 1);
        assert!(project
            .search(&SearchQuery::new("logout"))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn unchanged_project_keeps_its_search_index() {
        let (_dir, project) = project(&[("auth.py", AUTH)]);
        project.index(false).unwrap();
        assert!(project.index(false).unwrap().search_index.is_none());
        assert!(project.index(true).unwrap().search_index.is_some());
    }

    #[test]
    fn search_index_catches_up_when_only_the_database_changed() {
        let (dir, project) = project(&[("a.py", "def alpha():\n    pass\n")]);
        project.index(false).unwrap();

        // Same number of symbols, and the search index is not updated.
        std::fs::write(dir.path().join("a.py"), "def beta():\n    pass\n").unwrap();
        project.indexer().unwrap().index_full().unwrap();

        assert!(project.index(false).unwrap().search_index.is_some());
        assert!(project
            .search(&SearchQuery::new("alpha"))
            .unwrap()
            .is_empty());
        assert_eq!(
            names(&project.search(&SearchQuery::new("beta")).unwrap()),
            ["beta"]
        );
        assert!(project.index(false).unwrap().search_index.is_none());
    }

    #[test]
    fn simultaneous_index_runs_wait_for_each_other() {
        let files: Vec<_> = (0..30)
            .map(|i| (format!("m{i}.py"), format!("def f{i}():\n    pass\n")))
            .collect();
        let files: Vec<_> = files
            .iter()
            .map(|(p, s)| (p.as_str(), s.as_str()))
            .collect();
        let (_dir, project) = project(&files);
        std::thread::scope(|scope| {
            let runs: Vec<_> = (0..4)
                .map(|i| {
                    scope.spawn({
                        let project = &project;
                        move || project.index(i % 2 == 0)
                    })
                })
                .collect();
            for run in runs {
                assert_eq!(run.join().unwrap().unwrap().report.files_failed, 0);
            }
        });
        assert_eq!(project.status().unwrap().symbol_count, 30);
        assert_eq!(project.symbols(&SymbolFilter::default()).unwrap().len(), 30);
    }

    #[test]
    fn old_index_stays_readable_during_a_clean_run() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let (_dir, project) = project(&[("auth.py", AUTH), ("b.py", "def other():\n    pass\n")]);
        project.index(false).unwrap();
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let reader = scope.spawn(|| {
                let mut incomplete = 0;
                while !done.load(Ordering::Relaxed) {
                    let count = project.symbols(&SymbolFilter::default()).unwrap().len();
                    let engine = SearchEngine::open(&project.search_dir(), &project.config);
                    if count != 4 || engine.unwrap().text_doc_count().unwrap() != 4 {
                        incomplete += 1;
                    }
                }
                incomplete
            });
            let runs: Vec<_> = (0..20).map(|_| project.index(true)).collect();
            done.store(true, Ordering::Relaxed);
            assert!(runs.iter().all(|run| run.is_ok()));
            assert_eq!(reader.join().unwrap(), 0);
        });
    }

    #[test]
    fn filters_look_beyond_the_first_results() {
        // Many better-ranked functions must not hide the only class.
        let mut source = String::new();
        for i in 0..60 {
            source.push_str(&format!("def report_{i}():\n    \"report report\"\n\n"));
        }
        source.push_str("class Sheet:\n    \"\"\"Holds one report among other things.\"\"\"\n");
        let (_dir, project) = project(&[("a.py", &source)]);
        project.index(false).unwrap();

        let query = SearchQuery::new("report").with_limit(5).with_kind("class");
        assert_eq!(names(&project.search(&query).unwrap()), ["Sheet"]);
    }

    #[test]
    fn searches_can_run_at_the_same_time() {
        let (_dir, project) = project(&[("auth.py", AUTH)]);
        project.index(false).unwrap();
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| project.search(&SearchQuery::new("login")).map(|r| r.len()))
                })
                .collect();
            for handle in handles {
                assert!(handle.join().unwrap().unwrap() > 0);
            }
        });
    }

    #[test]
    fn symbols_can_be_filtered() {
        let (_dir, project) = project(&[("src/auth.py", AUTH), ("web/a.ts", "function go() {}\n")]);
        project.index(false).unwrap();
        let count = |filter: SymbolFilter| project.symbols(&filter).unwrap().len();

        assert_eq!(count(SymbolFilter::default()), 4);
        assert_eq!(
            count(SymbolFilter {
                language: Some(Language::TypeScript),
                ..Default::default()
            }),
            1
        );
        assert_eq!(
            count(SymbolFilter {
                kind: Some(SymbolKind::Method),
                ..Default::default()
            }),
            1
        );
        assert_eq!(
            count(SymbolFilter {
                path_prefix: Some("src/".into()),
                ..Default::default()
            }),
            3
        );
    }

    #[test]
    fn missing_index_is_reported_without_creating_it() {
        let (_dir, project) = project(&[]);
        assert_eq!(project.status().unwrap().file_count, 0);
        let error = project.search(&SearchQuery::new("x")).unwrap_err();
        assert!(matches!(error, GreenTestsError::IndexNotReady));
        let error = project.symbols(&SymbolFilter::default()).unwrap_err();
        assert!(matches!(error, GreenTestsError::IndexNotReady));
    }

    #[test]
    fn init_rejects_unknown_languages_before_writing() {
        let dir = TempDir::new().unwrap();
        assert!(Project::init(dir.path(), None, Some(&["cobol".into()])).is_err());
        assert!(!dir.path().join(CONFIG_DIR).exists());
    }
}
