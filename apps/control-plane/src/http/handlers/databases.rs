use std::collections::BTreeMap;

use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use crate::http::handlers::pagination::PageQuery;
use crate::models::Application;
use crate::services::quotas;

#[laravel::input]
#[validate(anyone)]
pub struct CreateDatabase {
    #[validate(required, max_length(63))]
    name: String,
    #[validate(max_length(32))]
    engine: Option<String>,
    #[validate(max_length(32))]
    version: Option<String>,
    #[validate(min_value(1))]
    storage_gb: Option<u32>,
    extensions: Option<Vec<String>>,
    #[validate(max_length(128))]
    backup_schedule: Option<String>,
    /// Scale to zero after this many idle seconds (requires the wake proxy).
    #[validate(min_value(0))]
    sleep_after_seconds: Option<u64>,
    /// Enable a PgBouncer sidecar with this server-pool size.
    #[validate(min_value(1))]
    pool_size: Option<u32>,
    /// Streaming read replicas (0–5). Exposed through `<name>-replica`.
    #[validate(max_value(5))]
    read_replicas: Option<u32>,
    /// Attach an existing database instead of provisioning one.
    external: Option<bool>,
    /// Connection URL for an external database (`postgres://` or `mysql://`).
    #[validate(max_length(1024))]
    url: Option<String>,
    /// Provider preset for external databases: `generic`, `aws-rds`,
    /// `aws-aurora`, `neon`, or `planetscale`.
    #[validate(max_length(32))]
    provider: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct DatabaseMaintenance {
    #[validate(required, max_length(16))]
    operation: String,
    #[validate(max_length(128))]
    table: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateDatabase {
    #[validate(min_value(1))]
    storage_gb: Option<u32>,
    extensions: Option<Vec<String>>,
    #[validate(min_value(1), max_value(100))]
    retention: Option<u32>,
    #[validate(max_length(128))]
    backup_schedule: Sometimes<Option<String>>,
    sleep_after_seconds: Sometimes<Option<u64>>,
    #[validate(min_value(1))]
    pool_size: Sometimes<Option<u32>>,
    #[validate(max_value(5))]
    read_replicas: Sometimes<Option<u32>>,
}

/// Resolve the cluster and namespace that hold a database CR.
async fn database_scope(database: &str) -> Result<crate::services::clusters::ResourceScope, Response> {
    match crate::services::clusters::ResourceScope::locate("Database", "databases", database).await {
        Ok(Some(scope)) => Ok(scope),
        Ok(None) => Err((StatusCode::NOT_FOUND, "database not found").into_response()),
        Err(error) => Err((StatusCode::SERVICE_UNAVAILABLE, error).into_response()),
    }
}

/// Engine stored on a managed database CR (`postgres` for older rows).
async fn database_engine(database: &str) -> Result<String, Response> {
    let scope = database_scope(database).await?;
    let resource = scope
        .resources()
        .get("Database", "databases", database)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "database not found").into_response())?;

    Ok(resource
        .pointer("/spec/engine")
        .and_then(Value::as_str)
        .unwrap_or("postgres")
        .to_string())
}

/// Postgres-only inspection and maintenance endpoints reject MySQL for now.
async fn ensure_postgres(database: &str) -> Result<(), Response> {
    if database_engine(database).await?.eq_ignore_ascii_case("mysql") {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "this operation is not available for bundled MySQL yet",
        )
            .into_response());
    }

    Ok(())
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

#[derive(Debug)]
struct ExternalTarget {
    url: String,
    engine: String,
    host: String,
    port: u32,
    provider: String,
}

