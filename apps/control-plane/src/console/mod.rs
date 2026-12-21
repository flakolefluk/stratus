//! Console commands and schedule.
//!
//! M2 adds: previews cleanup, certificate checks, usage rollups, backup
//! scheduling, and reconciliation nudges.

pub mod maintenance;
pub mod schedule;
pub mod tracking;

#[laravel::schedule::tasks]
fn schedule(schedule: &mut laravel::schedule::Schedule) {
    schedule.call(tracking::prune_audit).daily_at("03:00");
    schedule.call(tracking::audit_checkpoint).daily_at("03:02");
    schedule.call(tracking::prune_idempotency).daily_at("03:05");
    schedule.call(tracking::prune_previews).daily_at("03:30");
    schedule.call(tracking::prune_deployments).daily_at("03:15");
    schedule.call(tracking::renew_certificates).daily_at("03:45");
    schedule.call(tracking::certificate_alerts).daily_at("04:30");
    schedule.call(tracking::token_expiry_alerts).daily_at("04:45");
    schedule.call(tracking::approval_reminders).daily_at("08:30");
    schedule.call(tracking::domain_verification).daily_at("05:30");
    schedule.call(tracking::domain_pending_alerts).daily_at("05:45");
    schedule.call(tracking::autoscale_queues).every_minute();
    schedule.call(tracking::collect_usage).hourly_at(5);
    schedule.call(tracking::api_usage_spikes).hourly_at(20);
    schedule.call(tracking::prune_usage).daily_at("04:10");
    schedule.call(tracking::prune_notifications).daily_at("04:15");
    schedule.call(tracking::verify_backups).daily_at("04:00");
    schedule.call(tracking::backup_alerts).daily_at("04:15");
    schedule.call(tracking::expire_approvals).every_five_minutes();
    schedule.call(tracking::prune_token_rotations).daily_at("04:05");
    schedule.call(tracking::recover_deployments).every_five_minutes();
    schedule.call(tracking::queue_history).every_five_minutes();
    schedule.call(tracking::route_traffic).every_five_minutes();
    schedule.call(tracking::route_alerts).every_five_minutes();
    schedule.call(tracking::backfill_certificates).every_five_minutes();
    schedule.call(tracking::canary_analysis).every_minute();
    schedule.call(tracking::log_drains).every_minute();
    schedule.call(tracking::audit_subscriptions).every_five_minutes();
    schedule.call(tracking::queue_alerts).every_five_minutes();
    schedule.call(tracking::environment_health).every_five_minutes();
    schedule.call(tracking::environment_health_alerts).every_five_minutes();
    schedule.call(tracking::prune_reverbs).hourly_at(20);
    schedule.call(tracking::cache_stats).every_five_minutes();
    schedule.call(tracking::cache_auto_upsize).every_five_minutes();
    schedule.call(tracking::usage_digest).daily_at("09:00");
    schedule.call(tracking::export_csvs).daily_at("05:00");
    schedule.call(tracking::prune_registry).daily_at("04:55");
    schedule.call(tracking::registry_ecr_refresh).hourly_at(35);
    schedule.call(tracking::archive_logs).hourly_at(15);
    schedule.call(tracking::prune_log_archives).daily_at("03:55");
    schedule.call(tracking::log_sink).hourly_at(50);
    schedule.call(tracking::prune_log_sink).daily_at("03:58");
    schedule.call(tracking::prune_build_cache).daily_at("04:10");
}
