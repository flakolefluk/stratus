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

use crate::models::{ApiUsageRecord, Application, Organization, UsageRecord};

type UsageTotals = BTreeMap<(String, String), f64>;
type ApplicationUsageTotals = BTreeMap<i64, (String, UsageTotals)>;
/// One usage bucket row written by `collect`.
type UsageRow = (String, String, f64, String, i64, Option<i64>);

#[derive(Debug, Clone, Serialize)]
pub struct UsageTotal {
    pub kind: String,
    pub unit: String,
    pub quantity: f64,
    /// Average per day across the report window.
    pub daily_average: f64,
    /// Linear 30-day projection from the daily average.
    pub monthly_forecast: f64,
}

fn usage_total(kind: String, unit: String, quantity: f64, days: u32) -> UsageTotal {
    let daily_average = quantity / f64::from(days.max(1));

    UsageTotal {
        kind,
        unit,
        quantity,
        daily_average,
        monthly_forecast: daily_average * 30.0,
    }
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
    let applications = Application::query().get().await.map_err(|error| error.to_string())?;
    let applications = application_index(&applications);
    let recorded_at = laravel::now()
        .round(laravel::time::Unit::Hour)
        .unwrap_or_else(|_| laravel::now());
    let period = period_seconds.max(1) as f64;

    let mut rows: Vec<UsageRow> = Vec::new();
    for scope in crate::services::clusters::candidate_scopes().await? {
        collect_scope(&scope, &applications, period, &mut rows).await?;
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

async fn collect_scope(
    scope: &crate::services::clusters::ResourceScope,
    applications: &BTreeMap<String, &Application>,
    period: f64,
    rows: &mut Vec<UsageRow>,
) -> Result<(), String> {
    let target = scope.resources();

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

    Ok(())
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

    let mut totals: UsageTotals = BTreeMap::new();
    let mut applications: ApplicationUsageTotals = BTreeMap::new();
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
            .map(|((kind, unit), quantity)| usage_total(kind, unit, quantity, days))
            .collect(),
        applications: applications
            .into_iter()
            .map(|(organization_id, (application, totals))| ApplicationUsage {
                application,
                organization_id,
                totals: totals
                    .into_iter()
                    .map(|((kind, unit), quantity)| usage_total(kind, unit, quantity, days))
                    .collect(),
            })
            .collect(),
    })
}

/// Live usage derived directly from the CRs.
pub async fn current() -> Result<Vec<CurrentUsage>, String> {
    let applications = Application::query().get().await.map_err(|error| error.to_string())?;
    let applications = application_index(&applications);
    let mut usage = Vec::new();
    for scope in crate::services::clusters::candidate_scopes().await? {
        collect_current(&scope, &applications, &mut usage).await?;
    }

    Ok(usage)
}

async fn collect_current(
    scope: &crate::services::clusters::ResourceScope,
    applications: &BTreeMap<String, &Application>,
    usage: &mut Vec<CurrentUsage>,
) -> Result<(), String> {
    let target = scope.resources();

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

    Ok(())
}

/// Days to keep hourly usage buckets (`STRATUS_USAGE_RETENTION_DAYS`, 90).
pub fn retention_days() -> u32 {
    std::env::var("STRATUS_USAGE_RETENTION_DAYS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|days| *days > 0)
        .unwrap_or(90)
}

/// Delete resource and API usage buckets older than `days`. Returns
/// `(resource_buckets, api_buckets)`.
pub async fn prune(days: u32) -> Result<(u64, u64), String> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days.max(1)).days()).into();
    let resources = UsageRecord::query()
        .filter(UsageRecord::recorded_at.lt(cutoff))
        .delete()
        .await
        .map_err(|error| error.to_string())?;
    let api = ApiUsageRecord::query()
        .filter(ApiUsageRecord::period_start.lt(cutoff))
        .delete()
        .await
        .map_err(|error| error.to_string())?;

    Ok((resources, api))
}

