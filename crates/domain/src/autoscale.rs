/// Runtime families with published request-capacity estimates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Runtime {
    LaravelRust,
    LaravelGo,
    Go,
    Rust,
    FastApi,
    Node,
    Bun,
    Deno,
}

impl Runtime {
    /// Requests in flight per vCPU, from Laravel Cloud's load tests.
    pub fn requests_per_vcpu(self) -> u32 {
        match self {
            Self::LaravelRust => 373,
            Self::LaravelGo => 348,
            Self::Go => 348,
            Self::Rust => 374,
            Self::FastApi => 145,
            Self::Node => 181,
            Self::Bun => 348,
            Self::Deno => 275,
        }
    }

    pub fn uses_all_vcpus(self) -> bool {
        !matches!(self, Self::Node | Self::Bun | Self::Deno)
    }

    pub fn all() -> [Self; 8] {
        [
            Self::LaravelRust,
            Self::LaravelGo,
            Self::Go,
            Self::Rust,
            Self::FastApi,
            Self::Node,
            Self::Bun,
            Self::Deno,
        ]
    }
}

/// Laravel Cloud lowers the CPU threshold for single-process runtimes:
///
/// `round(60 × usable_vcpus / instance_vcpus)`
pub fn cpu_threshold_percent(usable_vcpus: f64, instance_vcpus: f64) -> u32 {
    if usable_vcpus <= 0.0 || instance_vcpus <= 0.0 {
        return 60;
    }

    (60.0 * usable_vcpus / instance_vcpus).round().clamp(1.0, 100.0) as u32
}

/// `ceil(peak_in_flight / requests_per_replica)`, with a floor of one replica.
pub fn desired_replicas(peak_in_flight: u32, requests_per_replica: u32) -> u32 {
    if peak_in_flight == 0 {
        return 1;
    }

    let capacity = requests_per_replica.max(1);
    peak_in_flight.div_ceil(capacity).max(1)
}

/// PHP-FPM worker estimate: one worker per 30 MB, clamped to 10..=1000.
pub fn php_fpm_workers(memory_mb: u32) -> u32 {
    (memory_mb / 30).clamp(10, 1_000)
}

/// Laravel Cloud adds a replica once 70% of PHP-FPM workers are busy.
pub fn php_fpm_requests_per_replica(memory_mb: u32) -> u32 {
    ((php_fpm_workers(memory_mb) as f64) * 0.7).floor() as u32
}

/// Default Octane worker count: one third of the runtime PHP-FPM pool
/// (`floor(memory_mb / 30)` clamped 2..=512), with a floor of one.
pub fn php_octane_workers(memory_mb: u32) -> u32 {
    let fpm = (memory_mb / 30).clamp(2, 512);
    (fpm / 3).max(1)
}

/// Capacity for event-loop runtimes: requests-per-vCPU × usable vCPUs.
pub fn event_loop_requests_per_replica(runtime: Runtime, vcpus: u32) -> u32 {
    runtime.requests_per_vcpu() * vcpus.max(1)
}

/// Scale up by up to 10 replicas or 3× the current count, whichever adds more,
/// capped by the configured maximum.
pub fn scale_up_target(current: u32, maximum: Option<u32>) -> u32 {
    let target = current.saturating_add(10).max(current.saturating_mul(3));

    maximum.map_or(target, |max| target.min(max.max(current)))
}

/// Scale down one replica per minute, never below one.
pub fn scale_down_target(current: u32) -> u32 {
    current.saturating_sub(1).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_threshold_matches_the_formula() {
        assert_eq!(cpu_threshold_percent(1.0, 1.0), 60);
        assert_eq!(cpu_threshold_percent(1.0, 2.0), 30);
        assert_eq!(cpu_threshold_percent(4.0, 4.0), 60);
        assert_eq!(cpu_threshold_percent(0.0, 2.0), 60);
    }

    #[test]
    fn desired_replicas_rounds_up() {
        assert_eq!(desired_replicas(0, 11), 1);
        assert_eq!(desired_replicas(11, 11), 1);
        assert_eq!(desired_replicas(12, 11), 2);
        assert_eq!(desired_replicas(100, 11), 10);
        assert_eq!(desired_replicas(5, 0), 5);
    }

    #[test]
    fn php_octane_workers_are_one_third_of_the_fpm_pool() {
        assert_eq!(php_octane_workers(512), 5);
        assert_eq!(php_octane_workers(128), 1);
        assert_eq!(php_octane_workers(0), 1);
        assert_eq!(php_octane_workers(64 * 1024), 170);
    }

    #[test]
    fn php_fpm_memory_estimate() {
        assert_eq!(php_fpm_workers(512), 17);
        assert_eq!(php_fpm_requests_per_replica(512), 11);
        assert_eq!(php_fpm_workers(128), 10);
        assert_eq!(php_fpm_workers(64 * 1024), 1_000);
    }

    #[test]
    fn event_loop_capacity_by_runtime() {
        assert_eq!(event_loop_requests_per_replica(Runtime::LaravelRust, 2), 746);
        assert_eq!(event_loop_requests_per_replica(Runtime::Go, 2), 696);
        assert_eq!(event_loop_requests_per_replica(Runtime::Node, 2), 362);
        assert_eq!(event_loop_requests_per_replica(Runtime::Node, 1), 181);
    }

    #[test]
    fn scale_up_adds_ten_or_triples() {
        assert_eq!(scale_up_target(1, None), 11);
        assert_eq!(scale_up_target(5, None), 15);
        assert_eq!(scale_up_target(1, Some(10)), 10);
        assert_eq!(scale_up_target(8, Some(10)), 10);
    }

    #[test]
    fn scale_down_removes_one_and_floors_at_one() {
        assert_eq!(scale_down_target(5), 4);
        assert_eq!(scale_down_target(1), 1);
        assert_eq!(scale_down_target(0), 1);
    }

    #[test]
    fn every_runtime_has_positive_capacity() {
        for runtime in Runtime::all() {
            assert!(runtime.requests_per_vcpu() > 0);
        }
    }
}
