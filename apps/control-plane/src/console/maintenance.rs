//! Scheduled/console maintenance tasks.

use laravel::console::{Console, command};
use laravel::model::update;
use laravel::prelude::*;

use crate::models::{ApiToken, AuditLog, Deployment, Organization, ResourceIdempotencyKey};
use crate::services::{
    api_usage, autoscale, backups::BackupTarget, certificates, previews, resources::ResourceTarget, usage,
};

pub fn retention_days() -> u32 {
    std::env::var("STRATUS_AUDIT_RETENTION_DAYS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(90)
}

fn idempotency_retention_days() -> u32 {
    std::env::var("STRATUS_IDEMPOTENCY_RETENTION_DAYS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(30)
}

fn preview_ttl_days() -> u32 {
    std::env::var("STRATUS_PREVIEW_TTL_DAYS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(7)
}

fn cutoff(days: u32) -> laravel::time::Timestamp {
    laravel::now().minus(i64::from(days).days()).into()
}

/// Send one error to the configured tracker, to prove the wiring.
#[command("diagnostics:error")]
pub async fn diagnostics_error(console: &mut Console) -> laravel::Result<()> {
    tracing::error!(check = "diagnostics", "stratus diagnostics error");

    if let Some(client) = sentry::Hub::current().client() {
        sentry::capture_message("stratus diagnostics message", sentry::Level::Error);
        client.flush(Some(std::time::Duration::from_secs(5)));
    }

    console.info("sent a diagnostics error");

    Ok(())
}

/// Prune audit events older than the retention window.
#[command("maintenance:prune-audit")]
pub async fn prune_audit(
    /// Days to keep; defaults to STRATUS_AUDIT_RETENTION_DAYS or 90.
    #[arg(long)]
    older_than_days: Option<u32>,
    #[arg(long)] dry_run: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let days = older_than_days.unwrap_or_else(retention_days);

    if dry_run {
        let matched = AuditLog::query()
            .filter(AuditLog::created_at.lt(cutoff(days)))
            .count()
            .await?;
        console.info(format!("{matched} audit event(s) would be deleted"));

        return Ok(());
    }

    let deleted = AuditLog::query()
        .filter(AuditLog::created_at.lt(cutoff(days)))
        .delete()
        .await?;
    console.info(format!("{deleted} audit event(s) deleted"));

    Ok(())
}

/// Delete old image tags from the configured registry.
#[command("maintenance:prune-registry")]
pub async fn prune_registry(
    /// Deployments per environment whose image survives; defaults to
    /// STRATUS_REGISTRY_RETENTION or 10.
    #[arg(long)]
    keep: Option<usize>,
    /// Restrict pruning to one application slug.
    #[arg(long)]
    application: Option<String>,
    #[arg(long)] dry_run: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let keep = keep.unwrap_or_else(crate::services::registry::retention);
    let report = crate::services::registry::prune(application.as_deref(), keep, !dry_run)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    console.info(serde_json::to_string_pretty(&report).unwrap_or_default());

    Ok(())
}

pub async fn prune_registry_scheduled() -> laravel::Result<()> {
    let report = crate::services::registry::prune(None, crate::services::registry::retention(), true)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    let deleted = report
        .get("applications")
        .and_then(serde_json::Value::as_array)
        .map(|apps| {
            apps.iter()
                .map(|app| {
                    app.get("deleted")
                        .and_then(serde_json::Value::as_array)
                        .map(Vec::len)
                        .unwrap_or(0)
                })
                .sum::<usize>()
        })
        .unwrap_or(0);

    tracing::info!(deleted, "pruned registry tags");

    Ok(())
}

pub async fn prune_audit_scheduled() -> laravel::Result<()> {
    let days = retention_days();

    if days == 0 {
        return Ok(());
    }

    AuditLog::query()
        .filter(AuditLog::created_at.lt(cutoff(days)))
        .delete()
        .await?;

    crate::services::audit_integrity::forget_pruned()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;
    prune_organization_retention().await?;

    Ok(())
}

/// Organizations may shorten their audit window; delete their events older
/// than the organization's own cutoff (never longer than the platform window).
async fn prune_organization_retention() -> laravel::Result<()> {
    let organizations = Organization::query().get().await?;
    let windows = organizations
        .iter()
        .filter_map(|organization| {
            organization
                .audit_retention_days
                .and_then(|days| u32::try_from(days).ok())
                .filter(|days| *days > 0)
                .map(|days| (organization.id, days))
        })
        .collect::<std::collections::BTreeMap<_, _>>();

    if windows.is_empty() {
        return Ok(());
    }
    let Some(min_days) = windows.values().min().copied() else {
        return Ok(());
    };

    let events = AuditLog::query()
        .filter(AuditLog::created_at.lt(cutoff(min_days)))
        .get()
        .await?;
    if events.is_empty() {
        return Ok(());
    }

    let resolver = crate::services::audit_subscriptions::Resolver::load()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;
    let mut ids = Vec::new();
    for event in events {
        let Some(organization_id) = resolver.organization_for_event(&event) else {
            continue;
        };
        let Some(days) = windows.get(&organization_id) else {
            continue;
        };
        if event.created_at < cutoff(*days) {
            ids.push(event.id);
        }
    }

    if !ids.is_empty() {
        AuditLog::query().filter(AuditLog::id.is_in(ids)).delete().await?;
    }

    Ok(())
}

/// Clear rotated token hashes whose overlap window has closed.
#[command("tokens:prune-rotations")]
pub async fn prune_token_rotations(console: &mut Console) -> laravel::Result<()> {
    let cleared = prune_token_rotations_inner().await?;
    console.info(format!("{cleared} rotated token hash(es) cleared"));

    Ok(())
}

pub async fn prune_token_rotations_scheduled() -> laravel::Result<()> {
    prune_token_rotations_inner().await?;

    Ok(())
}

async fn prune_token_rotations_inner() -> laravel::Result<usize> {
    let now: laravel::time::Timestamp = laravel::now().into();
    let tokens = ApiToken::query()
        .filter(ApiToken::previous_expires_at.lt(now))
        .get()
        .await?;
    let mut cleared = 0;

    for mut token in tokens {
        let previous_expires_at = token.previous_expires_at;
        update!(token {
            previous_token_hash: None,
            previous_expires_at: None
        })
        .await?;
        crate::services::audit::record(
            "token.rotation_pruned",
            "api_token",
            &token.id.to_string(),
            serde_json::json!({
                "name": token.name,
                "previous_expires_at": previous_expires_at,
            }),
        )
        .await;
        cleared += 1;
    }

    Ok(cleared)
}

/// Remind humans about approvals that have waited too long.
#[command("approvals:remind")]
pub async fn approval_reminders(console: &mut Console) -> laravel::Result<()> {
    let sent = crate::services::approval_reminders::send_reminders()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;
    console.info(format!("{sent} reminder(s) sent"));

    Ok(())
}

pub async fn approval_reminders_scheduled() -> laravel::Result<()> {
    crate::services::approval_reminders::send_reminders()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    Ok(())
}

/// Expire approvals past their deadline and cancel their deployments.
#[command("approvals:expire")]
pub async fn expire_approvals(console: &mut Console) -> laravel::Result<()> {
    let expired = crate::services::approvals::expire_pending()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;
    console.info(format!("{expired} approval(s) expired"));

    Ok(())
}

pub async fn expire_approvals_scheduled() -> laravel::Result<()> {
    crate::services::approvals::expire_pending()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    Ok(())
}

pub async fn domain_verification_scheduled() -> laravel::Result<()> {
    crate::services::domain_verification::verify_pending()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    Ok(())
}

pub async fn domain_pending_alerts_scheduled() -> laravel::Result<()> {
    crate::services::domain_verification::send_stalled_alerts()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    Ok(())
}

/// Alert owners and webhooks about tokens expiring soon.
#[command("tokens:expiry-alerts")]
pub async fn token_expiry_alerts(console: &mut Console) -> laravel::Result<()> {
    let sent = crate::services::token_expiry::send_alerts()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;
    console.info(format!("{sent} token expiry alert(s) sent"));

    Ok(())
}

pub async fn token_expiry_alerts_scheduled() -> laravel::Result<()> {
    crate::services::token_expiry::send_alerts()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    Ok(())
}

/// Prune idempotency keys older than the retention window.
#[command("maintenance:prune-idempotency")]
pub async fn prune_idempotency(
    /// Days to keep; defaults to STRATUS_IDEMPOTENCY_RETENTION_DAYS or 30.
    #[arg(long)]
    older_than_days: Option<u32>,
    #[arg(long)] dry_run: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let days = older_than_days.unwrap_or_else(idempotency_retention_days);

    if dry_run {
        let matched = ResourceIdempotencyKey::query()
            .filter(ResourceIdempotencyKey::created_at.lt(cutoff(days)))
            .count()
            .await?;
        console.info(format!("{matched} idempotency key(s) would be deleted"));

        return Ok(());
    }

    let deleted = ResourceIdempotencyKey::query()
        .filter(ResourceIdempotencyKey::created_at.lt(cutoff(days)))
        .delete()
        .await?;
    console.info(format!("{deleted} idempotency key(s) deleted"));

    Ok(())
}

pub async fn prune_idempotency_scheduled() -> laravel::Result<()> {
    let days = idempotency_retention_days();

    if days == 0 {
        return Ok(());
    }

    ResourceIdempotencyKey::query()
        .filter(ResourceIdempotencyKey::created_at.lt(cutoff(days)))
        .delete()
        .await?;

    Ok(())
}

/// Prune stale preview environments.
#[command("maintenance:prune-previews")]
pub async fn prune_previews(
    /// Days to keep; defaults to STRATUS_PREVIEW_TTL_DAYS or 7.
    #[arg(long)]
    older_than_days: Option<u32>,
    #[arg(long)] application: Option<String>,
    #[arg(long)] pull_request: Option<i64>,
    #[arg(long)] dry_run: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let days = older_than_days.unwrap_or_else(preview_ttl_days);
    let (count, _) = previews::prune(days, application.as_deref(), pull_request, dry_run)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    if dry_run {
        console.info(format!("{count} preview(s) would be deleted"));
    } else {
        console.info(format!("{count} preview(s) deleted"));
    }

    Ok(())
}

pub async fn prune_previews_scheduled() -> laravel::Result<()> {
    let days = preview_ttl_days();

    if days == 0 {
        return Ok(());
    }

    previews::prune(days, None, None, false)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    Ok(())
}

/// Renew certificates that are missing or close to expiry.
#[command("maintenance:renew-certificates")]
pub async fn renew_certificates(
    /// Renew certificates expiring within this many days.
    #[arg(long, default_value_t = 30)]
    within_days: i64,
    #[arg(long)] dry_run: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    if dry_run {
        console.info(format!(
            "certificates expiring within {within_days} day(s) would be renewed"
        ));
        return Ok(());
    }

    let renewed = certificates::renew_due(within_days)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;
    console.info(format!("{renewed} certificate(s) renewed"));

    Ok(())
}

pub async fn renew_certificates_scheduled() -> laravel::Result<()> {
    certificates::renew_due(30)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    Ok(())
}

/// Delete notification delivery history past retention.
#[command("notifications:prune")]
pub async fn prune_notifications(
    /// Days to keep; defaults to STRATUS_NOTIFICATION_RETENTION_DAYS or 30.
    #[arg(long)]
    older_than_days: Option<u32>,
    #[arg(long)] dry_run: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let days = older_than_days.unwrap_or_else(crate::services::notifications::retention_days);

    if dry_run {
        let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
        let matched = crate::models::NotificationDelivery::query()
            .filter(crate::models::NotificationDelivery::created_at.lt(cutoff))
            .count()
            .await?;
        console.info(format!("{matched} delivery record(s) would be removed"));

        return Ok(());
    }

    let removed = crate::services::notifications::prune(days)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;
    crate::services::audit::record(
        "notification.pruned",
        "notification_delivery",
        "history",
        serde_json::json!({ "days": days, "removed": removed }),
    )
    .await;
    console.info(format!("{removed} delivery record(s) removed"));

    Ok(())
}

pub async fn prune_notifications_scheduled() -> laravel::Result<()> {
    let days = crate::services::notifications::retention_days();
    let removed = crate::services::notifications::prune(days)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;
    crate::services::audit::record(
        "notification.pruned",
        "notification_delivery",
        "history",
        serde_json::json!({ "days": days, "removed": removed }),
    )
    .await;

    Ok(())
}

/// Delete resource and API usage buckets past retention./// Delete resource and API usage buckets past retention.
#[command("usage:prune")]
pub async fn prune_usage(
    /// Days to keep; defaults to STRATUS_USAGE_RETENTION_DAYS or 90.
    #[arg(long)]
    older_than_days: Option<u32>,
    #[arg(long)] dry_run: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let days = older_than_days.unwrap_or_else(usage::retention_days);

    if dry_run {
        let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
        let resources = crate::models::UsageRecord::query()
            .filter(crate::models::UsageRecord::recorded_at.lt(cutoff))
            .count()
            .await?;
        let api = crate::models::ApiUsageRecord::query()
            .filter(crate::models::ApiUsageRecord::period_start.lt(cutoff))
            .count()
            .await?;
        console.info(format!(
            "{resources} resource bucket(s) and {api} API bucket(s) would be removed"
        ));

        return Ok(());
    }

    let (resources, api) = usage::prune(days)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;
    crate::services::audit::record(
        "usage.pruned",
        "usage",
        "buckets",
        serde_json::json!({ "days": days, "resources": resources, "api": api }),
    )
    .await;
    console.info(format!(
        "{resources} resource bucket(s) and {api} API bucket(s) removed"
    ));

    Ok(())
}

pub async fn prune_usage_scheduled() -> laravel::Result<()> {
    let days = usage::retention_days();
    let (resources, api) = usage::prune(days)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;
    crate::services::audit::record(
        "usage.pruned",
        "usage",
        "buckets",
        serde_json::json!({ "days": days, "resources": resources, "api": api }),
    )
    .await;

    Ok(())
}

/// Notify organizations whose token API usage jumped in the last 24 hours./// Notify organizations whose token API usage jumped in the last 24 hours.
#[command("usage:api-spikes")]
pub async fn api_usage_spikes(console: &mut Console) -> laravel::Result<()> {
    let sent = api_usage::send_spike_alerts()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;
    console.info(format!("{sent} organization(s) notified"));

    Ok(())
}

pub async fn api_usage_spikes_scheduled() -> laravel::Result<()> {
    api_usage::send_spike_alerts()
        .await
        .map(|_| ())
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))
}

