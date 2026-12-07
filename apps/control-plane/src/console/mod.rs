//! Console commands and schedule.
//!
//! M2 adds: previews cleanup, certificate checks, usage rollups, backup
//! scheduling, and reconciliation nudges.

pub mod maintenance;
pub mod schedule;

use maintenance::{
    autoscale_queues_scheduled, backup_alerts_scheduled, cache_stats_sampled, collect_usage_scheduled,
    environment_health_sampled, exports_uploaded_scheduled, prune_audit_scheduled, prune_deployments_scheduled,
    prune_previews_scheduled, queue_alerts_scheduled, queue_history_sampled, recover_deployments_scheduled,
    renew_certificates_scheduled, usage_digest_scheduled, verify_backups_scheduled,
};

#[laravel::schedule::tasks]
fn schedule(schedule: &mut laravel::schedule::Schedule) {
    schedule.call(prune_audit_scheduled).daily_at("03:00");
    schedule.call(prune_previews_scheduled).daily_at("03:30");
    schedule.call(prune_deployments_scheduled).daily_at("03:15");
    schedule.call(renew_certificates_scheduled).daily_at("03:45");
    schedule.call(autoscale_queues_scheduled).every_minute();
    schedule.call(collect_usage_scheduled).hourly_at(5);
    schedule.call(verify_backups_scheduled).daily_at("04:00");
    schedule.call(backup_alerts_scheduled).daily_at("04:15");
    schedule.call(recover_deployments_scheduled).every_five_minutes();
    schedule.call(queue_history_sampled).every_five_minutes();
    schedule.call(queue_alerts_scheduled).every_five_minutes();
    schedule.call(environment_health_sampled).every_five_minutes();
    schedule.call(cache_stats_sampled).every_five_minutes();
    schedule.call(usage_digest_scheduled).daily_at("09:00");
    schedule.call(exports_uploaded_scheduled).daily_at("05:00");
}
