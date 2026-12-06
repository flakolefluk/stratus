//! Queue worker autoscaling from backlog depth.
//!
//! The control plane is the only component that knows both the backlog (Valkey)
//! and the desired worker count (Queue CR), so the scale decision lives here.
//! The operator renders `desiredWorkers` into the worker Deployment.

use std::collections::HashMap;

use laravel::redis::{self, Commands};
use serde_json::{Value, json};

use crate::services::environments::EnvironmentTarget;
use crate::services::resources::ResourceTarget;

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

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

/// Backlog items one worker is expected to drain. Defaults to 20.
fn jobs_per_worker() -> usize {
    std::env::var("STRATUS_QUEUE_JOBS_PER_WORKER")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(20)
}

/// Compute (and unless `dry_run`, persist) the desired worker count for every
/// queue in the namespace. Queues without a reachable Redis are skipped.
pub async fn apply(dry_run: bool) -> Result<Vec<Change>, String> {
    let target = ResourceTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let mut environments = EnvironmentTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;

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
        let queue_name = spec["name"].as_str().unwrap_or("default").to_string();
        let max = spec["maxWorkers"].as_u64().unwrap_or(1) as u32;
        let min = spec["minWorkers"].as_u64().unwrap_or(1) as u32;
        let workers = spec["desiredWorkers"].as_u64().map(|value| value as u32).unwrap_or(max);

        if !specs.contains_key(&environment) {
            let spec = environments.spec(&environment).await.unwrap_or(Value::Null);
            specs.insert(environment.clone(), spec);
        }

        let Some(redis_url) = redis_url(&specs[&environment]) else {
            continue;
        };

        let depth = match depth_for(&name, &queue_name, redis_url).await {
            Ok(depth) => depth,
            Err(_) => continue,
        };

        let per_worker = jobs_per_worker();
        let required = depth.div_ceil(per_worker) as u32;
        let desired = required.max(min).min(max);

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

pub(crate) fn redis_url(spec: &Value) -> Option<String> {
    std::env::var("STRATUS_QUEUE_REDIS_URL")
        .ok()
        .or_else(|| {
            spec.pointer("/env/REDIS_URL")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
        .filter(|url| !url.is_empty())
}

pub(crate) async fn depth_for(queue: &str, queue_name: &str, url: String) -> Result<usize, String> {
    let connection = format!("queue-autoscale-{queue}");
    redis::manager().add_connection(&connection, laravel::config::redis::ConnectionConfig::new(url));

    let result = async {
        let mut connection = redis::connection(&connection).map_err(|error| error.to_string())?;
        connection
            .llen(format!("queues:{{{queue_name}}}"))
            .await
            .map_err(|error| error.to_string())
    }
    .await;

    redis::manager().remove_connection(&connection);
    result
}
