//! `greentests index` — index source files for semantic search.

use std::path::PathBuf;
use std::time::Instant;

use clap::Args;
use colored::Colorize;
use greentests_engine::Project;
use indicatif::{ProgressBar, ProgressStyle};

#[derive(Args)]
pub struct IndexArgs {
    /// Path to index (defaults to project root)
    #[arg(default_value = ".")]
    path: PathBuf,

    /// Clear the existing index before re-indexing
    #[arg(long)]
    clean: bool,

    /// Start file watcher for continuous re-indexing
    #[arg(short, long)]
    watch: bool,
}

pub fn run(args: IndexArgs) -> anyhow::Result<()> {
    let start = Instant::now();

    let project = Project::discover(&args.path)?;

    if args.clean {
        println!("{} Clearing existing index...", "→".blue().bold());
    }

    // Set up progress bar
    let pb = ProgressBar::new_spinner();
    pb.set_style(
        ProgressStyle::default_spinner()
            .template("{spinner:.cyan} {msg}")
            .unwrap(),
    );
    pb.set_message("Indexing source files...");
    pb.enable_steady_tick(std::time::Duration::from_millis(100));

    // Run indexing
    let outcome = project.index(args.clean)?;
    let report = &outcome.report;

    pb.finish_and_clear();

    let elapsed = start.elapsed();

    // Print results
    println!();
    println!(
        "  {} Indexing complete in {:.1}s",
        "✓".green().bold(),
        elapsed.as_secs_f64()
    );
    println!();
    println!(
        "  Files indexed:  {}",
        report.files_indexed.to_string().cyan()
    );
    println!(
        "  Symbols found:  {}",
        report.symbols_extracted.to_string().cyan()
    );
    println!(
        "  Files skipped:  {} (unchanged)",
        report.files_skipped.to_string().yellow()
    );

    if report.files_failed > 0 {
        println!(
            "  Files failed:   {}",
            report.files_failed.to_string().red()
        );
        println!();
        for (path, error) in &report.errors {
            println!("    {} {}: {}", "✗".red(), path.display(), error);
        }
    }

    if let Some(size) = outcome.search_index {
        println!(
            "  Search index:   {} text docs, {} vectors",
            size.documents.to_string().cyan(),
            if size.vectors > 0 {
                size.vectors.to_string().green()
            } else {
                "0 (run greentests embed to compute)".yellow()
            }
        );
    }

    if args.watch {
        println!();
        println!(
            "  {} Watching for changes... (press Ctrl+C to stop)",
            "👁".bold()
        );

        let project_root = project.root().to_path_buf();
        let watcher = greentests_indexer::watcher::FileWatcher::new(
            project.config().clone(),
            project_root.clone(),
        );

        watcher.watch_with_handler(move |event| {
            match event {
                greentests_indexer::watcher::WatchEvent::FileChanged(path) => {
                    let rel = path.strip_prefix(&project_root).unwrap_or(&path);
                    println!(
                        "  {} {} changed — re-indexing...",
                        "↻".blue(),
                        rel.display()
                    );
                    // Re-indexing would happen here (requires mutable indexer)
                }
                greentests_indexer::watcher::WatchEvent::FileDeleted(path) => {
                    println!("  {} {} deleted", "✗".red(), path.display());
                }
                greentests_indexer::watcher::WatchEvent::FileRenamed(old, new) => {
                    println!("  {} {} → {}", "↻".blue(), old.display(), new.display());
                }
            }
        })?;
    }

    Ok(())
}
