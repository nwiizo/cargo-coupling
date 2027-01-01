//! HTTP access to design jobs. Analysis stays in the shared Rust pipeline.

use super::server::AppState;
use crate::design::{
    assessment::{AssessmentRequest, review},
    changes,
    model::{DesignAssessment, ReviewEvidence},
    references::{References, references},
    scope::{self, ScopeDiff},
    source::SourceInventory,
};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub(super) fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/design", get(get_design))
        .route("/api/impact", get(get_impact))
}

#[derive(Deserialize)]
struct DesignQuery {
    changed_since: Option<String>,
    depth: Option<usize>,
    focus: Option<String>,
}

#[derive(Serialize)]
struct DesignResponse<'a> {
    #[serde(flatten)]
    report: &'a DesignAssessment,
    #[serde(flatten)]
    evidence: &'a ReviewEvidence,
    origins: Vec<&'a String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    references: Option<References<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope_diff: Option<ScopeDiff>,
}

fn design_response(
    state: &AppState,
    report: &DesignAssessment,
    evidence: &ReviewEvidence,
    scope_diff: Option<ScopeDiff>,
) -> Response {
    let mut origins: Vec<_> = state.metrics.modules.keys().collect();
    origins.sort();
    let references = match report.impact.as_slice() {
        [impact] => Some(references(&report.edges, &impact.origin)),
        _ => None,
    };
    Json(DesignResponse {
        report,
        evidence,
        origins,
        references,
        scope_diff,
    })
    .into_response()
}

#[derive(Default)]
pub(super) struct ReviewOptions {
    pub evidence: ReviewEvidence,
    pub wider_path: Option<std::path::PathBuf>,
}

async fn get_design(
    options: Option<Extension<Arc<ReviewOptions>>>,
    State(state): State<Arc<AppState>>,
    Query(query): Query<DesignQuery>,
) -> Response {
    let options = options
        .map(|Extension(options)| options)
        .unwrap_or_default();
    if query.depth == Some(0) {
        return api_error(StatusCode::BAD_REQUEST, "Depth must be at least 1");
    }
    let reference = query.changed_since.filter(|s| !s.trim().is_empty());
    if reference.is_none() && query.focus.is_none() && query.depth.is_none() {
        return design_response(&state, &state.design, &options.evidence, None);
    }
    let Ok(permit) = state.design_slots.clone().try_acquire_owned() else {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Design analysis is already running. Retry after it finishes.",
        );
    };
    let result = tokio::task::spawn_blocking(move || {
        // A cancelled HTTP request must not release capacity while analysis continues.
        let _permit = permit;
        // Refuse to combine startup metrics with later source edits.
        let current = crate::analyzer::analyze_workspace_with_config(&state.analysis_path, &state.analysis_config)
            .map_err(|error| (StatusCode::CONFLICT, error.to_string()))?;
        let inventory = SourceInventory::read(&current, state.analysis_config.exclude_tests);
        let root = changes::git_root(&state.analysis_path).unwrap_or_else(|| state.source_root.clone());
        if changes::source_fingerprint(&inventory, &root) != state.design.provenance.source_fingerprint {
            return Err((StatusCode::CONFLICT, "Source files changed after startup. Restart cargo coupling --web to refresh the snapshot.".to_string()));
        }
        let result = review(&state.metrics, &state.analysis_config, &state.thresholds, AssessmentRequest {
            path: &state.analysis_path, context_path: state.context_path.as_deref(), changed_since: reference.as_deref().map(str::trim), baseline: None, focus: query.focus.as_deref(),
            max_depth: query.depth.or(state.design.provenance.max_depth), git_months: state.git_months, git_used: state.design.provenance.git_used,
        }).map_err(|error| (StatusCode::BAD_REQUEST, error.to_string()))?;
        let report = result.assessment;
        if report.provenance.context_fingerprint != state.design.provenance.context_fingerprint {
            return Err((StatusCode::CONFLICT, "Design context changed after startup. Restart cargo coupling --web to refresh the snapshot.".into()));
        }
        let scope_diff = match (&options.wider_path, query.focus, reference) {
            (Some(path), Some(_), None) => Some(scope::compare(
                &state.metrics, &report, &state.analysis_config, state.context_path.as_deref(), path,
            ).map_err(|error| (StatusCode::BAD_REQUEST, error.to_string()))?),
            _ => None,
        };
        Ok(design_response(&state, &report, &result.evidence, scope_diff))
    }).await;
    match result {
        Ok(Ok(response)) => response,
        Ok(Err((status, error))) => api_error(status, &error),
        Err(error) => api_error(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string()),
    }
}

#[derive(Deserialize)]
struct ImpactQuery {
    module: String,
    depth: Option<usize>,
}

async fn get_impact(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ImpactQuery>,
) -> Response {
    if query.depth == Some(0) {
        return api_error(StatusCode::BAD_REQUEST, "Depth must be at least 1");
    }
    match crate::cli_output::analyze_impact_with_depth(
        &state.metrics,
        &query.module,
        query.depth.or(state.design.provenance.max_depth),
    ) {
        Some(impact) => Json(impact).into_response(),
        None => api_error(
            StatusCode::NOT_FOUND,
            "Module not found or ambiguous; use its complete name",
        ),
    }
}

