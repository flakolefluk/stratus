//! Grow a cache when its sampled memory stays near the configured limit.

use laravel::model::create;
use serde_json::{Value, json};

use crate::models::CacheStatSample;
use crate::services::resources::ResourceTarget;

const WINDOW: usize = 3;
const THRESHOLD_PERCENT: i64 = 90;
const MAX_MB: u32 = 8192;

/// Target size when every sample is at or above the threshold.
pub fn growth_target(current_mb: u32, samples: &[i64], threshold_percent: i64) -> Option<u32> {
    if current_mb == 0 || current_mb >= MAX_MB || samples.len() < WINDOW {
        return None;
    }
    let limit = i64::from(current_mb) * 1024 * 1024;
    let threshold = limit * threshold_percent / 100;
    if !samples.iter().take(WINDOW).all(|bytes| *bytes >= threshold) {
        return None;
    }

    Some((current_mb + (current_mb / 2).max(1)).min(MAX_MB))
}

/// Load recent samples and decide whether a cache should grow.
pub async fn decision(cache: &Value) -> Result<Value, String> {
    let Some(name) = cache.get("name").and_then(Value::as_str) else {
        return Err("cache has no name".to_string());
    };
    let current_mb = cache.pointer("/spec/sizeMb").and_then(Value::as_u64).unwrap_or(256) as u32;

    let samples = CacheStatSample::query()
        .filter(CacheStatSample::cache.eq(name.to_string()))
        .order_by(CacheStatSample::id.desc())
        .limit(WINDOW as u64)
        .get()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|sample| sample.memory_bytes)
        .collect::<Vec<_>>();
    let target = growth_target(current_mb, &samples, THRESHOLD_PERCENT);
    let highest = samples.iter().copied().max().unwrap_or(0);
    let percent = if current_mb == 0 {
        0
    } else {
        (highest * 100) / (i64::from(current_mb) * 1024 * 1024)
    };

    Ok(json!({
        "cache": name,
        "current_mb": current_mb,
        "samples": samples.len(),
        "used_percent": percent,
        "threshold_percent": THRESHOLD_PERCENT,
        "target_mb": target,
        "upsize": target.is_some(),
    }))
}

async fn target_for(name: &str, resources: &ResourceTarget) -> Result<Option<(u32, Value)>, String> {
    let Some(cache) = resources.get("Cache", "caches", name).await? else {
        return Ok(None);
    };
    let decision = decision(&cache).await?;

    Ok(decision["target_mb"].as_u64().map(|target| (target as u32, decision)))
}

/// Upsize every cache above the threshold (or report what would happen).
pub async fn run_all(dry_run: bool) -> Result<Vec<Value>, String> {
    let mut results = Vec::new();

    for scope in crate::services::clusters::candidate_scopes().await? {
        results.extend(run_scope(&scope, dry_run).await?);
    }

    Ok(results)
}

async fn run_scope(scope: &crate::services::clusters::ResourceScope, dry_run: bool) -> Result<Vec<Value>, String> {
    let resources = scope.resources();
    let caches = resources.list_all("Cache", "caches").await?;
    let mut results = Vec::new();

    for cache in caches {
        let Some(name) = cache.get("name").and_then(Value::as_str) else {
            continue;
        };
        let decision = decision(&cache).await?;
        let Some(target) = decision["target_mb"].as_u64().map(|target| target as u32) else {
            continue;
        };

        if !dry_run {
            resources
                .update("Cache", "caches", name, json!({ "sizeMb": target }))
                .await?;
            crate::services::audit::record(
                "cache.upsized",
                "cache",
                name,
                json!({
                    "from_mb": decision["current_mb"],
                    "to_mb": target,
                    "used_percent": decision["used_percent"],
                }),
            )
            .await;
        }

        results.push(decision);
    }

    Ok(results)
}

/// Upsize one cache (or report the decision).
pub async fn run_one(
    scope: &crate::services::clusters::ResourceScope,
    name: &str,
    dry_run: bool,
) -> Result<Value, String> {
    let resources = scope.resources();
    let Some((target, decision)) = target_for(name, &resources).await? else {
        return decision_for(name, &resources).await;
    };

    if !dry_run {
        resources
            .update("Cache", "caches", name, json!({ "sizeMb": target }))
            .await?;
        crate::services::audit::record(
            "cache.upsized",
            "cache",
            name,
            json!({
                "from_mb": decision["current_mb"],
                "to_mb": target,
                "used_percent": decision["used_percent"],
            }),
        )
        .await;
    }

    Ok(decision)
}

async fn decision_for(name: &str, resources: &ResourceTarget) -> Result<Value, String> {
    let Some(cache) = resources.get("Cache", "caches", name).await? else {
        return Err(format!("cache {name} was not found"));
    };

    decision(&cache).await
}

/// Record a synthetic sample, used by tests and manual drills.
pub async fn record_sample(cache: &str, memory_bytes: i64) -> Result<(), String> {
    create!(CacheStatSample {
        cache: cache.to_string(),
        memory_bytes,
        keys: 0,
        connected_clients: 0,
        sampled_at: laravel::now(),
    })
    .await
    .map_err(|error| error.to_string())?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_after_three_high_samples() {
        let limit = 64 * 1024 * 1024;
        assert_eq!(growth_target(64, &[limit, limit, limit], 90), Some(96));
        assert_eq!(growth_target(64, &[limit, limit, limit * 8 / 10], 90), None);
        assert_eq!(growth_target(64, &[limit, limit], 90), None);
    }

    #[test]
    fn caps_growth_at_the_maximum() {
        let limit = 8192 * 1024 * 1024;
        assert_eq!(growth_target(8192, &[limit, limit, limit], 90), None);
        assert_eq!(growth_target(8000, &[limit, limit, limit], 90), Some(8192));
    }
}
