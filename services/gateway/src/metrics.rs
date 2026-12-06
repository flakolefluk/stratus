//! Prometheus counters for the edge gateway.

use std::sync::atomic::{AtomicU64, Ordering};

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
}
