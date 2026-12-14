use laravel::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use crate::models::{ApiToken, Application, AuditLog, Environment, Organization, User};

fn threshold_days() -> i64 {
    std::env::var("STRATUS_TOKEN_EXPIRY_ALERT_DAYS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|days| *days > 0)
        .unwrap_or(7)
}

async fn application_for(token: &ApiToken) -> Option<Application> {
    let application_id = if let Some(application_id) = token.application_id {
        Some(application_id)
    } else if let Some(environment_id) = token.environment_id {
        Environment::query()
            .filter(Environment::id.eq(environment_id))
            .first()
            .await
            .ok()
            .flatten()
            .map(|environment| environment.application_id)
    } else {
        None
    }?;

    Application::query()
        .filter(Application::id.eq(application_id))
        .first()
        .await
        .ok()
        .flatten()
}

async fn context_for(token: &ApiToken) -> Option<(Option<Application>, Organization)> {
    let application = application_for(token).await;
    let organization_id = token
        .organization_id
        .or_else(|| application.as_ref().map(|application| application.organization_id))?;
    let organization = Organization::query()
        .filter(Organization::id.eq(organization_id))
        .first()
        .await
        .ok()
        .flatten()?;

    Some((application, organization))
}

/// Alert token owners and the organization webhook about tokens expiring
/// within the threshold window.
pub async fn send_alerts() -> Result<usize, String> {
    let threshold = threshold_days();
    let now = laravel::now();
    let horizon: Timestamp = now.clone().plus(threshold.days()).into();
    let now_ts = now.timestamp();
    let tokens = ApiToken::query()
        .filter(ApiToken::expires_at.lt(horizon))
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let mut sent = 0;

    for token in tokens {
        let Some(expires_at) = token.expires_at.as_ref() else {
            continue;
        };
        if expires_at.is_past() || recently_alerted(token.id).await? {
            continue;
        }
        let days = ((expires_at.as_second() - now_ts.as_second()) / 86_400).max(0);
        let mut channels = Vec::new();
        let mut delivery_id = None;

        if let Some((application, organization)) = context_for(&token).await
            && let Some(url) = organization
                .notification_url
                .as_deref()
                .map(str::trim)
                .filter(|url| !url.is_empty())
        {
            let label = application
                .as_ref()
                .map(|application| application.slug.as_str())
                .unwrap_or(organization.slug.as_str());
            let payload = json!({
                "event": "token.expiry_alert",
                "organization": { "id": organization.id, "slug": organization.slug },
                "token": {
                    "id": token.id,
                    "name": token.name,
                    "actor": token.actor,
                    "expires_at": expires_at,
                    "days": days,
                }
            });
            if let Some(delivery) = crate::services::notifications::application_event(
                url,
                crate::services::approvals::organization_webhook_secret(&organization).as_deref(),
                label,
                "token.expiry_alert",
                payload,
            )
            .await
                && delivery.status == "delivered"
            {
                channels.push("webhook");
                delivery_id = Some(delivery.id);
            }
        }

        if let Some(user_id) = token.user_id
            && let Ok(Some(user)) = User::query().filter(User::id.eq(user_id)).first().await
            && laravel::mail::to(&user.email)
                .send(crate::mail::TokenExpiryMail {
                    name: user.name.clone(),
                    token: token.name.clone(),
                    days,
                    expires_at: expires_at.to_string(),
                })
                .await
                .is_ok()
        {
            channels.push("email");
        }

        if channels.is_empty() {
            continue;
        }
        crate::services::audit::record(
            "token.expiry_alert",
            "api_token",
            &token.id.to_string(),
            json!({
                "token": token.name,
                "days": days,
                "channels": channels,
                "delivery_id": delivery_id,
            }),
        )
        .await;
        sent += 1;
    }

    Ok(sent)
}

async fn recently_alerted(token_id: i64) -> Result<bool, String> {
    let cutoff: Timestamp = laravel::now().minus(24.hours()).into();

    Ok(AuditLog::query()
        .filter(AuditLog::action.eq("token.expiry_alert"))
        .filter(AuditLog::subject_id.eq(token_id.to_string()))
        .filter(AuditLog::created_at.gt(cutoff))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .is_some())
}
