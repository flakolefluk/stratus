use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::pagination::PageQuery;
use crate::models::Application;
use crate::services::access::{self, Access};
use crate::services::quotas;
use crate::services::resources::ResourceTarget;

#[laravel::input]
#[validate(anyone)]
pub struct CreateCache {
    #[validate(required, max_length(63))]
    name: String,
    #[validate(min_value(1))]
    size_mb: Option<u32>,
    #[validate(max_length(64))]
    eviction_policy: Option<String>,
    /// Scale to zero after this many idle seconds (requires the wake proxy).
    #[validate(min_value(0))]
    sleep_after_seconds: Option<u64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateCache {
    #[validate(min_value(1))]
    size_mb: Option<u32>,
    #[validate(max_length(64))]
    eviction_policy: Option<String>,
    sleep_after_seconds: Option<u64>,
}

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

pub async fn index_json(application: Application, Query(page): Query<PageQuery>) -> Response {
    if let Err(response) =
        crate::services::access::require_application(&application, crate::services::access::Access::View).await
    {
        return response;
    }

    match list(&application).await {
        Ok(caches) => Json(
            caches
                .into_iter()
                .skip(page.offset() as usize)
                .take(page.limit() as usize)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Create a cache from the dashboard, then return to the resources page.
pub async fn store_web(application: Application, Valid(form): Valid<CreateCache>) -> Response {
    if let Err(response) =
        crate::services::access::require_application(&application, crate::services::access::Access::Write).await
    {
        return response;
    }

    let slug = application.slug.clone();

    if let Err(error) = quotas::enforce_resources(&application, "Cache").await {
        return (StatusCode::CONFLICT, error).into_response();
    }
    if let Err(error) = quotas::enforce_usage(&application, quotas::UsageKind::Cache).await {
        return (StatusCode::CONFLICT, error).into_response();
    }

    match create(&application, form).await {
        Ok(_) => Redirect::to(&format!("/applications/{slug}/resources")).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn store(
    application: Application,
    headers: laravel::axum::http::HeaderMap,
    Valid(form): Valid<CreateCache>,
) -> Response {
    if let Err(response) =
        crate::services::access::require_application(&application, crate::services::access::Access::Write).await
    {
        return response;
    }

    let key = crate::services::idempotency::key(&headers);
    if let Some(key) = key.as_deref() {
        match crate::services::idempotency::lookup(application.id, key, "cache").await {
            Ok(crate::services::idempotency::Lookup::Hit(body)) => return Json(body).into_response(),
            Ok(crate::services::idempotency::Lookup::Conflict(message)) => {
                return (StatusCode::CONFLICT, message).into_response();
            }
            Ok(crate::services::idempotency::Lookup::Miss) => {}
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        }
    }

    if let Err(error) = quotas::enforce_resources(&application, "Cache").await {
        return (StatusCode::CONFLICT, error).into_response();
    }
    if let Err(error) = quotas::enforce_usage(&application, quotas::UsageKind::Cache).await {
        return (StatusCode::CONFLICT, error).into_response();
    }

    let name = form.name.clone();
    match create(&application, form).await {
        Ok(cache) => {
            if let Some(key) = key.as_deref()
                && let Err(error) =
                    crate::services::idempotency::remember(application.id, key, "cache", &name, &cache).await
            {
                return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
            }
            Json(cache).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn show(Params(cache): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Cache", "caches", &cache, crate::services::access::Access::View)
            .await
    {
        return response;
    }

    let target = match ResourceTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.get("Cache", "caches", &cache).await {
        Ok(Some(cache)) => Json(cache).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "cache not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn update(Params(cache): Params<String>, Valid(form): Valid<UpdateCache>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Cache", "caches", &cache, crate::services::access::Access::Write)
            .await
    {
        return response;
    }

    let target = match ResourceTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    let mut spec = json!({});

    if let Some(size_mb) = form.size_mb {
        spec["sizeMb"] = json!(size_mb);
    }
    if let Some(eviction_policy) = &form.eviction_policy {
        spec["evictionPolicy"] = json!(eviction_policy);
    }
    if let Some(seconds) = form.sleep_after_seconds {
        if seconds > 0 {
            spec["sleepAfterSeconds"] = json!(seconds);
        } else {
            spec["sleepAfterSeconds"] = serde_json::Value::Null;
        }
    }

    if spec.as_object().is_some_and(|spec| spec.is_empty()) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "no fields to update").into_response();
    }

    match target.update("Cache", "caches", &cache, spec.clone()).await {
        Ok(Some(cache)) => {
            crate::services::audit::record(
                "cache.updated",
                "cache",
                &cache_value_name(&cache).unwrap_or_default(),
                json!({ "changes": spec }),
            )
            .await;
            Json(cache).into_response()
        }
        Ok(None) => (StatusCode::NOT_FOUND, "cache not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

fn cache_value_name(cache: &Value) -> Option<String> {
    cache
        .get("metadata")
        .and_then(|metadata| metadata.get("name"))
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

pub async fn pause(Params(cache): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Cache", "caches", &cache, crate::services::access::Access::Write)
            .await
    {
        return response;
    }

    set_paused(cache, true).await
}

pub async fn resume(Params(cache): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Cache", "caches", &cache, crate::services::access::Access::Write)
            .await
    {
        return response;
    }

    set_paused(cache, false).await
}

async fn set_paused(cache: String, paused: bool) -> Response {
    let target = match ResourceTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target
        .update("Cache", "caches", &cache, json!({ "paused": paused }))
        .await
    {
        Ok(Some(cache)) => Json(cache).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "cache not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Update from the dashboard, then return to the cache page.
pub async fn update_web(Params(cache): Params<String>, Valid(form): Valid<UpdateCache>) -> Response {
    let response = update(Params(cache.clone()), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(&format!("/caches/{cache}")).into_response()
    } else {
        response
    }
}

/// Delete from the dashboard, then return to the resources page.
/// Download the resource audit timeline as CSV.
pub async fn activity_csv(Params(cache): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::View).await {
        return response;
    }

    let csv = crate::services::audit::subject_csv("Cache", &cache, 500).await;
    crate::services::exports::csv_download(csv, &format!("{cache}-activity.csv"))
}

pub async fn destroy_web(Params(cache): Params<String>) -> Response {
    let application = resource_application("Cache", "caches", &cache).await;
    let response = destroy(Params(cache)).await;

    match (response.status().is_success(), application) {
        (true, Some(application)) => Redirect::to(&format!("/applications/{application}/resources")).into_response(),
        (true, None) => Redirect::to("/").into_response(),
        _ => response,
    }
}

async fn resource_application(kind: &str, plural: &str, name: &str) -> Option<String> {
    let target = ResourceTarget::connect(namespace()).await.ok()?;
    let resource = target.get(kind, plural, name).await.ok().flatten()?;

    resource
        .pointer("/spec/application")
        .and_then(|value| value.as_str())
        .map(ToString::to_string)
}

pub async fn destroy(Params(cache): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Cache", "caches", &cache, crate::services::access::Access::Manage)
            .await
    {
        return response;
    }

    let target = match ResourceTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.delete("Cache", "caches", &cache).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

async fn list(application: &Application) -> Result<Vec<Value>, String> {
    let target = ResourceTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;

    target.list("Cache", "caches", &application.slug).await
}

async fn create(application: &Application, form: CreateCache) -> Result<Value, String> {
    let target = ResourceTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;

    let mut spec = json!({
        "application": application.slug,
        "sizeMb": form.size_mb.unwrap_or(256),
        "evictionPolicy": form.eviction_policy.unwrap_or_else(|| "allkeys-lru".to_string()),
    });
    if let Some(seconds) = form.sleep_after_seconds.filter(|seconds| *seconds > 0) {
        spec["sleepAfterSeconds"] = json!(seconds);
    }

    target.apply("Cache", "caches", &form.name, spec.clone()).await?;

    Ok(json!({
        "name": form.name,
        "spec": spec,
        "status": Value::Null,
    }))
}

pub async fn stats(Params(cache): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::View).await {
        return response;
    }

    let target = match crate::services::valkey::ValkeyTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.stats(&cache).await {
        Ok(stats) => Json(stats).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::query]
pub struct KeysQuery {
    pattern: Option<String>,
    limit: Option<usize>,
}

#[laravel::query]
pub struct KeyQuery {
    key: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct DeleteKey {
    #[validate(required, max_length(2048))]
    key: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct DeletePattern {
    /// Glob pattern, e.g. `session:*`. A bare `*` is rejected.
    #[validate(required, max_length(1024))]
    pattern: String,
    #[validate(min_value(1), max_value(1000))]
    limit: Option<u32>,
    /// Must be true; pattern deletes are irreversible.
    confirm: bool,
}

/// Delete up to `limit` keys matching a glob pattern.
pub async fn delete_pattern(Params(cache): Params<String>, Valid(form): Valid<DeletePattern>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::Write).await {
        return response;
    }
    if !form.confirm {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm must be true").into_response();
    }

    let pattern = form.pattern.trim().to_string();
    if pattern.is_empty() {
        return (StatusCode::UNPROCESSABLE_ENTITY, "pattern is required").into_response();
    }
    if pattern == "*" {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "refusing to delete every key; use flush or a narrower pattern",
        )
            .into_response();
    }

    let target = match crate::services::valkey::ValkeyTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target
        .delete_pattern(&cache, &pattern, form.limit.unwrap_or(500) as usize)
        .await
    {
        Ok(result) => Json(result).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn delete_pattern_web(Params(cache): Params<String>, Valid(form): Valid<DeletePattern>) -> Response {
    let response = delete_pattern(Params(cache.clone()), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(&format!("/caches/{cache}")).into_response()
    } else {
        response
    }
}

pub async fn keys(Params(cache): Params<String>, Query(query): Query<KeysQuery>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::View).await {
        return response;
    }

    let target = match crate::services::valkey::ValkeyTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let pattern = query.pattern.unwrap_or_else(|| "*".to_string());
    let limit = query.limit.unwrap_or(50);

    match target.keys(&cache, &pattern, limit).await {
        Ok(keys) => Json(json!({ "cache": cache, "pattern": pattern, "keys": keys })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::query]
pub struct CacheHistoryQuery {
    #[default = 24]
    #[validate(min_value(1), max_value(720))]
    hours: u32,
}

pub async fn history(Params(cache): Params<String>, Query(query): Query<CacheHistoryQuery>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::View).await {
        return response;
    }

    match crate::services::cache_history::history(&cache, query.hours).await {
        Ok(history) => Json(history).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Sample every managed cache now.
#[laravel::input]
#[validate(anyone)]
pub struct AutoUpsizeCache {
    /// Report the decision without changing the cache.
    dry_run: Option<bool>,
}

pub async fn auto_upsize(Params(cache): Params<String>, Valid(form): Valid<AutoUpsizeCache>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::Write).await {
        return response;
    }

    match crate::services::cache_upsize::run_one(&cache, form.dry_run.unwrap_or(false)).await {
        Ok(result) => Json(result).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn auto_upsize_web(Params(cache): Params<String>, Valid(form): Valid<AutoUpsizeCache>) -> Response {
    let response = auto_upsize(Params(cache.clone()), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(&format!("/caches/{cache}")).into_response()
    } else {
        response
    }
}

pub async fn sample() -> Response {
    match crate::services::cache_history::sample().await {
        Ok(sampled) => Json(json!({ "sampled": sampled })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Download cached keys (pattern/limit) as CSV.
pub async fn keys_export(Params(cache): Params<String>, Query(query): Query<KeysQuery>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::View).await {
        return response;
    }
    let target = match crate::services::valkey::ValkeyTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let pattern = query.pattern.unwrap_or_else(|| "*".to_string());
    let limit = query.limit.unwrap_or(500);
    let keys = match target.keys(&cache, &pattern, limit).await {
        Ok(keys) => keys,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let mut csv = String::from("key,type,ttl_seconds\n");
    for key in keys {
        csv.push_str(&format!(
            "{},{},{}\n",
            crate::services::exports::csv_field(key["key"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(key["type"].as_str().unwrap_or_default()),
            key["ttl_seconds"].as_i64().unwrap_or(-1),
        ));
    }

    crate::services::exports::csv_download(csv, &format!("{cache}-keys.csv"))
}

pub async fn value(Params(cache): Params<String>, Query(query): Query<KeyQuery>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::View).await {
        return response;
    }

    let Some(key) = query.key.filter(|key| !key.is_empty()) else {
        return (StatusCode::UNPROCESSABLE_ENTITY, "key is required").into_response();
    };

    let target = match crate::services::valkey::ValkeyTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.value(&cache, &key).await {
        Ok(value) => Json(value).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn delete_key(Params(cache): Params<String>, Query(query): Query<KeyQuery>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::Write).await {
        return response;
    }

    let Some(key) = query.key.filter(|key| !key.is_empty()) else {
        return (StatusCode::UNPROCESSABLE_ENTITY, "key is required").into_response();
    };

    let target = match crate::services::valkey::ValkeyTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.delete_key(&cache, &key).await {
        Ok(deleted) => Json(json!({ "cache": cache, "key": key, "deleted": deleted })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn delete_key_web(Params(cache): Params<String>, Valid(form): Valid<DeleteKey>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::Write).await {
        return response;
    }

    let target = match crate::services::valkey::ValkeyTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.delete_key(&cache, form.key.trim()).await {
        Ok(_) => Redirect::to(&format!("/caches/{cache}")).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn flush(Params(cache): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::Write).await {
        return response;
    }

    let target = match crate::services::valkey::ValkeyTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.flush(&cache).await {
        Ok(()) => Json(json!({ "cache": cache, "flushed": true })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn flush_web(Params(cache): Params<String>) -> Response {
    let response = flush(Params(cache.clone())).await;

    if response.status().is_success() {
        Redirect::to(&format!("/caches/{cache}")).into_response()
    } else {
        response
    }
}

pub async fn restart(Params(cache): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::Write).await {
        return response;
    }

    let restart = match crate::services::restart::PodRestart::connect(namespace()).await {
        Ok(restart) => restart,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match restart.restart(&format!("stratus.dev/cache={cache}")).await {
        Ok(pods) => {
            crate::services::audit::record("cache.restarted", "cache", &cache, json!({ "pods": pods })).await;

            Json(json!({ "cache": cache, "restarted": pods })).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn restart_web(Params(cache): Params<String>) -> Response {
    let response = restart(Params(cache.clone())).await;

    if response.status().is_success() {
        Redirect::to(&format!("/caches/{cache}")).into_response()
    } else {
        response
    }
}
