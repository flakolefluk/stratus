//! Per-token API rate limiting.
//!
//! One fixed one-minute window per API token, stored on the token row so it
//! works across replicas without a second service. `0` disables the limit.

pub const WINDOW_SECONDS: i64 = 60;

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// Requests allowed per token per minute; `STRATUS_API_RATE_LIMIT_PER_MINUTE`,
/// default 600, `0` disables.
pub fn window_limit() -> i64 {
    std::env::var("STRATUS_API_RATE_LIMIT_PER_MINUTE")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|limit| *limit >= 0)
        .unwrap_or(600)
}

/// A token's own limit when set, otherwise the platform default.
pub fn effective_limit(token_limit: Option<i64>) -> i64 {
    token_limit.filter(|limit| *limit > 0).unwrap_or_else(window_limit)
}

/// Advance the fixed window and return `(start, count, retry_after)`.
///
/// `retry_after` is set only when this request is refused.
pub fn take_slot(now: i64, started_at: Option<i64>, count: Option<i32>, limit: i64) -> (i64, i32, Option<i64>) {
    let (start, used) = match started_at {
        Some(start) if now.saturating_sub(start) < WINDOW_SECONDS => (start, count.unwrap_or(0).max(0)),
        _ => (now, 0),
    };

    if i64::from(used) >= limit {
        let retry_after = (WINDOW_SECONDS - now.saturating_sub(start)).clamp(1, WINDOW_SECONDS);
        return (start, used, Some(retry_after));
    }

    (start, used + 1, None)
}

#[cfg(test)]
mod tests {
    use super::{WINDOW_SECONDS, effective_limit, take_slot};

    #[test]
    fn token_limits_override_the_platform_default() {
        assert_eq!(effective_limit(Some(5)), 5);
        assert_eq!(effective_limit(None), super::window_limit());
        assert_eq!(effective_limit(Some(0)), super::window_limit());
    }

    #[test]
    fn spends_slots_inside_one_window() {
        let (start, count, refused) = take_slot(1_000, Some(990), Some(2), 3);
        assert_eq!(start, 990);
        assert_eq!(count, 3);
        assert_eq!(refused, None);
    }

    #[test]
    fn refuses_when_the_window_is_full_and_reports_retry_after() {
        let (start, count, refused) = take_slot(1_030, Some(1_000), Some(3), 3);
        assert_eq!(start, 1_000);
        assert_eq!(count, 3);
        assert_eq!(refused, Some(WINDOW_SECONDS - 30));
    }

    #[test]
    fn opens_a_new_window_after_a_minute() {
        let (start, count, refused) = take_slot(1_060, Some(1_000), Some(3), 3);
        assert_eq!(start, 1_060);
        assert_eq!(count, 1);
        assert_eq!(refused, None);
    }

    #[test]
    fn missing_state_starts_fresh() {
        let (start, count, refused) = take_slot(42, None, None, 1);
        assert_eq!((start, count, refused), (42, 1, None));
    }
}
