//! Outbound lifecycle notifications with a delivery log.

use laravel::model::create;
use laravel::prelude::*;
use serde_json::json;

use crate::models::NotificationDelivery;

const MAX_ATTEMPTS: i32 = 3;

/// POST a deployment event to the application's notification URL, if set.
pub async fn deployment(url: Option<&str>, application: &str, environment: &str, payload: serde_json::Value) {
    let body = json!({
        "application": application,
        "environment": environment,
        "deployment": payload,
    });

    event(url, body).await;
}

/// POST a lifecycle event and record the delivery attempt.
pub async fn event(url: Option<&str>, payload: serde_json::Value) {
    let _ = deliver(url, payload).await;
}

/// Send a test event to the application's configured webhook and/or email.
pub async fn test(application: &crate::models::Application) -> Result<serde_json::Value, String> {
    let webhook = application
        .notifications_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty());
    let email = application
        .notifications_email
        .as_deref()
        .map(str::trim)
        .filter(|email| !email.is_empty());

    if webhook.is_none() && email.is_none() {
        return Err("set a notification URL or email first".to_string());
    }

    let payload = json!({
        "application": application.slug,
        "event": "notification.test",
        "message": "This is a Stratus notification test.",
    });
    let mut delivered = serde_json::json!({});

    if let Some(url) = webhook {
        event(Some(url), payload.clone()).await;
        delivered["webhook"] = json!(url);
    }

    if let Some(email) = email {
        laravel::mail::to(email)
            .send(crate::mail::NotificationTestMail {
                application: application.name.clone(),
                webhook: webhook.map(ToString::to_string),
            })
            .await
            .map_err(|error| error.to_string())?;
        delivered["email"] = json!(email);
    }

    crate::services::audit::record(
        "notification.tested",
        "application",
        &application.slug,
        delivered.clone(),
    )
    .await;

    Ok(delivered)
}

/// Re-send a stored delivery payload and record the new attempt.
pub async fn retry(delivery: &NotificationDelivery) -> Result<i64, String> {
    let payload = delivery
        .payload
        .as_deref()
        .ok_or_else(|| "delivery has no stored payload; only new deliveries can be retried".to_string())?;
    let payload: serde_json::Value =
        serde_json::from_str(payload).map_err(|error| format!("stored payload is invalid: {error}"))?;

    deliver(Some(&delivery.url), payload)
        .await
        .ok_or_else(|| "the notification URL is empty".to_string())
}

async fn deliver(url: Option<&str>, payload: serde_json::Value) -> Option<i64> {
    let Some(url) = url.filter(|url| !url.is_empty()) else {
        return None;
    };

    let application = payload
        .get("application")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let event = payload
        .get("event")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    let stored = payload.to_string();

    let mut attempts = 0;
    let mut response_code = None;
    let mut error = None;

    for attempt in 1..=MAX_ATTEMPTS {
        attempts = attempt;

        match laravel::http::client::post(url)
            .json(payload.clone())
            .timeout(5.seconds())
            .await
        {
            Ok(response) if response.status().is_success() => {
                response_code = Some(i32::from(response.status().as_u16()));
                error = None;
                break;
            }
            Ok(response) => {
                response_code = Some(i32::from(response.status().as_u16()));
                error = Some(format!("HTTP {}", response.status()));
            }
            Err(failure) => {
                response_code = None;
                error = Some(failure.to_string());
            }
        }

        if attempt < MAX_ATTEMPTS {
            tokio::time::sleep(std::time::Duration::from_millis(300 * attempt as u64)).await;
        }
    }

    let status = if error.is_none() { "delivered" } else { "failed" };

    match create!(NotificationDelivery {
        application,
        event,
        url: url.to_string(),
        status: status.to_string(),
        attempts,
        response_code,
        error,
        payload: Some(stored),
    })
    .await
    {
        Ok(delivery) => Some(delivery.id),
        Err(_) => None,
    }
}
