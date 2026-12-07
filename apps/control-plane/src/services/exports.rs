//! Scheduled CSV exports of usage and audit events to an S3 bucket.
//!
//! The destination is an existing `Bucket` CR named by
//! `STRATUS_EXPORT_BUCKET` (or the `--bucket` argument). Files are written
//! under `exports/usage/<date>.csv` and `exports/audit/<date>.csv`.

use laravel::prelude::*;

use crate::models::AuditLog;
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

fn date_stamp() -> String {
    let now = laravel::now().to_string();
    now.get(..10).unwrap_or("export").to_string()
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
    let mut usage_csv = String::from("application,kind,unit,quantity,daily_average,monthly_forecast\n");
    for application in &report.applications {
        for total in &application.totals {
            usage_csv.push_str(&format!(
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
        usage_csv.push_str(&format!(
            "__total__,{},{},{},{},{}\n",
            csv_field(&total.kind),
            csv_field(&total.unit),
            total.quantity,
            total.daily_average,
            total.monthly_forecast
        ));
    }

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
