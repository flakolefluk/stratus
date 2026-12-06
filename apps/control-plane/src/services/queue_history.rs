//! Backlog history for queue workers.
//!
//! The sampler reads every Queue's Valkey depth and stores a sample so the
//! dashboard can show a trend instead of a single number.

use std::collections::HashMap;

use laravel::model::create;
use laravel::prelude::*;
use serde_json::Value;

use crate::models::QueueDepthSample;
use crate::services::autoscale;
use crate::services::environments::EnvironmentTarget;
use crate::services::resources::ResourceTarget;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

fn retention_days() -> u32 {
    std::env::var("STRATUS_QUEUE_HISTORY_DAYS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(7)
}

/// Sample the depth of every queue and prune expired samples.
pub async fn sample() -> Result<usize, String> {
    let target = ResourceTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let mut environments = EnvironmentTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let queues = target.list_all("Queue", "queues").await?;
    let mut specs: HashMap<String, Value> = HashMap::new();
    let mut sampled = 0;

    for queue in &queues {
        let name = queue["name"].as_str().unwrap_or_default();
        let spec = &queue["spec"];
        let environment = spec["environment"].as_str().unwrap_or_default().to_string();
        let queue_name = spec["name"].as_str().unwrap_or("default").to_string();

        if !specs.contains_key(&environment) {
            let spec = environments.spec(&environment).await.unwrap_or(Value::Null);
            specs.insert(environment.clone(), spec);
        }

        let Some(redis_url) = autoscale::redis_url(&specs[&environment]) else {
            continue;
        };
        let Ok(depth) = autoscale::depth_for(name, &queue_name, redis_url).await else {
            continue;
        };

        create!(QueueDepthSample {
            queue: name.to_string(),
            depth: depth as i64,
            sampled_at: laravel::now(),
        })
        .await
        .map_err(|error| error.to_string())?;
        sampled += 1;
    }

    let days = retention_days();
    if days > 0 {
        let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
        QueueDepthSample::query()
            .filter(QueueDepthSample::sampled_at.lt(cutoff))
            .delete()
            .await
            .map_err(|error| error.to_string())?;
    }

    Ok(sampled)
}

/// Recent samples for one queue, oldest first.
pub async fn history(queue: &str, hours: u32) -> Result<Vec<QueueDepthSample>, String> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(hours).hours()).into();

    QueueDepthSample::query()
        .filter(QueueDepthSample::queue.eq(queue))
        .filter(QueueDepthSample::sampled_at.gt(cutoff))
        .order_by(QueueDepthSample::sampled_at.asc())
        .get()
        .await
        .map_err(|error| error.to_string())
}
