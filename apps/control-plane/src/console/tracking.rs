//! Records scheduled task runs and exposes tracked wrappers for the schedule.

use std::future::Future;

use laravel::model::create;
use laravel::prelude::*;

use crate::models::ScheduledTaskRun;
use crate::services::exports as export_service;

/// Run `future`, recording its outcome and pruning runs older than 7 days.
pub async fn track<F>(task: &str, future: F) -> laravel::Result<()>
where
    F: Future<Output = laravel::Result<()>>,
{
    let started = laravel::now();
    let result = crate::services::audit::with_actor(format!("system:{task}"), future).await;
    let finished = laravel::now();
    let (status, error) = match &result {
        Ok(()) => ("succeeded", None),
        Err(error) => ("failed", Some(error.to_string())),
    };

    let cutoff: laravel::time::Timestamp = finished.clone().minus(7.days()).into();
    let _ = create!(ScheduledTaskRun {
        task: task.to_string(),
        status: status.to_string(),
        started_at: started,
        finished_at: Some(finished),
        error,
    })
    .await;
    let _ = ScheduledTaskRun::query()
        .filter(ScheduledTaskRun::started_at.lt(cutoff))
        .delete()
        .await;

    result
}

pub async fn archive_logs() -> laravel::Result<()> {
    track("archive_logs", super::maintenance::archive_logs_scheduled()).await
}

pub async fn prune_log_archives() -> laravel::Result<()> {
    track("prune_log_archives", super::maintenance::prune_log_archives_scheduled()).await
}

pub async fn log_sink() -> laravel::Result<()> {
    track("log_sink", super::maintenance::sink_logs_scheduled()).await
}

pub async fn prune_log_sink() -> laravel::Result<()> {
    track("prune_log_sink", super::maintenance::prune_log_sink_scheduled()).await
}

pub async fn prune_build_cache() -> laravel::Result<()> {
    track("prune_build_cache", super::maintenance::prune_build_cache_scheduled()).await
}

pub async fn prune_audit() -> laravel::Result<()> {
    track("prune_audit", super::maintenance::prune_audit_scheduled()).await
}

pub async fn audit_checkpoint() -> laravel::Result<()> {
    track("audit_checkpoint", super::maintenance::audit_checkpoint_scheduled()).await
}

pub async fn prune_registry() -> laravel::Result<()> {
    track("prune_registry", super::maintenance::prune_registry_scheduled()).await
}

pub async fn prune_idempotency() -> laravel::Result<()> {
    track("prune_idempotency", super::maintenance::prune_idempotency_scheduled()).await
}

pub async fn approval_reminders() -> laravel::Result<()> {
    track("approval_reminders", super::maintenance::approval_reminders_scheduled()).await
}

pub async fn expire_approvals() -> laravel::Result<()> {
    track("expire_approvals", super::maintenance::expire_approvals_scheduled()).await
}

pub async fn prune_token_rotations() -> laravel::Result<()> {
    track(
        "prune_token_rotations",
        super::maintenance::prune_token_rotations_scheduled(),
    )
    .await
}

pub async fn domain_pending_alerts() -> laravel::Result<()> {
    track(
        "domain_pending_alerts",
        super::maintenance::domain_pending_alerts_scheduled(),
    )
    .await
}

pub async fn domain_verification() -> laravel::Result<()> {
    track(
        "domain_verification",
        super::maintenance::domain_verification_scheduled(),
    )
    .await
}

pub async fn token_expiry_alerts() -> laravel::Result<()> {
    track(
        "token_expiry_alerts",
        super::maintenance::token_expiry_alerts_scheduled(),
    )
    .await
}

pub async fn prune_previews() -> laravel::Result<()> {
    track("prune_previews", super::maintenance::prune_previews_scheduled()).await
}

pub async fn prune_deployments() -> laravel::Result<()> {
    track("prune_deployments", super::maintenance::prune_deployments_scheduled()).await
}

pub async fn renew_certificates() -> laravel::Result<()> {
    track("renew_certificates", super::maintenance::renew_certificates_scheduled()).await
}

