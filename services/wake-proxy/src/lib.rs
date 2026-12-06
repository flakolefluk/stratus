//! Sleep and wake decisions for the TCP wake proxy.
//!
//! The network and Kubernetes halves live in `main.rs`; these pure helpers are
//! unit tested without a cluster.

use std::time::Duration;

/// Whether the target should be scaled to zero now.
///
/// A target sleeps only when nothing is connected and it has been idle for at
/// least `sleep_after`. A zero or absent `sleep_after` disables sleeping.
pub fn should_sleep(active_connections: usize, idle_for: Duration, sleep_after: Duration) -> bool {
    sleep_after > Duration::ZERO && active_connections == 0 && idle_for >= sleep_after
}

/// Parse a positive number of seconds, treating empty and invalid values as
/// "disabled" (zero).
pub fn parse_sleep_after(value: Option<&str>) -> Duration {
    value
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(Duration::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleeps_only_when_idle_past_the_threshold() {
        let after = Duration::from_secs(60);

        assert!(!should_sleep(0, Duration::from_secs(59), after));
        assert!(should_sleep(0, Duration::from_secs(60), after));
        assert!(!should_sleep(1, Duration::from_secs(600), after));
    }

    #[test]
    fn a_zero_threshold_disables_sleeping() {
        assert!(!should_sleep(0, Duration::from_secs(600), Duration::ZERO));
    }

    #[test]
    fn parses_sleep_after_with_a_disabled_default() {
        assert_eq!(parse_sleep_after(Some("45")), Duration::from_secs(45));
        assert_eq!(parse_sleep_after(Some(" 90 ")), Duration::from_secs(90));
        assert_eq!(parse_sleep_after(Some("nope")), Duration::ZERO);
        assert_eq!(parse_sleep_after(None), Duration::ZERO);
    }
}