/// Snapshot live resources into hourly usage buckets.
#[command("usage:collect")]
pub async fn collect_usage(
    #[arg(long, default_value_t = 3600)] period_seconds: i64,
    #[arg(long)] dry_run: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    if dry_run {
        let current = usage::current()
            .await
            .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;
        for record in &current {
            console.info(format!(
                "{} {} {} {}",
                record.subject, record.kind, record.quantity, record.unit
            ));
        }
        console.info(format!("{} live resource(s) would be recorded", current.len()));
        return Ok(());
    }

    let count = usage::collect(period_seconds)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;
    console.info(format!("{count} usage bucket(s) recorded"));

    match usage::send_alerts().await {
        Ok(sent) => console.info(format!("{sent} usage alert(s) sent")),
        Err(error) => console.error(format!("usage alerts failed: {error}")),
    }

    Ok(())
}

pub async fn collect_usage_scheduled() -> laravel::Result<()> {
    usage::collect(3600)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;
    let _ = usage::send_alerts().await;

    Ok(())
}

async fn database_backup_candidates() -> Result<Vec<(String, String)>, String> {
    let namespace = std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string());
    let resources = ResourceTarget::connect(namespace.clone())
        .await
        .map_err(|error| error.to_string())?;
    let backups = BackupTarget::connect(namespace)
        .await
        .map_err(|error| error.to_string())?;
    let mut candidates = Vec::new();

    for database in resources.list_all("Database", "databases").await? {
        let Some(name) = database.get("name").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let latest = backups
            .list(name)
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|backup| backup.get("status").and_then(serde_json::Value::as_str) == Some("succeeded"))
            .filter_map(|backup| {
                backup
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
            })
            .max();

        if let Some(backup) = latest {
            candidates.push((name.to_string(), backup));
        }
    }

    Ok(candidates)
}

