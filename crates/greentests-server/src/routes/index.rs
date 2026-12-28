//! Indexing endpoint — triggers full or incremental re-indexing.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};

use super::health::ErrorResponse;
use crate::state::{AppState, JobProgress};

#[derive(Deserialize)]
pub struct IndexRequest {
    #[serde(default = "default_path")]
    pub path: String,
    #[serde(default)]
    pub clean: bool,
}

fn default_path() -> String {
    ".".into()
}

#[derive(Serialize)]
pub struct IndexJobResponse {
    pub job_id: String,
    pub status: String,
    pub progress_ws: String,
}

/// `POST /api/index` — trigger indexing (async).
pub async fn trigger_index(
    State(state): State<Arc<AppState>>,
    Json(req): Json<IndexRequest>,
) -> Result<(StatusCode, Json<IndexJobResponse>), (StatusCode, Json<ErrorResponse>)> {
    let (job_id, tx) = state.create_job("idx").await;
    let ws_url = format!(
        "ws://{}:{}/ws/progress/{}",
        state.config.server.host, state.config.server.port, job_id
    );

    // Spawn async indexing task
    let state_clone = state.clone();
    let job_id_clone = job_id.clone();
    let clean = req.clean;

    tokio::spawn(async move {
        // Notify start
        let _ = tx.send(JobProgress::Progress {
            message: "Starting indexing...".into(),
            percent: Some(0.0),
            current_item: None,
        });

        let _ = tx.send(run_index(state_clone.clone(), clean).await);

        // Cleanup
        state_clone.remove_job(&job_id_clone).await;
    });

    Ok((
        StatusCode::ACCEPTED,
        Json(IndexJobResponse {
            job_id,
            status: "running".into(),
            progress_ws: ws_url,
        }),
    ))
}

/// Index the project and return the final message of the job.
///
/// Waits for its turn if the project is already being indexed, by this server
/// or by the command line.
async fn run_index(state: Arc<AppState>, clean: bool) -> JobProgress {
    let result = tokio::task::spawn_blocking(move || state.project.index(clean)).await;
    match result {
        Ok(Ok(outcome)) => JobProgress::Complete {
            message: "Indexing complete".into(),
            result: serde_json::json!({
                "files_indexed": outcome.report.files_indexed,
                "symbols_extracted": outcome.report.symbols_extracted,
                "files_skipped": outcome.report.files_skipped,
                "files_failed": outcome.report.files_failed,
            }),
        },
        Ok(Err(error)) => JobProgress::Error {
            message: error.to_string(),
        },
        Err(error) => JobProgress::Error {
            message: format!("Indexing stopped unexpectedly: {error}"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greentests_core::Config;
    use greentests_engine::Project;

    fn state(dir: &std::path::Path) -> Arc<AppState> {
        std::fs::write(dir.join("a.py"), "def alpha():\n    pass\n").unwrap();
        Project::init(dir, None, None).unwrap();
        Arc::new(AppState::new(Config::default(), dir).unwrap())
    }

    #[tokio::test]
    async fn command_line_can_index_while_the_server_runs() {
        let dir = tempfile::TempDir::new().unwrap();
        let state = state(dir.path());
        let done = run_index(state.clone(), false).await;
        assert!(matches!(done, JobProgress::Complete { .. }), "{done:?}");

        std::fs::write(dir.path().join("a.py"), "def beta():\n    pass\n").unwrap();
        let project = Project::discover(dir.path()).unwrap();
        project.index(false).unwrap();
        assert_eq!(state.all_symbols().unwrap()[0].name, "beta");

        let other = tokio::task::spawn_blocking(move || project.index(true));
        let done = run_index(state.clone(), true).await;
        assert!(matches!(done, JobProgress::Complete { .. }), "{done:?}");
        other.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn failed_job_is_reported() {
        let dir = tempfile::TempDir::new().unwrap();
        let state = state(dir.path());
        let text_index = dir.path().join(".greentests/search/tantivy");
        std::fs::create_dir_all(&text_index).unwrap();
        std::fs::write(text_index.join("meta.json"), "x").unwrap();
        let done = run_index(state, false).await;
        assert!(matches!(done, JobProgress::Error { .. }), "{done:?}");
    }
}
