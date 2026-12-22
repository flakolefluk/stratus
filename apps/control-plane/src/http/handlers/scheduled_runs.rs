use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::console::tracking;
use crate::models::{AuditLog, ScheduledTaskRun};
use crate::services::access;

/// Expected scheduled tasks and their human labels.
pub const TASKS: &[(&str, &str)] = &[
    ("audit_subscriptions", "Audit webhook subscriptions"),
    ("autoscale_queues", "Queue autoscaling"),
    ("backup_alerts", "Backup failure alerts"),
    ("cache_auto_upsize", "Cache auto-upsize"),
    ("certificate_alerts", "Certificate expiry alerts"),
    ("cache_stats", "Cache stats sampling"),
    ("collect_usage", "Usage collection"),
    ("environment_health", "Environment health"),
    ("environment_health_alerts", "Environment health alerts"),
    ("canary_analysis", "Canary health analysis"),
    ("exports", "Usage/audit exports"),
    ("prune_audit", "Audit retention"),
    ("audit_checkpoint", "Audit integrity checkpoint"),
    ("token_expiry_alerts", "API token expiry alerts"),
    ("approval_reminders", "Deployment approval reminders"),
    ("domain_verification", "Domain verification"),
    ("domain_pending_alerts", "Domain pending alerts"),
    ("prune_idempotency", "Idempotency key retention"),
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

#[laravel::input]
#[validate(anyone)]
pub struct RunTask {
    /// Must be true; runs the maintenance task immediately.
    confirm: bool,
}

/// Run one whitelisted maintenance task now.
pub async fn run(Params(task): Params<String>, Valid(form): Valid<RunTask>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }
    if !form.confirm {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm must be true").into_response();
    }

    let result = match task.as_str() {
        "audit_subscriptions" => tracking::audit_subscriptions().await,
        "autoscale_queues" => tracking::autoscale_queues().await,
        "backup_alerts" => tracking::backup_alerts().await,
        "cache_auto_upsize" => tracking::cache_auto_upsize().await,
        "certificate_alerts" => tracking::certificate_alerts().await,
        "cache_stats" => tracking::cache_stats().await,
        "collect_usage" => tracking::collect_usage().await,
        "environment_health" => tracking::environment_health().await,
        "environment_health_alerts" => tracking::environment_health_alerts().await,
        "canary_analysis" => tracking::canary_analysis().await,
        "exports" => tracking::export_csvs().await,
        "prune_audit" => tracking::prune_audit().await,
        "audit_checkpoint" => tracking::audit_checkpoint().await,
        "token_expiry_alerts" => tracking::token_expiry_alerts().await,
        "approval_reminders" => tracking::approval_reminders().await,
        "domain_verification" => tracking::domain_verification().await,
        "domain_pending_alerts" => tracking::domain_pending_alerts().await,
        "prune_idempotency" => tracking::prune_idempotency().await,
        "prune_deployments" => tracking::prune_deployments().await,
        "prune_previews" => tracking::prune_previews().await,
        "queue_alerts" => tracking::queue_alerts().await,
        "queue_history" => tracking::queue_history().await,
        "recover_deployments" => tracking::recover_deployments().await,
        "renew_certificates" => tracking::renew_certificates().await,
        "usage_digest" => tracking::usage_digest().await,
        "verify_backups" => tracking::verify_backups().await,
        _ => return (StatusCode::NOT_FOUND, "unknown task").into_response(),
    };

    match result {
        Ok(()) => Json(json!({ "task": task, "status": "succeeded" })).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

pub async fn run_web(Params(task): Params<String>, Valid(form): Valid<RunTask>) -> Response {
    let response = run(Params(task), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to("/schedules").into_response()
    } else {
        response
    }
}

pub async fn index_json() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match latest().await {
        Ok(rows) => Json(json!({ "runs": rows })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct PruneSamplesForm {
    #[validate(min_value(1), max_value(365))]
    older_than_days: Option<u32>,
}

/// Prune metric samples from the dashboard, then return to the schedule.
pub async fn prune_samples_web(Valid(form): Valid<PruneSamplesForm>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::services::metric_samples::prune(form.older_than_days.unwrap_or(7), false).await {
        Ok(_) => Redirect::to("/schedules").into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}

#[laravel::query]
pub struct RetentionPreviewQuery {
    #[default = 30]
    #[validate(min_value(1), max_value(3650))]
    days: u32,
}

#[laravel::query]
pub struct PreviewPageQuery {
    /// When set, show a dry-run retention preview for this many days.
    #[validate(min_value(1), max_value(3650))]
    preview_days: Option<u32>,
}

/// Count what each retention task would delete, without deleting anything.
pub async fn retention_preview(days: u32) -> Result<Value, String> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
    let audit = AuditLog::query()
        .filter(AuditLog::created_at.lt(cutoff))
        .count()
        .await
        .map_err(|error| error.to_string())?;

    let deployments = crate::services::deployment_retention::prune(days, true).await?;
    let (previews, preview_rows) = crate::services::previews::prune(days, None, None, true).await?;
    let metrics = crate::services::metric_samples::prune(days, true).await?;
    let usage_resources = crate::models::UsageRecord::query()
        .filter(crate::models::UsageRecord::recorded_at.lt(cutoff))
        .count()
        .await
        .map_err(|error| error.to_string())?;
    let usage_api = crate::models::ApiUsageRecord::query()
        .filter(crate::models::ApiUsageRecord::period_start.lt(cutoff))
        .count()
        .await
        .map_err(|error| error.to_string())?;
    let organization_retention = crate::models::Organization::query()
        .order_by(crate::models::Organization::slug.asc())
        .get()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|organization| {
            organization.audit_retention_days.is_some()
                || organization.usage_retention_days.is_some()
                || organization.retention_tier.is_some()
        })
        .map(|organization| {
            json!({
                "organization": organization.slug,
                "days": organization.audit_retention_days,
                "audit_retention_days": organization.audit_retention_days,
                "usage_retention_days": organization.usage_retention_days,
                "retention_tier": organization.retention_tier,
                "effective_audit_days": crate::services::retention::effective_audit_days(&organization),
                "effective_usage_days": crate::services::retention::effective_usage_days(&organization),
            })
        })
        .collect::<Vec<_>>();
    let idempotency_keys = crate::models::ResourceIdempotencyKey::query()
        .filter(crate::models::ResourceIdempotencyKey::created_at.lt(cutoff))
        .count()
        .await
        .map_err(|error| error.to_string())?;

    let deployment_matches = deployments["matched"].as_u64().unwrap_or(0);
    let kept_latest = deployments["kept_latest"].as_u64().unwrap_or(0);

    Ok(json!({
        "days": days,
        "dry_run": true,
        "audit": { "matched": audit },
        "deployments": {
            "matched": deployment_matches,
            "would_delete": deployment_matches.saturating_sub(kept_latest),
            "kept_latest": kept_latest,
        },
        "previews": {
            "matched": previews,
            "rows": preview_rows.iter().take(20).collect::<Vec<_>>(),
        },
        "metric_samples": {
            "matched": metrics["matched"].as_u64().unwrap_or(0),
            "tables": metrics["tables"].clone(),
        },
        "idempotency_keys": { "matched": idempotency_keys },
        "usage": {
            "matched": usage_resources + usage_api,
            "resources": usage_resources,
            "api": usage_api,
        },
        "organization_retention": organization_retention,
    }))
}

/// Download recent scheduled task runs as CSV.
pub async fn export() -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }
    let runs = match ScheduledTaskRun::query()
        .order_by(ScheduledTaskRun::id.desc())
        .limit(500)
        .get()
        .await
    {
        Ok(runs) => runs,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut csv = String::from("task,status,started_at,finished_at,error\n");
    for run in runs {
        csv.push_str(&format!(
            "{},{},{},{},{}\n",
            crate::services::exports::csv_field(&run.task),
            crate::services::exports::csv_field(&run.status),
            crate::services::exports::csv_field(&run.started_at.to_string()),
            run.finished_at
                .as_ref()
                .map(|finished| crate::services::exports::csv_field(&finished.to_string()))
                .unwrap_or_default(),
            crate::services::exports::csv_field(run.error.as_deref().unwrap_or_default()),
        ));
    }

    crate::services::exports::csv_download(csv, "scheduled-runs.csv")
}

/// Dry-run retention counts as JSON.
pub async fn retention_preview_json(Query(query): Query<RetentionPreviewQuery>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    match retention_preview(query.days).await {
        Ok(preview) => Json(preview).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn page(Query(query): Query<PreviewPageQuery>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    let rows = match latest().await {
        Ok(rows) => rows,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let retention = match query.preview_days {
        Some(days) => match retention_preview(days).await {
            Ok(preview) => Some(preview),
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        },
        None => None,
    };

    let ops = serde_json::json!({
        "log_sink": {
            "bucket": crate::services::log_sink::configured_bucket(),
            "prefix": crate::services::log_sink::configured_prefix(),
            "retention_days": crate::services::log_sink::retention_days(),
        },
        "build_cache": {
            "pvc": crate::services::build_cache::pvc(),
            "limit_mb": crate::services::build_cache::max_mb(),
        },
    });

    inertia::render(
        "Schedules/Index",
        props! { runs => rows, retention => retention, ops => ops },
    )
    .into_response()
}