/// Restore the latest backup of every database into a scratch database.
#[command("backups:verify")]
pub async fn verify_backups(#[arg(long)] dry_run: bool, console: &mut Console) -> laravel::Result<()> {
    let candidates = database_backup_candidates()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;

    for (database, backup) in &candidates {
        console.info(format!("{database} -> {backup}"));
    }

    if dry_run {
        console.info(format!("{} backup(s) would be verified", candidates.len()));
        return Ok(());
    }

    let namespace = std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string());
    let target = BackupTarget::connect(namespace)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error.to_string()))?;
    let mut verified = 0;
    let mut failed = 0;

    for (database, backup) in candidates {
        match target.verify(&database, &backup).await {
            Ok(result) => {
                verified += 1;
                console.info(format!(
                    "{database}: {backup} verified ({} tables)",
                    result.get("tables").and_then(serde_json::Value::as_i64).unwrap_or(0)
                ));
            }
            Err(error) => {
                failed += 1;
                console.error(format!("{database}: {backup} failed: {error}"));
            }
        }
    }

    console.info(format!("{verified} verified, {failed} failed"));
    Ok(())
}

pub async fn verify_backups_scheduled() -> laravel::Result<()> {
    let candidates = database_backup_candidates()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;
    let namespace = std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string());
    let target = BackupTarget::connect(namespace)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error.to_string()))?;

    for (database, backup) in candidates {
        let _ = target.verify(&database, &backup).await;
    }

    Ok(())
}

