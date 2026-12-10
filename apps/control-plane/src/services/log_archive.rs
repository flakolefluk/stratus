//! Retained environment logs.
//!
//! Live logs come from the Kubernetes API and disappear with the pod. The
//! archiver copies each environment's current container logs into chunks in
//! Postgres, then a daily prune removes chunks older than the retention window.

use k8s_openapi::api::core::v1::Pod;
use kube::api::{Api, ListParams, LogParams};
use laravel::model::create;
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{Environment, LogArchive};

#[derive(Debug, Serialize)]
pub struct CaptureReport {
    pub environment: String,
    pub chunks: usize,
    pub bytes: usize,
    pub skipped: usize,
    pub truncated: usize,
}

/// Retention window in days; `0` disables both archiving and pruning.
pub fn retention_days() -> u32 {
    std::env::var("STRATUS_LOG_RETENTION_DAYS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(7)
}

/// Upper bound for one chunk; older bytes are dropped from the front.
pub fn max_chunk_bytes() -> usize {
    std::env::var("STRATUS_LOG_ARCHIVE_MAX_BYTES")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|bytes| *bytes >= 4096)
        .unwrap_or(512 * 1024)
}

/// Copy an environment's current logs into archive chunks.
pub async fn capture(slug: &str) -> Result<CaptureReport, String> {
    let environment = Environment::query()
        .filter(Environment::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("environment {slug} not found"))?;

    let client = kube::Client::try_default().await.map_err(|error| error.to_string())?;
    let namespace = std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string());
    let pods: Api<Pod> = Api::namespaced(client, &namespace);
    let list = pods
        .list(&ListParams::default().labels(&format!("app.kubernetes.io/name={slug}")))
        .await
        .map_err(|error| error.to_string())?;

    let previous = LogArchive::query()
        .filter(LogArchive::environment_id.eq(environment.id))
        .order_by(LogArchive::id.desc())
        .first()
        .await
        .ok()
        .flatten();
    let captured_at: laravel::time::Timestamp = laravel::now().into();
    let since_seconds = previous
        .as_ref()
        .map(|archive| (captured_at - archive.captured_at).as_secs().clamp(1, 7 * 24 * 60 * 60));

    let max_bytes = max_chunk_bytes();
    let mut report = CaptureReport {
        environment: slug.to_string(),
        chunks: 0,
        bytes: 0,
        skipped: 0,
        truncated: 0,
    };

    for pod in list.items {
        let Some(pod_name) = pod.metadata.name.clone() else {
            continue;
        };
        let containers = pod
            .status
            .as_ref()
            .and_then(|status| status.container_statuses.clone())
            .unwrap_or_default();

        for container in containers {
            let params = LogParams {
                container: Some(container.name.clone()),
                since_seconds,
                tail_lines: since_seconds.is_none().then_some(5000),
                ..Default::default()
            };
            let Ok(output) = pods.logs(&pod_name, &params).await else {
                report.skipped += 1;
                continue;
            };
            if output.trim().is_empty() {
                report.skipped += 1;
                continue;
            }

            let (content, truncated) = truncate_tail(&output, max_bytes);
            if truncated {
                report.truncated += 1;
            }
            let bytes = content.len();
            if create!(LogArchive {
                environment_id: environment.id,
                source: pod_name.clone(),
                container: container.name,
                captured_at,
                content,
            })
            .await
            .is_err()
            {
                report.skipped += 1;
                continue;
            }
            report.chunks += 1;
            report.bytes += bytes;
        }
    }

    Ok(report)
}

/// Archive every environment; missing or sleeping workloads are skipped.
pub async fn capture_all() -> Result<usize, String> {
    let environments = Environment::query().get().await.map_err(|error| error.to_string())?;
    let mut chunks = 0;
    for environment in environments {
        match capture(&environment.slug).await {
            Ok(report) => chunks += report.chunks,
            Err(error) => tracing::debug!(environment = %environment.slug, %error, "log archive skipped"),
        }
    }
    Ok(chunks)
}

/// List an environment's chunks, newest first.
pub async fn list(slug: &str, limit: i64) -> Result<Vec<LogArchive>, String> {
    let environment = Environment::query()
        .filter(Environment::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("environment {slug} not found"))?;

    LogArchive::query()
        .filter(LogArchive::environment_id.eq(environment.id))
        .order_by(LogArchive::id.desc())
        .limit(limit.clamp(1, 200) as u64)
        .get()
        .await
        .map_err(|error| error.to_string())
}

/// Search chunks for a case-insensitive substring.
pub async fn search(slug: &str, query: &str, limit: i64) -> Result<Vec<LogArchive>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("query is required".to_string());
    }

    let environment = Environment::query()
        .filter(Environment::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("environment {slug} not found"))?;

    LogArchive::query()
        .filter(LogArchive::environment_id.eq(environment.id))
        .filter(LogArchive::content.like(like_pattern(query)))
        .order_by(LogArchive::id.desc())
        .limit(limit.clamp(1, 50) as u64)
        .get()
        .await
        .map_err(|error| error.to_string())
}

