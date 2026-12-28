//! Configuration management for GreenTests.
//!
//! Configuration is read from `.greentests/config.toml` at the project root.
//! Every field has a sensible default so a minimal config file works out of the box.
//!
//! # Example
//!
//! ```toml
//! [project]
//! name = "my-app"
//! languages = ["python", "typescript"]
//!
//! [llm]
//! provider = "claude"
//! ```

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{GreenTestsError, Result};

/// Root configuration structure, mapping 1:1 to `.greentests/config.toml`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub project: ProjectConfig,
    pub indexer: IndexerConfig,
    pub embeddings: EmbeddingsConfig,
    pub llm: LlmConfig,
    pub generation: GenerationConfig,
    pub server: ServerConfig,

    /// Notes about old defaults upgraded by [`Config::load`] (not saved).
    ///
    /// They only matter for test generation, so commands that call the LLM
    /// show them (see [`Config::generation_warnings`]); other commands stay quiet.
    #[serde(skip)]
    pub upgrade_notes: Vec<String>,
}

/// Project-level metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectConfig {
    /// Human-readable project name (defaults to directory name).
    pub name: String,

    /// Languages to index. Empty means auto-detect.
    pub languages: Vec<String>,

    /// Glob patterns to exclude from indexing.
    pub exclude: Vec<String>,
}

/// Indexer tuning knobs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct IndexerConfig {
    /// Maximum file size to index (in KB). Files above this are skipped.
    pub max_file_size_kb: u64,

    /// Whether to start the file watcher for incremental re-indexing.
    pub watch: bool,

    /// Number of parallel parsing threads (0 = auto-detect).
    pub parallelism: usize,
}

/// Embedding model configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EmbeddingsConfig {
    /// Provider: `"local"` (sentence-transformers) or `"openai"`.
    pub provider: String,

    /// Model name or path.
    pub model: String,

    /// Batch size for embedding generation.
    pub batch_size: usize,

    /// Optional API key (only for remote providers).
    pub api_key_env: Option<String>,
}

/// LLM provider configuration (for test generation).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LlmConfig {
    /// Provider: `"claude"`, `"openai"`, or `"local"`.
    pub provider: String,

    /// Model identifier.
    pub model: String,

    /// Environment variable holding the API key.
    pub api_key_env: Option<String>,

    /// Maximum output tokens per generation request (thinking included).
    pub max_tokens: usize,

    /// Reasoning effort: `"low"`, `"medium"`, `"high"`, `"xhigh"` or `"max"`.
    ///
    /// Current Claude models no longer accept a sampling `temperature`;
    /// effort is the knob that trades thoroughness against token spend.
    /// An old `temperature` key in `config.toml` is ignored.
    pub effort: String,
}

/// Accepted values for [`LlmConfig::effort`].
///
/// Keep in sync with `VALID_EFFORTS` in
/// `python/greentests/generator/providers/claude.py` (a Python test checks it).
pub const VALID_EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// Default LLM model.
pub const DEFAULT_LLM_MODEL: &str = "claude-opus-5-5";

/// Default output budget (thinking included).
pub const DEFAULT_LLM_MAX_TOKENS: usize = 16000;

/// Model written by `greentests init` up to v0.1.0. It does not accept
/// adaptive thinking or `effort`, so it is replaced when a config is loaded.
pub const LEGACY_DEFAULT_LLM_MODEL: &str = "claude-sonnet-4-20250514";

/// `max_tokens` written by `greentests init` up to v0.1.0.
pub const LEGACY_DEFAULT_LLM_MAX_TOKENS: usize = 4096;

/// Below this budget, adaptive thinking often leaves no room for the answer.
pub const MIN_RECOMMENDED_LLM_MAX_TOKENS: usize = 8192;

/// Test generation preferences.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GenerationConfig {
    /// Target test framework (e.g., `"pytest"`, `"jest"`, `"cargo-test"`).
    pub test_framework: String,

    /// Whether to generate edge-case tests.
    pub include_edge_cases: bool,

    /// Whether to generate mock/stub setups.
    pub include_mocks: bool,

    /// Automatically run generated tests after creation.
    pub auto_run: bool,

    /// Output directory for generated test files.
    pub output_dir: String,
}

/// Built-in API server settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    /// Enable CORS (useful for VS Code extension).
    pub cors: bool,
}

// ── Defaults ─────────────────────────────────────────────────────────

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            name: String::from("greentests-project"),
            languages: Vec::new(),
            exclude: vec![
                "node_modules".into(),
                ".venv".into(),
                "__pycache__".into(),
                "target".into(),
                "dist".into(),
                ".git".into(),
                "*.min.js".into(),
                "*.lock".into(),
            ],
        }
    }
}