/// Recompute queue worker counts from backlog depth.
#[command("queues:autoscale")]
pub async fn autoscale_queues(#[arg(long)] dry_run: bool, console: &mut Console) -> laravel::Result<()> {
    let changes = autoscale::apply(dry_run)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    for change in &changes {
        console.info(format!(
            "{} depth={} workers={} -> {} (min {} max {})",
            change.queue, change.depth, change.workers, change.desired, change.min, change.max
        ));
    }

    console.info(format!(
        "{} queue(s) {}",
        changes.len(),
        if dry_run { "would change" } else { "changed" }
    ));

    Ok(())
}

pub async fn autoscale_queues_scheduled() -> laravel::Result<()> {
    autoscale::apply(false)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    Ok(())
}

fn stale_minutes() -> i64 {
    std::env::var("STRATUS_DEPLOY_STALE_MINUTES")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(30)
}

/// Fail deployments abandoned by a restarted control plane so the active-deploy
/// index does not block the environment forever.
#[command("maintenance:recover-deployments")]
pub async fn recover_deployments(
    /// Minutes without a status update before a deployment is abandoned.
    #[arg(long)]
    older_than_minutes: Option<i64>,
    #[arg(long)] dry_run: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let minutes = older_than_minutes.unwrap_or_else(stale_minutes);
    let cutoff: laravel::time::Timestamp = laravel::now().minus(minutes.minutes()).into();

    let stale = Deployment::query()
        .filter(Deployment::updated_at.lt(cutoff))
        .get()
        .await?
        .into_iter()
        .filter(|deployment| {
            stratus_domain::DeploymentState::parse(&deployment.status).is_some_and(|state| !state.is_terminal())
        })
        .collect::<Vec<_>>();

    if dry_run {
        console.info(format!("{} abandoned deployment(s) would be cancelled", stale.len()));
        return Ok(());
    }

    let mut recovered = 0;

    for mut deployment in stale {
        if deployment.status == "queued"
            && crate::services::approvals::pending_for_deployment(deployment.id)
                .await
                .is_some()
        {
            continue;
        }

        let abandoned = deployment.clone();
        update!(deployment {
            status: stratus_domain::DeploymentState::Cancelled.as_str().to_string(),
            failure_reason: Some("deployment abandoned; the control plane restarted or the job stopped".to_string()),
            finished_at: Some(laravel::now()),
        })
        .await?;
        crate::services::deployment::cleanup_build_artifacts(&abandoned).await;
        recovered += 1;
    }

    console.info(format!("{recovered} abandoned deployment(s) cancelled"));

    Ok(())
}

