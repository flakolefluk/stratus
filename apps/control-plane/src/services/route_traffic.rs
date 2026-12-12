//! Per-host gateway traffic history.
//!
//! The gateway exposes cumulative request counts and wake latency per host.
//! The sampler stores a row per host so the route table can draw a trend
//! instead of only the latest counter.

use std::collections::HashMap;
use std::time::Duration;

use kube::Client;
use laravel::model::create;
use laravel::prelude::*;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::models::{Cluster, RouteTrafficSample};
use crate::services::certificates::default_edge_namespace;

/// How long a single gateway scrape may take before it is skipped.
const SCRAPE_TIMEOUT: Duration = Duration::from_secs(3);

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

fn gateway_service() -> String {
    std::env::var("STRATUS_GATEWAY_SERVICE").unwrap_or_else(|_| "stratus-gateway".to_string())
}

fn metrics_port() -> String {
    std::env::var("STRATUS_GATEWAY_METRICS_PORT").unwrap_or_else(|_| "9090".to_string())
}

/// Current per-host counters from every edge in the platform: the local
/// gateway plus each registered cluster's edge namespace.
///
/// A registration or scrape that fails is skipped so one unreachable data
/// plane cannot take down the route table.
pub async fn current() -> HashMap<String, HostTraffic> {
    let mut traffic = match Client::try_default().await {
        Ok(client) => scrape(&client, &namespace()).await,
        Err(_) => HashMap::new(),
    };

    let Ok(clusters) = Cluster::query().order_by(Cluster::name.asc()).get().await else {
        return traffic;
    };
    for cluster in clusters {
        let Ok(target) = crate::services::clusters::target(&cluster.name).await else {
            continue;
        };
        let edge = cluster.edge_namespace.clone().unwrap_or_else(default_edge_namespace);
        merge(&mut traffic, scrape(&target.client, &edge).await);
    }

    traffic
}

/// Read one gateway's Prometheus endpoint through the Kubernetes service proxy.
async fn scrape(client: &Client, namespace: &str) -> HashMap<String, HostTraffic> {
    let path = format!(
        "/api/v1/namespaces/{namespace}/services/{}:{}/proxy/metrics",
        gateway_service(),
        metrics_port()
    );
    let Ok(request) = http::Request::builder().uri(path).body(Vec::new()) else {
        return HashMap::new();
    };
    let Ok(Ok(text)) = tokio::time::timeout(SCRAPE_TIMEOUT, client.request_text(request)).await else {
        return HashMap::new();
    };

    parse(&text)
}

fn parse(text: &str) -> HashMap<String, HostTraffic> {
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

/// Add counters from another edge. Hosts are cumulative counters, so the
/// larger value wins when a host appears on two edges (e.g. during a move).
fn merge(into: &mut HashMap<String, HostTraffic>, other: HashMap<String, HostTraffic>) {
    for (host, stats) in other {
        let entry = into.entry(host).or_default();
        entry.requests = entry.requests.max(stats.requests);
        entry.errors_5xx = entry.errors_5xx.max(stats.errors_5xx);
        entry.canary_requests = entry.canary_requests.max(stats.canary_requests);
        entry.canary_5xx = entry.canary_5xx.max(stats.canary_5xx);
        if stats.wake_ms.is_some() {
            entry.wake_ms = stats.wake_ms;
        }
        if stats.last_request_at.is_some() {
            entry.last_request_at = stats.last_request_at;
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(lines: &[&str]) -> String {
        lines.join("\n")
    }

    #[test]
    fn parses_host_metrics_from_one_gateway() {
        let text = sample(&[
            "# TYPE stratus_gateway_host_requests_total counter",
            "stratus_gateway_host_requests_total{host=\"a.siren.local\"} 12",
            "stratus_gateway_host_requests_total{host=\"b.siren.local\"} 3",
            "stratus_gateway_host_last_request_seconds{host=\"a.siren.local\"} 1700000000",
            "stratus_gateway_last_wake_milliseconds{host=\"a.siren.local\"} 850",
            "stratus_gateway_host_responses_5xx_total{host=\"a.siren.local\"} 1",
            "stratus_gateway_host_canary_requests_total{host=\"a.siren.local\"} 2",
            "stratus_gateway_host_canary_responses_5xx_total{host=\"a.siren.local\"} 0",
        ]);

        let traffic = parse(&text);

        assert_eq!(traffic.len(), 2);
        let a = &traffic["a.siren.local"];
        assert_eq!(a.requests, 12);
        assert_eq!(a.wake_ms, Some(850));
        assert_eq!(a.errors_5xx, 1);
        assert_eq!(a.canary_requests, 2);
        assert!(
            a.last_request_at
                .as_deref()
                .is_some_and(|at| at.starts_with("2023-11-14"))
        );
        assert_eq!(traffic["b.siren.local"].requests, 3);
    }

    #[test]
    fn merging_edges_keeps_the_largest_counter_per_host() {
        let mut local = parse(&sample(&[
            "stratus_gateway_host_requests_total{host=\"a.siren.local\"} 4",
            "stratus_gateway_host_requests_total{host=\"local.siren.local\"} 9",
        ]));
        let remote = parse(&sample(&[
            "stratus_gateway_host_requests_total{host=\"a.siren.local\"} 11",
            "stratus_gateway_host_requests_total{host=\"remote.siren.local\"} 2",
            "stratus_gateway_last_wake_milliseconds{host=\"remote.siren.local\"} 700",
        ]));

        merge(&mut local, remote);

        assert_eq!(local.len(), 3);
        assert_eq!(local["a.siren.local"].requests, 11);
        assert_eq!(local["local.siren.local"].requests, 9);
        assert_eq!(local["remote.siren.local"].requests, 2);
        assert_eq!(local["remote.siren.local"].wake_ms, Some(700));
    }

    #[test]
    fn ignoring_lines_without_a_host_label() {
        let traffic = parse(&sample(&[
            "stratus_gateway_routes 3",
            "stratus_gateway_requests_total 40",
            "not a metric line",
        ]));

        assert!(traffic.is_empty());
    }
}