impl Default for IndexerConfig {
    fn default() -> Self {
        Self {
            max_file_size_kb: 500,
            watch: false,
            parallelism: 0,
        }
    }
}

impl Default for EmbeddingsConfig {
    fn default() -> Self {
        Self {
            provider: "local".into(),
            model: "all-MiniLM-L6-v2".into(),
            batch_size: 64,
            api_key_env: None,
        }
    }
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            provider: "claude".into(),
            model: DEFAULT_LLM_MODEL.into(),
            api_key_env: Some("ANTHROPIC_API_KEY".into()),
            max_tokens: DEFAULT_LLM_MAX_TOKENS,
            effort: "high".into(),
        }
    }
}

impl Default for GenerationConfig {
    fn default() -> Self {
        Self {
            test_framework: "pytest".into(),
            include_edge_cases: true,
            include_mocks: true,
            auto_run: false,
            output_dir: "tests/generated".into(),
        }
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 7654,
            cors: true,
        }
    }
}

/// Warning for an output budget that leaves little room once adaptive
/// thinking is counted, or `None` when the budget is comfortable.
pub fn small_budget_warning(max_tokens: usize) -> Option<String> {
    (max_tokens < MIN_RECOMMENDED_LLM_MAX_TOKENS).then(|| {
        format!(
            "max_tokens {max_tokens} leaves little room once thinking is counted; \
             generated tests may be truncated (recommended: {DEFAULT_LLM_MAX_TOKENS})"
        )
    })
}

// ── Loading & Saving ─────────────────────────────────────────────────

/// Name of the hidden config directory.
pub const CONFIG_DIR: &str = ".greentests";

/// Name of the config file inside the config directory.
pub const CONFIG_FILE: &str = "config.toml";

impl Config {
    /// Discover and load config by walking up from `start` until we find `.greentests/`.
    ///
    /// Returns the parsed config and the absolute path to the project root.
    pub fn discover(start: &Path) -> Result<(Self, PathBuf)> {
        let root = Self::find_project_root(start)?;
        let config_path = root.join(CONFIG_DIR).join(CONFIG_FILE);
        let config = Self::load(&config_path)?;
        Ok((config, root))
    }