/// Cancel non-terminal deployments left behind by a control-plane restart.
/// Deployments waiting for a human approval are not abandoned and stay queued.
pub async fn recover_abandoned_on_startup() -> laravel::Result<()> {
    let deployments = Deployment::query().get().await?;
    for mut deployment in deployments {
        if !stratus_domain::DeploymentState::parse(&deployment.status).is_some_and(|state| !state.is_terminal()) {
            continue;
        }
        if deployment.status == "queued"
            && crate::services::approvals::pending_for_deployment(deployment.id)
                .await
                .is_some()
        {
            continue;
        }

        let stale = deployment.clone();
        update!(deployment {
            status: stratus_domain::DeploymentState::Cancelled.as_str().to_string(),
            failure_reason: Some("deployment abandoned; the control plane restarted".to_string()),
            finished_at: Some(laravel::now()),
        })
        .await?;
        crate::services::deployment::cleanup_build_artifacts(&stale).await;
    }

    Ok(())
}

pub async fn recover_deployments_scheduled() -> laravel::Result<()> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(stale_minutes().minutes()).into();

    let stale = Deployment::query()
        .filter(Deployment::updated_at.lt(cutoff))
        .get()
        .await?
        .into_iter()
        .filter(|deployment| {
            stratus_domain::DeploymentState::parse(&deployment.status).is_some_and(|state| !state.is_terminal())
        })
        .collect::<Vec<_>>();

    for mut deployment in stale {
        if deployment.status == "queued"
            && crate::services::approvals::pending_for_deployment(deployment.id)
                .await
                .is_some()
        {
            continue;
        }

        let stale = deployment.clone();
        update!(deployment {
            status: stratus_domain::DeploymentState::Cancelled.as_str().to_string(),
            failure_reason: Some("deployment abandoned; the control plane restarted or the job stopped".to_string()),
            finished_at: Some(laravel::now()),
        })
        .await?;
        crate::services::deployment::cleanup_build_artifacts(&stale).await;
    }

    Ok(())
}

/// Backfill missing TLS certificates for environment, preview, and Reverb hosts.
pub async fn backfill_certificates_scheduled() -> laravel::Result<()> {
    let _ = crate::services::certificates::backfill_routes().await;
    Ok(())
}

/// Send usage threshold alerts now.
#[command("usage:alerts")]
pub async fn usage_alerts(console: &mut Console) -> laravel::Result<()> {
    let sent = usage::send_alerts()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    console.info(format!("{sent} usage alert(s) sent"));

    Ok(())
}

async fn digest() -> laravel::Result<usize> {
    usage::send_digests()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))
}

/// Email a 30-day usage digest to organizations with a notification email.
#[command("usage:digest")]
pub async fn usage_digest(console: &mut Console) -> laravel::Result<()> {
    let sent = digest().await?;
    console.info(format!("{sent} usage digest(s) sent"));

    Ok(())
}

pub async fn usage_digest_scheduled() -> laravel::Result<()> {
    digest().await?;

    Ok(())
}

/// Email organizations whose databases have failed or stale backups.
#[command("backups:alert")]
pub async fn backup_alerts(console: &mut Console) -> laravel::Result<()> {
    let sent = crate::services::backups::send_alerts()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    console.info(format!("{sent} backup alert(s) sent"));

    Ok(())
}

pub async fn backup_alerts_scheduled() -> laravel::Result<()> {
    let _ = crate::services::backups::send_alerts().await;

    Ok(())
}

/// Record one backlog sample for every queue.
#[command("queues:sample")]
pub async fn sample_queue_depths(console: &mut Console) -> laravel::Result<()> {
    let sampled = crate::services::queue_history::sample()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    console.info(format!("{sampled} queue depth sample(s) recorded"));

    Ok(())
}

pub async fn queue_history_sampled() -> laravel::Result<()> {
    let _ = crate::services::queue_history::sample().await;

    Ok(())
}

