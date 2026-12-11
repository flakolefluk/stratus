//! In-process HTTP metrics for the Prometheus endpoint.
//!
//! Counters reset on restart (Prometheus handles that); they are process-local
//! and cheap enough to update in a middleware.

use std::sync::atomic::{AtomicU64, Ordering};

static REQUESTS: AtomicU64 = AtomicU64::new(0);
static IN_FLIGHT: AtomicU64 = AtomicU64::new(0);
static STATUS_2XX: AtomicU64 = AtomicU64::new(0);
static STATUS_3XX: AtomicU64 = AtomicU64::new(0);
static STATUS_4XX: AtomicU64 = AtomicU64::new(0);
static STATUS_5XX: AtomicU64 = AtomicU64::new(0);
static DURATION_MICROS: AtomicU64 = AtomicU64::new(0);

pub struct Snapshot {
    pub requests: u64,
    pub in_flight: u64,
    pub status_2xx: u64,
    pub status_3xx: u64,
    pub status_4xx: u64,
    pub status_5xx: u64,
    pub duration_seconds: f64,
}

pub fn begin() -> std::time::Instant {
    IN_FLIGHT.fetch_add(1, Ordering::Relaxed);
    std::time::Instant::now()
}

pub fn finish(started: std::time::Instant, status: u16) {
    IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
    REQUESTS.fetch_add(1, Ordering::Relaxed);
    DURATION_MICROS.fetch_add(started.elapsed().as_micros() as u64, Ordering::Relaxed);

    let counter = match status {
        200..=299 => &STATUS_2XX,
        300..=399 => &STATUS_3XX,
        400..=499 => &STATUS_4XX,
        _ => &STATUS_5XX,
    };
    counter.fetch_add(1, Ordering::Relaxed);
}

pub fn snapshot() -> Snapshot {
    Snapshot {
        requests: REQUESTS.load(Ordering::Relaxed),
        in_flight: IN_FLIGHT.load(Ordering::Relaxed),
        status_2xx: STATUS_2XX.load(Ordering::Relaxed),
        status_3xx: STATUS_3XX.load(Ordering::Relaxed),
        status_4xx: STATUS_4XX.load(Ordering::Relaxed),
        status_5xx: STATUS_5XX.load(Ordering::Relaxed),
        duration_seconds: DURATION_MICROS.load(Ordering::Relaxed) as f64 / 1_000_000.0,
    }
}

#[cfg(test)]
mod tests {
    use super::{begin, finish, snapshot};

    #[test]
    fn records_status_classes_and_duration() {
        let before = snapshot();
        finish(begin(), 200);
        finish(begin(), 302);
        finish(begin(), 404);
        finish(begin(), 503);
        let after = snapshot();

        assert_eq!(after.requests, before.requests + 4);
        assert_eq!(after.status_2xx, before.status_2xx + 1);
        assert_eq!(after.status_3xx, before.status_3xx + 1);
        assert_eq!(after.status_4xx, before.status_4xx + 1);
        assert_eq!(after.status_5xx, before.status_5xx + 1);
        assert_eq!(after.in_flight, before.in_flight);
        assert!(after.duration_seconds >= before.duration_seconds);
    }
}
