//! Alert application owners when a certificate is close to expiry.

use laravel::prelude::*;
use serde_json::json;
use time::OffsetDateTime;

use crate::models::{Application, AuditLog, Domain, Environment};
use crate::services::{audit, certificates, notifications};

const DEDUPE_HOURS: i64 = 24;

fn default_threshold() -> i64 {
    std::env::var("STRATUS_CERT_ALERT_DAYS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(14)
}

/// True when a certificate is at or below the threshold.
pub fn alert_due(days_remaining: Option<i64>, threshold_days: i64) -> bool {
    days_remaining.is_some_and(|days| days <= threshold_days)
}

async fn recently_alerted(host: &str) -> Result<bool, String> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(DEDUPE_HOURS.hours()).into();

    Ok(AuditLog::query()
        .filter(AuditLog::action.eq("certificate.expiry_alert"))
        .filter(AuditLog::subject_id.eq(host.to_string()))
        .filter(AuditLog::created_at.gt(cutoff))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .is_some())
}

/// Email/webhook owners about certificates at or below `threshold_days`.
pub async fn send_alerts(threshold_days: Option<i64>) -> Result<usize, String> {
    let threshold = threshold_days.unwrap_or_else(default_threshold);
    let domains = Domain::query().get().await.map_err(|error| error.to_string())?;
    let mut sent = 0;

    for domain in domains {
        let Some(certificate) = certificates::show(&domain.hostname).await? else {
            continue;
        };
        let (days_remaining, _) = certificates::certificate_state(&certificate.expires_at, OffsetDateTime::now_utc());
        if !alert_due(days_remaining, threshold) || recently_alerted(&domain.hostname).await? {
            continue;
        }

        let Some(environment) = Environment::query()
            .filter(Environment::id.eq(domain.environment_id))
            .first()
            .await
            .map_err(|error| error.to_string())?
        else {
            continue;
        };
        let Ok(application) = Application::find_or_fail(environment.application_id).await else {
            continue;
        };

        let payload = json!({
            "event": "certificate.expiring",
            "application": application.slug,
            "host": domain.hostname,
            "expires_at": certificate.expires_at,
            "days_remaining": days_remaining,
            "threshold_days": threshold,
        });
        let mut delivered = false;

        if let Some(url) = application
            .notifications_url
            .as_deref()
            .filter(|url| !url.trim().is_empty())
        {
            notifications::event(Some(url), application.notifications_secret.as_deref(), payload.clone()).await;
            delivered = true;
        }

        if let Some(email) = application
            .notifications_email
            .as_deref()
            .filter(|email| !email.trim().is_empty())
        {
            match laravel::mail::to(email)
                .send(crate::mail::CertificateExpiryMail {
                    application: application.name.clone(),
                    host: domain.hostname.clone(),
                    days_remaining: days_remaining.unwrap_or(0),
                    expires_at: certificate.expires_at.clone(),
                })
                .await
            {
                Ok(_) => delivered = true,
                Err(error) => {
                    tracing::warn!(%error, host = %domain.hostname, "certificate alert email failed")
                }
            }
        }

        if delivered {
            audit::record(
                "certificate.expiry_alert",
                "host",
                &domain.hostname,
                json!({ "days_remaining": days_remaining, "threshold_days": threshold }),
            )
            .await;
            sent += 1;
        }
    }

    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alerts_at_or_below_the_threshold() {
        assert!(alert_due(Some(5), 14));
        assert!(alert_due(Some(14), 14));
        assert!(alert_due(Some(-1), 14));
        assert!(!alert_due(Some(15), 14));
        assert!(!alert_due(None, 14));
    }
}
