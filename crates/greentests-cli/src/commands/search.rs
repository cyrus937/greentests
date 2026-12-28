//! `greentests search` — search the codebase using natural language or keywords.
//!
//! Uses the hybrid search engine (tantivy full-text + vector cosine similarity)
//! when embeddings are available, gracefully falling back to full-text only.

use clap::Args;
use colored::Colorize;
use greentests_engine::{parse_language, Project};
use greentests_search::{ranking, SearchQuery};

#[derive(Args)]
pub struct SearchArgs {
    /// Search query (natural language or keywords)
    query: String,

    /// Maximum number of results
    #[arg(short, long, default_value = "10")]
    limit: usize,

    /// Filter by language (e.g., "python", "rust")
    #[arg(short = 'L', long)]
    language: Option<String>,

    /// Filter by symbol kind (function, class, method, struct, etc.)
    #[arg(short, long)]
    kind: Option<String>,

    /// Filter by file path prefix
    #[arg(short, long)]
    path: Option<String>,

    /// Semantic weight: 0.0 = text only, 1.0 = semantic only (default 0.6)
    #[arg(short, long, default_value = "0.6")]
    semantic_weight: f32,

    /// Output format: "pretty" (default) or "json"
    #[arg(short, long, default_value = "pretty")]
    format: String,

    /// Show ranking explanation for each result
    #[arg(long)]
    explain: bool,
}

pub fn run(args: SearchArgs) -> anyhow::Result<()> {
    let project = Project::discover(&std::env::current_dir()?)?;

    // Build search query
    let mut query = SearchQuery::new(&args.query)
        .with_limit(args.limit)
        .with_semantic_weight(args.semantic_weight);

    if let Some(ref lang) = args.language {
        query = query.with_language(parse_language(lang)?);
    }

    if let Some(ref kind) = args.kind {
        query = query.with_kind(kind.to_lowercase());
    }

    if let Some(ref path) = args.path {
        query = query.with_path_prefix(path.clone());
    }

    let results = project.search(&query)?;

    // Output
    if args.format == "json" {
        // For JSON output, serialize just the symbols (backward compatible)
        let symbols: Vec<_> = results.iter().map(|r| &r.symbol).collect();
        println!("{}", serde_json::to_string_pretty(&symbols)?);
        return Ok(());
    }

    if results.is_empty() {
        println!(
            "  {} No results for \"{}\"",
            "○".yellow(),
            args.query.bold()
        );
        println!(
            "  Try broader terms or run {} first.",
            "greentests index .".cyan()
        );
        return Ok(());
    }

    println!(
        "\n  Found {} results for \"{}\"\n",
        results.len().to_string().cyan(),
        args.query.bold()
    );

    for (i, result) in results.iter().enumerate() {
        let sym = &result.symbol;

        let source_badge = match result.match_source {
            greentests_core::models::MatchSource::Semantic => " semantic ".on_magenta().white(),
            greentests_core::models::MatchSource::FullText => " text ".on_blue().white(),
            greentests_core::models::MatchSource::Hybrid => " hybrid ".on_green().white(),
        };

        let kind_badge = format!(" {} ", sym.kind).on_bright_black().white().bold();
        let score_str = format!("{:.3}", result.score).dimmed();

        println!(
            "  {} {} {} {}  {}",
            format!("{:>2}.", i + 1).dimmed(),
            kind_badge,
            source_badge,
            sym.qualified_name.bold(),
            score_str,
        );

        println!(
            "     {} {}:{}–{}",
            "↳".dimmed(),
            sym.file_path.display().to_string().underline(),
            sym.start_line,
            sym.end_line
        );

        if let Some(ref sig) = sym.signature {
            let truncated = if sig.len() > 80 {
                format!("{}…", &sig[..77])
            } else {
                sig.clone()
            };
            println!("     {}", truncated.dimmed());
        }

        if let Some(ref doc) = sym.docstring {
            let truncated = if doc.len() > 80 {
                format!("{}…", &doc[..77])
            } else {
                doc.clone()
            };
            println!("     {}", truncated.italic().dimmed());
        }

        if args.explain {
            let explanation = ranking::explain_ranking(result, &args.query);
            println!("     {} {}", "?".yellow(), explanation.dimmed());
        }

        println!();
    }

    Ok(())
}