pub async fn route_traffic_sampled() -> laravel::Result<()> {
    let _ = crate::services::route_traffic::sample().await;

    Ok(())
}

pub async fn canary_analysis_scheduled() -> laravel::Result<()> {
    let _ = crate::services::canary_analysis::run().await;

    Ok(())
}

pub async fn route_alerts_scheduled() -> laravel::Result<()> {
    let _ = crate::services::route_alerts::send_alerts().await;

    Ok(())
}

pub async fn log_drains_scheduled() -> laravel::Result<()> {
    let _ = crate::services::log_drain::drain_all().await;

    Ok(())
}

pub async fn prune_reverbs_scheduled() -> laravel::Result<()> {
    let _ = crate::services::reverb::prune_orphans().await;

    Ok(())
}

pub async fn environment_health_alerts_scheduled() -> laravel::Result<()> {
    let _ = crate::services::environment_health::send_alerts().await;

    Ok(())
}

pub async fn certificate_alerts_scheduled() -> laravel::Result<()> {
    let _ = crate::services::certificate_alerts::send_alerts(None).await;

    Ok(())
}

pub async fn cache_auto_upsize_scheduled() -> laravel::Result<()> {
    let _ = crate::services::cache_upsize::run_all(false).await;

    Ok(())
}

pub async fn audit_subscriptions_scheduled() -> laravel::Result<()> {
    let _ = crate::services::audit_subscriptions::dispatch_all().await;

    Ok(())
}

/// Upload usage and audit CSVs to the export bucket now.
#[command("exports:run")]
pub async fn run_exports(
    /// Report window in days.
    #[arg(long)]
    days: Option<u32>,
    /// Bucket CR name; defaults to STRATUS_EXPORT_BUCKET.
    #[arg(long)]
    bucket: Option<String>,
    console: &mut Console,
) -> laravel::Result<()> {
    match crate::services::exports::run(days.unwrap_or(30), bucket.as_deref()).await {
        Ok(Some(result)) => console.info(format!(
            "uploaded {} and {} ({} audit events)",
            result["usage"].as_str().unwrap_or_default(),
            result["audit"].as_str().unwrap_or_default(),
            result["audit_events"].as_u64().unwrap_or(0)
        )),
        Ok(None) => console.info("no platform bucket configured (STRATUS_EXPORT_BUCKET/--bucket)"),
        Err(error) => {
            return Err(laravel::abort_with(
                laravel::http::StatusCode::SERVICE_UNAVAILABLE,
                error,
            ));
        }
    }

    match crate::services::exports::run_organizations(days.unwrap_or(30)).await {
        Ok(results) => console.info(format!("{} organization usage export(s) uploaded", results.len())),
        Err(error) => {
            return Err(laravel::abort_with(
                laravel::http::StatusCode::SERVICE_UNAVAILABLE,
                error,
            ));
        }
    }

    Ok(())
}

pub async fn exports_uploaded_scheduled() -> laravel::Result<()> {
    let _ = crate::services::exports::run(30, None).await;
    let _ = crate::services::exports::run_organizations(30).await;

    Ok(())
}

/// Send queue backlog alerts now.
#[command("queues:alert")]
pub async fn queue_alerts(console: &mut Console) -> laravel::Result<()> {
    let sent = crate::services::queue_alerts::send_alerts()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    console.info(format!("{sent} queue alert(s) sent"));

    Ok(())
}

pub async fn queue_alerts_scheduled() -> laravel::Result<()> {
    let _ = crate::services::queue_alerts::send_alerts().await;

    Ok(())
}

/// Record readiness samples for every environment.
#[command("environments:health")]
pub async fn sample_environment_health(console: &mut Console) -> laravel::Result<()> {
    let sampled = crate::services::environment_health::sample()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    console.info(format!("{sampled} environment health sample(s) recorded"));

    Ok(())
}

pub async fn environment_health_sampled() -> laravel::Result<()> {
    let _ = crate::services::environment_health::sample().await;

    Ok(())
}

/// Record memory/key samples for every cache.
#[command("caches:sample")]
pub async fn sample_caches(console: &mut Console) -> laravel::Result<()> {
    let sampled = crate::services::cache_history::sample()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    console.info(format!("{sampled} cache stat sample(s) recorded"));

    Ok(())
}

pub async fn cache_stats_sampled() -> laravel::Result<()> {
    let _ = crate::services::cache_history::sample().await;

    Ok(())
}

/// Delete terminal deployment history older than the retention window.
#[command("deployments:prune")]
pub async fn prune_deployments(
    /// Days to keep; defaults to STRATUS_DEPLOYMENT_RETENTION_DAYS or 30.
    #[arg(long)]
    older_than_days: Option<u32>,
    #[arg(long)] dry_run: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let days = older_than_days.unwrap_or_else(crate::services::deployment_retention::retention_days);
    let result = crate::services::deployment_retention::prune(days, dry_run)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    console.info(format!(
        "{} matched, {} deleted, {} latest kept{}",
        result["matched"],
        result["deleted"],
        result["kept_latest"],
        if dry_run { " (dry run)" } else { "" }
    ));

    Ok(())
}

