//! Organization quotas.
//!
//! `None` means unlimited; every check counts current rows/resources before a
//! create operation.

use laravel::prelude::*;

use crate::models::{Application, Environment, Organization, Preview, UsageRecord};
use crate::services::resources::ResourceTarget;

pub async fn enforce_applications(organization_id: i64) -> Result<(), String> {
    let Some(organization) = find(organization_id).await? else {
        return Err("organization not found".to_string());
    };
    let Some(limit) = organization.max_applications else {
        return Ok(());
    };

    let count = Application::query()
        .filter(Application::organization_id.eq(organization_id))
        .count()
        .await
        .map_err(|error| error.to_string())?;

    if count >= limit as u64 {
        return Err(format!(
            "organization `{}` allows at most {limit} applications",
            organization.slug
        ));
    }

    Ok(())
}

pub async fn enforce_environments(application: &Application) -> Result<(), String> {
    let Some(organization) = find(application.organization_id).await? else {
        return Ok(());
    };
    let Some(limit) = organization.max_environments else {
        return Ok(());
    };

    let count = Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .count()
        .await
        .map_err(|error| error.to_string())?;

    if count >= limit as u64 {
        return Err(format!(
            "organization `{}` allows at most {limit} environments per application",
            organization.slug
        ));
    }

    Ok(())
}

pub async fn enforce_previews(application: &Application) -> Result<(), String> {
    let Some(organization) = find(application.organization_id).await? else {
        return Ok(());
    };
    let Some(limit) = organization.max_previews else {
        return Ok(());
    };

    let count = Preview::query()
        .filter(Preview::application_id.eq(application.id))
        .count()
        .await
        .map_err(|error| error.to_string())?;

    if count >= limit as u64 {
        return Err(format!(
            "organization `{}` allows at most {limit} previews per application",
            organization.slug
        ));
    }

    Ok(())
}

pub async fn enforce_resources(application: &Application, kind: &str) -> Result<(), String> {
    let Some(organization) = find(application.organization_id).await? else {
        return Ok(());
    };

    let (limit, label, plural) = match kind {
        "Database" => (organization.max_databases, "databases", "databases"),
        "Cache" => (organization.max_caches, "caches", "caches"),
        "Queue" => (organization.max_queues, "queues", "queues"),
        _ => return Ok(()),
    };

    let Some(limit) = limit else {
        return Ok(());
    };

    let resources =
        ResourceTarget::connect(std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string()))
            .await
            .map_err(|error| error.to_string())?;

    let apps = Application::query()
        .filter(Application::organization_id.eq(organization.id))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let mut count = 0;
    for app in apps {
        count += resources
            .list(kind, plural, &app.slug)
            .await
            .map(|items| items.len())
            .unwrap_or(0);
    }

    if count >= limit as usize {
        return Err(format!(
            "organization `{}` allows at most {limit} {label}",
            organization.slug
        ));
    }

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageKind {
    Compute,
    Database,
    Cache,
    Queue,
}

impl UsageKind {
    fn parts(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Compute => ("compute", "replica_seconds", "max_compute_seconds", "compute seconds"),
            Self::Database => (
                "database",
                "gib_seconds",
                "max_database_gib_seconds",
                "database GiB-seconds",
            ),
            Self::Cache => ("cache", "mib_seconds", "max_cache_mib_seconds", "cache MiB-seconds"),
            Self::Queue => (
                "queue",
                "worker_seconds",
                "max_queue_worker_seconds",
                "queue worker-seconds",
            ),
        }
    }

    fn limit(self, organization: &Organization) -> Option<i64> {
        match self {
            Self::Compute => organization.max_compute_seconds,
            Self::Database => organization.max_database_gib_seconds,
            Self::Cache => organization.max_cache_mib_seconds,
            Self::Queue => organization.max_queue_worker_seconds,
        }
    }
}

/// Block an action once rolling 30-day metered usage reaches the cap.
pub async fn enforce_usage(application: &Application, kind: UsageKind) -> Result<(), String> {
    let Some(organization) = find(application.organization_id).await? else {
        return Ok(());
    };
    let Some(limit) = kind.limit(&organization) else {
        return Ok(());
    };

    let (record_kind, unit, _, label) = kind.parts();
    let since: laravel::time::Timestamp = laravel::now().minus(30.days()).into();
    let records = UsageRecord::query()
        .filter(UsageRecord::organization_id.eq(organization.id))
        .filter(UsageRecord::kind.eq(record_kind.to_string()))
        .filter(UsageRecord::unit.eq(unit.to_string()))
        .filter(UsageRecord::recorded_at.ge(since))
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let used: f64 = records.iter().map(|record| record.quantity).sum::<f64>().max(0.0);

    if used >= limit as f64 {
        return Err(format!(
            "organization `{}` reached its {limit} {label} limit for the last 30 days (used {used:.0})",
            organization.slug
        ));
    }

    Ok(())
}

/// Usage and caps for every metered kind, for the organization overview.
pub async fn usage_summary(organization_id: i64) -> Result<Vec<serde_json::Value>, String> {
    let Some(organization) = find(organization_id).await? else {
        return Ok(Vec::new());
    };
    let since: laravel::time::Timestamp = laravel::now().minus(30.days()).into();
    let records = UsageRecord::query()
        .filter(UsageRecord::organization_id.eq(organization_id))
        .filter(UsageRecord::recorded_at.ge(since))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let mut rows = Vec::new();
    for kind in [
        UsageKind::Compute,
        UsageKind::Database,
        UsageKind::Cache,
        UsageKind::Queue,
    ] {
        let (record_kind, unit, _, label) = kind.parts();
        let used: f64 = records
            .iter()
            .filter(|record| record.kind == record_kind && record.unit == unit)
            .map(|record| record.quantity)
            .sum::<f64>()
            .max(0.0);
        let limit = kind.limit(&organization);
        rows.push(serde_json::json!({
            "kind": record_kind,
            "unit": unit,
            "label": label,
            "used": used,
            "limit": limit,
            "percent": limit.map(|limit| if limit > 0 { (used / limit as f64) * 100.0 } else { 100.0 }),
        }));
    }

    Ok(rows)
}

async fn find(organization_id: i64) -> Result<Option<Organization>, String> {
    Organization::query()
        .filter(Organization::id.eq(organization_id))
        .first()
        .await
        .map_err(|error| error.to_string())
}
