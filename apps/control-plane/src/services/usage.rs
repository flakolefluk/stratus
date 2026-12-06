//! Hourly usage metering.
//!
//! The scheduler snapshots live replica counts, storage, cache size, and worker
//! counts into `usage_records`. Reports sum those buckets; `current()` reads the
//! CRs directly for a live view.

use std::collections::BTreeMap;

use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::Value;

use crate::models::{Application, Organization, UsageRecord};
use crate::services::resources::ResourceTarget;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageTotal {
    pub kind: String,
    pub unit: String,
    pub quantity: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApplicationUsage {
    pub application: String,
    pub organization_id: i64,
    pub totals: Vec<UsageTotal>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageReport {
    pub days: u32,
    pub records: usize,
    pub totals: Vec<UsageTotal>,
    pub applications: Vec<ApplicationUsage>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CurrentUsage {
    pub application: String,
    pub organization_id: i64,
    pub subject: String,
    pub kind: String,
    pub quantity: f64,
    pub unit: String,
}

fn spec_number(spec: &Value, key: &str, fallback: f64) -> f64 {
    spec.get(key).and_then(Value::as_f64).unwrap_or(fallback)
}

fn spec_string(spec: &Value, key: &str) -> Option<String> {
    spec.get(key).and_then(Value::as_str).map(str::to_string)
}

fn application_index(applications: &[Application]) -> BTreeMap<String, &Application> {
    applications
        .iter()
        .map(|application| (application.slug.clone(), application))
        .collect()
}

/// Snapshot the live resources into the current hour's usage buckets.
pub async fn collect(period_seconds: i64) -> Result<usize, String> {
    let target = ResourceTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let applications = Application::query().get().await.map_err(|error| error.to_string())?;
    let applications = application_index(&applications);
    let recorded_at = laravel::now()
        .round(laravel::time::Unit::Hour)
        .unwrap_or_else(|_| laravel::now());
    let period = period_seconds.max(1) as f64;

    let mut rows: Vec<(String, String, f64, String, i64, Option<i64>)> = Vec::new();

    for environment in target.list_all("Environment", "environments").await? {
        let Some(name) = environment.get("name").and_then(Value::as_str) else {
            continue;
        };
        let spec = environment.get("spec").cloned().unwrap_or(Value::Null);
        let Some(application_slug) = spec_string(&spec, "application") else {
            continue;
        };
        let Some(application) = applications.get(&application_slug) else {
            continue;
        };

        let replicas = spec_number(&spec, "replicas", 1.0);
        rows.push((
            format!("environment/{name}"),
            "compute".to_string(),
            replicas * period,
            "replica_seconds".to_string(),
            application.organization_id,
            Some(application.id),
        ));

        if spec.get("scheduler").and_then(Value::as_bool).unwrap_or(false) {
            rows.push((
                format!("scheduler/{name}"),
                "scheduler".to_string(),
                period,
                "cronjob_seconds".to_string(),
                application.organization_id,
                Some(application.id),
            ));
        }
    }

    for database in target.list_all("Database", "databases").await? {
        let Some(name) = database.get("name").and_then(Value::as_str) else {
            continue;
        };
        let spec = database.get("spec").cloned().unwrap_or(Value::Null);
        let Some(application) = spec_string(&spec, "application").and_then(|slug| applications.get(&slug).copied())
        else {
            continue;
        };

        rows.push((
            format!("database/{name}"),
            "database".to_string(),
            spec_number(&spec, "storageGb", 1.0) * period,
            "gib_seconds".to_string(),
            application.organization_id,
            Some(application.id),
        ));
    }

    for cache in target.list_all("Cache", "caches").await? {
        let Some(name) = cache.get("name").and_then(Value::as_str) else {
            continue;
        };
        let spec = cache.get("spec").cloned().unwrap_or(Value::Null);
        let Some(application) = spec_string(&spec, "application").and_then(|slug| applications.get(&slug).copied())
        else {
            continue;
        };

        rows.push((
            format!("cache/{name}"),
            "cache".to_string(),
            spec_number(&spec, "sizeMb", 256.0) * period,
            "mib_seconds".to_string(),
            application.organization_id,
            Some(application.id),
        ));
    }

    for queue in target.list_all("Queue", "queues").await? {
        let Some(name) = queue.get("name").and_then(Value::as_str) else {
            continue;
        };
        let spec = queue.get("spec").cloned().unwrap_or(Value::Null);
        let Some(application) = spec_string(&spec, "application").and_then(|slug| applications.get(&slug).copied())
        else {
            continue;
        };

        let workers = spec_number(&spec, "desiredWorkers", spec_number(&spec, "maxWorkers", 1.0));
        rows.push((
            format!("queue/{name}"),
            "queue".to_string(),
            workers * period,
            "worker_seconds".to_string(),
            application.organization_id,
            Some(application.id),
        ));
    }

    for (subject, kind, quantity, unit, organization_id, application_id) in &rows {
        if let Some(mut existing) = UsageRecord::query()
            .filter(UsageRecord::subject.eq(subject.clone()))
            .filter(UsageRecord::kind.eq(kind.clone()))
            .filter(UsageRecord::recorded_at.eq(recorded_at.clone()))
            .first()
            .await
            .map_err(|error| error.to_string())?
        {
            update!(existing {
                quantity: *quantity,
                unit: unit.clone(),
                organization_id: *organization_id,
                application_id: *application_id,
            })
            .await
            .map_err(|error| error.to_string())?;
        } else {
            create!(UsageRecord {
                organization_id: *organization_id,
                application_id: *application_id,
                subject: subject.clone(),
                kind: kind.clone(),
                quantity: *quantity,
                unit: unit.clone(),
                recorded_at: recorded_at.clone(),
            })
            .await
            .map_err(|error| error.to_string())?;
        }
    }

    Ok(rows.len())
}

/// Sum stored buckets for the last `days`, optionally filtered to one
/// organization or to the organizations a dashboard user belongs to.
pub async fn report(
    days: u32,
    organization_id: Option<i64>,
    allowed_organizations: Option<Vec<i64>>,
) -> Result<UsageReport, String> {
    let since = laravel::now().minus(i64::from(days.max(1)).days());
    let records = UsageRecord::query()
        .filter(UsageRecord::recorded_at.ge(since))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let mut totals: BTreeMap<(String, String), f64> = BTreeMap::new();
    let mut applications: BTreeMap<i64, (String, BTreeMap<(String, String), f64>)> = BTreeMap::new();
    let mut counted = 0;

    for record in records {
        if let Some(organization) = organization_id
            && record.organization_id != organization
        {
            continue;
        }
        if let Some(allowed) = &allowed_organizations
            && !allowed.contains(&record.organization_id)
        {
            continue;
        }

        counted += 1;
        *totals.entry((record.kind.clone(), record.unit.clone())).or_default() += record.quantity;

        if let Some(application_id) = record.application_id {
            let application = Application::query()
                .filter(Application::id.eq(application_id))
                .first()
                .await
                .map_err(|error| error.to_string())?;
            let name = application
                .map(|application| application.slug)
                .unwrap_or_else(|| format!("application-{application_id}"));

            let entry = applications
                .entry(application_id)
                .or_insert_with(|| (name.clone(), BTreeMap::new()));
            *entry.1.entry((record.kind.clone(), record.unit.clone())).or_default() += record.quantity;
        }
    }

    Ok(UsageReport {
        days: days.max(1),
        records: counted,
        totals: totals
            .into_iter()
            .map(|((kind, unit), quantity)| UsageTotal { kind, unit, quantity })
            .collect(),
        applications: applications
            .into_iter()
            .map(|(organization_id, (application, totals))| ApplicationUsage {
                application,
                organization_id,
                totals: totals
                    .into_iter()
                    .map(|((kind, unit), quantity)| UsageTotal { kind, unit, quantity })
                    .collect(),
            })
            .collect(),
    })
}

/// Live usage derived directly from the CRs.
pub async fn current() -> Result<Vec<CurrentUsage>, String> {
    let target = ResourceTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let applications = Application::query().get().await.map_err(|error| error.to_string())?;
    let applications = application_index(&applications);
    let mut usage = Vec::new();

    let organization_of = |slug: &str| applications.get(slug).map(|application| application.organization_id);

    for environment in target.list_all("Environment", "environments").await? {
        let Some(name) = environment.get("name").and_then(Value::as_str) else {
            continue;
        };
        let spec = environment.get("spec").cloned().unwrap_or(Value::Null);
        let Some(application) = spec_string(&spec, "application") else {
            continue;
        };
        let Some(organization_id) = organization_of(&application) else {
            continue;
        };

        usage.push(CurrentUsage {
            application: application.clone(),
            organization_id,
            subject: format!("environment/{name}"),
            kind: "compute".to_string(),
            quantity: spec_number(&spec, "replicas", 1.0),
            unit: "replicas".to_string(),
        });

        if spec.get("scheduler").and_then(Value::as_bool).unwrap_or(false) {
            usage.push(CurrentUsage {
                application,
                organization_id,
                subject: format!("scheduler/{name}"),
                kind: "scheduler".to_string(),
                quantity: 1.0,
                unit: "cronjob".to_string(),
            });
        }
    }

    for database in target.list_all("Database", "databases").await? {
        let Some(name) = database.get("name").and_then(Value::as_str) else {
            continue;
        };
        let spec = database.get("spec").cloned().unwrap_or(Value::Null);
        let Some(application) = spec_string(&spec, "application") else {
            continue;
        };
        let Some(organization_id) = organization_of(&application) else {
            continue;
        };

        usage.push(CurrentUsage {
            application,
            organization_id,
            subject: format!("database/{name}"),
            kind: "database".to_string(),
            quantity: spec_number(&spec, "storageGb", 1.0),
            unit: "gib".to_string(),
        });
    }

    for cache in target.list_all("Cache", "caches").await? {
        let Some(name) = cache.get("name").and_then(Value::as_str) else {
            continue;
        };
        let spec = cache.get("spec").cloned().unwrap_or(Value::Null);
        let Some(application) = spec_string(&spec, "application") else {
            continue;
        };
        let Some(organization_id) = organization_of(&application) else {
            continue;
        };

        usage.push(CurrentUsage {
            application,
            organization_id,
            subject: format!("cache/{name}"),
            kind: "cache".to_string(),
            quantity: spec_number(&spec, "sizeMb", 256.0),
            unit: "mib".to_string(),
        });
    }

    for queue in target.list_all("Queue", "queues").await? {
        let Some(name) = queue.get("name").and_then(Value::as_str) else {
            continue;
        };
        let spec = queue.get("spec").cloned().unwrap_or(Value::Null);
        let Some(application) = spec_string(&spec, "application") else {
            continue;
        };
        let Some(organization_id) = organization_of(&application) else {
            continue;
        };

        usage.push(CurrentUsage {
            application,
            organization_id,
            subject: format!("queue/{name}"),
            kind: "queue".to_string(),
            quantity: spec_number(&spec, "desiredWorkers", spec_number(&spec, "maxWorkers", 1.0)),
            unit: "workers".to_string(),
        });
    }

    Ok(usage)
}

pub async fn organization_for(slug: &str) -> Result<Option<Organization>, String> {
    Organization::query()
        .filter(Organization::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())
}
