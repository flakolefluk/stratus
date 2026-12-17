//! Queue worker autoscaling from backlog depth.
//!
//! The control plane is the only component that knows both the backlog (Valkey)
//! and the desired worker count (Queue CR), so the scale decision lives here.
//! The operator renders `desiredWorkers` into the worker Deployment.

use std::collections::HashMap;

use laravel::prelude::*;
use laravel::redis::{self, Commands};
use serde_json::{Value, json};

use crate::services::environments::EnvironmentTarget;
use crate::services::sqs;

/// One queue whose worker count should change.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Change {
    pub queue: String,
    pub environment: String,
    pub depth: usize,
    pub workers: u32,
    pub desired: u32,
    pub min: u32,
    pub max: u32,
}

/// Backlog items one worker is expected to drain. Defaults to 20.
fn jobs_per_worker() -> usize {
    std::env::var("STRATUS_QUEUE_JOBS_PER_WORKER")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(20)
}

/// Clamp the workers needed for a backlog between the queue's bounds.
pub(crate) fn suggested_workers(depth: usize, per_worker: usize, min: u32, max: u32) -> u32 {
    (depth.div_ceil(per_worker) as u32).max(min).min(max)
}

/// Compute (and unless `dry_run`, persist) the desired worker count for every
/// queue in the namespace. Queues without a reachable Redis are skipped.
pub async fn apply(dry_run: bool) -> Result<Vec<Change>, String> {
    let mut changes = Vec::new();

    for scope in crate::services::clusters::candidate_scopes().await? {
        changes.extend(apply_scope(&scope, dry_run).await?);
    }

    Ok(changes)
}

async fn apply_scope(scope: &crate::services::clusters::ResourceScope, dry_run: bool) -> Result<Vec<Change>, String> {
    let target = scope.resources();
    let environments = EnvironmentTarget::with_client(scope.client.clone(), scope.namespace.clone());

    let queues = target.list_all("Queue", "queues").await?;
    let mut specs: HashMap<String, Value> = HashMap::new();
    let mut changes = Vec::new();

    for queue in &queues {
        let name = queue["name"].as_str().unwrap_or_default().to_string();
        let spec = &queue["spec"];

        if spec["paused"].as_bool().unwrap_or(false) {
            continue;
        }

        let environment = spec["environment"].as_str().unwrap_or_default().to_string();
        let max = spec["maxWorkers"].as_u64().unwrap_or(1) as u32;
        let min = spec["minWorkers"].as_u64().unwrap_or(1) as u32;
        let workers = spec["desiredWorkers"].as_u64().map(|value| value as u32).unwrap_or(max);

        if !specs.contains_key(&environment) {
            let spec = environments.spec(&environment).await.unwrap_or(Value::Null);
            specs.insert(environment.clone(), spec);
        }

        let depth = match queue_depth(scope, &name, spec, &specs[&environment], &environment).await {
            Ok(depth) => depth,
            Err(_) => continue,
        };

        let desired = suggested_workers(depth, jobs_per_worker(), min, max);

        if desired == workers {
            continue;
        }

        if !dry_run {
            target
                .update("Queue", "queues", &name, json!({ "desiredWorkers": desired }))
                .await?;
        }

        changes.push(Change {
            queue: name,
            environment,
            depth,
            workers,
            desired,
            min,
            max,
        });
    }

    Ok(changes)
}