/// Validate an external database URL and pull the host/port out for status.
fn external_target(form: &CreateDatabase) -> Result<Option<ExternalTarget>, String> {
    if !form.external.unwrap_or(false) {
        return Ok(None);
    }

    let url = form.url.as_deref().unwrap_or("").trim().to_string();
    if url.is_empty() {
        return Err("url is required when attaching an external database".to_string());
    }
    if url.contains(char::is_whitespace) {
        return Err("url must not contain whitespace".to_string());
    }

    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| "url must include a scheme".to_string())?;
    let (engine, default_port) = match scheme {
        "postgres" | "postgresql" => ("postgres".to_string(), 5432),
        "mysql" => ("mysql".to_string(), 3306),
        _ => return Err("url scheme must be postgres, postgresql, or mysql".to_string()),
    };

    let authority = rest.split('/').next().unwrap_or_default();
    let hostport = authority.rsplit('@').next().unwrap_or(authority);
    let (host, port) = split_host_port(hostport).unwrap_or((hostport.to_string(), 0));
    if host.is_empty() {
        return Err("url must include a host".to_string());
    }
    let port = if port == 0 { default_port } else { port };
    let provider = stratus_domain::external::normalize_database_provider(form.provider.as_deref())?;
    let url = stratus_domain::external::apply_database_provider(&provider, &engine, &url)?;

    Ok(Some(ExternalTarget {
        url,
        engine,
        host,
        port,
        provider,
    }))
}

/// Normalize the requested engine and reject Postgres-only options for
/// bundled MySQL.
fn managed_engine(form: &CreateDatabase) -> Result<&'static str, String> {
    let engine = form
        .engine
        .as_deref()
        .map(str::trim)
        .filter(|engine| !engine.is_empty())
        .unwrap_or("postgres")
        .to_ascii_lowercase();
    let engine = match engine.as_str() {
        "postgres" | "postgresql" => "postgres",
        "mysql" => "mysql",
        _ => return Err("engine must be postgres or mysql".to_string()),
    };

    if engine == "mysql" {
        if let Some(version) = form
            .version
            .as_deref()
            .map(str::trim)
            .filter(|version| !version.is_empty())
            && !matches!(version, "8.0" | "8.4")
        {
            return Err("MySQL version must be 8.0 or 8.4".to_string());
        }

        let unsupported = [
            (
                form.extensions.as_ref().is_some_and(|values| !values.is_empty()),
                "extensions are not available for bundled MySQL",
            ),
            (
                form.pool_size.is_some_and(|size| size > 0),
                "connection pooling is only available for Postgres",
            ),
            (
                form.read_replicas.is_some_and(|count| count > 0),
                "read replicas are only available for Postgres",
            ),
        ];

        if let Some((_, message)) = unsupported.into_iter().find(|(requested, _)| *requested) {
            return Err(message.to_string());
        }
    }

    Ok(engine)
}

/// Split `host:port`, including bracketed IPv6 hosts.
pub(crate) fn split_host_port(value: &str) -> Option<(String, u32)> {
    if let Some(rest) = value.strip_prefix('[') {
        let (host, rest) = rest.split_once(']')?;
        let port = rest
            .strip_prefix(':')
            .and_then(|port| port.parse::<u32>().ok())
            .unwrap_or(0);

        return Some((host.to_string(), port));
    }

    match value.rsplit_once(':') {
        Some((host, port)) => Some((host.to_string(), port.parse::<u32>().ok()?)),
        None => Some((value.to_string(), 0)),
    }
}

