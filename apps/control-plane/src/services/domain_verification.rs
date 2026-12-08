use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Application, AuditLog, Domain, Environment};

/// Re-check pending custom domains and mark the ones that now resolve.
pub async fn verify_pending() -> Result<usize, String> {
    let domains = Domain::query()
        .filter(Domain::status.eq("pending"))
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let mut verified = 0;

    for mut domain in domains {
        let resolved = tokio::net::lookup_host((domain.hostname.as_str(), 80))
            .await
            .map(|mut addresses| addresses.next().is_some())
            .unwrap_or(false);
        if !resolved {
            continue;
        }

        update!(domain {
            status: "verified".to_string()
        })
        .await
        .map_err(|error| error.to_string())?;
        crate::services::audit::record(
            "domain.verified",
            "domain",
            &domain.hostname,
            json!({ "environment_id": domain.environment_id, "automatic": true }),
        )
        .await;
        verified += 1;
    }

    Ok(verified)
}

fn pending_alert_days() -> i64 {
    std::env::var("STRATUS_DOMAIN_PENDING_ALERT_DAYS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|days| *days > 0)
        .unwrap_or(7)
}

/// Email the application alert address when a pending domain has not resolved
/// for the configured number of days, at most once a week per domain.
pub async fn send_stalled_alerts() -> Result<usize, String> {
    let days = pending_alert_days();
    let cutoff: laravel::time::Timestamp = laravel::now().minus(days.days()).into();
    let domains = Domain::query()
        .filter(Domain::status.eq("pending"))
        .filter(Domain::created_at.lt(cutoff))
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let mut sent = 0;

    for domain in domains {
        if recently_alerted(&domain.hostname).await? {
            continue;
        }
        let Ok(environment) = Environment::find_or_fail(domain.environment_id).await else {
            continue;
        };
        let Ok(application) = Application::find_or_fail(environment.application_id).await else {
            continue;
        };
        let Some(email) = application
            .notifications_email
            .as_deref()
            .filter(|email| !email.trim().is_empty())
        else {
            continue;
        };

        match laravel::mail::to(email)
            .send(crate::mail::DomainPendingMail {
                application: application.name.clone(),
                environment: environment.slug.clone(),
                hostname: domain.hostname.clone(),
                days,
            })
            .await
        {
            Ok(_) => {
                crate::services::audit::record(
                    "domain.verification_stalled",
                    "domain",
                    &domain.hostname,
                    json!({ "environment": environment.slug, "days": days }),
                )
                .await;
                sent += 1;
            }
            Err(error) => tracing::warn!(%error, hostname = %domain.hostname, "domain pending email failed"),
        }
    }

    Ok(sent)
}

async fn recently_alerted(hostname: &str) -> Result<bool, String> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(7.days()).into();

    Ok(AuditLog::query()
        .filter(AuditLog::action.eq("domain.verification_stalled"))
        .filter(AuditLog::subject_id.eq(hostname.to_string()))
        .filter(AuditLog::created_at.gt(cutoff))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .is_some())
}
