//! Per-host gateway traffic history.
//!
//! The gateway exposes cumulative request counts and wake latency per host.
//! The sampler stores a row per host so the route table can draw a trend
//! instead of only the latest counter.

use std::collections::HashMap;

use kube::Client;
use laravel::model::create;
use laravel::prelude::*;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::models::RouteTrafficSample;

#[derive(Default)]
pub struct HostTraffic {
    pub requests: u64,
    pub last_request_at: Option<String>,
    pub wake_ms: Option<u64>,
    pub errors_5xx: u64,
    pub canary_requests: u64,
    pub canary_5xx: u64,
}

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

fn retention_days() -> u32 {
    std::env::var("STRATUS_ROUTE_HISTORY_DAYS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(7)
}

/// Current per-host counters from the gateway's Prometheus endpoint, read
/// through the Kubernetes service proxy.
pub async fn current() -> HashMap<String, HostTraffic> {
    let service = std::env::var("STRATUS_GATEWAY_SERVICE").unwrap_or_else(|_| "stratus-gateway".to_string());
    let port = std::env::var("STRATUS_GATEWAY_METRICS_PORT").unwrap_or_else(|_| "9090".to_string());
    let path = format!(
        "/api/v1/namespaces/{}/services/{service}:{port}/proxy/metrics",
        namespace()
    );
    let Ok(client) = Client::try_default().await else {
        return HashMap::new();
    };
    let Ok(request) = http::Request::builder().uri(path).body(Vec::new()) else {
        return HashMap::new();
    };
    let Ok(text) = client.request_text(request).await else {
        return HashMap::new();
    };

    let mut traffic: HashMap<String, HostTraffic> = HashMap::new();
    for line in text.lines() {
        let Some((metric, value)) = line.rsplit_once(' ') else {
            continue;
        };
        let Some(host) = metric_label(metric, "host") else {
            continue;
        };
        let Ok(value) = value.parse::<u64>() else {
            continue;
        };
        let entry = traffic.entry(host.to_string()).or_default();
        if metric.starts_with("stratus_gateway_host_requests_total") {
            entry.requests = value;
        } else if metric.starts_with("stratus_gateway_host_last_request_seconds") {
            entry.last_request_at = OffsetDateTime::from_unix_timestamp(value as i64)
                .ok()
                .and_then(|time| time.format(&Rfc3339).ok());
        } else if metric.starts_with("stratus_gateway_last_wake_milliseconds") && value > 0 {
            entry.wake_ms = Some(value);
        } else if metric.starts_with("stratus_gateway_host_responses_5xx_total") {
            entry.errors_5xx = value;
        } else if metric.starts_with("stratus_gateway_host_canary_requests_total") {
            entry.canary_requests = value;
        } else if metric.starts_with("stratus_gateway_host_canary_responses_5xx_total") {
            entry.canary_5xx = value;
        }
    }

    traffic
}

fn metric_label<'a>(metric: &'a str, label: &str) -> Option<&'a str> {
    let prefix = format!("{label}=\"");
    let start = metric.find(&prefix)? + prefix.len();
    let rest = &metric[start..];
    let end = rest.find('"')?;

    Some(&rest[..end])
}

/// Record one sample per routed host and prune expired history.
pub async fn sample() -> Result<usize, String> {
    let traffic = current().await;
    let mut sampled = 0;

    for (host, stats) in traffic {
        create!(RouteTrafficSample {
            host,
            requests: stats.requests as i64,
            wake_ms: stats.wake_ms.map(|milliseconds| milliseconds as i64),
            sampled_at: laravel::now(),
        })
        .await
        .map_err(|error| error.to_string())?;
        sampled += 1;
    }

    let days = retention_days();
    if days > 0 {
        let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
        RouteTrafficSample::query()
            .filter(RouteTrafficSample::sampled_at.lt(cutoff))
            .delete()
            .await
            .map_err(|error| error.to_string())?;
    }

    Ok(sampled)
}

/// All samples within the last `hours`, oldest first.
pub async fn rows(hours: u32) -> Vec<RouteTrafficSample> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(hours).hours()).into();
    RouteTrafficSample::query()
        .filter(RouteTrafficSample::sampled_at.gt(cutoff))
        .order_by(RouteTrafficSample::sampled_at.asc())
        .get()
        .await
        .unwrap_or_default()
}

/// Wake samples (non-null wake_ms) within the last `hours`, newest first.
pub async fn wakes(hours: u32) -> Vec<RouteTrafficSample> {
    let mut rows = rows(hours).await;
    rows.retain(|row| row.wake_ms.is_some());
    rows.reverse();

    rows
}

/// Samples for the given hosts within the last `hours`, oldest first.
pub async fn history(hosts: &[String], hours: u32) -> HashMap<String, Vec<Value>> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(hours).hours()).into();
    let rows = RouteTrafficSample::query()
        .filter(RouteTrafficSample::sampled_at.gt(cutoff))
        .order_by(RouteTrafficSample::sampled_at.asc())
        .get()
        .await
        .unwrap_or_default();

    let mut history: HashMap<String, Vec<Value>> = HashMap::new();
    for row in rows {
        if !hosts.contains(&row.host) {
            continue;
        }
        history.entry(row.host).or_default().push(json!({
            "requests": row.requests,
            "wake_ms": row.wake_ms,
            "sampled_at": row.sampled_at,
        }));
    }

    history
}
