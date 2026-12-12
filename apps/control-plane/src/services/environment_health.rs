//! Readiness sampling and uptime for environments.

use laravel::model::create;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{Application, AuditLog, EnvironmentHealthSample};
use crate::services::{audit, notifications};

fn retention_days() -> u32 {
    std::env::var("STRATUS_HEALTH_HISTORY_DAYS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(7)
}

/// An environment is ready when at least one replica reports ready.
pub fn ready_of(environment: &Value) -> bool {
    environment
        .pointer("/status/readyReplicas")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        > 0
}

/// Sample every environment's readiness and prune expired samples.
pub async fn sample() -> Result<usize, String> {
    let mut sampled = 0;

    for scope in crate::services::clusters::candidate_scopes().await? {
        sampled += sample_scope(&scope).await?;
    }

    let days = retention_days();
    if days > 0 {
        let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
        EnvironmentHealthSample::query()
            .filter(EnvironmentHealthSample::sampled_at.lt(cutoff))
            .delete()
            .await
            .map_err(|error| error.to_string())?;
    }

    Ok(sampled)
}

async fn sample_scope(scope: &crate::services::clusters::ResourceScope) -> Result<usize, String> {
    let environments = scope.resources().list_all("Environment", "environments").await?;
    let mut sampled = 0;

    for environment in &environments {
        let Some(name) = environment.get("name").and_then(Value::as_str) else {
            continue;
        };

        create!(EnvironmentHealthSample {
            environment: name.to_string(),
            ready: ready_of(environment),
            sampled_at: laravel::now(),
        })
        .await
        .map_err(|error| error.to_string())?;
        sampled += 1;
    }

    Ok(sampled)
}

const ALERT_SAMPLES: u64 = 3;
const DEDUPE_HOURS: i64 = 1;

/// True when at least three samples exist and none is ready.
pub fn three_unready(flags: &[bool]) -> bool {
    flags.len() >= 3 && !flags.iter().any(|ready| *ready)
}

async fn last_actions(
    environment: &str,
) -> Result<(Option<laravel::time::Timestamp>, Option<laravel::time::Timestamp>), String> {
    let alert = AuditLog::query()
        .filter(AuditLog::action.eq("environment.health_alert"))
        .filter(AuditLog::subject_id.eq(environment.to_string()))
        .order_by(AuditLog::id.desc())
        .first()
        .await
        .map_err(|error| error.to_string())?
        .map(|log| log.created_at);
    let recovery = AuditLog::query()
        .filter(AuditLog::action.eq("environment.recovered"))
        .filter(AuditLog::subject_id.eq(environment.to_string()))
        .order_by(AuditLog::id.desc())
        .first()
        .await
        .map_err(|error| error.to_string())?
        .map(|log| log.created_at);

    Ok((alert, recovery))
}

async fn recently_alerted(environment: &str) -> Result<bool, String> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(DEDUPE_HOURS.hours()).into();

    Ok(AuditLog::query()
        .filter(AuditLog::action.eq("environment.health_alert"))
        .filter(AuditLog::subject_id.eq(environment.to_string()))
        .filter(AuditLog::created_at.gt(cutoff))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .is_some())
}

/// Alert the owning application when the last three samples are all unready.
pub async fn send_alerts() -> Result<usize, String> {
    let mut sent = 0;

    for scope in crate::services::clusters::candidate_scopes().await? {
        sent += send_scope(&scope).await?;
    }

    Ok(sent)
}

