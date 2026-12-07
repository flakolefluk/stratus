use std::collections::BTreeMap;

use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::models::{
    Application, CacheStatSample, Deployment, Environment, EnvironmentHealthSample, Preview, QueueDepthSample,
    RouteTrafficSample,
};

pub async fn index() -> Response {
    let applications = match Application::query().get().await {
        Ok(applications) => applications.len(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let environments = match Environment::query().get().await {
        Ok(environments) => environments.len(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let previews = match Preview::query().get().await {
        Ok(previews) => previews.len(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let deployments = match Deployment::query().get().await {
        Ok(deployments) => deployments,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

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

    (StatusCode::OK, body).into_response()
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

    let days = form.older_than_days.unwrap_or(7);
    let dry_run = form.dry_run.unwrap_or(true);
    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();

    let route = RouteTrafficSample::query().filter(RouteTrafficSample::sampled_at.lt(cutoff));
    let queue = QueueDepthSample::query().filter(QueueDepthSample::sampled_at.lt(cutoff));
    let cache = CacheStatSample::query().filter(CacheStatSample::sampled_at.lt(cutoff));
    let health = EnvironmentHealthSample::query().filter(EnvironmentHealthSample::sampled_at.lt(cutoff));

    if dry_run {
        let counts = [
            ("route_traffic_samples", route.count().await),
            ("queue_depth_samples", queue.count().await),
            ("cache_stat_samples", cache.count().await),
            ("environment_health_samples", health.count().await),
        ];
        let mut matched = serde_json::Map::new();
        let mut total = 0u64;
        for (name, count) in counts {
            match count {
                Ok(count) => {
                    total += count;
                    matched.insert(name.to_string(), serde_json::json!(count));
                }
                Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
            }
        }

        return Json(serde_json::json!({
            "dry_run": true,
            "older_than_days": days,
            "deleted": 0,
            "matched": total,
            "tables": matched,
        }))
        .into_response();
    }

    let mut deleted = serde_json::Map::new();
    let mut total = 0u64;
    for (name, result) in [
        ("route_traffic_samples", route.delete().await),
        ("queue_depth_samples", queue.delete().await),
        ("cache_stat_samples", cache.delete().await),
        ("environment_health_samples", health.delete().await),
    ] {
        match result {
            Ok(count) => {
                total += count;
                deleted.insert(name.to_string(), serde_json::json!(count));
            }
            Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        }
    }

    crate::services::audit::record(
        "metrics.samples_pruned",
        "metrics",
        "samples",
        serde_json::json!({ "older_than_days": days, "deleted": total }),
    )
    .await;

    Json(serde_json::json!({
        "dry_run": false,
        "older_than_days": days,
        "deleted": total,
        "tables": deleted,
    }))
    .into_response()
}
