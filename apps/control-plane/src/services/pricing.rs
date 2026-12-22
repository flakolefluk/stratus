//! Configurable micro-USD pricing for metered resources and API requests.
//!
//! Every rate defaults to 0, which leaves an install unpriced. Rates are
//! configured per billing hour for resource buckets (whose quantities are
//! stored as seconds) and per 1,000 requests for API usage.

use serde::Serialize;

pub const API_COST_ENV: &str = "STRATUS_API_COST_MICROS_PER_1K_REQUESTS";
pub const COMPUTE_COST_ENV: &str = "STRATUS_COMPUTE_COST_MICROS_PER_REPLICA_HOUR";
pub const SCHEDULER_COST_ENV: &str = "STRATUS_SCHEDULER_COST_MICROS_PER_HOUR";
pub const QUEUE_COST_ENV: &str = "STRATUS_QUEUE_COST_MICROS_PER_WORKER_HOUR";
pub const DATABASE_COST_ENV: &str = "STRATUS_DATABASE_COST_MICROS_PER_GIB_HOUR";
pub const CACHE_COST_ENV: &str = "STRATUS_CACHE_COST_MICROS_PER_MIB_HOUR";

const SECONDS_PER_HOUR: f64 = 3_600.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
pub struct Pricing {
    pub api_micros_per_1k_requests: i64,
    pub compute_micros_per_replica_hour: i64,
    pub scheduler_micros_per_hour: i64,
    pub queue_micros_per_worker_hour: i64,
    pub database_micros_per_gib_hour: i64,
    pub cache_micros_per_mib_hour: i64,
}

fn env_micros(name: &str) -> i64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<i64>().ok())
        .unwrap_or(0)
        .max(0)
}

impl Pricing {
    pub fn current() -> Self {
        Self {
            api_micros_per_1k_requests: env_micros(API_COST_ENV),
            compute_micros_per_replica_hour: env_micros(COMPUTE_COST_ENV),
            scheduler_micros_per_hour: env_micros(SCHEDULER_COST_ENV),
            queue_micros_per_worker_hour: env_micros(QUEUE_COST_ENV),
            database_micros_per_gib_hour: env_micros(DATABASE_COST_ENV),
            cache_micros_per_mib_hour: env_micros(CACHE_COST_ENV),
        }
    }

    pub fn api_cost_micros(&self, requests: i64) -> i64 {
        requests.max(0) * self.api_micros_per_1k_requests.max(0) / 1_000
    }

    /// Hourly rate for a usage bucket kind/unit pair, in micro-USD.
    pub fn resource_rate_micros(&self, kind: &str, unit: &str) -> i64 {
        match (kind, unit) {
            ("compute", "replica_seconds") => self.compute_micros_per_replica_hour,
            ("scheduler", "cronjob_seconds") => self.scheduler_micros_per_hour,
            ("queue", "worker_seconds") => self.queue_micros_per_worker_hour,
            ("database", "gib_seconds") => self.database_micros_per_gib_hour,
            ("cache", "mib_seconds") => self.cache_micros_per_mib_hour,
            _ => 0,
        }
    }

    pub fn resource_cost_micros(&self, kind: &str, unit: &str, quantity: f64) -> i64 {
        let rate = self.resource_rate_micros(kind, unit);
        if rate <= 0 || !quantity.is_finite() || quantity <= 0.0 {
            return 0;
        }

        let micros = quantity * rate as f64 / SECONDS_PER_HOUR;
        if micros >= i64::MAX as f64 {
            i64::MAX
        } else {
            micros.round() as i64
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn priced() -> Pricing {
        Pricing {
            api_micros_per_1k_requests: 500,
            compute_micros_per_replica_hour: 1_000,
            scheduler_micros_per_hour: 2_000,
            queue_micros_per_worker_hour: 3_000,
            database_micros_per_gib_hour: 4_000,
            cache_micros_per_mib_hour: 5_000,
        }
    }

    #[test]
    fn api_cost_uses_integer_per_thousand_pricing() {
        let pricing = priced();

        assert_eq!(pricing.api_cost_micros(0), 0);
        assert_eq!(pricing.api_cost_micros(1_000), 500);
        assert_eq!(pricing.api_cost_micros(2_500), 1_250);
        assert_eq!(pricing.api_cost_micros(-4), 0);
    }

    #[test]
    fn resource_cost_converts_seconds_to_hours() {
        let pricing = priced();

        assert_eq!(pricing.resource_rate_micros("compute", "replica_seconds"), 1_000);
        assert_eq!(
            pricing.resource_cost_micros("compute", "replica_seconds", 3_600.0),
            1_000
        );
        assert_eq!(
            pricing.resource_cost_micros("scheduler", "cronjob_seconds", 1_800.0),
            1_000
        );
        assert_eq!(pricing.resource_cost_micros("queue", "worker_seconds", 7_200.0), 6_000);
        assert_eq!(pricing.resource_cost_micros("database", "gib_seconds", 900.0), 1_000);
        assert_eq!(pricing.resource_cost_micros("cache", "mib_seconds", 720.0), 1_000);
        assert_eq!(pricing.resource_cost_micros("compute", "unknown", 3_600.0), 0);
        assert_eq!(pricing.resource_cost_micros("compute", "replica_seconds", 0.0), 0);
        assert_eq!(pricing.resource_cost_micros("compute", "replica_seconds", f64::NAN), 0);
    }

    #[test]
    fn unpriced_rates_cost_zero() {
        let pricing = Pricing::default();

        assert_eq!(pricing.api_cost_micros(10_000), 0);
        assert_eq!(pricing.resource_rate_micros("database", "gib_seconds"), 0);
        assert_eq!(pricing.resource_cost_micros("database", "gib_seconds", 10_000.0), 0);
    }
}