pub async fn prune_deployments_scheduled() -> laravel::Result<()> {
    let days = crate::services::deployment_retention::retention_days();
    let _ = crate::services::deployment_retention::prune(days, false).await;

    Ok(())
}

/// Archive current container logs for every environment (or one).
#[command("logs:archive")]
pub async fn archive_logs(
    /// Restrict the capture to one environment.
    #[arg(long)]
    environment: Option<String>,
    console: &mut Console,
) -> laravel::Result<()> {
    let days = crate::services::log_archive::retention_days();
    if days == 0 {
        console.info("log archiving is disabled (STRATUS_LOG_RETENTION_DAYS=0)");
        return Ok(());
    }

    match environment {
        Some(environment) => {
            let report = crate::services::log_archive::capture(&environment)
                .await
                .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;
            console.info(serde_json::to_string_pretty(&report).unwrap_or_default());
        }
        None => {
            let chunks = crate::services::log_archive::capture_all()
                .await
                .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;
            console.info(format!("archived {chunks} log chunks (retention {days} days)"));
        }
    }

    Ok(())
}

/// Delete archived logs older than the retention window.
#[command("logs:prune")]
pub async fn prune_log_archives(
    /// Days to keep; defaults to STRATUS_LOG_RETENTION_DAYS or 7.
    #[arg(long)]
    older_than_days: Option<u32>,
    console: &mut Console,
) -> laravel::Result<()> {
    let days = older_than_days.unwrap_or_else(crate::services::log_archive::retention_days);
    if days == 0 {
        console.info("log retention is disabled (STRATUS_LOG_RETENTION_DAYS=0)");
        return Ok(());
    }

    let deleted = crate::services::log_archive::prune(days)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;
    console.info(format!("deleted {deleted} log chunks older than {days} days"));

    Ok(())
}

pub async fn archive_logs_scheduled() -> laravel::Result<()> {
    let days = crate::services::log_archive::retention_days();
    if days == 0 {
        return Ok(());
    }

    let chunks = crate::services::log_archive::capture_all()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;
    tracing::info!(chunks, days, "archived environment logs");

    Ok(())
}

pub async fn prune_log_archives_scheduled() -> laravel::Result<()> {
    let days = crate::services::log_archive::retention_days();
    if days == 0 {
        return Ok(());
    }

    let deleted = crate::services::log_archive::prune(days)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;
    tracing::info!(deleted, days, "pruned log archives");

    Ok(())
}

/// Re-seal staged settings, CR env values, and deployment snapshots with the
/// current key. Run after setting a new `STRATUS_SECRET_KEY` and putting the
/// retired key in `STRATUS_SECRET_KEY_PREVIOUS`, then drop the previous key.
#[command("maintenance:reseal-secrets")]
pub async fn reseal_secrets(#[arg(long)] dry_run: bool, console: &mut Console) -> laravel::Result<()> {
    let report = crate::services::secrets_rotation::reseal_all(dry_run)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))?;

    console.info(serde_json::to_string_pretty(&report).unwrap_or_default());

    Ok(())
}

/// Copy retained log chunks to the long-term S3 sink.
#[command("logs:sink")]
pub async fn sink_logs(
    /// Bucket resource name; defaults to STRATUS_LOG_SINK_BUCKET.
    #[arg(long)]
    bucket: Option<String>,
    /// Object key prefix; defaults to STRATUS_LOG_SINK_PREFIX or `logs/`.
    #[arg(long)]
    prefix: Option<String>,
    #[arg(long)] dry_run: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let report = crate::services::log_sink::export(bucket.as_deref(), prefix.as_deref(), dry_run)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;

    console.info(serde_json::to_string_pretty(&report).unwrap_or_default());

    Ok(())
}

pub async fn sink_logs_scheduled() -> laravel::Result<()> {
    let _ = crate::services::log_sink::export(None, None, false).await;

    Ok(())
}

/// Delete sink objects beyond the retention window.
#[command("logs:sink-prune")]
pub async fn prune_log_sink(
    /// Bucket resource name; defaults to STRATUS_LOG_SINK_BUCKET.
    #[arg(long)]
    bucket: Option<String>,
    /// Object key prefix; defaults to STRATUS_LOG_SINK_PREFIX or `logs/`.
    #[arg(long)]
    prefix: Option<String>,
    /// Days to keep; defaults to STRATUS_LOG_SINK_RETENTION_DAYS or 30.
    #[arg(long)]
    older_than_days: Option<u32>,
    #[arg(long)] dry_run: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let report = crate::services::log_sink::prune(bucket.as_deref(), prefix.as_deref(), older_than_days, dry_run)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;

    console.info(serde_json::to_string_pretty(&report).unwrap_or_default());

    Ok(())
}

