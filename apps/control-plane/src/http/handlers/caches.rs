use std::collections::BTreeMap;

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::databases::split_host_port;
use crate::http::handlers::pagination::PageQuery;
use crate::models::Application;
use crate::services::access::{self, Access};
use crate::services::quotas;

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
    /// Attach an existing Redis server instead of provisioning one.
    external: Option<bool>,
    /// Connection URL for an external cache (`redis://` or `rediss://`).
    #[validate(max_length(1024))]
    url: Option<String>,
    /// Provider preset for external caches: `generic`, `aws-elasticache`, or
    /// `upstash`.
    #[validate(max_length(32))]
    provider: Option<String>,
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

/// Resolve the cluster and namespace that hold a cache CR.
async fn cache_scope(cache: &str) -> Result<crate::services::clusters::ResourceScope, Response> {
    match crate::services::clusters::ResourceScope::locate("Cache", "caches", cache).await {
        Ok(Some(scope)) => Ok(scope),
        Ok(None) => Err((StatusCode::NOT_FOUND, "cache not found").into_response()),
        Err(error) => Err((StatusCode::SERVICE_UNAVAILABLE, error).into_response()),
    }
}

#[derive(Debug)]
struct ExternalTarget {
    url: String,
    host: String,
    port: u32,
    provider: String,
}

/// Validate an external cache URL and pull the host/port out for status.
fn external_target(form: &CreateCache) -> Result<Option<ExternalTarget>, String> {
    if !form.external.unwrap_or(false) {
        return Ok(None);
    }

    let url = form.url.as_deref().unwrap_or("").trim().to_string();
    if url.is_empty() {
        return Err("url is required when attaching an external cache".to_string());
    }
    if url.contains(char::is_whitespace) {
        return Err("url must not contain whitespace".to_string());
    }

    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| "url must include a scheme".to_string())?;
    let default_port = match scheme {
        "redis" | "rediss" => 6379,
        _ => return Err("url scheme must be redis or rediss".to_string()),
    };

    let authority = rest.split('/').next().unwrap_or_default();
    let hostport = authority.rsplit('@').next().unwrap_or(authority);
    let (host, port) = split_host_port(hostport).unwrap_or((hostport.to_string(), 0));
    if host.is_empty() {
        return Err("url must include a host".to_string());
    }
    let port = if port == 0 { default_port } else { port };
    let provider = stratus_domain::external::normalize_cache_provider(form.provider.as_deref())?;
    let url = stratus_domain::external::apply_cache_provider(&provider, scheme, &url)?;

    Ok(Some(ExternalTarget {
        url,
        host,
        port,
        provider,
    }))
}

enum CreateError {
    Invalid(String),
    Unavailable(String),
}

impl CreateError {
    fn response(self) -> Response {
        match self {
            CreateError::Invalid(error) => (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
            CreateError::Unavailable(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        }
    }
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
        Ok(_) => Redirect::to(format!("/applications/{slug}/resources")).into_response(),
        Err(error) => error.response(),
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
        Err(error) => error.response(),
    }
}

pub async fn show(Params(cache): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Cache", "caches", &cache, crate::services::access::Access::View)
            .await
    {
        return response;
    }
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.resources();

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
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
        return response;
    }

    let target = scope.resources();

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
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
        return response;
    }

    let target = scope.resources();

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
        Redirect::to(format!("/caches/{cache}")).into_response()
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
        (true, Some(application)) => Redirect::to(format!("/applications/{application}/resources")).into_response(),
        (true, None) => Redirect::to("/").into_response(),
        _ => response,
    }
}

