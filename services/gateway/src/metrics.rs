//! Prometheus counters for the edge gateway.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub struct HostMetrics {
    pub requests: AtomicU64,
    pub last_seen: AtomicU64,
    pub last_wake_ms: AtomicU64,
    pub errors_5xx: AtomicU64,
    pub canary_requests: AtomicU64,
    pub canary_5xx: AtomicU64,
}

#[derive(Default)]
pub struct Metrics {
    pub requests: AtomicU64,
    pub responses_2xx: AtomicU64,
    pub responses_3xx: AtomicU64,
    pub responses_4xx: AtomicU64,
    pub responses_5xx: AtomicU64,
    pub cache_hits: AtomicU64,
    pub canary_requests: AtomicU64,
    pub maintenance_responses: AtomicU64,
    pub paused_responses: AtomicU64,
    pub rate_limited: AtomicU64,
    pub upstream_errors: AtomicU64,
    pub websockets: AtomicU64,
    pub wakes: AtomicU64,
    hosts: Mutex<HashMap<String, HostMetrics>>,
}

impl Metrics {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_status(&self, status: u16) {
        self.requests.fetch_add(1, Ordering::Relaxed);

        match status / 100 {
            2 => self.responses_2xx.fetch_add(1, Ordering::Relaxed),
            3 => self.responses_3xx.fetch_add(1, Ordering::Relaxed),
            4 => self.responses_4xx.fetch_add(1, Ordering::Relaxed),
            5 => self.responses_5xx.fetch_add(1, Ordering::Relaxed),
            _ => 0,
        };
    }

