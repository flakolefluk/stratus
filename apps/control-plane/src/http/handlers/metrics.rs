use std::collections::BTreeMap;

use axum::http::HeaderMap;
use laravel::prelude::*;

use crate::models::{
    Application, AuditCheckpoint, AuditLog, CacheStatSample, Deployment, Environment, Preview, QueueDepthSample,
};

pub async fn index() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match render().await {
        Ok(body) => (StatusCode::OK, body).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Unauthenticated (or token-guarded) Prometheus scrape endpoint.
pub async fn prometheus(headers: HeaderMap) -> Response {
    if let Ok(expected) = std::env::var("STRATUS_METRICS_TOKEN") {
        let expected = expected.trim();
        if !expected.is_empty() {
            let supplied = headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.strip_prefix("Bearer "))
                .map(str::trim)
                .unwrap_or("");
            if supplied != expected {
                return (StatusCode::UNAUTHORIZED, "invalid metrics token").into_response();
            }
        }
    }

    match render().await {
        Ok(body) => {
            let mut response = (StatusCode::OK, body).into_response();
            if let Ok(value) = "text/plain; version=0.0.4; charset=utf-8".parse() {
                response.headers_mut().insert("content-type", value);
            }
            response
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

async fn render() -> Result<String, String> {
    let applications = Application::query()
        .get()
        .await
        .map_err(|error| error.to_string())?
        .len();
    let environments = Environment::query()
        .get()
        .await
        .map_err(|error| error.to_string())?
        .len();
    let previews = Preview::query().get().await.map_err(|error| error.to_string())?.len();
    let deployments = Deployment::query().get().await.map_err(|error| error.to_string())?;

    let mut statuses: BTreeMap<String, usize> = BTreeMap::new();
    for deployment in &deployments {
        *statuses.entry(deployment.status.clone()).or_insert(0) += 1;
    }

    let mut body = String::new();
    body.push_str("# HELP stratus_applications Number of applications\n");
    body.push_str("# TYPE stratus_applications gauge\n");
    body.push_str(&format!("stratus_applications {applications}\n"));
    body.push_str("# HELP stratus_environments Number of environments\n");
    body.push_str("# TYPE stratus_environments gauge\n");
    body.push_str(&format!("stratus_environments {environments}\n"));
    body.push_str("# HELP stratus_previews Number of previews\n");
    body.push_str("# TYPE stratus_previews gauge\n");
    body.push_str(&format!("stratus_previews {previews}\n"));
    body.push_str("# HELP stratus_deployments Number of deployments by status\n");
    body.push_str("# TYPE stratus_deployments gauge\n");
    for (status, count) in statuses {
        body.push_str(&format!("stratus_deployments{{status=\"{status}\"}} {count}\n"));
    }

    let last_success = deployments
        .iter()
        .filter(|deployment| deployment.status == "succeeded")
        .filter_map(|deployment| deployment.finished_at.as_ref())
        .map(|finished| finished.as_second())
        .max();
    body.push_str(
        "# HELP stratus_deployments_last_succeeded_timestamp_seconds Unix time of the newest succeeded deployment\n",
    );
    body.push_str("# TYPE stratus_deployments_last_succeeded_timestamp_seconds gauge\n");
    body.push_str(&format!(
        "stratus_deployments_last_succeeded_timestamp_seconds {}\n",
        last_success.unwrap_or(0)
    ));

    let http = crate::services::http_metrics::snapshot();
    body.push_str("# HELP stratus_http_requests_total HTTP requests handled by this process\n");
    body.push_str("# TYPE stratus_http_requests_total counter\n");
    body.push_str(&format!("stratus_http_requests_total {}\n", http.requests));
    body.push_str("# HELP stratus_http_requests_in_flight Requests currently being handled\n");
    body.push_str("# TYPE stratus_http_requests_in_flight gauge\n");
    body.push_str(&format!("stratus_http_requests_in_flight {}\n", http.in_flight));
    body.push_str("# HELP stratus_http_responses_total Responses by status class\n");
    body.push_str("# TYPE stratus_http_responses_total counter\n");
    for (class, count) in [
        ("2xx", http.status_2xx),
        ("3xx", http.status_3xx),
        ("4xx", http.status_4xx),
        ("5xx", http.status_5xx),
    ] {
        body.push_str(&format!(
            "stratus_http_responses_total{{status_class=\"{class}\"}} {count}\n"
        ));
    }
    body.push_str("# HELP stratus_http_request_duration_seconds_sum Total request time\n");
    body.push_str("# TYPE stratus_http_request_duration_seconds_sum counter\n");
    body.push_str(&format!(
        "stratus_http_request_duration_seconds_sum {:.3}\n",
        http.duration_seconds
    ));
    body.push_str("# HELP stratus_http_request_duration_seconds_count Requests timed\n");
    body.push_str("# TYPE stratus_http_request_duration_seconds_count counter\n");
    body.push_str(&format!(
        "stratus_http_request_duration_seconds_count {}\n",
        http.requests
    ));

    if let Ok(Some(checkpoint)) = AuditCheckpoint::query()
        .order_by(AuditCheckpoint::id.desc())
        .first()
        .await
    {
        let age = laravel::now().timestamp().as_second() - checkpoint.created_at.as_second();
        body.push_str("# HELP stratus_audit_checkpoint_age_seconds Age of the newest audit checkpoint\n");
        body.push_str("# TYPE stratus_audit_checkpoint_age_seconds gauge\n");
        body.push_str(&format!("stratus_audit_checkpoint_age_seconds {age}\n"));
        body.push_str("# HELP stratus_audit_checkpoint_up_to_id Newest audit id covered by a checkpoint\n");
        body.push_str("# TYPE stratus_audit_checkpoint_up_to_id gauge\n");
        body.push_str(&format!("stratus_audit_checkpoint_up_to_id {}\n", checkpoint.up_to_id));
    }

    if let Ok(samples) = CacheStatSample::query()
        .order_by(CacheStatSample::sampled_at.desc())
        .limit(5_000)
        .get()
        .await
    {
        let mut seen = std::collections::BTreeSet::new();
        let mut rows = Vec::new();
        for sample in samples {
            if !seen.insert(sample.cache.clone()) {
                continue;
            }
            rows.push(sample);
        }
        body.push_str("# HELP stratus_cache_memory_bytes Latest sampled cache memory\n");
        body.push_str("# TYPE stratus_cache_memory_bytes gauge\n");
        for row in &rows {
            body.push_str(&format!(
                "stratus_cache_memory_bytes{{cache=\"{}\"}} {}\n",
                row.cache, row.memory_bytes
            ));
        }
        body.push_str("# HELP stratus_cache_keys Latest sampled cache key count\n");
        body.push_str("# TYPE stratus_cache_keys gauge\n");
        for row in &rows {
            body.push_str(&format!("stratus_cache_keys{{cache=\"{}\"}} {}\n", row.cache, row.keys));
        }
        body.push_str("# HELP stratus_cache_clients Latest sampled cache client count\n");
        body.push_str("# TYPE stratus_cache_clients gauge\n");
        for row in &rows {
            body.push_str(&format!(
                "stratus_cache_clients{{cache=\"{}\"}} {}\n",
                row.cache, row.connected_clients
            ));
        }
    }

    if let Ok(samples) = QueueDepthSample::query()
        .order_by(QueueDepthSample::sampled_at.desc())
        .limit(5_000)
        .get()
        .await
    {
        let mut seen = std::collections::BTreeSet::new();
        body.push_str("# HELP stratus_queue_depth Latest sampled queue backlog\n");
        body.push_str("# TYPE stratus_queue_depth gauge\n");
        for sample in samples {
            if !seen.insert(sample.queue.clone()) {
                continue;
            }
            body.push_str(&format!(
                "stratus_queue_depth{{queue=\"{}\"}} {}\n",
                sample.queue, sample.depth
            ));
        }
    }

    if let Ok(total) = AuditLog::query().count().await {
        body.push_str("# HELP stratus_audit_events_total Retained audit events\n");
        body.push_str("# TYPE stratus_audit_events_total gauge\n");
        body.push_str(&format!("stratus_audit_events_total {total}\n"));
    }

    if let Ok((used, max)) = postgres_connection_usage().await {
        append_postgres_connection_metrics(&mut body, used, max);
    }

    body.push_str("# HELP stratus_api_rate_limit_per_minute Configured API token limit\n");
    body.push_str("# TYPE stratus_api_rate_limit_per_minute gauge\n");
    body.push_str(&format!(
        "stratus_api_rate_limit_per_minute {}\n",
        crate::services::api_rate_limit::window_limit()
    ));
    body.push_str("# HELP stratus_build_info Build metadata\n");
    body.push_str("# TYPE stratus_build_info gauge\n");
    body.push_str(&format!(
        "stratus_build_info{{version=\"{}\"}} 1\n",
        env!("CARGO_PKG_VERSION")
    ));

    Ok(body)
}

async fn postgres_connection_usage() -> laravel::Result<(i64, i64)> {
    use laravel::db;

    let used =
        db::query!("SELECT COUNT(*)::bigint AS used FROM pg_stat_activity WHERE backend_type = 'client backend'")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
    let max = db::query!("SELECT current_setting('max_connections')::bigint AS max")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    Ok((used, max))
}

fn connection_saturation(used: i64, max: i64) -> f64 {
    if max <= 0 { 0.0 } else { used as f64 / max as f64 }
}

fn append_postgres_connection_metrics(body: &mut String, used: i64, max: i64) {
    body.push_str("# HELP stratus_postgres_connections_used Client connections open on the control-plane Postgres\n");
    body.push_str("# TYPE stratus_postgres_connections_used gauge\n");
    body.push_str(&format!("stratus_postgres_connections_used {used}\n"));
    body.push_str("# HELP stratus_postgres_connections_max Configured PostgreSQL max_connections\n");
    body.push_str("# TYPE stratus_postgres_connections_max gauge\n");
    body.push_str(&format!("stratus_postgres_connections_max {max}\n"));
    body.push_str(
        "# HELP stratus_postgres_connection_saturation Ratio of open client connections to max_connections\n",
    );
    body.push_str("# TYPE stratus_postgres_connection_saturation gauge\n");
    body.push_str(&format!(
        "stratus_postgres_connection_saturation {:.4}\n",
        connection_saturation(used, max)
    ));
}

#[laravel::input]
#[validate(anyone)]
pub struct PruneSamples {
    #[validate(min_value(1), max_value(365))]
    older_than_days: Option<u32>,
    dry_run: Option<bool>,
}

/// Delete route, queue, cache, and environment health samples older than a cutoff.
pub async fn prune(Valid(form): Valid<PruneSamples>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::services::metric_samples::prune(form.older_than_days.unwrap_or(7), form.dry_run.unwrap_or(true)).await
    {
        Ok(result) => Json(result).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::{append_postgres_connection_metrics, connection_saturation};

    #[test]
    fn connection_saturation_handles_zero_max() {
        assert_eq!(connection_saturation(5, 0), 0.0);
        assert!((connection_saturation(50, 100) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn postgres_connection_metrics_render_used_max_and_ratio() {
        let mut body = String::new();
        append_postgres_connection_metrics(&mut body, 12, 100);
        assert!(body.contains("stratus_postgres_connections_used 12\n"));
        assert!(body.contains("stratus_postgres_connections_max 100\n"));
        assert!(body.contains("stratus_postgres_connection_saturation 0.1200\n"));
    }
}
