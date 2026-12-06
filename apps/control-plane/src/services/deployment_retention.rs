//! Retention for finished deployment history.

use std::collections::HashMap;

use laravel::prelude::*;

use crate::models::Deployment;
use crate::services::audit;

/// Deployment states that are safe to remove from history.
pub fn is_terminal(status: &str) -> bool {
    matches!(status, "succeeded" | "failed" | "cancelled" | "rolled_back")
}

pub fn retention_days() -> u32 {
    std::env::var("STRATUS_DEPLOYMENT_RETENTION_DAYS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(30)
}

/// Delete terminal deployments older than `days`, keeping the newest
/// succeeded deployment for each environment.
pub async fn prune(days: u32, dry_run: bool) -> Result<serde_json::Value, String> {
    if days == 0 {
        return Ok(serde_json::json!({
            "older_than_days": 0,
            "matched": 0,
            "deleted": 0,
            "kept_latest": 0,
            "dry_run": dry_run,
        }));
    }

    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
    let candidates = Deployment::query()
        .filter(Deployment::created_at.lt(cutoff))
        .order_by(Deployment::id.desc())
        .get()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|deployment| is_terminal(&deployment.status))
        .collect::<Vec<_>>();

    let mut latest_succeeded: HashMap<i64, i64> = HashMap::new();
    for deployment in &candidates {
        if deployment.status == "succeeded" {
            latest_succeeded
                .entry(deployment.environment_id)
                .or_insert(deployment.id);
        }
    }

    let mut kept_latest = 0;
    let mut ids = Vec::new();

    for deployment in candidates {
        if latest_succeeded.get(&deployment.environment_id) == Some(&deployment.id) {
            kept_latest += 1;
            continue;
        }
        ids.push(deployment.id);
        if !dry_run {
            deployment.delete().await.map_err(|error| error.to_string())?;
        }
    }

    let result = serde_json::json!({
        "older_than_days": days,
        "matched": ids.len() + kept_latest,
        "deleted": if dry_run { 0 } else { ids.len() },
        "kept_latest": kept_latest,
        "dry_run": dry_run,
        "ids": ids,
    });

    if !dry_run && result["deleted"].as_u64().unwrap_or(0) > 0 {
        audit::record(
            "deployments.pruned",
            "deployment",
            "history",
            serde_json::json!({
                "older_than_days": days,
                "deleted": result["deleted"],
            }),
        )
        .await;
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_states_are_prunable() {
        for status in ["succeeded", "failed", "cancelled", "rolled_back"] {
            assert!(is_terminal(status), "{status} should be terminal");
        }
        for status in ["queued", "building", "deploying", "pending"] {
            assert!(!is_terminal(status), "{status} should be active");
        }
    }
}