pub async fn index_json(application: Application, Query(page): Query<PageQuery>) -> Response {
    if let Err(response) =
        crate::services::access::require_application(&application, crate::services::access::Access::View).await
    {
        return response;
    }

    match list(&application).await {
        Ok(databases) => Json(
            databases
                .into_iter()
                .skip(page.offset() as usize)
                .take(page.limit() as usize)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Create a database from the dashboard, then return to the resources page.
pub async fn store_web(application: Application, Valid(form): Valid<CreateDatabase>) -> Response {
    if let Err(response) =
        crate::services::access::require_application(&application, crate::services::access::Access::Write).await
    {
        return response;
    }

    let slug = application.slug.clone();

    if let Err(error) = quotas::enforce_resources(&application, "Database").await {
        return (StatusCode::CONFLICT, error).into_response();
    }
    if let Err(error) = quotas::enforce_usage(&application, quotas::UsageKind::Database).await {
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
    Valid(form): Valid<CreateDatabase>,
) -> Response {
    if let Err(response) =
        crate::services::access::require_application(&application, crate::services::access::Access::Write).await
    {
        return response;
    }

    let key = crate::services::idempotency::key(&headers);
    if let Some(key) = key.as_deref() {
        match crate::services::idempotency::lookup(application.id, key, "database").await {
            Ok(crate::services::idempotency::Lookup::Hit(body)) => return Json(body).into_response(),
            Ok(crate::services::idempotency::Lookup::Conflict(message)) => {
                return (StatusCode::CONFLICT, message).into_response();
            }
            Ok(crate::services::idempotency::Lookup::Miss) => {}
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        }
    }

    if let Err(error) = quotas::enforce_resources(&application, "Database").await {
        return (StatusCode::CONFLICT, error).into_response();
    }
    if let Err(error) = quotas::enforce_usage(&application, quotas::UsageKind::Database).await {
        return (StatusCode::CONFLICT, error).into_response();
    }

    let name = form.name.clone();
    match create(&application, form).await {
        Ok(database) => {
            if let Some(key) = key.as_deref()
                && let Err(error) =
                    crate::services::idempotency::remember(application.id, key, "database", &name, &database).await
            {
                return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
            }
            Json(database).into_response()
        }
        Err(error) => error.response(),
    }
}

pub async fn show(Params(database): Params<String>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::View,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.resources();

    match target.get("Database", "databases", &database).await {
        Ok(Some(database)) => Json(database).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "database not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn update(Params(database): Params<String>, Valid(form): Valid<UpdateDatabase>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Write,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.resources();

    let touches_postgres_only = form.extensions.as_ref().is_some_and(|values| !values.is_empty())
        || matches!(form.pool_size, Sometimes::Present(Some(_)))
        || matches!(form.read_replicas, Sometimes::Present(Some(_)));

    if touches_postgres_only && let Err(response) = ensure_postgres(&database).await {
        return response;
    }

    let mut spec = json!({});

    if let Some(storage_gb) = form.storage_gb {
        spec["storageGb"] = json!(storage_gb);
    }
    if let Some(extensions) = &form.extensions {
        spec["extensions"] = json!(extensions);
    }
    if let Some(retention) = form.retention {
        spec["retention"] = json!(retention);
    }
    if let Sometimes::Present(pool_size) = form.pool_size {
        match pool_size {
            Some(pool_size) => spec["poolSize"] = json!(pool_size),
            None => spec["poolSize"] = serde_json::Value::Null,
        }
    }
    if let Sometimes::Present(sleep_after_seconds) = form.sleep_after_seconds {
        match sleep_after_seconds.filter(|seconds| *seconds > 0) {
            Some(seconds) => spec["sleepAfterSeconds"] = json!(seconds),
            None => spec["sleepAfterSeconds"] = serde_json::Value::Null,
        }
    }
    if let Sometimes::Present(read_replicas) = form.read_replicas {
        match read_replicas.filter(|replicas| *replicas > 0) {
            Some(replicas) => spec["readReplicas"] = json!(replicas),
            None => spec["readReplicas"] = serde_json::Value::Null,
        }
    }
    if let Sometimes::Present(schedule) = &form.backup_schedule {
        match schedule
            .as_ref()
            .map(|schedule| schedule.trim().to_string())
            .filter(|schedule| !schedule.is_empty())
        {
            Some(schedule) => spec["backupSchedule"] = json!(schedule),
            None => spec["backupSchedule"] = serde_json::Value::Null,
        }
    }

    if spec.as_object().is_some_and(|spec| spec.is_empty()) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "no fields to update").into_response();
    }

    if let Some(read_replicas) = spec.get("readReplicas").and_then(Value::as_u64)
        && let Ok(Some(current)) = target.get("Database", "databases", &database).await
        && let Some(promoted) = current.pointer("/spec/promotedReplica").and_then(Value::as_u64)
        && read_replicas <= promoted
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "readReplicas must stay above the promoted replica index",
        )
            .into_response();
    }

    match target.update("Database", "databases", &database, spec).await {
        Ok(Some(database)) => Json(database).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "database not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn pause(Params(database): Params<String>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Write,
    )
    .await
    {
        return response;
    }

    set_paused(database, true).await
}

pub async fn resume(Params(database): Params<String>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Write,
    )
    .await
    {
        return response;
    }

    set_paused(database, false).await
}

