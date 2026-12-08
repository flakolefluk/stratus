//! Scheduled CSV exports of usage and audit events to an S3 bucket.
//!
//! The destination is an existing `Bucket` CR named by
//! `STRATUS_EXPORT_BUCKET` (or the `--bucket` argument). Files are written
//! under `exports/usage/<date>.csv` and `exports/audit/<date>.csv`.

use laravel::prelude::*;

use crate::models::{AuditLog, Organization};
use crate::services::s3::S3Target;
use crate::services::usage;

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

pub fn usage_csv(report: &usage::UsageReport) -> String {
    let mut csv = String::from("application,kind,unit,quantity,daily_average,monthly_forecast\n");
    for application in &report.applications {
        for total in &application.totals {
            csv.push_str(&format!(
                "{},{},{},{},{},{}\n",
                csv_field(&application.application),
                csv_field(&total.kind),
                csv_field(&total.unit),
                total.quantity,
                total.daily_average,
                total.monthly_forecast
            ));
        }
    }
    for total in &report.totals {
        csv.push_str(&format!(
            "__total__,{},{},{},{},{}\n",
            csv_field(&total.kind),
            csv_field(&total.unit),
            total.quantity,
            total.daily_average,
            total.monthly_forecast
        ));
    }

    csv
}

/// Upload each organization's usage CSV to its configured export bucket.
pub async fn run_organizations(days: u32) -> Result<Vec<serde_json::Value>, String> {
    let days = days.clamp(1, 3650);
    let stamp = date_stamp();
    let organizations = Organization::query()
        .order_by(Organization::name.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?;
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
        let key = format!("exports/organizations/{}/usage/{stamp}.csv", organization.slug);
        let target = match S3Target::connect(&namespace(), &bucket).await {
            Ok(target) => target,
            Err(error) => {
                uploaded.push(serde_json::json!({
                    "organization": organization.slug,
                    "bucket": bucket,
                    "error": error,
                }));
                continue;
            }
        };
        if let Err(error) = target.put(&key, usage_csv(&report).into_bytes(), "text/csv").await {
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
            serde_json::json!({ "bucket": bucket, "usage": key, "days": days, "records": report.records }),
        )
        .await;

        uploaded.push(serde_json::json!({
            "organization": organization.slug,
            "bucket": bucket,
            "usage": key,
            "records": report.records,
        }));
    }

    Ok(uploaded)
}

/// Upload usage and audit CSVs. Returns `None` when no bucket is configured.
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
    let usage_csv = usage_csv(&report);

    let since: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
    let events = AuditLog::query()
        .filter(AuditLog::created_at.ge(since))
        .order_by(AuditLog::id.desc())
        .limit(100_000)
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let mut audit_csv = String::from("id,created_at,actor,action,subject_type,subject_id,metadata\n");
    for event in &events {
        audit_csv.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            event.id,
            csv_field(&event.created_at.to_string()),
            csv_field(&event.actor),
            csv_field(&event.action),
            csv_field(&event.subject_type),
            csv_field(&event.subject_id),
            csv_field(event.metadata.as_deref().unwrap_or_default())
        ));
    }

    let usage_key = format!("exports/usage/{stamp}.csv");
    let audit_key = format!("exports/audit/{stamp}.csv");
    target.put(&usage_key, usage_csv.into_bytes(), "text/csv").await?;
    target.put(&audit_key, audit_csv.into_bytes(), "text/csv").await?;

    crate::services::audit::record(
        "exports.uploaded",
        "exports",
        &bucket,
        serde_json::json!({
            "usage": usage_key,
            "audit": audit_key,
            "audit_events": events.len(),
            "usage_records": report.records,
            "days": days,
        }),
    )
    .await;

    Ok(Some(serde_json::json!({
        "bucket": bucket,
        "usage": usage_key,
        "audit": audit_key,
        "audit_events": events.len(),
        "usage_records": report.records,
        "days": days,
    })))
}

#[cfg(test)]
mod tests {
    use super::csv_field;

    #[test]
    fn quotes_csv_fields_when_needed() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("line\nbreak"), "\"line\nbreak\"");
    }
}
