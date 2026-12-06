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
    let Some(url) = url.filter(|url| !url.is_empty()) else {
        return;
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

    let _ = create!(NotificationDelivery {
        application,
        event,
        url: url.to_string(),
        status: status.to_string(),
        attempts,
        response_code,
        error,
    })
    .await;
}