async fn resource_application(kind: &str, plural: &str, name: &str) -> Option<String> {
    crate::services::clusters::locate_resource(kind, plural, name)
        .await
        .ok()
        .flatten()
        .and_then(|located| {
            located
                .object
                .pointer("/spec/application")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
}

pub async fn destroy(Params(cache): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Cache", "caches", &cache, crate::services::access::Access::Manage)
            .await
    {
        return response;
    }
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.resources();

    if let Ok(Some(resource)) = target.get("Cache", "caches", &cache).await
        && resource
            .pointer("/spec/external")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        let _ = scope.secrets().delete_named(&format!("{cache}-env")).await;
    }

    match target.delete("Cache", "caches", &cache).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// External caches live outside the cluster; managed-only operations return 422.
async fn ensure_managed(scope: &crate::services::clusters::ResourceScope, cache: &str) -> Option<Response> {
    let resource = scope.resources().get("Cache", "caches", cache).await.ok().flatten()?;
    let external = resource
        .pointer("/spec/external")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    external.then(|| {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            "external caches are not managed by Stratus",
        )
            .into_response()
    })
}

async fn list(application: &Application) -> Result<Vec<Value>, String> {
    let scope = crate::services::clusters::ResourceScope::for_application(application).await?;

    scope.resources().list("Cache", "caches", &application.slug).await
}

async fn create(application: &Application, form: CreateCache) -> Result<Value, CreateError> {
    let scope = crate::services::clusters::ResourceScope::for_application(application)
        .await
        .map_err(CreateError::Unavailable)?;
    let target = scope.resources();

    let external = external_target(&form).map_err(CreateError::Invalid)?;

    if let Some(external) = external {
        let secret = format!("{}-env", form.name);
        let mut values = BTreeMap::from([("REDIS_URL".to_string(), external.url.clone())]);
        values.extend(stratus_domain::redis_env_aliases(&external.url));
        scope
            .secrets()
            .apply_named(&secret, &values)
            .await
            .map_err(CreateError::Unavailable)?;

        let spec = json!({
            "application": application.slug,
            "sizeMb": 0,
            "evictionPolicy": "allkeys-lru",
            "external": true,
            "externalProvider": external.provider,
            "externalHost": external.host,
            "externalPort": external.port,
        });

        target
            .apply("Cache", "caches", &form.name, spec.clone())
            .await
            .map_err(CreateError::Unavailable)?;

        return Ok(json!({
            "name": form.name,
            "spec": spec,
            "status": Value::Null,
        }));
    }

    let mut spec = json!({
        "application": application.slug,
        "sizeMb": form.size_mb.unwrap_or(256),
        "evictionPolicy": form.eviction_policy.unwrap_or_else(|| "allkeys-lru".to_string()),
    });
    if let Some(seconds) = form.sleep_after_seconds.filter(|seconds| *seconds > 0) {
        spec["sleepAfterSeconds"] = json!(seconds);
    }

    target
        .apply("Cache", "caches", &form.name, spec.clone())
        .await
        .map_err(CreateError::Unavailable)?;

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
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
        return response;
    }

    let target = scope.valkey();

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
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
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

    let target = scope.valkey();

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
        Redirect::to(format!("/caches/{cache}")).into_response()
    } else {
        response
    }
}