/// Send usage threshold alerts over webhook and/or email./// Send usage threshold alerts over webhook and/or email.
/// At most one alert is sent per organization per 24 hours.
pub async fn send_alerts() -> Result<usize, String> {
    let organizations = Organization::query().get().await.map_err(|error| error.to_string())?;
    let cutoff: laravel::time::Timestamp = laravel::now().minus(24.hours()).into();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|error| error.to_string())?;
    let mut sent = 0;

    for organization in organizations {
        let url = organization.notification_url.clone();
        let email = organization.notification_email.clone();
        if url.is_none() && email.is_none() {
            continue;
        }
        if organization.usage_alerted_at.is_some_and(|last| last > cutoff) {
            continue;
        }

        let threshold = f64::from(organization.usage_alert_threshold.clamp(0, 100));
        let rows = crate::services::quotas::usage_summary(organization.id).await?;
        let alerts = rows
            .iter()
            .filter(|row| row.get("percent").and_then(Value::as_f64).unwrap_or(0.0) >= threshold)
            .cloned()
            .collect::<Vec<_>>();
        if alerts.is_empty() {
            continue;
        }

        let payload = serde_json::json!({
            "event": "usage.threshold",
            "organization": {
                "id": organization.id,
                "slug": organization.slug,
            },
            "threshold": threshold,
            "alerts": alerts,
        });
        let mut delivered = false;

        if let Some(url) = url {
            let response = client
                .post(&url)
                .header("content-type", "application/json")
                .body(serde_json::to_vec(&payload).map_err(|error| error.to_string())?)
                .send()
                .await;

            match response {
                Ok(response) if response.status().is_success() => delivered = true,
                Ok(response) => {
                    crate::services::audit::record(
                        "usage.alert_failed",
                        "organization",
                        &organization.slug,
                        serde_json::json!({ "status": response.status().as_u16(), "channel": "webhook" }),
                    )
                    .await;
                }
                Err(error) => {
                    crate::services::audit::record(
                        "usage.alert_failed",
                        "organization",
                        &organization.slug,
                        serde_json::json!({ "error": error.to_string(), "channel": "webhook" }),
                    )
                    .await;
                }
            }
        }

        if let Some(email) = email {
            match laravel::mail::to(&email)
                .send(crate::mail::UsageAlertMail {
                    organization: organization.name.clone(),
                    threshold: organization.usage_alert_threshold,
                    alerts: alerts.clone(),
                })
                .await
            {
                Ok(_) => delivered = true,
                Err(error) => {
                    crate::services::audit::record(
                        "usage.alert_failed",
                        "organization",
                        &organization.slug,
                        serde_json::json!({ "error": error.to_string(), "channel": "email" }),
                    )
                    .await;
                }
            }
        }

        if delivered {
            let mut organization = organization;
            update!(organization {
                usage_alerted_at: Some(laravel::now())
            })
            .await
            .map_err(|error| error.to_string())?;
            crate::services::audit::record(
                "usage.alert_sent",
                "organization",
                &organization.slug,
                serde_json::json!({ "alerts": payload["alerts"] }),
            )
            .await;
            sent += 1;
        }
    }

    Ok(sent)
}

pub async fn organization_for(slug: &str) -> Result<Option<Organization>, String> {
    Organization::query()
        .filter(Organization::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())
}

/// Email a 30-day usage digest to organizations with a notification email.
pub async fn send_digests() -> Result<usize, String> {
    let organizations = Organization::query().get().await.map_err(|error| error.to_string())?;
    let mut sent = 0;

    for organization in organizations {
        let Some(email) = organization.notification_email.clone() else {
            continue;
        };

        let rows = crate::services::quotas::usage_summary(organization.id).await?;
        if rows.is_empty() {
            continue;
        }

        match laravel::mail::to(&email)
            .send(crate::mail::UsageDigestMail {
                organization: organization.name.clone(),
                totals: rows,
            })
            .await
        {
            Ok(_) => sent += 1,
            Err(error) => {
                tracing::warn!(%error, organization = %organization.slug, "usage digest failed");
            }
        }
    }

    Ok(sent)
}
