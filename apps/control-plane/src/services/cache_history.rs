//! Memory/key history for managed caches.

use laravel::model::create;
use laravel::prelude::*;
use serde_json::Value;

use crate::models::CacheStatSample;
use crate::services::resources::ResourceTarget;
use crate::services::valkey::ValkeyTarget;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

fn retention_days() -> u32 {
    std::env::var("STRATUS_CACHE_HISTORY_DAYS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(7)
}

/// Sample every managed cache and prune expired samples.
pub async fn sample() -> Result<usize, String> {
    let resources = ResourceTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let valkey = ValkeyTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let caches = resources.list_all("Cache", "caches").await?;
    let mut sampled = 0;

    for cache in &caches {
        let Some(name) = cache.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Ok(stats) = valkey.stats(name).await else {
            continue;
        };
        let number = |key: &str| stats.get(key).and_then(Value::as_i64).unwrap_or(0);

        create!(CacheStatSample {
            cache: name.to_string(),
            memory_bytes: number("memory_bytes"),
            keys: number("keys"),
            connected_clients: number("connected_clients"),
            sampled_at: laravel::now(),
        })
        .await
        .map_err(|error| error.to_string())?;
        sampled += 1;
    }

    let days = retention_days();
    if days > 0 {
        let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
        CacheStatSample::query()
            .filter(CacheStatSample::sampled_at.lt(cutoff))
            .delete()
            .await
            .map_err(|error| error.to_string())?;
    }

    Ok(sampled)
}

/// Recent samples for one cache, oldest first.
pub async fn history(cache: &str, hours: u32) -> Result<Value, String> {
    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(hours).hours()).into();
    let samples = CacheStatSample::query()
        .filter(CacheStatSample::cache.eq(cache))
        .filter(CacheStatSample::sampled_at.gt(cutoff))
        .order_by(CacheStatSample::sampled_at.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?;

    Ok(serde_json::json!({
        "cache": cache,
        "hours": hours,
        "samples": samples,
    }))
}
