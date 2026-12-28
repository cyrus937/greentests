//! # GreenTests Core
//!
//! Foundational types, configuration management, and error handling
//! shared across all GreenTests crates.
//!
//! This crate provides:
//! - [`config::Config`] — Project configuration (parsed from `.greentests/config.toml`)
//! - [`models`] — Domain types: symbols, search results, code chunks
//! - [`error::GreenTestsError`] — Unified error type for the entire project

pub mod config;
pub mod error;
pub mod models;
pub mod paths;
pub mod python_env;
pub mod retry;

pub use config::Config;
pub use error::{GreenTestsError, Result};
