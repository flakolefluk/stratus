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

use crate::models::{ApiUsageRecord, Application, Environment, Organization, UsageRecord};
use crate::services::pricing::Pricing;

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
    /// Configured hourly rate in micro-USD; 0 means unpriced.
    pub price_micros: i64,
    /// Cost of `quantity` at the configured rate, in micro-USD.
    pub cost_micros: i64,
}

fn usage_total(kind: String, unit: String, quantity: f64, days: u32, pricing: &Pricing) -> UsageTotal {
    let daily_average = quantity / f64::from(days.max(1));

    UsageTotal {
        price_micros: pricing.resource_rate_micros(&kind, &unit),
        cost_micros: pricing.resource_cost_micros(&kind, &unit, quantity),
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
    /// Sum of this application's resource costs, in micro-USD.
    pub cost_micros: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageReport {
    pub days: u32,
    pub records: usize,
    pub totals: Vec<UsageTotal>,
    /// Sum of every resource total's cost, in micro-USD.
    pub cost_micros: i64,
    pub pricing: Pricing,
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

    let pricing = Pricing::current();
    let totals = totals
        .into_iter()
        .map(|((kind, unit), quantity)| usage_total(kind, unit, quantity, days, &pricing))
        .collect::<Vec<_>>();
    let cost_micros = totals.iter().map(|total| total.cost_micros).sum();

    Ok(UsageReport {
        days: days.max(1),
        records: counted,
        totals,
        cost_micros,
        pricing,
        applications: applications
            .into_iter()
            .map(|(organization_id, (application, totals))| {
                let totals = totals
                    .into_iter()
                    .map(|((kind, unit), quantity)| usage_total(kind, unit, quantity, days, &pricing))
                    .collect::<Vec<_>>();
                let cost_micros = totals.iter().map(|total| total.cost_micros).sum();
                ApplicationUsage {
                    application,
                    organization_id,
                    totals,
                    cost_micros,
                }
            })
            .collect(),
    })
}

pub const COMPUTE_BOUNDARY: &str = "compute is metered hourly per Environment (`replicas * period_seconds`)";
pub const API_REQUEST_BOUNDARY: &str =
    "api_requests counts only environment-scoped tokens; requests from other tokens are unattributed_api_requests";

/// Compute and API request attribution for one environment.
#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentUsage {
    pub environment_id: i64,
    pub environment: String,
    pub application: String,
    pub organization_id: i64,
    /// Sum of hourly `compute` buckets (`replica_seconds`) in the window.
    pub compute_replica_seconds: f64,
    /// API requests made with tokens scoped to this environment.
    pub api_requests: i64,
    /// Share of all counted API requests, including unattributed ones.
    pub requests_share: f64,
    pub compute_cost_micros: i64,
    pub api_cost_micros: i64,
    pub cost_micros: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentUsageReport {
    pub days: u32,
    pub environments: Vec<EnvironmentUsage>,
    pub compute_replica_seconds: f64,
    pub api_requests: i64,
    pub unattributed_api_requests: i64,
    pub unattributed_api_cost_micros: i64,
    /// Sum of environment costs plus unattributed API request cost.
    pub cost_micros: i64,
    pub pricing: Pricing,
    pub compute_boundary: &'static str,
    pub api_request_boundary: &'static str,
}

/// Environment slug encoded in a compute bucket subject (`environment/{slug}`).
pub fn environment_slug(subject: &str) -> Option<&str> {
    subject.strip_prefix("environment/").filter(|slug| !slug.is_empty())
}

pub fn empty_environment_report(days: u32) -> EnvironmentUsageReport {
    finalize_environment_report(days, Vec::new(), 0, &Pricing::current())
}

fn finalize_environment_report(
    days: u32,
    mut environments: Vec<EnvironmentUsage>,
    unattributed_api_requests: i64,
    pricing: &Pricing,
) -> EnvironmentUsageReport {
    environments.sort_by(|left, right| {
        right
            .compute_replica_seconds
            .partial_cmp(&left.compute_replica_seconds)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| right.api_requests.cmp(&left.api_requests))
            .then_with(|| left.environment.cmp(&right.environment))
    });
    let unattributed = unattributed_api_requests.max(0);
    let attributed: i64 = environments.iter().map(|row| row.api_requests).sum();
    let total_requests = attributed + unattributed;
    let total_compute: f64 = environments.iter().map(|row| row.compute_replica_seconds).sum();
    for row in &mut environments {
        row.requests_share = crate::services::api_usage::share(row.api_requests, total_requests);
        row.compute_cost_micros =
            pricing.resource_cost_micros("compute", "replica_seconds", row.compute_replica_seconds);
        row.api_cost_micros = pricing.api_cost_micros(row.api_requests);
        row.cost_micros = row.compute_cost_micros + row.api_cost_micros;
    }
    let unattributed_api_cost_micros = pricing.api_cost_micros(unattributed);
    let cost_micros = environments.iter().map(|row| row.cost_micros).sum::<i64>() + unattributed_api_cost_micros;

    EnvironmentUsageReport {
        days: days.max(1),
        environments,
        compute_replica_seconds: total_compute,
        api_requests: total_requests,
        unattributed_api_requests: unattributed,
        unattributed_api_cost_micros,
        cost_micros,
        pricing: *pricing,
        compute_boundary: COMPUTE_BOUNDARY,
        api_request_boundary: API_REQUEST_BOUNDARY,
    }
}

/// Per-environment compute (replica-seconds) next to API requests attributed
/// to environment-scoped tokens. Other requests stay in
/// `unattributed_api_requests` so the missing compute/request linkage is
/// explicit instead of silently folded into an environment.
pub async fn environment_report(
    days: u32,
    organization_id: Option<i64>,
    allowed_organizations: Option<Vec<i64>>,
    application_id: Option<i64>,
    environment_id: Option<i64>,
) -> Result<EnvironmentUsageReport, String> {
    let applications = Application::query().get().await.map_err(|error| error.to_string())?;
    let applications: BTreeMap<i64, Application> = applications
        .into_iter()
        .map(|application| (application.id, application))
        .collect();
    let environments = Environment::query().get().await.map_err(|error| error.to_string())?;
    let mut rows: BTreeMap<String, EnvironmentUsage> = BTreeMap::new();
    for environment in environments {
        let Some(application) = applications.get(&environment.application_id) else {
            continue;
        };
        if organization_id.is_some_and(|id| application.organization_id != id) {
            continue;
        }
        if let Some(allowed) = &allowed_organizations
            && !allowed.contains(&application.organization_id)
        {
            continue;
        }
        if application_id.is_some_and(|id| environment.application_id != id)
            || environment_id.is_some_and(|id| environment.id != id)
        {
            continue;
        }
        rows.insert(
            environment.slug.clone(),
            EnvironmentUsage {
                environment_id: environment.id,
                environment: environment.slug,
                application: application.slug.clone(),
                organization_id: application.organization_id,
                compute_replica_seconds: 0.0,
                api_requests: 0,
                requests_share: 0.0,
                compute_cost_micros: 0,
                api_cost_micros: 0,
                cost_micros: 0,
            },
        );
    }

    let since = laravel::now().minus(i64::from(days.max(1)).days());
    let usage_records = UsageRecord::query()
        .filter(UsageRecord::recorded_at.ge(since.clone()))
        .filter(UsageRecord::kind.eq("compute".to_string()))
        .get()
        .await
        .map_err(|error| error.to_string())?;
    for record in usage_records {
        let Some(slug) = environment_slug(&record.subject) else {
            continue;
        };
        if let Some(row) = rows.get_mut(slug) {
            row.compute_replica_seconds += record.quantity;
        }
    }

    let application_tokens = match application_id {
        Some(application_id) => Some(crate::services::api_usage::token_ids_for_application(application_id).await?),
        None => None,
    };
    let api_records = ApiUsageRecord::query()
        .filter(ApiUsageRecord::period_start.ge(since))
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let mut unattributed = 0_i64;
    for record in api_records {
        if let Some(organization) = organization_id
            && record.organization_id != Some(organization)
        {
            continue;
        }
        if let Some(allowed) = &allowed_organizations
            && record.organization_id.is_none_or(|id| !allowed.contains(&id))
        {
            continue;
        }
        match record.environment_id {
            Some(id) => {
                if let Some(row) = rows.values_mut().find(|row| row.environment_id == id) {
                    row.api_requests += record.requests;
                }
            }
            None if environment_id.is_none()
                && application_tokens
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&record.token_id)) =>
            {
                unattributed += record.requests;
            }
            None => {}
        }
    }

    Ok(finalize_environment_report(
        days,
        rows.into_values().collect(),
        unattributed,
        &Pricing::current(),
    ))
}

