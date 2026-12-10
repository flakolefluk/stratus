//! Long-term log archive sink.
//!
//! The database keeps a short retention window; this hourly pass copies each
//! retained chunk to an S3-compatible bucket under
//! `{prefix}{environment}/{date}/{chunk}.ndjson`, in the same newline-delimited
//! shape as the export API. Object keys are deterministic, so the overlapping
//! window re-uploads over itself instead of duplicating objects, and a missed
//! run still catches up.

use std::collections::BTreeMap;

use laravel::prelude::*;
use serde_json::json;

use crate::models::{Environment, LogArchive};
use crate::services::s3::S3Target;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

/// Bucket resource name; the sink is disabled when unset.
pub fn configured_bucket() -> Option<String> {
    std::env::var("STRATUS_LOG_SINK_BUCKET")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub fn configured_prefix() -> String {
    let prefix = std::env::var("STRATUS_LOG_SINK_PREFIX")
        .ok()
        .unwrap_or_else(|| "logs/".to_string())
        .trim()
        .trim_start_matches('/')
        .to_string();

    if prefix.is_empty() {
        String::new()
    } else if prefix.ends_with('/') {
        prefix
    } else {
        format!("{prefix}/")
    }
}

/// Hours of chunks to re-export; overlaps the previous run.
pub fn window_hours() -> i64 {
    std::env::var("STRATUS_LOG_SINK_WINDOW_HOURS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(26)
}

/// `logs/siren/2026-12-10/42-app.ndjson`
pub fn object_key(prefix: &str, slug: &str, date: &str, id: i64, container: &str) -> String {
    let container = container
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();

    let prefix = if prefix.is_empty() || prefix.ends_with('/') {
        prefix.to_string()
    } else {
        format!("{prefix}/")
    };

    format!("{prefix}{slug}/{date}/{id}-{container}.ndjson")
}

/// One chunk as a single NDJSON line, matching the export endpoint.
pub fn ndjson_line(archive: &LogArchive) -> String {
    line_parts(
        &archive.source,
        &archive.container,
        archive.captured_at,
        &archive.content,
    )
}

fn line_parts(source: &str, container: &str, captured_at: laravel::time::Timestamp, content: &str) -> String {
    let line = json!({
        "captured_at": captured_at,
        "source": source,
        "container": container,
        "content": content,
    });

    format!("{line}\n")
}

/// Copy the retention window's chunks to the sink bucket.
pub async fn export(bucket: Option<&str>, prefix: Option<&str>, dry_run: bool) -> Result<serde_json::Value, String> {
    let bucket = bucket
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
        .or_else(configured_bucket);

    let Some(bucket) = bucket else {
        return Ok(json!({ "enabled": false, "reason": "STRATUS_LOG_SINK_BUCKET is not set" }));
    };

    let prefix = prefix.map(str::to_string).unwrap_or_else(configured_prefix);
    let prefix = if prefix.is_empty() || prefix.ends_with('/') {
        prefix
    } else {
        format!("{prefix}/")
    };

    let cutoff: laravel::time::Timestamp = laravel::now().minus(window_hours().hours()).into();
    let archives = LogArchive::query()
        .filter(LogArchive::captured_at.gt(cutoff))
        .order_by(LogArchive::id.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let environments = Environment::query()
        .get()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|environment| (environment.id, environment.slug))
        .collect::<BTreeMap<_, _>>();

    let target = if dry_run {
        None
    } else {
        Some(S3Target::connect(&namespace(), &bucket).await?)
    };

    let mut objects = 0;
    let mut bytes = 0;
    let mut skipped = 0;
    let mut environments_seen = BTreeMap::<String, usize>::new();

    for archive in archives {
        let Some(slug) = environments.get(&archive.environment_id) else {
            skipped += 1;
            continue;
        };

        let date = archive.captured_at.to_string().chars().take(10).collect::<String>();
        let key = object_key(&prefix, slug, &date, archive.id, &archive.container);
        let body = ndjson_line(&archive).into_bytes();

        if let Some(target) = &target {
            target.put(&key, body.clone(), "application/x-ndjson").await?;
        }

        objects += 1;
        bytes += body.len();
        *environments_seen.entry(slug.clone()).or_default() += 1;
    }

    Ok(json!({
        "enabled": true,
        "bucket": bucket,
        "prefix": prefix,
        "dry_run": dry_run,
        "window_hours": window_hours(),
        "environments": environments_seen,
        "objects": objects,
        "bytes": bytes,
        "skipped": skipped,
    }))
}

#[cfg(test)]
mod tests {
    use super::{configured_prefix, object_key};

    #[test]
    fn keys_are_deterministic_and_sanitized() {
        assert_eq!(
            object_key("logs/", "siren", "2026-12-10", 42, "app"),
            "logs/siren/2026-12-10/42-app.ndjson"
        );
        assert_eq!(
            object_key("audit", "siren", "2026-12-10", 7, "side/car"),
            "audit/siren/2026-12-10/7-side_car.ndjson"
        );
    }

    #[test]
    fn prefix_has_one_trailing_slash() {
        assert!(configured_prefix().is_empty() || configured_prefix().ends_with('/'));
    }

    #[test]
    fn a_chunk_serializes_as_one_ndjson_line() {
        let captured_at: laravel::time::Timestamp = "2026-12-10T00:00:00Z".parse().expect("timestamp");
        let line = super::line_parts("siren-abc", "app", captured_at, "line one\nline two\n");
        assert!(line.ends_with('\n'));
        assert_eq!(line.matches('\n').count(), 1);

        let parsed: serde_json::Value = serde_json::from_str(line.trim()).expect("valid JSON");
        assert_eq!(parsed["source"], "siren-abc");
        assert_eq!(parsed["content"], "line one\nline two\n");
    }
}