pub async fn keys(Params(cache): Params<String>, Query(query): Query<KeysQuery>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::View).await {
        return response;
    }
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
        return response;
    }

    let target = scope.valkey();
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
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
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
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
        return response;
    }

    match crate::services::cache_upsize::run_one(&scope, &cache, form.dry_run.unwrap_or(false)).await {
        Ok(result) => Json(result).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn auto_upsize_web(Params(cache): Params<String>, Valid(form): Valid<AutoUpsizeCache>) -> Response {
    let response = auto_upsize(Params(cache.clone()), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/caches/{cache}")).into_response()
    } else {
        response
    }
}

pub async fn sample() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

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
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
        return response;
    }
    let target = scope.valkey();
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
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
        return response;
    }

    let Some(key) = query.key.filter(|key| !key.is_empty()) else {
        return (StatusCode::UNPROCESSABLE_ENTITY, "key is required").into_response();
    };

    let target = scope.valkey();

    match target.value(&cache, &key).await {
        Ok(value) => Json(value).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn delete_key(Params(cache): Params<String>, Query(query): Query<KeyQuery>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::Write).await {
        return response;
    }
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
        return response;
    }

    let Some(key) = query.key.filter(|key| !key.is_empty()) else {
        return (StatusCode::UNPROCESSABLE_ENTITY, "key is required").into_response();
    };

    let target = scope.valkey();

    match target.delete_key(&cache, &key).await {
        Ok(deleted) => Json(json!({ "cache": cache, "key": key, "deleted": deleted })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn delete_key_web(Params(cache): Params<String>, Valid(form): Valid<DeleteKey>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::Write).await {
        return response;
    }
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
        return response;
    }

    let target = scope.valkey();

    match target.delete_key(&cache, form.key.trim()).await {
        Ok(_) => Redirect::to(format!("/caches/{cache}")).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn flush(Params(cache): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::Write).await {
        return response;
    }
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
        return response;
    }

    let target = scope.valkey();

    match target.flush(&cache).await {
        Ok(()) => Json(json!({ "cache": cache, "flushed": true })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn flush_web(Params(cache): Params<String>) -> Response {
    let response = flush(Params(cache.clone())).await;

    if response.status().is_success() {
        Redirect::to(format!("/caches/{cache}")).into_response()
    } else {
        response
    }
}

pub async fn restart(Params(cache): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, Access::Write).await {
        return response;
    }
    let scope = match cache_scope(&cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if let Some(response) = ensure_managed(&scope, &cache).await {
        return response;
    }

    let restart = scope.restart();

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
        Redirect::to(format!("/caches/{cache}")).into_response()
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    use super::{CreateCache, external_target};

    fn form(external: bool, url: Option<&str>) -> CreateCache {
        CreateCache {
            name: "shared-cache".to_string(),
            size_mb: None,
            eviction_policy: None,
            sleep_after_seconds: None,
            external: Some(external),
            url: url.map(ToString::to_string),
            provider: None,
        }
    }

    #[test]
    fn ignores_the_url_without_external() {
        assert!(
            external_target(&form(false, Some("redis://cache:6379")))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn reads_redis_and_rediss_urls() {
        let target = external_target(&form(true, Some("redis://user:pass@cache.example.com:6380/0")))
            .unwrap()
            .unwrap();
        assert_eq!(target.host, "cache.example.com");
        assert_eq!(target.port, 6380);

        let target = external_target(&form(true, Some("rediss://cache.example.com")))
            .unwrap()
            .unwrap();
        assert_eq!(target.port, 6379);
    }

    #[test]
    fn rejects_missing_urls_and_other_schemes() {
        assert!(external_target(&form(true, None)).is_err());
        assert!(external_target(&form(true, Some("postgres://cache:5432"))).is_err());
        assert!(external_target(&form(true, Some("redis://"))).is_err());
    }

    #[test]
    fn provider_presets_validate_cache_tls() {
        let mut elasticache = form(true, Some("redis://cache.example.com:6379/0"));
        elasticache.provider = Some("aws-elasticache".to_string());
        let target = external_target(&elasticache).unwrap().unwrap();
        assert_eq!(target.provider, "aws-elasticache");

        let mut upstash = form(true, Some("rediss://:pw@cache.upstash.io:6379/0"));
        upstash.provider = Some("upstash".to_string());
        assert_eq!(external_target(&upstash).unwrap().unwrap().provider, "upstash");

        let mut plaintext = form(true, Some("redis://:pw@cache.upstash.io:6379/0"));
        plaintext.provider = Some("upstash".to_string());
        assert!(external_target(&plaintext).unwrap_err().contains("rediss://"));

        let mut azure = form(true, Some("rediss://:pw@cache.redis.cache.windows.net:6380/0"));
        azure.provider = Some("azure-redis".to_string());
        assert_eq!(external_target(&azure).unwrap().unwrap().provider, "azure-redis");

        let mut azure_plain = form(true, Some("redis://:pw@cache.redis.cache.windows.net:6379/0"));
        azure_plain.provider = Some("azure".to_string());
        assert!(external_target(&azure_plain).unwrap_err().contains("rediss://"));

        let mut memorystore = form(true, Some("redis://10.0.0.3:6379"));
        memorystore.provider = Some("memorystore".to_string());
        assert_eq!(
            external_target(&memorystore).unwrap().unwrap().provider,
            "gcp-memorystore"
        );

        let mut unknown = form(true, Some("redis://cache:6379"));
        unknown.provider = Some("oracle-cache".to_string());
        assert!(external_target(&unknown).unwrap_err().contains("provider must be"));
    }
}