    /// Load configuration from a specific TOML file.
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Err(GreenTestsError::ConfigNotFound {
                path: path.to_path_buf(),
            });
        }

        let content = std::fs::read_to_string(path)?;
        let mut config: Config = toml::from_str(&content)?;
        config.validate()?;
        config.upgrade_notes = config.upgrade_legacy_defaults();
        for note in &config.upgrade_notes {
            tracing::debug!("{} ({})", note, path.display());
        }
        Ok(config)
    }

    /// Warnings to show before generating tests with `max_tokens` as the
    /// output budget: upgraded old defaults, and a budget too small once
    /// thinking is counted.
    pub fn generation_warnings(&self, max_tokens: usize) -> Vec<String> {
        let mut warnings = self.upgrade_notes.clone();
        warnings.extend(small_budget_warning(max_tokens));
        warnings
    }

    /// Replace defaults written by older versions of `greentests init`.
    ///
    /// `init` saves every default value, so configs created up to v0.1.0
    /// still name a model that rejects adaptive thinking and `effort`, with
    /// a `max_tokens` too small for thinking. Those untouched defaults are
    /// upgraded in memory (the file is not rewritten). A small `max_tokens`
    /// set on purpose with a current model is kept (see
    /// [`small_budget_warning`]).
    ///
    /// Returns one human-readable note per change.
    pub fn upgrade_legacy_defaults(&mut self) -> Vec<String> {
        let mut notes = Vec::new();

        if self.llm.model == LEGACY_DEFAULT_LLM_MODEL {
            notes.push(format!(
                "llm.model '{LEGACY_DEFAULT_LLM_MODEL}' is an old default that no longer works \
                 with test generation; using '{DEFAULT_LLM_MODEL}'. Update config.toml to silence this"
            ));
            self.llm.model = DEFAULT_LLM_MODEL.into();

            if self.llm.max_tokens == LEGACY_DEFAULT_LLM_MAX_TOKENS {
                notes.push(format!(
                    "llm.max_tokens {LEGACY_DEFAULT_LLM_MAX_TOKENS} is an old default too small \
                     for adaptive thinking; using {DEFAULT_LLM_MAX_TOKENS}"
                ));
                self.llm.max_tokens = DEFAULT_LLM_MAX_TOKENS;
            }
        }

        notes
    }

    /// Write the configuration to a TOML file.
    pub fn save(&self, path: &Path) -> Result<()> {
        let content = toml::to_string_pretty(self)
            .map_err(|e| GreenTestsError::internal(format!("Failed to serialize config: {e}")))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, content)?;
        Ok(())
    }

    /// Initialize a new `.greentests/` directory at the given project root.
    ///
    /// Creates the config directory and writes a default `config.toml`.
    /// Returns the path to the created config file.
    pub fn init(project_root: &Path, project_name: Option<&str>) -> Result<PathBuf> {
        let config_dir = project_root.join(CONFIG_DIR);
        std::fs::create_dir_all(&config_dir)?;

        let config_path = config_dir.join(CONFIG_FILE);
        if config_path.exists() {
            tracing::warn!("Configuration already exists at {}", config_path.display());
            return Ok(config_path);
        }

        let mut config = Config::default();
        if let Some(name) = project_name {
            config.project.name = name.to_string();
        } else {
            // Use directory name as project name
            if let Some(dir_name) = project_root.file_name().and_then(|n| n.to_str()) {
                config.project.name = dir_name.to_string();
            }
        }

        config.save(&config_path)?;

        // Create data subdirectories
        std::fs::create_dir_all(config_dir.join("index"))?;
        std::fs::create_dir_all(config_dir.join("cache"))?;

        tracing::info!("Initialized GreenTests at {}", config_path.display());
        Ok(config_path)
    }

    /// Walk up from `start` looking for a `.greentests/` directory.
    fn find_project_root(start: &Path) -> Result<PathBuf> {
        // A path that does not exist must not select the project of a parent
        // directory: `index typo --clean` would erase its index.
        let start = dunce::canonicalize(start).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => GreenTestsError::FileNotFound {
                path: start.to_path_buf(),
            },
            _ => e.into(),
        })?;
        let mut current = start.as_path();

        loop {
            if current.join(CONFIG_DIR).is_dir() {
                return Ok(current.to_path_buf());
            }
            match current.parent() {
                Some(parent) => current = parent,
                None => {
                    return Err(GreenTestsError::ConfigNotFound {
                        path: start.join(CONFIG_DIR).join(CONFIG_FILE),
                    });
                }
            }
        }
    }

    /// Validate configuration invariants.
    fn validate(&self) -> Result<()> {
        if self.indexer.max_file_size_kb == 0 {
            return Err(GreenTestsError::ConfigInvalid {
                message: "indexer.max_file_size_kb must be > 0".into(),
            });
        }
        if self.server.port == 0 {
            return Err(GreenTestsError::ConfigInvalid {
                message: "server.port must be > 0".into(),
            });
        }

        let valid_llm_providers = ["claude", "openai", "local"];
        if !valid_llm_providers.contains(&self.llm.provider.as_str()) {
            return Err(GreenTestsError::ConfigInvalid {
                message: format!(
                    "Unknown LLM provider '{}'. Valid: {}",
                    self.llm.provider,
                    valid_llm_providers.join(", ")
                ),
            });
        }

        if !VALID_EFFORTS.contains(&self.llm.effort.as_str()) {
            return Err(GreenTestsError::ConfigInvalid {
                message: format!(
                    "Unknown llm.effort '{}'. Valid: {}",
                    self.llm.effort,
                    VALID_EFFORTS.join(", ")
                ),
            });
        }

        if self.llm.max_tokens == 0 {
            return Err(GreenTestsError::ConfigInvalid {
                message: "llm.max_tokens must be > 0".into(),
            });
        }

        let valid_embed_providers = ["local", "openai"];
        if !valid_embed_providers.contains(&self.embeddings.provider.as_str()) {
            return Err(GreenTestsError::ConfigInvalid {
                message: format!(
                    "Unknown embeddings provider '{}'. Valid: {}",
                    self.embeddings.provider,
                    valid_embed_providers.join(", ")
                ),
            });
        }

        Ok(())
    }

    /// Resolve the effective number of indexing threads.
    pub fn effective_parallelism(&self) -> usize {
        if self.indexer.parallelism == 0 {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
        } else {
            self.indexer.parallelism
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn default_config_is_valid() {
        let config = Config::default();
        assert!(config.validate().is_ok());
    }

    #[test]
    fn init_creates_config_directory() {
        let dir = TempDir::new().unwrap();
        let result = Config::init(dir.path(), Some("test-project"));
        assert!(result.is_ok());

        let config_path = result.unwrap();
        assert!(config_path.exists());
        assert!(dir.path().join(CONFIG_DIR).join("index").exists());
        assert!(dir.path().join(CONFIG_DIR).join("cache").exists());
    }

    #[test]
    fn roundtrip_save_load() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("config.toml");

        let original = Config::default();
        original.save(&path).unwrap();

        let loaded = Config::load(&path).unwrap();
        assert_eq!(original.project.name, loaded.project.name);
        assert_eq!(original.server.port, loaded.server.port);
    }

    #[test]
    fn discover_walks_up_directories() {
        let dir = TempDir::new().unwrap();
        Config::init(dir.path(), Some("root-project")).unwrap();

        let nested = dir.path().join("src").join("deep").join("module");
        std::fs::create_dir_all(&nested).unwrap();

        let (config, root) = Config::discover(&nested).unwrap();
        assert_eq!(config.project.name, "root-project");
        assert_eq!(root, dunce::canonicalize(dir.path()).unwrap());
    }

    #[test]
    fn validation_rejects_zero_port() {
        let mut config = Config::default();
        config.server.port = 0;
        assert!(config.validate().is_err());
    }

    #[test]
    fn validation_rejects_unknown_effort() {
        let mut config = Config::default();
        config.llm.effort = "extreme".into();
        assert!(config.validate().is_err());
    }

    #[test]
    fn legacy_init_defaults_are_upgraded_on_load() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        // What `greentests init` wrote up to v0.1.0.
        std::fs::write(
            &path,
            "[llm]\nprovider = \"claude\"\nmodel = \"claude-sonnet-4-20250514\"\n\
             api_key_env = \"ANTHROPIC_API_KEY\"\nmax_tokens = 4096\ntemperature = 0.2\n",
        )
        .unwrap();

        let config = Config::load(&path).unwrap();
        assert_eq!(config.llm.model, DEFAULT_LLM_MODEL);
        assert_eq!(config.llm.max_tokens, DEFAULT_LLM_MAX_TOKENS);
        assert_eq!(config.llm.effort, "high");
        assert_eq!(config.upgrade_notes.len(), 2);
        assert_eq!(config.generation_warnings(config.llm.max_tokens).len(), 2);

        // The file itself is left untouched.
        let on_disk = std::fs::read_to_string(&path).unwrap();
        assert!(on_disk.contains(LEGACY_DEFAULT_LLM_MODEL));
    }

    #[test]
    fn legacy_model_with_custom_max_tokens_keeps_the_budget() {
        let mut config = Config::default();
        config.llm.model = LEGACY_DEFAULT_LLM_MODEL.into();
        config.llm.max_tokens = 32000;

        let notes = config.upgrade_legacy_defaults();
        assert_eq!(config.llm.model, DEFAULT_LLM_MODEL);
        assert_eq!(config.llm.max_tokens, 32000);
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn small_max_tokens_with_current_model_is_kept_and_quiet_on_load() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[llm]\nmodel = \"claude-opus-5-5\"\nmax_tokens = 4096\n",
        )
        .unwrap();

        let config = Config::load(&path).unwrap();
        assert_eq!(config.llm.max_tokens, 4096);
        // Nothing to report for commands that do not call the LLM...
        assert!(config.upgrade_notes.is_empty());
        // ...but generation warns about the small budget.
        let warnings = config.generation_warnings(config.llm.max_tokens);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("truncated"));
    }

    #[test]
    fn small_budget_warning_threshold() {
        assert!(small_budget_warning(4096).is_some());
        assert!(small_budget_warning(MIN_RECOMMENDED_LLM_MAX_TOKENS).is_none());
        assert!(small_budget_warning(DEFAULT_LLM_MAX_TOKENS).is_none());
    }

    #[test]
    fn invalid_config_fails_before_any_upgrade_note() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[llm]\nmodel = \"claude-sonnet-4-20250514\"\nmax_tokens = 0\n",
        )
        .unwrap();

        let err = Config::load(&path).unwrap_err();
        assert!(err.to_string().contains("max_tokens"));
    }

    #[test]
    fn current_defaults_need_no_upgrade() {
        let mut config = Config::default();
        assert!(config.upgrade_legacy_defaults().is_empty());
    }

    #[test]
    fn legacy_temperature_key_is_ignored() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[llm]\nprovider = \"claude\"\nmodel = \"claude-opus-5-5\"\ntemperature = 0.2\n",
        )
        .unwrap();

        let config = Config::load(&path).unwrap();
        assert_eq!(config.llm.effort, "high");
    }

    #[test]
    fn validation_rejects_unknown_provider() {
        let mut config = Config::default();
        config.llm.provider = "unknown".into();
        assert!(config.validate().is_err());
    }
}
