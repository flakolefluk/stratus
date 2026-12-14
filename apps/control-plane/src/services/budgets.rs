//! Rolling-window budget arithmetic for organization API limits.

use laravel::time::Timestamp;

/// Organization budgets reset every 30 days.
pub const WINDOW_SECONDS: i64 = 30 * 24 * 60 * 60;

pub fn window_expired(started: Option<&Timestamp>, now: &Timestamp) -> bool {
    started.is_none_or(|started| now.as_second() - started.as_second() >= WINDOW_SECONDS)
}

pub fn remaining(limit: Option<i64>, used: i64) -> Option<i64> {
    limit.map(|limit| (limit - used).max(0))
}

/// Unix second when the current window ends.
pub fn resets_at(started: Option<&Timestamp>) -> Option<i64> {
    started.map(|started| started.as_second() + WINDOW_SECONDS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use laravel::prelude::*;

    #[test]
    fn windows_close_after_thirty_days() {
        let now = laravel::now();
        assert!(window_expired(None, &now));
        assert!(window_expired(Some(&now.clone().minus(31.days())), &now));
        assert!(!window_expired(Some(&now.clone().minus(1.days())), &now));
    }

    #[test]
    fn remaining_never_goes_negative() {
        assert_eq!(remaining(None, 99), None);
        assert_eq!(remaining(Some(10), 3), Some(7));
        assert_eq!(remaining(Some(10), 12), Some(0));
        assert_eq!(resets_at(None), None);
    }
}
