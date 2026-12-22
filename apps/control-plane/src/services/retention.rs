//! Organization retention tiers and tier-aware pruning.
//!
//! Platform defaults come from `STRATUS_AUDIT_RETENTION_DAYS` and
//! `STRATUS_USAGE_RETENTION_DAYS` (90 days each). Organizations can pick a
//! named tier or override either window explicitly, bounded by
//! `STRATUS_AUDIT_RETENTION_MAX_DAYS` / `STRATUS_USAGE_RETENTION_MAX_DAYS`
//! (365 days each).

use std::collections::BTreeMap;

use laravel::prelude::*;

use crate::models::{ApiUsageRecord, AuditLog, Organization, UsageRecord};
use crate::services::audit_subscriptions::Resolver;

pub const STANDARD_TIER: &str = "standard";
pub const EXTENDED_TIER: &str = "extended";
pub const COMPLIANCE_TIER: &str = "compliance";

pub const TIERS: &[(&str, u32)] = &[(STANDARD_TIER, 30), (EXTENDED_TIER, 90), (COMPLIANCE_TIER, 365)];

fn env_days(name: &str, fallback: u32) -> u32 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|days| *days > 0)
        .unwrap_or(fallback)
}

pub fn platform_audit_default_days() -> u32 {
    env_days("STRATUS_AUDIT_RETENTION_DAYS", 90)
}

pub fn platform_usage_default_days() -> u32 {
    env_days("STRATUS_USAGE_RETENTION_DAYS", 90)
}

pub fn platform_audit_max_days() -> u32 {
    env_days("STRATUS_AUDIT_RETENTION_MAX_DAYS", 365).max(platform_audit_default_days())
}

pub fn platform_usage_max_days() -> u32 {
    env_days("STRATUS_USAGE_RETENTION_MAX_DAYS", 365).max(platform_usage_default_days())
}

pub fn tier_days(name: &str) -> Option<u32> {
    TIERS
        .iter()
        .find(|(tier, _)| *tier == name.trim().to_ascii_lowercase())
        .map(|(_, days)| *days)
}

pub fn valid_tier(name: &str) -> bool {
    tier_days(name).is_some()
}

fn effective_days(override_days: Option<i32>, tier: Option<&str>, default_days: u32, max_days: u32) -> u32 {
    let days = override_days
        .and_then(|days| u32::try_from(days).ok())
        .filter(|days| *days > 0)
        .or_else(|| tier.and_then(tier_days))
        .unwrap_or(default_days);

    days.clamp(1, max_days)
}

pub fn effective_audit_days(organization: &Organization) -> u32 {
    effective_days(
        organization.audit_retention_days,
        organization.retention_tier.as_deref(),
        platform_audit_default_days(),
        platform_audit_max_days(),
    )
}

pub fn effective_usage_days(organization: &Organization) -> u32 {
    effective_days(
        organization.usage_retention_days,
        organization.retention_tier.as_deref(),
        platform_usage_default_days(),
        platform_usage_max_days(),
    )
}

fn cutoff(days: u32) -> laravel::time::Timestamp {
    laravel::now().minus(i64::from(days).days()).into()
}

/// Delete audit events past each organization's effective window. Events that
/// do not belong to an organization use the platform default window.
pub async fn prune_audit() -> Result<u64, String> {
    let organizations = Organization::query().get().await.map_err(|error| error.to_string())?;
    let windows: BTreeMap<i64, u32> = organizations
        .iter()
        .map(|organization| (organization.id, effective_audit_days(organization)))
        .collect();
    let default_days = platform_audit_default_days().min(platform_audit_max_days());
    let min_days = windows
        .values()
        .copied()
        .min()
        .map(|days| days.min(default_days))
        .unwrap_or(default_days);
    let floor_cutoff = cutoff(min_days);
    let resolver = Resolver::load().await.ok();
    let mut deleted = 0_u64;
    let mut cursor = 0_i64;

    loop {
        let batch = AuditLog::query()
            .filter(AuditLog::id.gt(cursor))
            .filter(AuditLog::created_at.lt(floor_cutoff))
            .order_by(AuditLog::id.asc())
            .limit(500)
            .get()
            .await
            .map_err(|error| error.to_string())?;
        let Some(last) = batch.last().map(|event| event.id) else {
            break;
        };
        let count = batch.len();
        let mut ids = Vec::new();
        for event in &batch {
            let days = resolver
                .as_ref()
                .and_then(|resolver| resolver.organization_for_event(event))
                .and_then(|organization_id| windows.get(&organization_id).copied())
                .unwrap_or(default_days);
            if event.created_at < cutoff(days) {
                ids.push(event.id);
            }
        }
        if !ids.is_empty() {
            deleted += AuditLog::query()
                .filter(AuditLog::id.is_in(ids))
                .delete()
                .await
                .map_err(|error| error.to_string())?;
        }
        cursor = last;
        if count < 500 {
            break;
        }
    }

    Ok(deleted)
}

