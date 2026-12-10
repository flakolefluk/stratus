//! Platform maintenance operations exposed to the API/CLI/MCP.

use laravel::prelude::*;
use serde_json::json;

use crate::services::{access, build_cache, log_sink, secrets_rotation};

#[laravel::input]
#[validate(anyone)]
pub struct DryRun {
    dry_run: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct SinkPrune {
    dry_run: Option<bool>,
    older_than_days: Option<u32>,
}

fn failure(error: String) -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, error).into_response()
}

/// Copy retained log chunks to the configured sink now.
pub async fn log_sink_run(Valid(form): Valid<DryRun>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    match log_sink::export(None, None, form.dry_run.unwrap_or(false)).await {
        Ok(report) => Json(report).into_response(),
        Err(error) => failure(error),
    }
}

/// Delete sink objects beyond the retention window now.
pub async fn log_sink_prune(Valid(form): Valid<SinkPrune>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    match log_sink::prune(None, None, form.older_than_days, form.dry_run.unwrap_or(false)).await {
        Ok(report) => Json(report).into_response(),
        Err(error) => failure(error),
    }
}

/// Measure and, when over the limit, clear the shared BuildKit cache.
pub async fn build_cache_prune(Valid(form): Valid<DryRun>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    match build_cache::prune(form.dry_run.unwrap_or(false)).await {
        Ok(report) => Json(report).into_response(),
        Err(error) => failure(error),
    }
}

/// Re-seal staged settings, CR env values, and snapshots with the current key.
pub async fn secrets_reseal(Valid(form): Valid<DryRun>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    match secrets_rotation::reseal_all(form.dry_run.unwrap_or(false)).await {
        Ok(report) => Json(report).into_response(),
        Err(error) => failure(error),
    }
}

/// Platform maintenance settings, without rendering any secret.
pub async fn status() -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    Json(json!({
        "log_sink": {
            "bucket": log_sink::configured_bucket(),
            "prefix": log_sink::configured_prefix(),
            "retention_days": log_sink::retention_days(),
        },
        "build_cache": {
            "pvc": build_cache::pvc(),
            "limit_mb": build_cache::max_mb(),
        },
    }))
    .into_response()
}

/// Run the log sink from the schedules page.
pub async fn log_sink_web() -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    let _ = log_sink::export(None, None, false).await;
    Redirect::to("/schedules".to_string()).into_response()
}

/// Prune the build cache from the schedules page.
pub async fn build_cache_web() -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    let _ = build_cache::prune(false).await;
    Redirect::to("/schedules".to_string()).into_response()
}
