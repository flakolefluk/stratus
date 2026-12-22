//! Scheduled CSV exports of usage and audit events to S3 buckets.
//!
//! The platform destination is an existing `Bucket` CR named by
//! `STRATUS_EXPORT_BUCKET` (or the `--bucket` argument). Organizations can
//! name their own `export_bucket`. Files are written under
//! `exports/usage/<date>.csv` and `exports/audit/<date>.csv`, or under
//! `exports/organizations/<slug>/{usage,audit}/<date>.csv` for organizations.
//! Audit exports stream in batches and large files use S3 multipart uploads.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use laravel::prelude::*;
use tokio::io::AsyncWriteExt;

use crate::models::{AuditLog, Organization};
use crate::services::audit_subscriptions::Resolver;
use crate::services::s3::S3Target;
use crate::services::usage;

const AUDIT_BATCH: u64 = 1_000;
const AUDIT_HEADER: &str = "id,created_at,actor,ip,user_agent,client,action,subject_type,subject_id,metadata\n";
static EXPORT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

pub fn configured_bucket() -> Option<String> {
    std::env::var("STRATUS_EXPORT_BUCKET")
        .ok()
        .map(|bucket| bucket.trim().to_string())
        .filter(|bucket| !bucket.is_empty())
}

pub fn csv_field(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// Build a downloadable CSV response with an attachment filename.
pub fn csv_download(csv: String, filename: &str) -> Response {
    let mut response = csv.into_response();
    let headers = response.headers_mut();
    headers.insert("content-type", "text/csv; charset=utf-8".parse().expect("valid header"));
    headers.insert(
        "content-disposition",
        format!("attachment; filename=\"{filename}\"")
            .parse()
            .expect("valid header"),
    );

    response
}

fn date_stamp() -> String {
    let now = laravel::now().to_string();
    now.get(..10).unwrap_or("export").to_string()
}

fn temp_path(label: &str) -> PathBuf {
    let sequence = EXPORT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let now: laravel::time::Timestamp = laravel::now().into();
    std::env::temp_dir().join(format!(
        "stratus-export-{label}-{}-{}-{sequence}.csv",
        std::process::id(),
        now.as_second()
    ))
}

pub fn usage_csv(report: &usage::UsageReport) -> String {
    let mut csv =
        String::from("application,kind,unit,quantity,daily_average,monthly_forecast,price_micros,cost_micros\n");
    for application in &report.applications {
        for total in &application.totals {
            csv.push_str(&format!(
                "{},{},{},{},{},{},{},{}\n",
                csv_field(&application.application),
                csv_field(&total.kind),
                csv_field(&total.unit),
                total.quantity,
                total.daily_average,
                total.monthly_forecast,
                total.price_micros,
                total.cost_micros
            ));
        }
    }
    for total in &report.totals {
        csv.push_str(&format!(
            "__total__,{},{},{},{},{},{},{}\n",
            csv_field(&total.kind),
            csv_field(&total.unit),
            total.quantity,
            total.daily_average,
            total.monthly_forecast,
            total.price_micros,
            total.cost_micros
        ));
    }

    csv
}

#[allow(clippy::too_many_arguments)]
pub fn audit_csv_line(
    id: i64,
    created_at: &str,
    actor: &str,
    ip: Option<&str>,
    user_agent: Option<&str>,
    client: Option<&str>,
    action: &str,
    subject_type: &str,
    subject_id: &str,
    metadata: Option<&str>,
) -> String {
    format!(
        "{},{},{},{},{},{},{},{},{},{}\n",
        id,
        csv_field(created_at),
        csv_field(actor),
        csv_field(ip.unwrap_or_default()),
        csv_field(user_agent.unwrap_or_default()),
        csv_field(client.unwrap_or_default()),
        csv_field(action),
        csv_field(subject_type),
        csv_field(subject_id),
        csv_field(metadata.unwrap_or_default())
    )
}

pub fn audit_csv_row(event: &AuditLog) -> String {
    audit_csv_line(
        event.id,
        &event.created_at.to_string(),
        &event.actor,
        event.ip.as_deref(),
        event.user_agent.as_deref(),
        event.client.as_deref(),
        &event.action,
        &event.subject_type,
        &event.subject_id,
        event.metadata.as_deref(),
    )
}

async fn write_usage_file(path: &Path, report: &usage::UsageReport) -> Result<(), String> {
    let mut file = tokio::fs::File::create(path).await.map_err(|error| error.to_string())?;
    file.write_all(usage_csv(report).as_bytes())
        .await
        .map_err(|error| error.to_string())?;
    file.flush().await.map_err(|error| error.to_string())
}

/// Stream audit events since `since` into a CSV file, optionally restricted to
/// one organization. Returns the number of rows written.
async fn write_audit_csv(
    path: &Path,
    since: laravel::time::Timestamp,
    organization_id: Option<i64>,
    resolver: Option<&Resolver>,
) -> Result<usize, String> {
    let mut file = tokio::fs::File::create(path).await.map_err(|error| error.to_string())?;
    file.write_all(AUDIT_HEADER.as_bytes())
        .await
        .map_err(|error| error.to_string())?;

    let up_to = AuditLog::query()
        .order_by(AuditLog::id.desc())
        .first()
        .await
        .map_err(|error| error.to_string())?
        .map(|event| event.id)
        .unwrap_or(0);
    let mut cursor = 0_i64;
    let mut rows = 0_usize;

    while cursor < up_to {
        let batch = AuditLog::query()
            .filter(AuditLog::id.gt(cursor))
            .filter(AuditLog::id.le(up_to))
            .filter(AuditLog::created_at.ge(since))
            .order_by(AuditLog::id.asc())
            .limit(AUDIT_BATCH)
            .get()
            .await
            .map_err(|error| error.to_string())?;
        let Some(last) = batch.last().map(|event| event.id) else {
            break;
        };
        let count = batch.len();
        let mut chunk = String::new();
        for event in &batch {
            if let Some(organization_id) = organization_id {
                let belongs =
                    resolver.is_some_and(|resolver| resolver.organization_for_event(event) == Some(organization_id));
                if !belongs {
                    continue;
                }
            }
            chunk.push_str(&audit_csv_row(event));
            rows += 1;
        }
        if !chunk.is_empty() {
            file.write_all(chunk.as_bytes())
                .await
                .map_err(|error| error.to_string())?;
        }
        cursor = last;
        if count < AUDIT_BATCH as usize {
            break;
        }
    }

    file.flush().await.map_err(|error| error.to_string())?;
    Ok(rows)
}

/// Upload each organization's usage and audit CSVs to its configured export
/// bucket.
pub async fn run_organizations(days: u32) -> Result<Vec<serde_json::Value>, String> {
    let days = days.clamp(1, 3650);
    let stamp = date_stamp();
    let since: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
    let organizations = Organization::query()
        .order_by(Organization::name.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let resolver = Resolver::load().await?;
    let mut uploaded = Vec::new();

    for organization in organizations {
        let Some(bucket) = organization
            .export_bucket
            .as_deref()
            .map(str::trim)
            .filter(|bucket| !bucket.is_empty())
            .map(ToString::to_string)
        else {
            continue;
        };
        let report = usage::report(days, Some(organization.id), None).await?;
        let usage_key = format!("exports/organizations/{}/usage/{stamp}.csv", organization.slug);
        let audit_key = format!("exports/organizations/{}/audit/{stamp}.csv", organization.slug);
        let usage_path = temp_path(&format!("{}-usage", organization.slug));
        let audit_path = temp_path(&format!("{}-audit", organization.slug));
        let mut audit_events = 0_usize;

        let result: Result<(), String> = async {
            let target = S3Target::connect(&namespace(), &bucket).await?;
            write_usage_file(&usage_path, &report).await?;
            audit_events = write_audit_csv(&audit_path, since, Some(organization.id), Some(&resolver)).await?;
            target.put_file(&usage_key, &usage_path, "text/csv").await?;
            target.put_file(&audit_key, &audit_path, "text/csv").await?;
            Ok(())
        }
        .await;
        let _ = tokio::fs::remove_file(&usage_path).await;
        let _ = tokio::fs::remove_file(&audit_path).await;

        if let Err(error) = result {
            uploaded.push(serde_json::json!({
                "organization": organization.slug,
                "bucket": bucket,
                "error": error,
            }));
            continue;
        }

        crate::services::audit::record(
            "exports.organization_uploaded",
            "organization",
            &organization.slug,
            serde_json::json!({
                "bucket": bucket,
                "usage": usage_key,
                "audit": audit_key,
                "audit_events": audit_events,
                "days": days,
                "records": report.records,
            }),
        )
        .await;

        uploaded.push(serde_json::json!({
            "organization": organization.slug,
            "bucket": bucket,
            "usage": usage_key,
            "audit": audit_key,
            "audit_events": audit_events,
            "records": report.records,
        }));
    }

    Ok(uploaded)
}

/// Upload platform usage and audit CSVs. Returns `None` when no bucket is
/// configured.
pub async fn run(days: u32, bucket: Option<&str>) -> Result<Option<serde_json::Value>, String> {
    let Some(bucket) = bucket
        .map(str::trim)
        .filter(|bucket| !bucket.is_empty())
        .map(ToString::to_string)
        .or_else(configured_bucket)
    else {
        return Ok(None);
    };

    let target = S3Target::connect(&namespace(), &bucket).await?;
    let days = days.clamp(1, 3650);
    let stamp = date_stamp();
    let report = usage::report(days, None, None).await?;
    let since: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
    let usage_key = format!("exports/usage/{stamp}.csv");
    let audit_key = format!("exports/audit/{stamp}.csv");
    let usage_path = temp_path("platform-usage");
    let audit_path = temp_path("platform-audit");
    let mut audit_events = 0_usize;

    let result: Result<(), String> = async {
        write_usage_file(&usage_path, &report).await?;
        audit_events = write_audit_csv(&audit_path, since, None, None).await?;
        target.put_file(&usage_key, &usage_path, "text/csv").await?;
        target.put_file(&audit_key, &audit_path, "text/csv").await?;
        Ok(())
    }
    .await;
    let _ = tokio::fs::remove_file(&usage_path).await;
    let _ = tokio::fs::remove_file(&audit_path).await;
    result?;

    crate::services::audit::record(
        "exports.uploaded",
        "exports",
        &bucket,
        serde_json::json!({
            "usage": usage_key,
            "audit": audit_key,
            "audit_events": audit_events,
            "usage_records": report.records,
            "days": days,
        }),
    )
    .await;

    Ok(Some(serde_json::json!({
        "bucket": bucket,
        "usage": usage_key,
        "audit": audit_key,
        "audit_events": audit_events,
        "usage_records": report.records,
        "days": days,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::pricing::Pricing;
    use crate::services::usage::{ApplicationUsage, UsageReport, UsageTotal};

    #[test]
    fn quotes_csv_fields_when_needed() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("line\nbreak"), "\"line\nbreak\"");
    }

    #[test]
    fn usage_csv_includes_prices_and_costs() {
        let total = UsageTotal {
            kind: "compute".to_string(),
            unit: "replica_seconds".to_string(),
            quantity: 3_600.0,
            daily_average: 3_600.0,
            monthly_forecast: 108_000.0,
            price_micros: 1_000,
            cost_micros: 1_000,
        };
        let report = UsageReport {
            days: 1,
            records: 1,
            totals: vec![total.clone()],
            cost_micros: 1_000,
            pricing: Pricing {
                compute_micros_per_replica_hour: 1_000,
                ..Pricing::default()
            },
            applications: vec![ApplicationUsage {
                application: "siren".to_string(),
                organization_id: 1,
                totals: vec![total],
                cost_micros: 1_000,
            }],
        };
        let csv = usage_csv(&report);

        assert!(
            csv.starts_with("application,kind,unit,quantity,daily_average,monthly_forecast,price_micros,cost_micros\n")
        );
        assert!(csv.contains("siren,compute,replica_seconds,3600,3600,108000,1000,1000\n"));
        assert!(csv.contains("__total__,compute,replica_seconds,3600,3600,108000,1000,1000\n"));
    }

    #[test]
    fn audit_csv_rows_quote_and_include_context() {
        let row = audit_csv_line(
            7,
            "2026-12-22T10:00:00Z",
            "agent",
            Some("203.0.113.4"),
            Some("stratus-cli/1.0"),
            Some("stratus-cli"),
            "deployment.created",
            "environment",
            "production",
            Some("{\"note\":\"a,b\"}"),
        );

        assert!(row.starts_with("7,"));
        assert!(
            row.contains(",agent,203.0.113.4,stratus-cli/1.0,stratus-cli,deployment.created,environment,production,")
        );
        assert!(row.contains("\"{\"\"note\"\":\"\"a,b\"\"}\""));
        assert!(row.ends_with('\n'));
    }
}
