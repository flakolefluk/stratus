//! Rolling-window budget arithmetic for organization API limits.

use laravel::model::update;
use laravel::time::Timestamp;

use crate::models::Organization;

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

/// Whether this window still needs a warning. A fresh limit resets the window
/// and the alert marker, so each window warns at most once.
pub fn should_alert(
    used: i64,
    limit: i64,
    percent: i32,
    alerted_at: Option<&Timestamp>,
    window_started: Option<&Timestamp>,
) -> bool {
    let percent = i64::from(percent.clamp(0, 100));
    if percent == 0 || limit <= 0 || used * 100 < limit * percent {
        return false;
    }

    match (alerted_at, window_started) {
        (Some(alerted), Some(started)) => alerted.as_second() < started.as_second(),
        (Some(_), None) => false,
        (None, _) => true,
    }
}

/// Warn an organization once per window when API usage crosses its alert
/// percentage. Runs fire-and-forget so the request that crossed the line is
/// not delayed.
pub fn maybe_alert_api_budget(organization: Organization, used: i64, limit: i64) {
    if !should_alert(
        used,
        limit,
        organization.usage_alert_threshold,
        organization.api_requests_alerted_at.as_ref(),
        organization.api_requests_window_started_at.as_ref(),
    ) {
        return;
    }

    let slug = organization.slug.clone();
    let organization_id = organization.id;
    let url = organization.notification_url.clone();
    let percent = i64::from(organization.usage_alert_threshold.clamp(0, 100));
    let resets_at = resets_at(organization.api_requests_window_started_at.as_ref());
    let mut organization = organization;
    laravel::task::spawn(async move {
        let _ = update!(organization {
            api_requests_alerted_at: Some(laravel::now())
        })
        .await;

        crate::services::audit::record(
            "organization.api_budget_warning",
            "organization",
            &slug,
            serde_json::json!({
                "organization_id": organization_id,
                "budget_requests": limit,
                "budget_used": used,
                "percent": percent,
                "resets_at": resets_at,
            }),
        )
        .await;

        let Some(url) = url.filter(|url| !url.trim().is_empty()) else {
            return;
        };
        let payload = serde_json::json!({
            "event": "organization.api_budget",
            "organization": { "id": organization_id, "slug": slug },
            "budget_requests": limit,
            "budget_used": used,
            "percent": percent,
            "resets_at": resets_at,
        });
        let delivery = crate::services::notifications::application_event(
            &url,
            crate::services::approvals::organization_webhook_secret(&organization).as_deref(),
            &slug,
            "organization.api_budget",
            payload,
        )
        .await;

        match delivery {
            Some(delivery) if delivery.status == "delivered" => {
                crate::services::audit::record(
                    "organization.api_budget_delivered",
                    "organization",
                    &slug,
                    serde_json::json!({
                        "status": delivery.response_code,
                        "attempts": delivery.attempts,
                        "delivery_id": delivery.id,
                    }),
                )
                .await;
            }
            Some(delivery) => {
                crate::services::audit::record(
                    "organization.api_budget_failed",
                    "organization",
                    &slug,
                    serde_json::json!({
                        "status": delivery.response_code,
                        "attempts": delivery.attempts,
                        "delivery_id": delivery.id,
                        "error": delivery.error,
                    }),
                )
                .await;
            }
            None => {
                crate::services::audit::record(
                    "organization.api_budget_failed",
                    "organization",
                    &slug,
                    serde_json::json!({ "error": "delivery was not recorded" }),
                )
                .await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_close_after_thirty_days() {
        let now = Timestamp::from_second(1_700_000_000).expect("valid timestamp");
        let old = Timestamp::from_second(now.as_second() - 31 * 24 * 60 * 60).expect("valid timestamp");
        let recent = Timestamp::from_second(now.as_second() - 24 * 60 * 60).expect("valid timestamp");

        assert!(window_expired(None, &now));
        assert!(window_expired(Some(&old), &now));
        assert!(!window_expired(Some(&recent), &now));
    }

    #[test]
    fn budget_alerts_fire_once_past_the_threshold() {
        let start = Timestamp::from_second(1_700_000_000).expect("valid timestamp");
        let before = Timestamp::from_second(1_699_000_000).expect("valid timestamp");
        let during = Timestamp::from_second(1_700_100_000).expect("valid timestamp");

        assert!(should_alert(80, 100, 80, None, Some(&start)));
        assert!(!should_alert(79, 100, 80, None, Some(&start)));
        assert!(!should_alert(90, 100, 80, Some(&during), Some(&start)));
        assert!(should_alert(90, 100, 80, Some(&before), Some(&start)));
        assert!(!should_alert(90, 100, 0, None, Some(&start)));
        assert!(!should_alert(1_000, 0, 80, None, Some(&start)));
    }

    #[test]
    fn remaining_never_goes_negative() {
        assert_eq!(remaining(None, 99), None);
        assert_eq!(remaining(Some(10), 3), Some(7));
        assert_eq!(remaining(Some(10), 12), Some(0));
        assert_eq!(resets_at(None), None);
    }
}