pub fn environment_usage_csv(report: &EnvironmentUsageReport) -> String {
    use crate::services::exports::csv_field;

    let mut csv = String::from(
        "environment,application,organization_id,compute_replica_seconds,compute_cost_micros,api_requests,api_cost_micros,cost_micros,requests_share\n",
    );
    for row in &report.environments {
        csv.push_str(&format!(
            "{},{},{},{:.2},{},{},{},{},{:.4}\n",
            csv_field(&row.environment),
            csv_field(&row.application),
            row.organization_id,
            row.compute_replica_seconds,
            row.compute_cost_micros,
            row.api_requests,
            row.api_cost_micros,
            row.cost_micros,
            row.requests_share
        ));
    }
    let unattributed_share = crate::services::api_usage::share(report.unattributed_api_requests, report.api_requests);
    csv.push_str(&format!(
        "__unattributed__,,,0.00,0,{},{},{},{:.4}\n",
        report.unattributed_api_requests,
        report.unattributed_api_cost_micros,
        report.unattributed_api_cost_micros,
        unattributed_share
    ));
    csv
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
    crate::services::retention::platform_usage_default_days()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn row(slug: &str, compute: f64, requests: i64) -> EnvironmentUsage {
        EnvironmentUsage {
            environment_id: 1,
            environment: slug.to_string(),
            application: "siren".to_string(),
            organization_id: 1,
            compute_replica_seconds: compute,
            api_requests: requests,
            requests_share: 0.0,
            compute_cost_micros: 0,
            api_cost_micros: 0,
            cost_micros: 0,
        }
    }

    #[test]
    fn compute_subjects_name_the_environment() {
        assert_eq!(environment_slug("environment/staging"), Some("staging"));
        assert_eq!(environment_slug("environment/"), None);
        assert_eq!(environment_slug("database/prod"), None);
    }

    #[test]
    fn environment_report_exposes_unattributed_requests() {
        let report = finalize_environment_report(
            7,
            vec![row("production", 0.0, 1), row("staging", 7200.0, 3)],
            6,
            &Pricing::default(),
        );

        assert_eq!(report.environments[0].environment, "staging");
        assert_eq!(report.environments[1].environment, "production");
        assert_eq!(report.compute_replica_seconds, 7200.0);
        assert_eq!(report.api_requests, 10);
        assert_eq!(report.unattributed_api_requests, 6);
        assert!((report.environments[0].requests_share - 0.3).abs() < 1e-9);
        assert!((report.environments[1].requests_share - 0.1).abs() < 1e-9);
    }

    #[test]
    fn environment_csv_includes_the_unattributed_row() {
        let report = finalize_environment_report(1, vec![row("staging", 3600.0, 2)], 1, &Pricing::default());
        let csv = environment_usage_csv(&report);

        assert!(csv.starts_with(
            "environment,application,organization_id,compute_replica_seconds,compute_cost_micros,api_requests,api_cost_micros,cost_micros,requests_share\n"
        ));
        assert!(csv.contains("staging,siren,1,3600.00,0,2,0,0,0.6667\n"));
        assert!(csv.ends_with("__unattributed__,,,0.00,0,1,0,0,0.3333\n"));
    }

    #[test]
    fn environment_report_prices_compute_and_requests() {
        let pricing = Pricing {
            api_micros_per_1k_requests: 500,
            compute_micros_per_replica_hour: 1_000,
            ..Pricing::default()
        };
        let report = finalize_environment_report(1, vec![row("staging", 3600.0, 2_000)], 1_000, &pricing);

        assert_eq!(report.environments[0].compute_cost_micros, 1_000);
        assert_eq!(report.environments[0].api_cost_micros, 1_000);
        assert_eq!(report.environments[0].cost_micros, 2_000);
        assert_eq!(report.unattributed_api_cost_micros, 500);
        assert_eq!(report.cost_micros, 2_500);
    }

    #[test]
    fn usage_total_prices_known_kinds_and_leaves_others_free() {
        let pricing = Pricing {
            compute_micros_per_replica_hour: 1_000,
            ..Pricing::default()
        };
        let compute = usage_total(
            "compute".to_string(),
            "replica_seconds".to_string(),
            3_600.0,
            1,
            &pricing,
        );
        let unknown = usage_total("mystery".to_string(), "units".to_string(), 3_600.0, 1, &pricing);

        assert_eq!(compute.price_micros, 1_000);
        assert_eq!(compute.cost_micros, 1_000);
        assert_eq!(unknown.price_micros, 0);
        assert_eq!(unknown.cost_micros, 0);
    }
}