async fn set_paused(database: String, paused: bool) -> Response {
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.resources();

    match target
        .update("Database", "databases", &database, json!({ "paused": paused }))
        .await
    {
        Ok(Some(database)) => Json(database).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "database not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Update from the dashboard, then return to the database page.
pub async fn update_web(Params(database): Params<String>, Valid(form): Valid<UpdateDatabase>) -> Response {
    let response = update(Params(database.clone()), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}")).into_response()
    } else {
        response
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct RestoreToTime {
    /// RFC3339 instant to recover to, e.g. `2026-12-06T01:30:00Z`.
    #[validate(required, max_length(64))]
    to_time: String,
    /// New database to create on the live server; defaults to `<db>_pitr_<stamp>`.
    #[validate(max_length(63))]
    target: Option<String>,
}

/// Recover a copy of the database as of `to_time` using the WAL archive.
pub async fn restore_to_time(Params(database): Params<String>, Valid(form): Valid<RestoreToTime>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Write,
    )
    .await
    {
        return response;
    }
    if let Err(response) = ensure_postgres(&database).await {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let to_time: jiff::Timestamp = match form.to_time.trim().parse() {
        Ok(time) => time,
        Err(_) => {
            return (StatusCode::UNPROCESSABLE_ENTITY, "to_time must be RFC3339").into_response();
        }
    };
    let epoch = to_time.as_second();
    let age = jiff::Timestamp::now().as_second() - epoch;
    if age < 60 {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "to_time must be at least 60 seconds in the past so the WAL is archived",
        )
            .into_response();
    }
    let stamp = chrono_like_stamp();
    let target = form.target.unwrap_or_else(|| format!("{database}_pitr_{stamp}"));

    let target_store = scope.backups();

    match target_store
        .restore_to_time(&database, &target, to_time.to_string(), epoch)
        .await
    {
        Ok(name) => Json(json!({
            "restore": name,
            "target": target,
            "to_time": to_time.to_string(),
        }))
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

fn chrono_like_stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateExtensions {
    /// Comma-separated extension names.
    #[validate(max_length(1024))]
    extensions: String,
}

/// Replace a database's extensions from the dashboard.
pub async fn update_extensions_web(Params(database): Params<String>, Valid(form): Valid<UpdateExtensions>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Write,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let extensions = form
        .extensions
        .split(',')
        .map(str::trim)
        .filter(|extension| !extension.is_empty())
        .map(ToString::to_string)
        .collect::<Vec<_>>();

    for extension in &extensions {
        if !extension
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '-')
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("invalid extension `{extension}`"),
            )
                .into_response();
        }
    }

    let target = scope.resources();

    match target
        .update("Database", "databases", &database, json!({ "extensions": extensions }))
        .await
    {
        Ok(Some(_)) => Redirect::to(format!("/databases/{database}")).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "database not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Delete from the dashboard, then return to the resources page.
/// Download the resource audit timeline as CSV.
pub async fn activity_csv(Params(database): Params<String>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::View,
    )
    .await
    {
        return response;
    }

    let csv = crate::services::audit::subject_csv("Database", &database, 500).await;
    crate::services::exports::csv_download(csv, &format!("{database}-activity.csv"))
}

pub async fn destroy_web(Params(database): Params<String>) -> Response {
    let application = resource_application("Database", "databases", &database).await;
    let response = destroy(Params(database)).await;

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

pub async fn destroy(Params(database): Params<String>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Manage,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let _ = scope.backups().delete_for_database(&database).await;

    let target = scope.resources();

    if let Ok(Some(resource)) = target.get("Database", "databases", &database).await
        && resource
            .pointer("/spec/external")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        let _ = scope.secrets().delete_named(&format!("{database}-env")).await;
    }

    match target.delete("Database", "databases", &database).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

async fn list(application: &Application) -> Result<Vec<Value>, String> {
    let scope = crate::services::clusters::ResourceScope::for_application(application).await?;

    scope.resources().list("Database", "databases", &application.slug).await
}

async fn create(application: &Application, form: CreateDatabase) -> Result<Value, CreateError> {
    let scope = crate::services::clusters::ResourceScope::for_application(application)
        .await
        .map_err(CreateError::Unavailable)?;
    let target = scope.resources();

    let external = external_target(&form).map_err(CreateError::Invalid)?;

    if let Some(external) = external {
        if form
            .backup_schedule
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        {
            return Err(CreateError::Invalid(
                "backups are not available for external databases".to_string(),
            ));
        }

        let secret = format!("{}-env", form.name);
        let mut values = BTreeMap::from([("DATABASE_URL".to_string(), external.url.clone())]);
        values.extend(stratus_domain::database_env_aliases(&external.url));
        scope
            .secrets()
            .apply_named(&secret, &values)
            .await
            .map_err(CreateError::Unavailable)?;

        let spec = json!({
            "application": application.slug,
            "engine": form.engine.unwrap_or(external.engine),
            "version": form.version.unwrap_or_else(|| "external".to_string()),
            "storageGb": 1,
            "extensions": [],
            "external": true,
            "externalProvider": external.provider,
            "externalHost": external.host,
            "externalPort": external.port,
        });

        target
            .apply("Database", "databases", &form.name, spec.clone())
            .await
            .map_err(CreateError::Unavailable)?;

        return Ok(json!({
            "name": form.name,
            "spec": spec,
            "status": Value::Null,
        }));
    }

    let engine = managed_engine(&form).map_err(CreateError::Invalid)?;
    let default_version = if engine == "mysql" { "8.4" } else { "17" };
    let spec = json!({
        "application": application.slug,
        "engine": engine,
        "version": form.version.unwrap_or_else(|| default_version.to_string()),
        "storageGb": form.storage_gb.unwrap_or(1),
        "extensions": form.extensions.unwrap_or_default(),
    });

    let mut spec = spec;
    if let Some(seconds) = form.sleep_after_seconds.filter(|seconds| *seconds > 0) {
        spec["sleepAfterSeconds"] = json!(seconds);
    }
    if let Some(pool_size) = form.pool_size.filter(|pool_size| *pool_size > 0) {
        spec["poolSize"] = json!(pool_size);
    }
    if let Some(read_replicas) = form.read_replicas.filter(|replicas| *replicas > 0) {
        spec["readReplicas"] = json!(read_replicas);
    }
    if let Some(schedule) = &form.backup_schedule {
        spec["backupSchedule"] = json!(schedule);
    }

    target
        .apply("Database", "databases", &form.name, spec.clone())
        .await
        .map_err(CreateError::Unavailable)?;

    Ok(json!({
        "name": form.name,
        "spec": spec,
        "status": Value::Null,
    }))
}

pub async fn extensions(Params(database): Params<String>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::View,
    )
    .await
    {
        return response;
    }
    if let Err(response) = ensure_postgres(&database).await {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.stats();

    match target.extensions(&database).await {
        Ok(rows) => Json(rows).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn activity(Params(database): Params<String>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Write,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.stats();

    match target.activity(&database).await {
        Ok(rows) => Json(rows).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn maintenance(Params(database): Params<String>, Valid(form): Valid<DatabaseMaintenance>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Write,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let operation = form.operation.trim().to_ascii_lowercase();
    if !matches!(operation.as_str(), "vacuum" | "analyze") {
        return (StatusCode::UNPROCESSABLE_ENTITY, "operation must be vacuum or analyze").into_response();
    }
    let table = form.table.as_deref().map(str::trim).filter(|table| !table.is_empty());
    if let Some(table) = table
        && !table
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '.'))
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "table may contain letters, digits, _ and .",
        )
            .into_response();
    }

    let target = scope.stats();

    match target.maintenance(&database, &operation, table).await {
        Ok(output) => {
            crate::services::audit::record(
                "database.maintenance",
                "database",
                &database,
                json!({ "operation": operation, "table": table }),
            )
            .await;
            Json(json!({ "database": database, "operation": operation, "table": table, "output": output }))
                .into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct SetParameter {
    #[validate(required, max_length(64))]
    value: String,
}

/// List the allowlisted engine settings with their current values.
pub async fn parameters(Params(database): Params<String>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::View,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.stats();

    match target.parameters(&database).await {
        Ok(parameters) => Json(json!({ "database": database, "parameters": parameters })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::query]
pub struct ParameterHistoryQuery {
    #[default = 20]
    #[validate(min_value(1), max_value(100))]
    limit: u32,
}

/// Recent `ALTER SYSTEM` changes recorded for a database.
pub async fn parameter_history(
    Params(database): Params<String>,
    Query(query): Query<ParameterHistoryQuery>,
) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::View,
    )
    .await
    {
        return response;
    }

    let changes = crate::services::audit::history("database.parameter_set", &database, query.limit as u64).await;

    Json(json!({ "database": database, "changes": changes })).into_response()
}

/// Apply one allowlisted engine setting.
pub async fn set_parameter(
    Params((database, name)): Params<(String, String)>,
    Valid(form): Valid<SetParameter>,
) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Write,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let engine = match database_engine(&database).await {
        Ok(engine) => engine,
        Err(response) => return response,
    };
    let validation = if engine.eq_ignore_ascii_case("mysql") {
        crate::services::database_stats::validate_mysql_parameter(&name, &form.value)
    } else {
        crate::services::database_stats::validate_parameter(&name, &form.value)
    };
    if let Err(error) = validation {
        return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response();
    }

    let target = scope.stats();

    match target.set_parameter(&database, &name, form.value.trim()).await {
        Ok(parameters) => {
            crate::services::audit::record(
                "database.parameter_set",
                "database",
                &database,
                json!({ "parameter": name, "value": form.value.trim() }),
            )
            .await;

            Json(json!({ "database": database, "parameters": parameters })).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Apply a parameter from the dashboard, then return to the database page.
pub async fn set_parameter_web(
    Params((database, name)): Params<(String, String)>,
    Valid(form): Valid<SetParameter>,
) -> Response {
    let response = set_parameter(Params((database.clone(), name)), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}")).into_response()
    } else {
        response
    }
}

/// Run maintenance from the dashboard, then return to the database page.
pub async fn maintenance_web(Params(database): Params<String>, Valid(form): Valid<DatabaseMaintenance>) -> Response {
    let response = maintenance(Params(database.clone()), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}")).into_response()
    } else {
        response
    }
}

pub async fn tables(Params(database): Params<String>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::View,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.stats();

    match target.tables(&database).await {
        Ok(tables) => Json(tables).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn stats(Params(database): Params<String>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::View,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.stats();

    match target.stats(&database).await {
        Ok(stats) => Json(stats).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct ResetSlowQueries {
    /// Must be true; clears all collected statement statistics.
    confirm: bool,
}

pub async fn reset_slow_queries(Params(database): Params<String>, Valid(form): Valid<ResetSlowQueries>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Write,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if !form.confirm {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm must be true").into_response();
    }

    let target = scope.stats();

    match target.reset_slow_queries(&database).await {
        Ok(()) => Json(json!({ "database": database, "reset": true })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn reset_slow_queries_web(
    Params(database): Params<String>,
    Valid(form): Valid<ResetSlowQueries>,
) -> Response {
    let response = reset_slow_queries(Params(database.clone()), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}")).into_response()
    } else {
        response
    }
}

#[laravel::query]
pub struct SlowQueryQuery {
    #[default = 20]
    #[validate(min_value(1), max_value(100))]
    limit: u32,
}

#[laravel::input]
#[validate(anyone)]
pub struct TerminateQuery {
    /// Must be true; terminating a backend rolls back its transaction.
    confirm: bool,
}

/// Terminate one active backend belonging to this database.
pub async fn terminate(Params((database, pid)): Params<(String, i64)>, Valid(form): Valid<TerminateQuery>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Write,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    if !form.confirm {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm must be true").into_response();
    }

    let target = scope.stats();

    match target.terminate(&database, pid).await {
        Ok(result) => Json(result).into_response(),
        Err(error) if error.contains("not found") => (StatusCode::NOT_FOUND, error).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn terminate_web(
    Params((database, pid)): Params<(String, i64)>,
    Valid(form): Valid<TerminateQuery>,
) -> Response {
    let response = terminate(Params((database.clone(), pid)), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}")).into_response()
    } else {
        response
    }
}

/// Top statements by total execution time from `pg_stat_statements`.
pub async fn slow_queries(Params(database): Params<String>, Query(query): Query<SlowQueryQuery>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::View,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.stats();

    match target.slow_queries(&database, query.limit).await {
        Ok(queries) => Json(queries).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Download the slow-query report as CSV.
pub async fn slow_queries_export(Params(database): Params<String>, Query(query): Query<SlowQueryQuery>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::View,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.stats();
    let report = match target.slow_queries(&database, query.limit).await {
        Ok(report) => report,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let mut csv = String::from("query,calls,total_ms,mean_ms,rows\n");
    for item in report["queries"].as_array().into_iter().flatten() {
        csv.push_str(&format!(
            "{},{},{},{},{}\n",
            crate::services::exports::csv_field(item["query"].as_str().unwrap_or_default()),
            item["calls"].as_u64().unwrap_or(0),
            item["total_ms"].as_f64().unwrap_or(0.0),
            item["mean_ms"].as_f64().unwrap_or(0.0),
            item["rows"].as_u64().unwrap_or(0),
        ));
    }

    crate::services::exports::csv_download(csv, &format!("{database}-slow-queries.csv"))
}

pub async fn restart(Params(database): Params<String>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Write,
    )
    .await
    {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let restart = scope.restart();

    match restart.restart(&format!("stratus.dev/database={database}")).await {
        Ok(pods) => {
            crate::services::audit::record("database.restarted", "database", &database, json!({ "pods": pods })).await;

            Json(json!({ "database": database, "restarted": pods })).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct PromoteReplica {
    #[validate(min_value(0), max_value(4))]
    replica: u32,
    /// Must be true; promotion stops the old primary and cannot be undone
    /// without manual recovery from the retained primary volume.
    confirm: bool,
}

/// Promote a ready read replica to primary. The operator stops the old
/// primary, restarts the replica as a primary, and repoints `<name>` at it.
pub async fn promote_replica(Params(database): Params<String>, Valid(form): Valid<PromoteReplica>) -> Response {
    if let Err(response) = crate::services::access::require_resource(
        "Database",
        "databases",
        &database,
        crate::services::access::Access::Write,
    )
    .await
    {
        return response;
    }
    if let Err(response) = ensure_postgres(&database).await {
        return response;
    }
    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    if !form.confirm {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm must be true").into_response();
    }

    let target = scope.resources();

    let current = match target.get("Database", "databases", &database).await {
        Ok(Some(database)) => database,
        Ok(None) => return (StatusCode::NOT_FOUND, "database not found").into_response(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let read_replicas = current
        .pointer("/spec/readReplicas")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u32;
    if form.replica >= read_replicas {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("replica index must be below readReplicas ({read_replicas})"),
        )
            .into_response();
    }
    if current
        .pointer("/spec/sleepAfterSeconds")
        .and_then(Value::as_u64)
        .is_some_and(|seconds| seconds > 0)
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "disable sleepAfterSeconds before promoting a replica",
        )
            .into_response();
    }
    if let Some(promoted) = current.pointer("/spec/promotedReplica").and_then(Value::as_u64) {
        if promoted == form.replica as u64 {
            return Json(json!({
                "database": database,
                "replica": form.replica,
                "promoted": true,
                "status": current.get("status").cloned().unwrap_or(Value::Null),
            }))
            .into_response();
        }

        return (
            StatusCode::CONFLICT,
            format!("replica {promoted} is already promoted to primary"),
        )
            .into_response();
    }

    match target
        .update(
            "Database",
            "databases",
            &database,
            json!({ "promotedReplica": form.replica }),
        )
        .await
    {
        Ok(Some(updated)) => {
            crate::services::audit::record(
                "database.replica_promoted",
                "database",
                &database,
                json!({ "replica": form.replica }),
            )
            .await;

            Json(json!({
                "database": database,
                "replica": form.replica,
                "promoted": true,
                "status": updated.get("status").cloned().unwrap_or(Value::Null),
            }))
            .into_response()
        }
        Ok(None) => (StatusCode::NOT_FOUND, "database not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn promote_replica_web(Params(database): Params<String>, Valid(form): Valid<PromoteReplica>) -> Response {
    let response = promote_replica(Params(database.clone()), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}")).into_response()
    } else {
        response
    }
}

pub async fn restart_web(Params(database): Params<String>) -> Response {
    let response = restart(Params(database.clone())).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}")).into_response()
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    use super::{CreateDatabase, external_target, managed_engine, split_host_port};

    fn form(external: bool, url: Option<&str>) -> CreateDatabase {
        CreateDatabase {
            name: "shared-db".to_string(),
            engine: None,
            version: None,
            storage_gb: None,
            extensions: None,
            backup_schedule: None,
            sleep_after_seconds: None,
            pool_size: None,
            read_replicas: None,
            external: Some(external),
            url: url.map(ToString::to_string),
            provider: None,
        }
    }

    #[test]
    fn managed_databases_need_no_url() {
        assert!(external_target(&form(false, None)).unwrap().is_none());
    }

    #[test]
    fn reads_external_postgres_and_mysql_urls() {
        let target = external_target(&form(true, Some("postgres://user:pw@db.example.com:6543/app")))
            .unwrap()
            .unwrap();
        assert_eq!(target.engine, "postgres");
        assert_eq!(target.host, "db.example.com");
        assert_eq!(target.port, 6543);

        let target = external_target(&form(true, Some("mysql://user:pw@10.0.0.7/app")))
            .unwrap()
            .unwrap();
        assert_eq!(target.engine, "mysql");
        assert_eq!(target.host, "10.0.0.7");
        assert_eq!(target.port, 3306);
    }

    #[test]
    fn rejects_unsupported_or_incomplete_urls() {
        assert!(external_target(&form(true, None)).is_err());
        assert!(external_target(&form(true, Some("redis://cache:6379"))).is_err());
        assert!(external_target(&form(true, Some("postgres://user@/app"))).is_err());
        assert!(external_target(&form(true, Some("not a url"))).is_err());
    }

    #[test]
    fn provider_presets_validate_and_default_tls() {
        let mut neon = form(true, Some("postgres://user:pw@ep-cool.neon.tech/app"));
        neon.provider = Some("neon".to_string());
        let target = external_target(&neon).unwrap().unwrap();
        assert_eq!(target.provider, "neon");
        assert!(target.url.ends_with("?sslmode=require"));

        let mut plaintext = form(true, Some("postgres://user:pw@ep-cool.neon.tech/app?sslmode=disable"));
        plaintext.provider = Some("neon".to_string());
        assert!(external_target(&plaintext).unwrap_err().contains("requires TLS"));

        let mut wrong_engine = form(true, Some("mysql://user:pw@db.example.com/app"));
        wrong_engine.provider = Some("neon".to_string());
        assert!(external_target(&wrong_engine).unwrap_err().contains("postgres"));

        let mut unknown = form(true, Some("postgres://user:pw@db.example.com/app"));
        unknown.provider = Some("oracle".to_string());
        assert!(external_target(&unknown).unwrap_err().contains("provider must be"));
    }

    #[test]
    fn normalizes_engines_and_defaults_to_postgres() {
        assert_eq!(managed_engine(&form(false, None)).unwrap(), "postgres");

        let mut mysql = form(false, None);
        mysql.engine = Some("MySQL".to_string());
        assert_eq!(managed_engine(&mysql).unwrap(), "mysql");

        let mut postgresql = form(false, None);
        postgresql.engine = Some("postgresql".to_string());
        assert_eq!(managed_engine(&postgresql).unwrap(), "postgres");

        let mut unknown = form(false, None);
        unknown.engine = Some("oracle".to_string());
        assert!(managed_engine(&unknown).is_err());
    }

    fn mysql_form() -> CreateDatabase {
        let mut form = form(false, None);
        form.engine = Some("mysql".to_string());
        form
    }

    #[test]
    fn mysql_rejects_postgres_only_options() {
        assert!(managed_engine(&mysql_form()).is_ok());

        let mut extensions = mysql_form();
        extensions.extensions = Some(vec!["vector".to_string()]);
        assert!(managed_engine(&extensions).unwrap_err().contains("extensions"));

        let mut pooled = mysql_form();
        pooled.pool_size = Some(20);
        assert!(managed_engine(&pooled).unwrap_err().contains("pooling"));

        let mut replicas = mysql_form();
        replicas.read_replicas = Some(1);
        assert!(managed_engine(&replicas).unwrap_err().contains("read replicas"));

        let mut backups = mysql_form();
        backups.backup_schedule = Some("0 2 * * *".to_string());
        assert!(managed_engine(&backups).is_ok());

        let mut old = mysql_form();
        old.version = Some("8.0".to_string());
        assert!(managed_engine(&old).is_ok());

        let mut unsupported = mysql_form();
        unsupported.version = Some("9.1".to_string());
        assert!(managed_engine(&unsupported).unwrap_err().contains("8.0 or 8.4"));
    }

    #[test]
    fn splits_ipv6_hosts() {
        assert_eq!(
            split_host_port("[2001:db8::1]:5433"),
            Some(("2001:db8::1".to_string(), 5433))
        );
        assert_eq!(split_host_port("db.local"), Some(("db.local".to_string(), 0)));
    }
}