async fn send_scope(scope: &crate::services::clusters::ResourceScope) -> Result<usize, String> {
    let environments = scope.resources().list_all("Environment", "environments").await?;
    let mut sent = 0;

    for environment in environments {
        if environment.pointer("/spec/paused").and_then(Value::as_bool) == Some(true)
            || environment.pointer("/spec/scaleToZero").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        let Some(name) = environment.get("name").and_then(Value::as_str) else {
            continue;
        };
        let samples = EnvironmentHealthSample::query()
            .filter(EnvironmentHealthSample::environment.eq(name.to_string()))
            .order_by(EnvironmentHealthSample::id.desc())
            .limit(ALERT_SAMPLES)
            .get()
            .await
            .map_err(|error| error.to_string())?;
        let flags = samples.iter().map(|sample| sample.ready).collect::<Vec<_>>();
        let unhealthy = three_unready(&flags);
        let recovered = !unhealthy && samples.first().is_some_and(|sample| sample.ready) && {
            let (alert, recovery) = last_actions(name).await?;
            alert.is_some() && alert > recovery
        };

        if !unhealthy && !recovered {
            continue;
        }
        if unhealthy && recently_alerted(name).await? {
            continue;
        }

        let Some(application_slug) = environment.pointer("/spec/application").and_then(Value::as_str) else {
            continue;
        };
        let Some(application) = Application::query()
            .filter(Application::slug.eq(application_slug.to_string()))
            .first()
            .await
            .map_err(|error| error.to_string())?
        else {
            continue;
        };

        let payload = if unhealthy {
            json!({
                "event": "environment.unhealthy",
                "application": application.slug,
                "environment": name,
                "unready_samples": samples.len(),
                "last_sampled_at": samples.first().map(|sample| sample.sampled_at),
            })
        } else {
            json!({
                "event": "environment.healthy",
                "application": application.slug,
                "environment": name,
                "last_sampled_at": samples.first().map(|sample| sample.sampled_at),
            })
        };
        let mut delivered = false;

        if let Some(url) = application
            .notifications_url
            .as_deref()
            .filter(|url| !url.trim().is_empty())
        {
            notifications::event(Some(url), application.notifications_secret.as_deref(), payload).await;
            delivered = true;
        }
        if let Some(email) = application
            .notifications_email
            .as_deref()
            .filter(|email| !email.trim().is_empty())
        {
            match laravel::mail::to(email)
                .send(crate::mail::EnvironmentHealthMail {
                    application: application.name.clone(),
                    environment: name.to_string(),
                    samples: if unhealthy { samples.len() } else { 0 },
                })
                .await
            {
                Ok(_) => delivered = true,
                Err(error) => {
                    tracing::warn!(%error, environment = name, "environment health alert email failed")
                }
            }
        }

        if delivered {
            if unhealthy {
                audit::record(
                    "environment.health_alert",
                    "environment",
                    name,
                    json!({ "unready_samples": samples.len() }),
                )
                .await;
            } else {
                audit::record("environment.recovered", "environment", name, json!({})).await;
            }
            sent += 1;
        }
    }

    Ok(sent)
}

/// CSV of readiness samples for one environment, oldest first.
pub async fn history_csv(environment: &str, hours: u32) -> Result<String, String> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(hours).hours()).into();
    let samples = EnvironmentHealthSample::query()
        .filter(EnvironmentHealthSample::environment.eq(environment.to_string()))
        .filter(EnvironmentHealthSample::sampled_at.gt(cutoff))
        .order_by(EnvironmentHealthSample::sampled_at.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let mut csv = String::from("sampled_at,ready\n");
    for sample in samples {
        csv.push_str(&format!(
            "{},{}\n",
            crate::services::exports::csv_field(&sample.sampled_at.to_string()),
            sample.ready
        ));
    }

    Ok(csv)
}

/// Readiness history and uptime percentage for one environment.
pub async fn history(environment: &str, hours: u32) -> Result<Value, String> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(hours).hours()).into();
    let samples = EnvironmentHealthSample::query()
        .filter(EnvironmentHealthSample::environment.eq(environment))
        .filter(EnvironmentHealthSample::sampled_at.gt(cutoff))
        .order_by(EnvironmentHealthSample::sampled_at.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let ready = samples.iter().filter(|sample| sample.ready).count();
    let uptime_percent = (!samples.is_empty()).then(|| (ready as f64 / samples.len() as f64) * 100.0);

    Ok(serde_json::json!({
        "environment": environment,
        "hours": hours,
        "samples": samples,
        "uptime_percent": uptime_percent,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alerts_after_three_unready_samples() {
        assert!(three_unready(&[false, false, false]));
        assert!(!three_unready(&[false, false]));
        assert!(!three_unready(&[false, true, false]));
    }

    #[test]
    fn readiness_requires_a_ready_replica() {
        assert!(ready_of(&serde_json::json!({ "status": { "readyReplicas": 2 } })));
        assert!(!ready_of(&serde_json::json!({ "status": { "readyReplicas": 0 } })));
        assert!(!ready_of(&serde_json::json!({ "status": {} })));
    }
}