pub async fn autoscale_queues() -> laravel::Result<()> {
    track("autoscale_queues", super::maintenance::autoscale_queues_scheduled()).await
}

pub async fn prune_notifications() -> laravel::Result<()> {
    track(
        "prune_notifications",
        super::maintenance::prune_notifications_scheduled(),
    )
    .await
}

pub async fn prune_usage() -> laravel::Result<()> {
    track("prune_usage", super::maintenance::prune_usage_scheduled()).await
}

pub async fn api_usage_spikes() -> laravel::Result<()> {
    track("api_usage_spikes", super::maintenance::api_usage_spikes_scheduled()).await
}

pub async fn collect_usage() -> laravel::Result<()> {
    track("collect_usage", super::maintenance::collect_usage_scheduled()).await
}

pub async fn verify_backups() -> laravel::Result<()> {
    track("verify_backups", super::maintenance::verify_backups_scheduled()).await
}

pub async fn backup_alerts() -> laravel::Result<()> {
    track("backup_alerts", super::maintenance::backup_alerts_scheduled()).await
}

pub async fn recover_deployments() -> laravel::Result<()> {
    track(
        "recover_deployments",
        super::maintenance::recover_deployments_scheduled(),
    )
    .await
}

pub async fn queue_history() -> laravel::Result<()> {
    track("queue_history", super::maintenance::queue_history_sampled()).await
}

pub async fn route_traffic() -> laravel::Result<()> {
    track("route_traffic", super::maintenance::route_traffic_sampled()).await
}

pub async fn canary_analysis() -> laravel::Result<()> {
    track("canary_analysis", super::maintenance::canary_analysis_scheduled()).await
}

pub async fn route_alerts() -> laravel::Result<()> {
    track("route_alerts", super::maintenance::route_alerts_scheduled()).await
}

pub async fn backfill_certificates() -> laravel::Result<()> {
    track(
        "backfill_certificates",
        super::maintenance::backfill_certificates_scheduled(),
    )
    .await
}

pub async fn log_drains() -> laravel::Result<()> {
    track("log_drains", super::maintenance::log_drains_scheduled()).await
}

pub async fn prune_reverbs() -> laravel::Result<()> {
    track("prune_reverbs", super::maintenance::prune_reverbs_scheduled()).await
}

pub async fn environment_health_alerts() -> laravel::Result<()> {
    track(
        "environment_health_alerts",
        super::maintenance::environment_health_alerts_scheduled(),
    )
    .await
}

pub async fn certificate_alerts() -> laravel::Result<()> {
    track("certificate_alerts", super::maintenance::certificate_alerts_scheduled()).await
}

pub async fn cache_auto_upsize() -> laravel::Result<()> {
    track("cache_auto_upsize", super::maintenance::cache_auto_upsize_scheduled()).await
}

pub async fn audit_subscriptions() -> laravel::Result<()> {
    track(
        "audit_subscriptions",
        super::maintenance::audit_subscriptions_scheduled(),
    )
    .await
}

pub async fn queue_alerts() -> laravel::Result<()> {
    track("queue_alerts", super::maintenance::queue_alerts_scheduled()).await
}

pub async fn environment_health() -> laravel::Result<()> {
    track("environment_health", super::maintenance::environment_health_sampled()).await
}

pub async fn cache_stats() -> laravel::Result<()> {
    track("cache_stats", super::maintenance::cache_stats_sampled()).await
}

pub async fn usage_digest() -> laravel::Result<()> {
    track("usage_digest", super::maintenance::usage_digest_scheduled()).await
}

pub async fn export_csvs() -> laravel::Result<()> {
    track("exports", async {
        let _ = export_service::run(30, None).await;
        let _ = export_service::run_organizations(30).await;
        Ok(())
    })
    .await
}

pub async fn registry_ecr_refresh() -> laravel::Result<()> {
    track(
        "registry_ecr_refresh",
        super::maintenance::refresh_ecr_registry_scheduled(),
    )
    .await
}
