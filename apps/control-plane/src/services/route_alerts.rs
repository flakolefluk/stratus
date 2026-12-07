//! Gateway traffic threshold alerts.
//!
//! Runs on the schedule (or on demand) and posts to the owning application's
//! notification webhook/email when a host crosses the 5xx count or wake latency
//! threshold. Alerts are deduplicated per host and kind for one hour unless the
//! value escalates.

use std::collections::HashMap;

use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Application, RouteAlertState};
use crate::services::audit;
use crate::services::resources::ResourceTarget;
use crate::services::route_traffic;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

fn threshold(name: &str) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0)
}

/// Deliver alerts for hosts above `STRATUS_ROUTE_5XX_ALERT` or
/// `STRATUS_ROUTE_WAKE_ALERT_MS` (both disabled at 0).
pub async fn send_alerts() -> Result<usize, String> {
    let error_threshold = threshold("STRATUS_ROUTE_5XX_ALERT");
    let wake_threshold = threshold("STRATUS_ROUTE_WAKE_ALERT_MS");

    let traffic = route_traffic::current().await;
    let applications = Application::query().get().await.map_err(|error| error.to_string())?;
    let target = ResourceTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let environments = target.list_all("Environment", "environments").await?;
    let mut hosts: HashMap<String, String> = HashMap::new();
    for environment in environments {
        let Some(application) = environment
            .pointer("/spec/application")
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        if let Some(list) = environment.pointer("/spec/hosts").and_then(serde_json::Value::as_array) {
            for host in list.iter().filter_map(serde_json::Value::as_str) {
                hosts.insert(host.to_string(), application.to_string());
            }
        }
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|error| error.to_string())?;
    let cutoff: laravel::time::Timestamp = laravel::now().minus(1_i64.hours()).into();
    let mut sent = 0;

    for (host, stats) in traffic {
        let Some(application_slug) = hosts.get(&host) else {
            continue;
        };
        let Some(application) = applications.iter().find(|app| &app.slug == application_slug) else {
            continue;
        };

        let error_limit = application
            .traffic_alert_5xx
            .filter(|value| *value > 0)
            .map(|value| value as u64)
            .unwrap_or(error_threshold);
        let wake_limit = application
            .wake_alert_ms
            .filter(|value| *value > 0)
            .map(|value| value as u64)
            .unwrap_or(wake_threshold);

        for (kind, value, limit) in [
            ("errors_5xx", stats.errors_5xx, error_limit),
            ("wake_slow", stats.wake_ms.unwrap_or(0), wake_limit),
        ] {
            if limit == 0 || value < limit {
                continue;
            }

            let state = RouteAlertState::query()
                .filter(RouteAlertState::host.eq(host.clone()))
                .filter(RouteAlertState::kind.eq(kind.to_string()))
                .first()
                .await
                .map_err(|error| error.to_string())?;
            let recent = state
                .as_ref()
                .and_then(|state| state.alerted_at)
                .is_some_and(|alerted| alerted > cutoff);
            let escalated = state.as_ref().is_none_or(|state| value as i64 > state.last_value);
            if recent && !escalated {
                continue;
            }

            let event = if kind == "errors_5xx" {
                "route.errors"
            } else {
                "route.wake_slow"
            };
            let payload = json!({
                "event": event,
                "application": application_slug,
                "host": host,
                "requests": stats.requests,
                "errors_5xx": stats.errors_5xx,
                "wake_ms": stats.wake_ms,
                "threshold": limit,
            });
            let mut delivered = false;

            if let Some(url) = application
                .notifications_url
                .clone()
                .filter(|url| !url.trim().is_empty())
            {
                match client
                    .post(&url)
                    .header("content-type", "application/json")
                    .body(payload.to_string())
                    .send()
                    .await
                {
                    Ok(response) if response.status().is_success() => delivered = true,
                    Ok(response) => {
                        audit::record(
                            "route.alert_failed",
                            "host",
                            &host,
                            json!({ "status": response.status().as_u16(), "channel": "webhook", "kind": kind }),
                        )
                        .await;
                    }
                    Err(error) => {
                        audit::record(
                            "route.alert_failed",
                            "host",
                            &host,
                            json!({ "error": error.to_string(), "channel": "webhook", "kind": kind }),
                        )
                        .await;
                    }
                }
            }

            if let Some(email) = application
                .notifications_email
                .clone()
                .filter(|email| !email.trim().is_empty())
            {
                match laravel::mail::to(&email)
                    .send(crate::mail::RouteAlertMail {
                        host: host.clone(),
                        application: application.name.clone(),
                        kind: kind.to_string(),
                        value: value as i64,
                        threshold: limit as i64,
                    })
                    .await
                {
                    Ok(_) => delivered = true,
                    Err(error) => {
                        audit::record(
                            "route.alert_failed",
                            "host",
                            &host,
                            json!({ "error": error.to_string(), "channel": "email", "kind": kind }),
                        )
                        .await;
                    }
                }
            }

            if delivered {
                match state {
                    Some(mut state) => {
                        update!(state {
                            last_value: value as i64,
                            alerted_at: Some(laravel::now())
                        })
                        .await
                        .map_err(|error| error.to_string())?;
                    }
                    None => {
                        create!(RouteAlertState {
                            host: host.clone(),
                            kind: kind.to_string(),
                            last_value: value as i64,
                            alerted_at: Some(laravel::now()),
                        })
                        .await
                        .map_err(|error| error.to_string())?;
                    }
                }
                audit::record(
                    "route.alert_sent",
                    "host",
                    &host,
                    json!({ "kind": kind, "value": value, "threshold": limit }),
                )
                .await;
                sent += 1;
            }
        }
    }

    Ok(sent)
}