    pub fn inc(&self, counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    /// Count a request against its routed host and remember when it happened.
    pub fn record_host(&self, host: &str, now_unix: u64, status: u16) {
        let mut hosts = self.hosts.lock().expect("host metrics poisoned");
        let stats = hosts.entry(host.to_string()).or_default();
        stats.requests.fetch_add(1, Ordering::Relaxed);
        stats.last_seen.store(now_unix, Ordering::Relaxed);
        if status >= 500 {
            stats.errors_5xx.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Count a request that was routed to the environment's canary upstream.
    pub fn record_canary(&self, host: &str, status: u16) {
        let mut hosts = self.hosts.lock().expect("host metrics poisoned");
        let stats = hosts.entry(host.to_string()).or_default();
        stats.canary_requests.fetch_add(1, Ordering::Relaxed);
        if status >= 500 {
            stats.canary_5xx.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Remember how long the last scale-to-zero wake took for a host.
    pub fn record_wake(&self, host: &str, milliseconds: u64) {
        let mut hosts = self.hosts.lock().expect("host metrics poisoned");
        hosts
            .entry(host.to_string())
            .or_default()
            .last_wake_ms
            .store(milliseconds, Ordering::Relaxed);
    }

    pub fn render(&self, routes: usize) -> String {
        let mut text = String::new();
        let mut metric = |name: &str, help: &str, value: u64| {
            text.push_str(&format!(
                "# HELP {name} {help}\n# TYPE {name} counter\n{name} {value}\n"
            ));
        };

        metric(
            "stratus_gateway_requests_total",
            "Requests handled by the gateway.",
            self.requests.load(Ordering::Relaxed),
        );
        metric(
            "stratus_gateway_responses_2xx_total",
            "Responses with a 2xx status.",
            self.responses_2xx.load(Ordering::Relaxed),
        );
        metric(
            "stratus_gateway_responses_3xx_total",
            "Responses with a 3xx status.",
            self.responses_3xx.load(Ordering::Relaxed),
        );
        metric(
            "stratus_gateway_responses_4xx_total",
            "Responses with a 4xx status.",
            self.responses_4xx.load(Ordering::Relaxed),
        );
        metric(
            "stratus_gateway_responses_5xx_total",
            "Responses with a 5xx status.",
            self.responses_5xx.load(Ordering::Relaxed),
        );
        metric(
            "stratus_gateway_cache_hits_total",
            "Response cache hits.",
            self.cache_hits.load(Ordering::Relaxed),
        );
        metric(
            "stratus_gateway_canary_requests_total",
            "Requests routed to a canary.",
            self.canary_requests.load(Ordering::Relaxed),
        );
        metric(
            "stratus_gateway_maintenance_responses_total",
            "Maintenance page responses.",
            self.maintenance_responses.load(Ordering::Relaxed),
        );
        metric(
            "stratus_gateway_paused_responses_total",
            "Paused environment responses.",
            self.paused_responses.load(Ordering::Relaxed),
        );
        metric(
            "stratus_gateway_rate_limited_total",
            "Requests rejected by the rate limiter.",
            self.rate_limited.load(Ordering::Relaxed),
        );
        metric(
            "stratus_gateway_upstream_errors_total",
            "Upstream request failures.",
            self.upstream_errors.load(Ordering::Relaxed),
        );
        metric(
            "stratus_gateway_websockets_total",
            "WebSocket upgrade requests.",
            self.websockets.load(Ordering::Relaxed),
        );
        metric(
            "stratus_gateway_wakes_total",
            "Scale-to-zero wake attempts.",
            self.wakes.load(Ordering::Relaxed),
        );

        text.push_str(&format!(
            "# HELP stratus_gateway_routes Gauge of configured host routes.\n\
             # TYPE stratus_gateway_routes gauge\n\
             stratus_gateway_routes {routes}\n"
        ));

        let mut hosts: Vec<(String, u64, u64, u64, u64, u64, u64)> = self
            .hosts
            .lock()
            .expect("host metrics poisoned")
            .iter()
            .map(|(host, stats)| {
                (
                    host.clone(),
                    stats.requests.load(Ordering::Relaxed),
                    stats.last_seen.load(Ordering::Relaxed),
                    stats.last_wake_ms.load(Ordering::Relaxed),
                    stats.errors_5xx.load(Ordering::Relaxed),
                    stats.canary_requests.load(Ordering::Relaxed),
                    stats.canary_5xx.load(Ordering::Relaxed),
                )
            })
            .collect();
        hosts.sort_by(|left, right| left.0.cmp(&right.0));

        if !hosts.is_empty() {
            text.push_str("# HELP stratus_gateway_host_requests_total Requests by routed host.\n");
            text.push_str("# TYPE stratus_gateway_host_requests_total counter\n");
            for (host, requests, _, _, _, _, _) in &hosts {
                text.push_str(&format!(
                    "stratus_gateway_host_requests_total{{host=\"{host}\"}} {requests}\n"
                ));
            }
            text.push_str("# HELP stratus_gateway_host_last_request_seconds Unix time of the last request by host.\n");
            text.push_str("# TYPE stratus_gateway_host_last_request_seconds gauge\n");
            for (host, _, last_seen, _, _, _, _) in &hosts {
                text.push_str(&format!(
                    "stratus_gateway_host_last_request_seconds{{host=\"{host}\"}} {last_seen}\n"
                ));
            }
            text.push_str(
                "# HELP stratus_gateway_last_wake_milliseconds Duration of the last scale-to-zero wake by host.\n",
            );
            text.push_str("# TYPE stratus_gateway_last_wake_milliseconds gauge\n");
            for (host, _, _, wake_ms, _, _, _) in &hosts {
                text.push_str(&format!(
                    "stratus_gateway_last_wake_milliseconds{{host=\"{host}\"}} {wake_ms}\n"
                ));
            }
            text.push_str("# HELP stratus_gateway_host_responses_5xx_total Responses with a 5xx status by host.\n");
            text.push_str("# TYPE stratus_gateway_host_responses_5xx_total counter\n");
            for (host, _, _, _, errors, _, _) in &hosts {
                text.push_str(&format!(
                    "stratus_gateway_host_responses_5xx_total{{host=\"{host}\"}} {errors}\n"
                ));
            }
            text.push_str("# HELP stratus_gateway_host_canary_requests_total Canary-routed requests by host.\n");
            text.push_str("# TYPE stratus_gateway_host_canary_requests_total counter\n");
            for (host, _, _, _, _, canary_requests, _) in &hosts {
                text.push_str(&format!(
                    "stratus_gateway_host_canary_requests_total{{host=\"{host}\"}} {canary_requests}\n"
                ));
            }
            text.push_str(
                "# HELP stratus_gateway_host_canary_responses_5xx_total 5xx responses from a canary by host.\n",
            );
            text.push_str("# TYPE stratus_gateway_host_canary_responses_5xx_total counter\n");
            for (host, _, _, _, _, _, canary_5xx) in &hosts {
                text.push_str(&format!(
                    "stratus_gateway_host_canary_responses_5xx_total{{host=\"{host}\"}} {canary_5xx}\n"
                ));
            }
        }

        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_prometheus_text() {
        let metrics = Metrics::new();
        metrics.record_status(200);
        metrics.record_status(503);
        metrics.inc(&metrics.cache_hits);

        let text = metrics.render(3);

        assert!(text.contains("stratus_gateway_requests_total 2"));
        assert!(text.contains("stratus_gateway_responses_2xx_total 1"));
        assert!(text.contains("stratus_gateway_responses_5xx_total 1"));
        assert!(text.contains("stratus_gateway_cache_hits_total 1"));
        assert!(text.contains("stratus_gateway_routes 3"));
    }

    #[test]
    fn renders_per_host_traffic() {
        let metrics = Metrics::new();
        metrics.record_host("staging.siren.local", 1_765_000_000, 200);
        metrics.record_host("staging.siren.local", 1_765_000_060, 503);
        metrics.record_host("siren.local", 1_765_000_030, 200);

        let text = metrics.render(2);

        assert!(text.contains("stratus_gateway_host_requests_total{host=\"staging.siren.local\"} 2"));
        assert!(text.contains("stratus_gateway_host_requests_total{host=\"siren.local\"} 1"));
        assert!(text.contains("stratus_gateway_host_last_request_seconds{host=\"staging.siren.local\"} 1765000060"));
        assert!(text.contains("stratus_gateway_host_responses_5xx_total{host=\"staging.siren.local\"} 1"));

        metrics.record_wake("staging.siren.local", 1234);
        metrics.record_canary("staging.siren.local", 200);
        metrics.record_canary("staging.siren.local", 503);
        let text = metrics.render(2);
        assert!(text.contains("stratus_gateway_last_wake_milliseconds{host=\"staging.siren.local\"} 1234"));
        assert!(text.contains("stratus_gateway_host_canary_requests_total{host=\"staging.siren.local\"} 2"));
        assert!(text.contains("stratus_gateway_host_canary_responses_5xx_total{host=\"staging.siren.local\"} 1"));
    }
}
