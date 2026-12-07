//! Readiness sampling and uptime for environments.

use laravel::model::create;
use laravel::prelude::*;
use serde_json::Value;

use crate::models::EnvironmentHealthSample;
use crate::services::resources::ResourceTarget;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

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
    let target = ResourceTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let environments = target.list_all("Environment", "environments").await?;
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
    fn readiness_requires_a_ready_replica() {
        assert!(ready_of(&serde_json::json!({ "status": { "readyReplicas": 2 } })));
        assert!(!ready_of(&serde_json::json!({ "status": { "readyReplicas": 0 } })));
        assert!(!ready_of(&serde_json::json!({ "status": {} })));
    }
}