/// Delete resource and API usage buckets past each organization's effective
/// usage window. Unattributed API buckets use the platform default window.
pub async fn prune_usage() -> Result<(u64, u64), String> {
    let organizations = Organization::query().get().await.map_err(|error| error.to_string())?;
    let default_days = platform_usage_default_days().min(platform_usage_max_days());
    let mut resources = 0_u64;
    let mut api = 0_u64;
    let mut organization_ids = Vec::new();

    for organization in organizations {
        organization_ids.push(organization.id);
        let days = effective_usage_days(&organization);
        let cutoff = cutoff(days);
        resources += UsageRecord::query()
            .filter(UsageRecord::organization_id.eq(organization.id))
            .filter(UsageRecord::recorded_at.lt(cutoff))
            .delete()
            .await
            .map_err(|error| error.to_string())?;
        api += ApiUsageRecord::query()
            .filter(ApiUsageRecord::organization_id.eq(Some(organization.id)))
            .filter(ApiUsageRecord::period_start.lt(cutoff))
            .delete()
            .await
            .map_err(|error| error.to_string())?;
    }

    let default_cutoff = cutoff(default_days);
    api += ApiUsageRecord::query()
        .filter(ApiUsageRecord::organization_id.is_null())
        .filter(ApiUsageRecord::period_start.lt(default_cutoff))
        .delete()
        .await
        .map_err(|error| error.to_string())?;
    if organization_ids.is_empty() {
        resources += UsageRecord::query()
            .filter(UsageRecord::recorded_at.lt(default_cutoff))
            .delete()
            .await
            .map_err(|error| error.to_string())?;
        api += ApiUsageRecord::query()
            .filter(ApiUsageRecord::organization_id.is_not_null())
            .filter(ApiUsageRecord::period_start.lt(default_cutoff))
            .delete()
            .await
            .map_err(|error| error.to_string())?;
    } else {
        resources += UsageRecord::query()
            .filter(UsageRecord::organization_id.is_not_in(organization_ids.clone()))
            .filter(UsageRecord::recorded_at.lt(default_cutoff))
            .delete()
            .await
            .map_err(|error| error.to_string())?;
        api += ApiUsageRecord::query()
            .filter(ApiUsageRecord::organization_id.is_not_null())
            .filter(ApiUsageRecord::organization_id.is_not_in(organization_ids))
            .filter(ApiUsageRecord::period_start.lt(default_cutoff))
            .delete()
            .await
            .map_err(|error| error.to_string())?;
    }

    Ok((resources, api))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiers_map_to_days() {
        assert_eq!(tier_days("standard"), Some(30));
        assert_eq!(tier_days("extended"), Some(90));
        assert_eq!(tier_days("compliance"), Some(365));
        assert_eq!(tier_days(" COMPLIANCE "), Some(365));
        assert_eq!(tier_days("unknown"), None);
        assert!(valid_tier("standard"));
        assert!(!valid_tier("forever"));
    }

    #[test]
    fn explicit_overrides_beat_the_tier() {
        assert_eq!(effective_days(Some(14), Some("compliance"), 90, 365), 14);
        assert_eq!(effective_days(Some(21), Some("compliance"), 90, 365), 21);
    }

    #[test]
    fn tiers_and_defaults_apply_when_no_override_exists() {
        assert_eq!(effective_days(None, Some("standard"), 90, 365), 30);
        assert_eq!(effective_days(None, Some("extended"), 90, 365), 90);
        assert_eq!(effective_days(None, None, 90, 365), 90);
        assert_eq!(effective_days(None, Some("unknown"), 90, 365), 90);
        assert_eq!(effective_days(Some(0), None, 90, 365), 90);
    }

    #[test]
    fn effective_windows_are_capped_by_the_platform_max() {
        assert_eq!(effective_days(Some(9_000), Some("compliance"), 90, 365), 365);
        assert_eq!(effective_days(None, Some("compliance"), 90, 180), 180);
        assert_eq!(effective_days(None, Some("standard"), 90, 30), 30);
    }
}
