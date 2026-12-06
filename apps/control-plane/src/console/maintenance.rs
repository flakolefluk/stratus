//! Scheduled/console maintenance tasks.

use laravel::console::{Console, command};
use laravel::prelude::*;

use crate::models::AuditLog;
use crate::services::{autoscale, certificates, previews, usage};

fn retention_days() -> u32 {
    std::env::var("STRATUS_AUDIT_RETENTION_DAYS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(90)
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

pub async fn prune_audit_scheduled() -> laravel::Result<()> {
    let days = retention_days();

    if days == 0 {
        return Ok(());
    }

    AuditLog::query()
        .filter(AuditLog::created_at.lt(cutoff(days)))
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

    Ok(())
}

pub async fn collect_usage_scheduled() -> laravel::Result<()> {
    usage::collect(3600)
        .await
        .map_err(|error| laravel::abort_with(laravel::http::StatusCode::SERVICE_UNAVAILABLE, error))?;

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
