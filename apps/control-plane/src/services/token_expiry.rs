use laravel::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::json;

use crate::models::{ApiToken, AuditLog, User};

fn threshold_days() -> i64 {
    std::env::var("STRATUS_TOKEN_EXPIRY_ALERT_DAYS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|days| *days > 0)
        .unwrap_or(7)
}

/// Email token owners about tokens expiring within the threshold window.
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
        let Some(user_id) = token.user_id else {
            continue;
        };
        let Some(user) = User::query()
            .filter(User::id.eq(user_id))
            .first()
            .await
            .map_err(|error| error.to_string())?
        else {
            continue;
        };

        let days = ((expires_at.as_second() - now_ts.as_second()) / 86_400).max(0);
        match laravel::mail::to(&user.email)
            .send(crate::mail::TokenExpiryMail {
                name: user.name.clone(),
                token: token.name.clone(),
                days,
                expires_at: expires_at.to_string(),
            })
            .await
        {
            Ok(_) => {
                crate::services::audit::record(
                    "token.expiry_alert",
                    "api_token",
                    &token.id.to_string(),
                    json!({ "token": token.name, "user": user.email, "days": days }),
                )
                .await;
                sent += 1;
            }
            Err(error) => tracing::warn!(%error, token = token.id, "token expiry email failed"),
        }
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
