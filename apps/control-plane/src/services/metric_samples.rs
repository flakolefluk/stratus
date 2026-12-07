//! Retention for metric sample tables.

use laravel::prelude::*;

use crate::models::{CacheStatSample, EnvironmentHealthSample, QueueDepthSample, RouteTrafficSample};

/// Delete route, queue, cache, and environment health samples older than
/// `days`. A dry run reports per-table matches without deleting.
pub async fn prune(days: u32, dry_run: bool) -> Result<serde_json::Value, String> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();

    let route = RouteTrafficSample::query().filter(RouteTrafficSample::sampled_at.lt(cutoff));
    let queue = QueueDepthSample::query().filter(QueueDepthSample::sampled_at.lt(cutoff));
    let cache = CacheStatSample::query().filter(CacheStatSample::sampled_at.lt(cutoff));
    let health = EnvironmentHealthSample::query().filter(EnvironmentHealthSample::sampled_at.lt(cutoff));

    let mut tables = serde_json::Map::new();
    let mut total = 0u64;

    if dry_run {
        for (name, count) in [
            ("route_traffic_samples", route.count().await),
            ("queue_depth_samples", queue.count().await),
            ("cache_stat_samples", cache.count().await),
            ("environment_health_samples", health.count().await),
        ] {
            let count = count.map_err(|error| error.to_string())?;
            total += count;
            tables.insert(name.to_string(), serde_json::json!(count));
        }

        return Ok(serde_json::json!({
            "dry_run": true,
            "older_than_days": days,
            "deleted": 0,
            "matched": total,
            "tables": tables,
        }));
    }

    for (name, result) in [
        ("route_traffic_samples", route.delete().await),
        ("queue_depth_samples", queue.delete().await),
        ("cache_stat_samples", cache.delete().await),
        ("environment_health_samples", health.delete().await),
    ] {
        let count = result.map_err(|error| error.to_string())?;
        total += count;
        tables.insert(name.to_string(), serde_json::json!(count));
    }

    crate::services::audit::record(
        "metrics.samples_pruned",
        "metrics",
        "samples",
        serde_json::json!({ "older_than_days": days, "deleted": total }),
    )
    .await;

    Ok(serde_json::json!({
        "dry_run": false,
        "older_than_days": days,
        "deleted": total,
        "tables": tables,
    }))
}