pub async fn prune_log_sink_scheduled() -> laravel::Result<()> {
    let _ = crate::services::log_sink::prune(None, None, None, false).await;

    Ok(())
}

/// Measure the shared BuildKit cache and clear it when over the limit.
#[command("maintenance:prune-build-cache")]
pub async fn prune_build_cache(#[arg(long)] dry_run: bool, console: &mut Console) -> laravel::Result<()> {
    let report = crate::services::build_cache::prune(dry_run)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;

    console.info(serde_json::to_string_pretty(&report).unwrap_or_default());

    Ok(())
}

pub async fn prune_build_cache_scheduled() -> laravel::Result<()> {
    let _ = crate::services::build_cache::prune(false).await;

    Ok(())
}

pub async fn audit_checkpoint_scheduled() -> laravel::Result<()> {
    crate::services::audit_integrity::checkpoint()
        .await
        .map(|_| ())
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::INTERNAL_SERVER_ERROR, error))
}

/// Refresh ECR registry tokens that are close to expiring.
pub async fn refresh_ecr_registry(dry_run: bool) -> Result<serde_json::Value, String> {
    let namespace = std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string());
    let store = crate::services::secrets::EnvironmentSecrets::connect(namespace)
        .await
        .map_err(|error| error.to_string())?;

    let settings = store.ecr_all().await?;
    let now = crate::services::ecr::now();

    // A deleted environment can leave its registry secrets behind; refresh
    // must not call AWS for it, and the secrets should not outlive the app.
    let mut orphans = Vec::new();
    let mut live = Vec::new();
    for setting in settings {
        let exists = crate::models::Environment::query()
            .filter(crate::models::Environment::slug.eq(setting.environment.clone()))
            .first()
            .await
            .map_err(|error| error.to_string())?
            .is_some();

        if exists {
            live.push(setting);
        } else if !dry_run {
            let _ = store.delete_registry(&setting.environment).await;
            let _ = store.delete_ecr(&setting.environment).await;
            orphans.push(setting.environment);
        } else {
            orphans.push(setting.environment);
        }
    }

    let due = live
        .into_iter()
        .filter(|setting| setting.needs_refresh(now))
        .collect::<Vec<_>>();

    let mut refreshed = Vec::new();
    let mut failed = Vec::new();

    if !dry_run {
        for setting in due {
            match crate::services::ecr::fetch_token(
                &setting.region,
                &setting.access_key_id,
                &setting.secret_access_key,
                setting.session_token.as_deref(),
            )
            .await
            {
                Ok(token) => {
                    if let Err(error) = store
                        .apply_registry(&setting.environment, &setting.server, &token.username, &token.password)
                        .await
                    {
                        let _ = store.set_ecr_error(&setting.environment, &error).await;
                        failed.push(serde_json::json!({ "environment": setting.environment, "error": error }));
                        continue;
                    }

                    let _ = store.set_ecr_expiry(&setting.environment, token.expires_at).await;
                    crate::services::audit::record(
                        "environment.registry_ecr_refreshed",
                        "environment",
                        &setting.environment,
                        serde_json::json!({ "server": setting.server, "expires_at": token.expires_at }),
                    )
                    .await;
                    refreshed.push(serde_json::json!({
                        "environment": setting.environment,
                        "expires_at": token.expires_at,
                    }));
                }
                Err(error) => {
                    let _ = store.set_ecr_error(&setting.environment, &error).await;
                    crate::services::audit::record(
                        "environment.registry_ecr_refresh_failed",
                        "environment",
                        &setting.environment,
                        serde_json::json!({ "server": setting.server, "error": error }),
                    )
                    .await;
                    failed.push(serde_json::json!({ "environment": setting.environment, "error": error }));
                }
            }
        }

        return Ok(serde_json::json!({
            "dry_run": false,
            "refreshed": refreshed,
            "failed": failed,
            "orphans_removed": orphans,
        }));
    }

    let due = due.into_iter().map(|setting| setting.environment).collect::<Vec<_>>();
    Ok(serde_json::json!({
        "dry_run": true,
        "would_refresh": due,
        "orphans": orphans,
    }))
}

pub async fn refresh_ecr_registry_scheduled() -> laravel::Result<()> {
    refresh_ecr_registry(false)
        .await
        .map(|_| ())
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))
}

/// Replicate gateway TLS material to every registered edge.
#[command("maintenance:sync-certificates")]
pub async fn sync_certificates(console: &mut Console) -> laravel::Result<()> {
    let synced = crate::services::certificates::sync_registered()
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;

    console.info(format!("synced certificates to {synced} edge(s)"));

    Ok(())
}

/// Refresh ECR registry tokens now, or print what a refresh would do.
#[command("maintenance:refresh-ecr")]
pub async fn refresh_ecr(#[arg(long)] dry_run: bool, console: &mut Console) -> laravel::Result<()> {
    let report = refresh_ecr_registry(dry_run)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;

    console.info(serde_json::to_string_pretty(&report).unwrap_or_default());

    Ok(())
}
