//! Ship environment container logs to an application's drain URL.
//!
//! Drains are pull-based: a minute task asks the Kubernetes API for log lines
//! newer than the per-environment cursor and POSTs them as one payload. That
//! keeps no long-lived tail connections in the control plane and survives
//! restarts, at the cost of up to a minute of latency.

use laravel::model::update;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use crate::models::{Application, Environment};
use crate::services::logs::PodLogs;

/// Lines sent per environment per run; the rest arrive on the next tick.
const MAX_LINES: i64 = 500;
/// Never request more than this much history, even after a long outage.
const MAX_WINDOW_SECONDS: i64 = 900;
/// How far back a brand-new drain looks.
const FIRST_WINDOW_SECONDS: i64 = 60;

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

fn settings(environment: &Environment) -> Map<String, Value> {
    environment
        .settings
        .as_deref()
        .and_then(|settings| serde_json::from_str::<Value>(settings).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

pub fn cursor(environment: &Environment) -> Option<i64> {
    settings(environment).get("logDrainedAt").and_then(Value::as_i64)
}

async fn set_cursor(environment: &Environment, at: i64) -> Result<(), String> {
    let mut settings = settings(environment);
    settings.insert("logDrainedAt".to_string(), json!(at));

    let mut environment = environment.clone();
    update!(environment {
        settings: Some(Value::Object(settings).to_string())
    })
    .await
    .map_err(|error| error.to_string())?;

    Ok(())
}

/// Seconds of logs to request for an environment on this run.
pub fn window(now: i64, cursor: Option<i64>) -> i64 {
    let since = cursor.unwrap_or(now - FIRST_WINDOW_SECONDS);
    (now - since).clamp(1, MAX_WINDOW_SECONDS)
}

fn body(application: &str, environment: &str, lines: &[String]) -> Value {
    json!({
        "application": application,
        "environment": environment,
        "lines": lines,
    })
}

/// Drain one application; returns how many lines were delivered.
pub async fn drain(application: &Application) -> Result<usize, String> {
    let Some(url) = application
        .log_drain_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    else {
        return Ok(0);
    };

    let namespace = std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string());
    let logs = PodLogs::connect(namespace).await.map_err(|error| error.to_string())?;
    let environments = Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let now = unix_now();
    let mut delivered = 0;

    for environment in environments {
        let since = window(now, cursor(&environment));
        let lines = logs
            .since(&environment.slug, "app", since, MAX_LINES)
            .await
            .unwrap_or_default();

        if lines.is_empty() {
            continue;
        }

        let payload = body(&application.slug, &environment.slug, &lines);
        let response = laravel::http::client::post(url)
            .json(payload)
            .timeout(5.seconds())
            .await
            .map_err(|error| error.to_string())?;

        if !response.status().is_success() {
            return Err(format!("drain returned HTTP {}", response.status()));
        }

        set_cursor(&environment, now).await?;
        delivered += lines.len();
    }

    Ok(delivered)
}

/// Drain every application with a configured URL.
pub async fn drain_all() -> Result<usize, String> {
    let applications = Application::query().get().await.map_err(|error| error.to_string())?;
    let mut delivered = 0;

    for application in applications {
        if application
            .log_drain_url
            .as_deref()
            .is_none_or(|url| url.trim().is_empty())
        {
            continue;
        }

        match drain(&application).await {
            Ok(count) => delivered += count,
            Err(error) => {
                tracing::warn!(application = %application.slug, %error, "log drain failed");
            }
        }
    }

    Ok(delivered)
}

#[cfg(test)]
mod tests {
    use super::{body, window};

    #[test]
    fn a_new_drain_looks_back_a_minute() {
        assert_eq!(window(1_000, None), 60);
    }

    #[test]
    fn a_long_outage_is_capped() {
        assert_eq!(window(10_000, Some(1_000)), 900);
    }

    #[test]
    fn a_recent_cursor_uses_the_gap() {
        assert_eq!(window(1_030, Some(1_000)), 30);
        // Same second: still request something so new lines are not skipped.
        assert_eq!(window(1_000, Some(1_000)), 1);
    }

    #[test]
    fn payload_carries_application_environment_and_lines() {
        let payload = body("siren", "staging", &["a".to_string(), "b".to_string()]);
        assert_eq!(payload["application"], "siren");
        assert_eq!(payload["environment"], "staging");
        assert_eq!(payload["lines"], serde_json::json!(["a", "b"]));
    }
}
