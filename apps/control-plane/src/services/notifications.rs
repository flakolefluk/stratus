//! Outbound lifecycle notifications with a delivery log.

use hmac::{Hmac, KeyInit, Mac};
use laravel::model::create;
use laravel::prelude::*;
use serde_json::json;
use sha2::Sha256;

use crate::models::NotificationDelivery;

const MAX_ATTEMPTS: i32 = 3;

/// Which slug namespace a delivery's `application` column refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryOwner {
    Application,
    Organization,
    /// `token.expiry_alert` uses the application slug when the token belongs
    /// to one, and the organization slug otherwise.
    Either,
}

/// Classify the stored owner of a delivery from its event name.
pub fn delivery_owner(event: &str) -> DeliveryOwner {
    match event {
        event if event.starts_with("organization.") || event == "api_usage.spike" => DeliveryOwner::Organization,
        "token.expiry_alert" => DeliveryOwner::Either,
        _ => DeliveryOwner::Application,
    }
}

/// How long delivery history is kept (`STRATUS_NOTIFICATION_RETENTION_DAYS`,
/// 30 days).
pub fn retention_days() -> u32 {
    std::env::var("STRATUS_NOTIFICATION_RETENTION_DAYS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|days| *days > 0)
        .unwrap_or(30)
}

/// Delete delivery history older than `days`.
pub async fn prune(days: u32) -> Result<u64, String> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days.max(1)).days()).into();

    NotificationDelivery::query()
        .filter(NotificationDelivery::created_at.lt(cutoff))
        .delete()
        .await
        .map_err(|error| error.to_string())
}

/// POST a deployment event to the application's notification URL, if set.
pub async fn deployment(
    url: Option<&str>,
    secret: Option<&str>,
    slack: Option<&str>,
    application: &str,
    environment: &str,
    payload: serde_json::Value,
) {
    let body = json!({
        "application": application,
        "environment": environment,
        "deployment": payload,
    });

    event(url, secret, body).await;

    if let Some(slack) = slack.map(str::trim).filter(|slack| !slack.is_empty()) {
        let status = payload
            .get("status")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("event");
        slack_message(
            slack,
            application,
            "deployment",
            slack_text(application, environment, status),
        )
        .await;
    }
}

/// One-line summary for a Slack message.
fn slack_text(application: &str, environment: &str, status: &str) -> String {
    format!("{application}/{environment}: deployment {status}")
}

/// Post a `{"text": ...}` message to Slack and record the attempt.
async fn slack_message(url: &str, application: &str, event: &str, text: String) {
    let body = json!({ "text": text });
    deliver_body(Some(url), None, application, event, body.clone(), body).await;
}

/// POST a lifecycle event and record the delivery attempt.
pub async fn event(url: Option<&str>, secret: Option<&str>, payload: serde_json::Value) {
    let _ = deliver(url, secret, payload).await;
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

    let slack = application
        .notifications_slack_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty());

    if webhook.is_none() && email.is_none() && slack.is_none() {
        return Err("set a notification URL, email, or Slack webhook first".to_string());
    }

    let payload = json!({
        "application": application.slug,
        "event": "notification.test",
        "message": "This is a Stratus notification test.",
    });
    let mut delivered = serde_json::json!({});

    if let Some(url) = webhook {
        event(Some(url), application.notifications_secret.as_deref(), payload.clone()).await;
        delivered["webhook"] = json!(url);
    }

    if let Some(url) = slack {
        slack_message(
            url,
            &application.slug,
            "notification.test",
            "This is a Stratus notification test.".to_string(),
        )
        .await;
        delivered["slack"] = json!(url);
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

    deliver_body(
        Some(&delivery.url),
        delivery.secret.as_deref(),
        &delivery.application,
        &delivery.event,
        payload.clone(),
        payload,
    )
    .await
    .map(|delivery| delivery.id)
    .ok_or_else(|| "the notification URL is empty".to_string())
}

fn signature(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac accepts any key length");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

/// Deliver an event for an application through the retrying delivery log.
/// Used by approval webhooks so failures retry and stay visible.
pub async fn application_event(
    url: &str,
    secret: Option<&str>,
    application: &str,
    event: &str,
    body: serde_json::Value,
) -> Option<NotificationDelivery> {
    deliver_body(Some(url), secret, application, event, body.clone(), body).await
}

async fn deliver(url: Option<&str>, secret: Option<&str>, payload: serde_json::Value) -> Option<i64> {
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

    deliver_body(url, secret, &application, &event, payload.clone(), payload)
        .await
        .map(|delivery| delivery.id)
}

async fn deliver_body(
    url: Option<&str>,
    secret: Option<&str>,
    application: &str,
    event: &str,
    stored_payload: serde_json::Value,
    body: serde_json::Value,
) -> Option<NotificationDelivery> {
    let url = url.filter(|url| !url.is_empty())?;
    let application = application.to_string();
    let event = event.to_string();
    let stored = stored_payload.to_string();

    let mut attempts = 0;
    let mut response_code = None;
    let mut error = None;

    for attempt in 1..=MAX_ATTEMPTS {
        attempts = attempt;

        let mut request = laravel::http::client::post(url)
            .json(body.clone())
            .header("X-Stratus-Event", event.clone());
        if let Some(secret) = secret.filter(|secret| !secret.is_empty()) {
            request = request.header("X-Stratus-Signature", signature(secret, stored.as_bytes()));
        }

        match request.timeout(5.seconds()).await {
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

    create!(NotificationDelivery {
        application,
        event,
        url: url.to_string(),
        status: status.to_string(),
        attempts,
        response_code,
        error,
        payload: Some(stored),
        secret: secret.filter(|secret| !secret.is_empty()).map(str::to_string),
    })
    .await
    .ok()
}

#[cfg(test)]
mod tests {
    use super::{DeliveryOwner, delivery_owner, signature, slack_text};

    #[test]
    fn classifies_delivery_owner_from_event() {
        assert_eq!(delivery_owner("organization.test"), DeliveryOwner::Organization);
        assert_eq!(delivery_owner("organization.api_budget"), DeliveryOwner::Organization);
        assert_eq!(delivery_owner("api_usage.spike"), DeliveryOwner::Organization);
        assert_eq!(delivery_owner("token.expiry_alert"), DeliveryOwner::Either);
        assert_eq!(delivery_owner("deployment.succeeded"), DeliveryOwner::Application);
        assert_eq!(delivery_owner("approval.requested"), DeliveryOwner::Application);
        assert_eq!(delivery_owner("notification.test"), DeliveryOwner::Application);
    }

    #[test]
    fn signs_webhook_bodies_with_sha256() {
        let body = br#"{"event":"deployment.succeeded"}"#;
        let first = signature("secret", body);

        assert!(first.starts_with("sha256="));
        assert_eq!(first, signature("secret", body));
        assert_ne!(first, signature("other", body));
        assert_ne!(first, signature("secret", b"{}"));
    }

    #[test]
    fn formats_a_slack_summary() {
        assert_eq!(
            slack_text("siren", "staging", "succeeded"),
            "siren/staging: deployment succeeded"
        );
    }
}