/// Read-only scaling recommendation for one queue, including 24-hour history.
pub async fn hint(scope: &crate::services::clusters::ResourceScope, name: &str) -> Result<Value, String> {
    use crate::models::QueueDepthSample;

    let target = scope.resources();
    let queue = target
        .list_all("Queue", "queues")
        .await?
        .into_iter()
        .find(|queue| queue["name"].as_str() == Some(name))
        .ok_or_else(|| "queue not found".to_string())?;
    let spec = &queue["spec"];

    let environment = spec["environment"].as_str().unwrap_or_default().to_string();
    let max = spec["maxWorkers"].as_u64().unwrap_or(1) as u32;
    let min = spec["minWorkers"].as_u64().unwrap_or(1) as u32;
    let current = spec["desiredWorkers"].as_u64().map(|value| value as u32).unwrap_or(max);
    let paused = spec["paused"].as_bool().unwrap_or(false);

    let environments = EnvironmentTarget::with_client(scope.client.clone(), scope.namespace.clone());
    let environment_spec = environments.spec(&environment).await.unwrap_or(Value::Null);

    let depth = queue_depth(scope, name, spec, &environment_spec, &environment).await?;
    let per_worker = jobs_per_worker();
    let suggested = suggested_workers(depth, per_worker, min, max);

    let cutoff: laravel::time::Timestamp = laravel::now().minus(1_i64.days()).into();
    let samples = QueueDepthSample::query()
        .filter(QueueDepthSample::queue.eq(name.to_string()))
        .filter(QueueDepthSample::sampled_at.gt(cutoff))
        .order_by(QueueDepthSample::sampled_at.asc())
        .get()
        .await
        .unwrap_or_default();
    let average_depth = if samples.is_empty() {
        None
    } else {
        Some(samples.iter().map(|sample| sample.depth).sum::<i64>() / samples.len() as i64)
    };
    let peak_depth = samples.iter().map(|sample| sample.depth).max();

    let hour_cutoff: laravel::time::Timestamp = laravel::now().minus(1_i64.hours()).into();
    let recent = QueueDepthSample::query()
        .filter(QueueDepthSample::queue.eq(name.to_string()))
        .filter(QueueDepthSample::sampled_at.gt(hour_cutoff))
        .order_by(QueueDepthSample::sampled_at.asc())
        .get()
        .await
        .unwrap_or_default();
    let (drain_per_minute, eta_minutes) = if recent.len() >= 2 {
        let first = &recent[0];
        let last = &recent[recent.len() - 1];
        let elapsed_minutes = (last.sampled_at.as_second() - first.sampled_at.as_second()) as f64 / 60.0;
        let drained = first.depth - last.depth;

        if elapsed_minutes > 0.0 && drained > 0 {
            let rate = drained as f64 / elapsed_minutes;
            let eta = if depth == 0 { 0.0 } else { (depth as f64 / rate).ceil() };

            (Some((rate * 10.0).round() / 10.0), Some(eta))
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    let action = if paused {
        "paused"
    } else if suggested > current {
        "scale_up"
    } else if suggested < current {
        "scale_down"
    } else {
        "steady"
    };

    Ok(json!({
        "queue": name,
        "environment": environment,
        "paused": paused,
        "depth": depth,
        "average_depth_24h": average_depth,
        "peak_depth_24h": peak_depth,
        "jobs_per_worker": per_worker,
        "min_workers": min,
        "max_workers": max,
        "current_workers": current,
        "suggested_workers": suggested,
        "drain_per_minute": drain_per_minute,
        "eta_minutes": eta_minutes,
        "action": action,
    }))
}

/// Depth for one queue, from Redis or SQS depending on its backend.
///
/// Redis is the default; `backend: sqs` samples the external queue with
/// `GetQueueAttributes` using the credentials in `<queue>-sqs`.
pub async fn queue_depth(
    scope: &crate::services::clusters::ResourceScope,
    queue: &str,
    spec: &Value,
    environment_spec: &Value,
    environment: &str,
) -> Result<usize, String> {
    if spec["backend"].as_str().unwrap_or("redis") == "sqs" {
        return sqs::depth(&sqs_target(scope, queue, spec).await?).await;
    }

    let queue_name = spec["name"].as_str().unwrap_or("default");
    let env_from = crate::services::environments::env_from_sources(scope, environment, environment_spec).await;
    let url = match std::env::var("STRATUS_QUEUE_REDIS_URL")
        .ok()
        .filter(|url| !url.is_empty())
    {
        Some(url) => Some(url),
        None => crate::services::environments::resolve_variable(environment_spec, "REDIS_URL", &env_from),
    }
    .ok_or_else(|| "queue has no reachable Redis".to_string())?;
    let keys = crate::services::environments::queue_key_candidates(environment_spec, &env_from, queue_name);

    depth_for(queue, keys, url).await
}

async fn sqs_target(
    scope: &crate::services::clusters::ResourceScope,
    queue: &str,
    spec: &Value,
) -> Result<sqs::SqsTarget, String> {
    let text = |key: &str| {
        spec[key]
            .as_str()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string)
    };

    let region = text("sqsRegion").ok_or_else(|| "SQS queue has no region".to_string())?;
    let queue_url = text("sqsUrl").ok_or_else(|| "SQS queue has no queue URL".to_string())?;
    let endpoint = text("sqsEndpoint")
        .or_else(|| {
            std::env::var("STRATUS_SQS_ENDPOINT")
                .ok()
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_else(|| format!("https://sqs.{region}.amazonaws.com"));

    let values = scope.secrets().values_named(&format!("{queue}-sqs")).await?;
    let access_key_id = values
        .get("access_key_id")
        .filter(|value| !value.is_empty())
        .cloned()
        .ok_or_else(|| "SQS queue has no access key id".to_string())?;
    let secret_access_key = values
        .get("secret_access_key")
        .filter(|value| !value.is_empty())
        .cloned()
        .ok_or_else(|| "SQS queue has no secret access key".to_string())?;

    Ok(sqs::SqsTarget {
        endpoint,
        region,
        queue_url,
        access_key_id,
        secret_access_key,
    })
}

pub(crate) async fn depth_for(queue: &str, keys: Vec<String>, url: String) -> Result<usize, String> {
    let connection = format!("queue-autoscale-{queue}");
    redis::manager().add_connection(&connection, laravel::config::redis::ConnectionConfig::new(url));

    let result = async {
        let mut connection = redis::connection(&connection).map_err(|error| error.to_string())?;
        // Laravel PHP prefixes keys and uses `queues:name` standalone (or
        // `queues:{name}` clustered); Laravel Rust uses `queues:{name}`.
        // Candidate keys include both so queue depth is consistent.
        let mut depth = 0usize;
        for key in keys {
            let count: usize = connection.llen(key).await.map_err(|error| error.to_string())?;
            depth += count;
        }
        Ok(depth)
    }
    .await;

    redis::manager().remove_connection(&connection);
    result
}

#[cfg(test)]
mod tests {
    use super::suggested_workers;

    #[test]
    fn clamps_worker_suggestions_to_queue_bounds() {
        assert_eq!(suggested_workers(0, 20, 1, 5), 1);
        assert_eq!(suggested_workers(45, 20, 1, 5), 3);
        assert_eq!(suggested_workers(1000, 20, 1, 5), 5);
        assert_eq!(suggested_workers(1, 20, 2, 5), 2);
    }
}
