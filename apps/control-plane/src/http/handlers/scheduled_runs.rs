use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::ScheduledTaskRun;

/// Expected scheduled tasks and their human labels.
pub const TASKS: &[(&str, &str)] = &[
    ("autoscale_queues", "Queue autoscaling"),
    ("backup_alerts", "Backup failure alerts"),
    ("cache_stats", "Cache stats sampling"),
    ("collect_usage", "Usage collection"),
    ("environment_health", "Environment health"),
    ("exports", "Usage/audit exports"),
    ("prune_audit", "Audit retention"),
    ("prune_deployments", "Deployment history retention"),
    ("prune_previews", "Preview cleanup"),
    ("queue_alerts", "Queue backlog alerts"),
    ("queue_history", "Queue depth sampling"),
    ("recover_deployments", "Abandoned deployments"),
    ("renew_certificates", "Certificate renewal"),
    ("usage_digest", "Usage digest"),
    ("verify_backups", "Backup verification"),
];

fn label(task: &str) -> &str {
    TASKS
        .iter()
        .find(|(name, _)| *name == task)
        .map(|(_, label)| *label)
        .unwrap_or(task)
}

async fn latest() -> Result<Vec<Value>, String> {
    let runs = ScheduledTaskRun::query()
        .order_by(ScheduledTaskRun::started_at.desc())
        .limit(200)
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let mut seen = std::collections::BTreeSet::new();
    let mut rows = Vec::new();

    for run in runs {
        if !seen.insert(run.task.clone()) {
            continue;
        }
        rows.push(json!({
            "task": run.task,
            "label": label(&run.task),
            "status": run.status,
            "started_at": run.started_at,
            "finished_at": run.finished_at,
            "error": run.error,
        }));
    }

    for (task, label) in TASKS {
        if seen.contains(*task) {
            continue;
        }
        rows.push(json!({
            "task": task,
            "label": label,
            "status": "never",
            "started_at": null,
            "finished_at": null,
            "error": null,
        }));
    }

    rows.sort_by(|left, right| {
        left.get("task")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .cmp(right.get("task").and_then(Value::as_str).unwrap_or_default())
    });

    Ok(rows)
}

pub async fn index_json() -> Response {
    match latest().await {
        Ok(rows) => Json(json!({ "runs": rows })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn page() -> Response {
    match latest().await {
        Ok(rows) => inertia::render("Schedules/Index", props! { runs => rows }).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}