fn api_error(status: StatusCode, message: &str) -> Response {
    (status, Json(serde_json::json!({"error": message}))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CompiledConfig, IssueThresholds};

    fn state() -> (tempfile::TempDir, Arc<AppState>) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "pub fn a() {}\n").unwrap();
        let metrics = crate::analyzer::analyze_project(dir.path()).unwrap();
        let config = CompiledConfig::empty();
        let thresholds = IssueThresholds::default();
        let design = crate::design::assessment::assess(
            &metrics,
            &config,
            &thresholds,
            AssessmentRequest {
                path: dir.path(),
                context_path: None,
                changed_since: None,
                baseline: None,
                focus: None,
                max_depth: None,
                git_months: 6,
                git_used: false,
            },
        )
        .unwrap();
        let state = Arc::new(AppState {
            metrics,
            thresholds,
            api_endpoint: None,
            history: crate::cli_output::JsonHistory {
                months: 6,
                points: vec![],
                skipped: vec![],
            },
            analysis_path: dir.path().into(),
            source_root: dir.path().canonicalize().unwrap(),
            analysis_config: config,
            git_months: 6,
            no_git: true,
            design,
            context_path: None,
            design_slots: Arc::new(tokio::sync::Semaphore::new(1)),
        });
        (dir, state)
    }

    #[tokio::test]
    async fn focused_review_includes_only_selectable_origins_and_opted_in_scope() {
        let (dir, state) = state();
        let query = || DesignQuery {
            changed_since: None,
            focus: Some("a".into()),
            depth: None,
        };
        let read = |response: Response| async move {
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = axum::body::to_bytes(response.into_body(), 1_000_000)
                .await
                .unwrap();
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()
        };
        let report = read(get_design(None, State(state.clone()), Query(query())).await).await;
        assert_eq!(report["origins"], serde_json::json!(["a"]));
        assert_eq!(report["references"]["consumers"]["total"], 0);
        assert!(report.get("scope_diff").is_none());
        let options = ReviewOptions {
            wider_path: Some(dir.path().into()),
            ..Default::default()
        };
        let report = read(
            get_design(
                Some(Extension(Arc::new(options))),
                State(state),
                Query(query()),
            )
            .await,
        )
        .await;
        assert_eq!(report["scope_diff"]["wider_origin"], "a");
        assert_eq!(
            report["scope_diff"]["additional_consumers"],
            serde_json::json!([])
        );
    }

    #[tokio::test]
    async fn concurrent_design_requests_return_busy_until_capacity_is_released() {
        let (_dir, state) = state();
        let occupied = state.design_slots.clone().acquire_owned().await.unwrap();
        let focused = || DesignQuery {
            changed_since: None,
            focus: Some("a".into()),
            depth: None,
        };
        let result = get_design(None, State(state.clone()), Query(focused())).await;
        assert_eq!(result.status(), StatusCode::SERVICE_UNAVAILABLE);
        // Reading the startup snapshot does not consume analysis capacity.
        let snapshot = get_design(
            None,
            State(state.clone()),
            Query(DesignQuery {
                changed_since: None,
                focus: None,
                depth: None,
            }),
        )
        .await;
        assert_eq!(snapshot.status(), StatusCode::OK);
        drop(occupied);
        let result = get_design(None, State(state.clone()), Query(focused())).await;
        assert_eq!(result.status(), StatusCode::OK);
        assert_eq!(state.design_slots.available_permits(), 1);
    }

    #[tokio::test]
    async fn focused_review_refuses_context_changed_since_startup() {
        let (dir, state) = state();
        std::fs::write(dir.path().join(".coupling-context.toml"), "version=1\n[[components]]\nname='a'\nmodules=['a']\nplanned_changes='Replace implementation'\n").unwrap();
        let result = get_design(
            None,
            State(state.clone()),
            Query(DesignQuery {
                focus: Some("a".into()),
                changed_since: None,
                depth: None,
            }),
        )
        .await;
        assert_eq!(result.status(), StatusCode::CONFLICT);
        assert_eq!(state.design_slots.available_permits(), 1);
    }

    #[tokio::test]
    async fn comparison_refuses_new_sources_missing_from_startup_metrics() {
        let (dir, state) = state();
        std::fs::write(dir.path().join("new.rs"), "pub fn added() {}\n").unwrap();
        let result = get_design(
            None,
            State(state),
            Query(DesignQuery {
                focus: None,
                changed_since: Some("HEAD".into()),
                depth: None,
            }),
        )
        .await;
        assert_eq!(result.status(), StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn web_jobs_distinguish_invalid_depth_missing_origin_and_stale_sources() {
        let (dir, state) = state();
        let result = get_impact(
            State(state.clone()),
            Query(ImpactQuery {
                module: "a".into(),
                depth: Some(0),
            }),
        )
        .await;
        assert_eq!(result.status(), StatusCode::BAD_REQUEST);
        let result = get_impact(
            State(state.clone()),
            Query(ImpactQuery {
                module: "missing".into(),
                depth: None,
            }),
        )
        .await;
        assert_eq!(result.status(), StatusCode::NOT_FOUND);
        let result = get_impact(
            State(state.clone()),
            Query(ImpactQuery {
                module: "a".into(),
                depth: None,
            }),
        )
        .await;
        assert_eq!(result.status(), StatusCode::OK);
        std::fs::write(dir.path().join("a.rs"), "pub fn changed() {}\n").unwrap();
        let result = get_design(
            None,
            State(state),
            Query(DesignQuery {
                focus: None,
                changed_since: Some("HEAD".into()),
                depth: None,
            }),
        )
        .await;
        assert_eq!(result.status(), StatusCode::CONFLICT);
    }
}