#[derive(Debug, Serialize)]
pub struct SearchHit {
    pub id: i64,
    pub source: String,
    pub container: String,
    pub captured_at: laravel::time::Timestamp,
    pub bytes: usize,
    pub matches: usize,
    pub snippet: String,
}

/// A matching chunk with the first matching line as a snippet.
pub fn hit(archive: &LogArchive, query: &str) -> SearchHit {
    hit_parts(
        archive.id,
        &archive.source,
        &archive.container,
        archive.captured_at,
        &archive.content,
        query,
    )
}

fn hit_parts(
    id: i64,
    source: &str,
    container: &str,
    captured_at: laravel::time::Timestamp,
    content: &str,
    query: &str,
) -> SearchHit {
    let needle = query.to_lowercase();
    let mut matches = 0;
    let mut snippet = String::new();

    for line in content.lines() {
        if line.to_lowercase().contains(&needle) {
            matches += 1;
            if snippet.is_empty() {
                snippet = line.trim().chars().take(240).collect();
            }
        }
    }

    SearchHit {
        id,
        source: source.to_string(),
        container: container.to_string(),
        captured_at,
        bytes: content.len(),
        matches,
        snippet,
    }
}

fn like_pattern(query: &str) -> String {
    let escaped = query
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

/// One chunk scoped to its environment.
pub async fn find(slug: &str, id: i64) -> Result<Option<LogArchive>, String> {
    let environment = Environment::query()
        .filter(Environment::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("environment {slug} not found"))?;

    LogArchive::query()
        .filter(LogArchive::environment_id.eq(environment.id))
        .filter(LogArchive::id.eq(id))
        .first()
        .await
        .map_err(|error| error.to_string())
}

/// Delete chunks older than `days` for one environment.
pub async fn prune_environment(slug: &str, days: u32) -> Result<u64, String> {
    let environment = Environment::query()
        .filter(Environment::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("environment {slug} not found"))?;

    let cutoff = cutoff(days);
    let count = LogArchive::query()
        .filter(LogArchive::environment_id.eq(environment.id))
        .filter(LogArchive::captured_at.lt(cutoff))
        .count()
        .await
        .map_err(|error| error.to_string())?;
    LogArchive::query()
        .filter(LogArchive::environment_id.eq(environment.id))
        .filter(LogArchive::captured_at.lt(cutoff))
        .delete()
        .await
        .map_err(|error| error.to_string())?;
    Ok(count as u64)
}

/// Delete every chunk older than `days`.
pub async fn prune(days: u32) -> Result<u64, String> {
    let cutoff = cutoff(days);
    let count = LogArchive::query()
        .filter(LogArchive::captured_at.lt(cutoff))
        .count()
        .await
        .map_err(|error| error.to_string())?;
    LogArchive::query()
        .filter(LogArchive::captured_at.lt(cutoff))
        .delete()
        .await
        .map_err(|error| error.to_string())?;
    Ok(count as u64)
}

fn cutoff(days: u32) -> laravel::time::Timestamp {
    laravel::now().minus(i64::from(days).days()).into()
}

/// Keep the newest `max` bytes, cutting on a character boundary.
fn truncate_tail(content: &str, max: usize) -> (String, bool) {
    if content.len() <= max {
        return (content.to_string(), false);
    }

    let mut start = content.len() - max;
    while !content.is_char_boundary(start) {
        start += 1;
    }
    (format!("[log truncated]\n{}", &content[start..]), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_logs_are_untouched() {
        assert_eq!(truncate_tail("hello", 10), ("hello".to_string(), false));
    }

    #[test]
    fn long_logs_keep_the_newest_bytes() {
        let (content, truncated) = truncate_tail("0123456789", 4);

        assert!(truncated);
        assert!(content.ends_with("6789"));
        assert!(!content.contains("0123"));
    }

    #[test]
    fn snippets_use_the_first_matching_line() {
        let hit = hit_parts(
            1,
            "pod",
            "app",
            "2026-12-09T00:00:00Z".parse().expect("timestamp"),
            "hello\nServer running at 8080\nbye",
            "server",
        );

        assert_eq!(hit.matches, 1);
        assert_eq!(hit.snippet, "Server running at 8080");
    }

    #[test]
    fn like_patterns_escape_wildcards() {
        assert_eq!(like_pattern("100%_ok"), "%100\\%\\_ok%");
    }

    #[test]
    fn truncation_respects_utf8_boundaries() {
        let (content, truncated) = truncate_tail("aé😀z", 2);

        assert!(truncated);
        assert!(content.ends_with('z'));
    }
}
