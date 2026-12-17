use laravel::prelude::*;
use laravel::redis::{self, Commands};
use serde_json::{Value, json};

use crate::http::handlers::pagination::PageQuery;
use crate::models::{Application, QueueAlertState};
use crate::services::autoscale;
use crate::services::environments::EnvironmentTarget;
use crate::services::quotas;

#[laravel::input]
#[validate(anyone)]
pub struct CreateQueue {
    #[validate(required, max_length(63))]
    name: String,
    #[validate(required, max_length(63))]
    environment: String,
    #[validate(max_length(63))]
    queue_name: Option<String>,
    #[validate(min_value(1))]
    max_workers: Option<u32>,
    #[validate(min_value(1))]
    min_workers: Option<u32>,
    /// Alert when backlog depth reaches this value (0 disables).
    alert_depth: Option<u32>,
    fifo: Option<bool>,
    keep_awake: Option<bool>,
    command: Option<Vec<String>>,
    /// Backlog backend: `redis` (default) or `sqs`.
    #[validate(max_length(16))]
    backend: Option<String>,
    /// SQS queue URL (backend = sqs).
    #[validate(max_length(1024))]
    queue_url: Option<String>,
    /// AWS region of the SQS queue.
    #[validate(max_length(32))]
    region: Option<String>,
    /// Override the SQS API endpoint (LocalStack, tests).
    #[validate(max_length(512))]
    endpoint: Option<String>,
    #[validate(max_length(128))]
    access_key_id: Option<String>,
    #[validate(max_length(512))]
    secret_access_key: Option<String>,
}

/// Validate the backend and store SQS credentials in `<queue>-sqs`.
///
/// Returns the spec fields the backend needs; `Null` for Redis.
async fn backend_fields(
    scope: &crate::services::clusters::ResourceScope,
    name: &str,
    form: &CreateQueue,
) -> Result<Value, String> {
    let backend = form.backend.as_deref().unwrap_or("redis").trim();
    match backend {
        "redis" => Ok(Value::Null),
        "sqs" => {
            let queue_url = form
                .queue_url
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "SQS queues need a queue_url".to_string())?;
            let region = form
                .region
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "SQS queues need a region".to_string())?;
            let access_key_id = form
                .access_key_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "SQS queues need an access_key_id".to_string())?;
            let secret_access_key = form
                .secret_access_key
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "SQS queues need a secret_access_key".to_string())?;

            scope
                .secrets()
                .apply_named(
                    &format!("{name}-sqs"),
                    &std::collections::BTreeMap::from([
                        ("access_key_id".to_string(), access_key_id.to_string()),
                        ("secret_access_key".to_string(), secret_access_key.to_string()),
                    ]),
                )
                .await?;

            let mut fields = json!({
                "backend": "sqs",
                "sqsUrl": queue_url,
                "sqsRegion": region,
            });
            if let Some(endpoint) = form
                .endpoint
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                fields["sqsEndpoint"] = json!(endpoint);
            }

            Ok(fields)
        }
        other => Err(format!("unknown queue backend `{other}`")),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateQueue {
    #[validate(max_length(63))]
    queue_name: Option<String>,
    #[validate(min_value(1))]
    max_workers: Option<u32>,
    #[validate(min_value(1))]
    min_workers: Option<u32>,
    /// Alert when backlog depth reaches this value (0 disables).
    alert_depth: Option<u32>,
    fifo: Option<bool>,
    keep_awake: Option<bool>,
    command: Option<Vec<String>>,
}

/// Resolve the cluster and namespace that hold a queue CR.
async fn queue_scope(queue: &str) -> Result<crate::services::clusters::ResourceScope, Response> {
    match crate::services::clusters::ResourceScope::locate("Queue", "queues", queue).await {
        Ok(Some(scope)) => Ok(scope),
        Ok(None) => Err((StatusCode::NOT_FOUND, "queue not found").into_response()),
        Err(error) => Err((StatusCode::SERVICE_UNAVAILABLE, error).into_response()),
    }
}

pub async fn index_json(application: Application, Query(page): Query<PageQuery>) -> Response {
    if let Err(response) =
        crate::services::access::require_application(&application, crate::services::access::Access::View).await
    {
        return response;
    }

    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let target = scope.resources();

    match target.list("Queue", "queues", &application.slug).await {
        Ok(queues) => Json(
            queues
                .into_iter()
                .skip(page.offset() as usize)
                .take(page.limit() as usize)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Create a queue worker from the dashboard, then return to the resources page.
pub async fn store_web(application: Application, Valid(form): Valid<CreateQueue>) -> Response {
    if let Err(response) =
        crate::services::access::require_application(&application, crate::services::access::Access::Write).await
    {
        return response;
    }

    let slug = application.slug.clone();

    if let Err(error) = quotas::enforce_resources(&application, "Queue").await {
        return (StatusCode::CONFLICT, error).into_response();
    }
    if let Err(error) = quotas::enforce_usage(&application, quotas::UsageKind::Queue).await {
        return (StatusCode::CONFLICT, error).into_response();
    }

    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let target = scope.resources();

    let backend = match backend_fields(&scope, &form.name, &form).await {
        Ok(fields) => fields,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    };

    let max_workers = form.max_workers.unwrap_or(1);
    let min_workers = form.min_workers.unwrap_or(1).min(max_workers);
    let queue_name = form.queue_name.clone().unwrap_or_else(|| "default".to_string());
    let queue_command = default_queue_command(&application.runtime, &queue_name, form.command.clone());

    let mut spec = json!({
        "application": application.slug,
        "environment": form.environment,
        "name": queue_name,
        "maxWorkers": max_workers,
        "minWorkers": min_workers,
        "fifo": form.fifo.unwrap_or(false),
        "keepAwake": form.keep_awake.unwrap_or(true),
        "command": queue_command,
    });
    if let Some(alert_depth) = form.alert_depth {
        spec["alertDepth"] = json!(alert_depth);
    }
    for (key, value) in backend.as_object().into_iter().flatten() {
        spec[key] = value.clone();
    }

    match target.apply("Queue", "queues", &form.name, spec).await {
        Ok(()) => Redirect::to(format!("/applications/{slug}/resources")).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn store(
    application: Application,
    headers: laravel::axum::http::HeaderMap,
    Valid(form): Valid<CreateQueue>,
) -> Response {
    if let Err(response) =
        crate::services::access::require_application(&application, crate::services::access::Access::Write).await
    {
        return response;
    }

    let key = crate::services::idempotency::key(&headers);
    if let Some(key) = key.as_deref() {
        match crate::services::idempotency::lookup(application.id, key, "queue").await {
            Ok(crate::services::idempotency::Lookup::Hit(body)) => return Json(body).into_response(),
            Ok(crate::services::idempotency::Lookup::Conflict(message)) => {
                return (StatusCode::CONFLICT, message).into_response();
            }
            Ok(crate::services::idempotency::Lookup::Miss) => {}
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        }
    }

    if let Err(error) = quotas::enforce_resources(&application, "Queue").await {
        return (StatusCode::CONFLICT, error).into_response();
    }
    if let Err(error) = quotas::enforce_usage(&application, quotas::UsageKind::Queue).await {
        return (StatusCode::CONFLICT, error).into_response();
    }

    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let target = scope.resources();

    let backend = match backend_fields(&scope, &form.name, &form).await {
        Ok(fields) => fields,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    };

    let max_workers = form.max_workers.unwrap_or(1);
    let min_workers = form.min_workers.unwrap_or(1).min(max_workers);
    let queue_name = form.queue_name.clone().unwrap_or_else(|| "default".to_string());
    let queue_command = default_queue_command(&application.runtime, &queue_name, form.command.clone());

    let mut spec = json!({
        "application": application.slug,
        "environment": form.environment,
        "name": queue_name,
        "maxWorkers": max_workers,
        "minWorkers": min_workers,
        "fifo": form.fifo.unwrap_or(false),
        "keepAwake": form.keep_awake.unwrap_or(true),
        "command": queue_command,
    });
    if let Some(alert_depth) = form.alert_depth {
        spec["alertDepth"] = json!(alert_depth);
    }
    for (key, value) in backend.as_object().into_iter().flatten() {
        spec[key] = value.clone();
    }

    if let Err(error) = target.apply("Queue", "queues", &form.name, spec.clone()).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    let body = json!({ "name": form.name, "spec": spec, "status": Value::Null });
    if let Some(key) = key.as_deref() {
        match crate::services::idempotency::remember(application.id, key, "queue", &form.name, &body).await {
            Ok(Some(replayed)) => return Json(replayed).into_response(),
            Ok(None) => {}
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        }
    }
    Json(body).into_response()
}

pub async fn show(Params(queue): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Queue", "queues", &queue, crate::services::access::Access::View)
            .await
    {
        return response;
    }
    let scope = match queue_scope(&queue).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.resources();

    match target.get("Queue", "queues", &queue).await {
        Ok(Some(queue)) => Json(queue).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "queue not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn update(Params(queue): Params<String>, Valid(form): Valid<UpdateQueue>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Queue", "queues", &queue, crate::services::access::Access::Write)
            .await
    {
        return response;
    }
    let scope = match queue_scope(&queue).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.resources();

    let mut spec = json!({});

    if let Some(queue_name) = &form.queue_name {
        spec["name"] = json!(queue_name);
    }
    if let Some(max_workers) = form.max_workers {
        spec["maxWorkers"] = json!(max_workers);
        spec["desiredWorkers"] = json!(max_workers);
    }
    if let Some(min_workers) = form.min_workers {
        spec["minWorkers"] = json!(min_workers);
    }
    if let Some(alert_depth) = form.alert_depth {
        spec["alertDepth"] = if alert_depth == 0 {
            Value::Null
        } else {
            json!(alert_depth)
        };
    }
    if let Some(fifo) = form.fifo {
        spec["fifo"] = json!(fifo);
    }
    if let Some(keep_awake) = form.keep_awake {
        spec["keepAwake"] = json!(keep_awake);
    }
    if let Some(command) = &form.command {
        spec["command"] = json!(command);
    }

    if spec.as_object().is_some_and(|spec| spec.is_empty()) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "no fields to update").into_response();
    }

    match target.update("Queue", "queues", &queue, spec.clone()).await {
        Ok(Some(queue)) => {
            crate::services::audit::record(
                "queue.updated",
                "queue",
                &queue_value_name(&queue).unwrap_or_default(),
                json!({ "changes": spec }),
            )
            .await;
            Json(queue).into_response()
        }
        Ok(None) => (StatusCode::NOT_FOUND, "queue not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Explicit worker command wins; otherwise use the runtime's default
/// (`php artisan queue:work --queue=<name>` for Laravel PHP, `./app
/// queue:work` in the operator for Laravel Rust).
fn default_queue_command(runtime: &str, queue_name: &str, explicit: Option<Vec<String>>) -> Vec<String> {
    if let Some(command) = explicit.filter(|command| !command.is_empty()) {
        return command;
    }
    crate::services::runtime_commands::queue_command(runtime, queue_name).unwrap_or_default()
}

fn queue_value_name(queue: &Value) -> Option<String> {
    queue
        .get("metadata")
        .and_then(|metadata| metadata.get("name"))
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

#[laravel::input]
#[validate(anyone)]
pub struct AutoscaleQueues {
    dry_run: Option<bool>,
}

pub async fn autoscale(Valid(form): Valid<AutoscaleQueues>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    let dry_run = form.dry_run.unwrap_or(false);

    match autoscale::apply(dry_run).await {
        Ok(changes) => Json(json!({ "dry_run": dry_run, "changes": changes })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Update from the dashboard, then return to the queue page.
pub async fn update_web(Params(queue): Params<String>, Valid(form): Valid<UpdateQueue>) -> Response {
    let response = update(Params(queue.clone()), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/queues/{queue}")).into_response()
    } else {
        response
    }
}

pub async fn pause(Params(queue): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Queue", "queues", &queue, crate::services::access::Access::Write)
            .await
    {
        return response;
    }

    set_paused(queue, true).await
}

pub async fn resume(Params(queue): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Queue", "queues", &queue, crate::services::access::Access::Write)
            .await
    {
        return response;
    }

    set_paused(queue, false).await
}

async fn set_paused(queue: String, paused: bool) -> Response {
    let scope = match queue_scope(&queue).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let target = scope.resources();

    let resource = match target.get("Queue", "queues", &queue).await {
        Ok(Some(resource)) => resource,
        Ok(None) => return (StatusCode::NOT_FOUND, "queue not found").into_response(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let body = if paused {
        json!({ "paused": true, "desiredWorkers": 0 })
    } else {
        let min_workers = resource
            .pointer("/spec/minWorkers")
            .and_then(Value::as_u64)
            .unwrap_or(1);
        json!({ "paused": false, "desiredWorkers": min_workers })
    };

    match target.update("Queue", "queues", &queue, body).await {
        Ok(Some(queue)) => Json(queue).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "queue not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Pause from the dashboard, then return to the queue page.
pub async fn pause_web(Params(queue): Params<String>) -> Response {
    let response = pause(Params(queue.clone())).await;

    if response.status().is_success() {
        Redirect::to(format!("/queues/{queue}")).into_response()
    } else {
        response
    }
}

/// Resume from the dashboard, then return to the queue page.
pub async fn resume_web(Params(queue): Params<String>) -> Response {
    let response = resume(Params(queue.clone())).await;

    if response.status().is_success() {
        Redirect::to(format!("/queues/{queue}")).into_response()
    } else {
        response
    }
}

/// Read-only worker scaling recommendation for one queue.
pub async fn scale_hint(Params(queue): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Queue", "queues", &queue, crate::services::access::Access::View)
            .await
    {
        return response;
    }
    let scope = match queue_scope(&queue).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    match crate::services::autoscale::hint(&scope, &queue).await {
        Ok(hint) => Json(hint).into_response(),
        Err(error) if error == "queue not found" => (StatusCode::NOT_FOUND, error).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::query]
pub struct HistoryQuery {
    hours: Option<u32>,
}

pub async fn history(Params(queue): Params<String>, Query(query): Query<HistoryQuery>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Queue", "queues", &queue, crate::services::access::Access::View)
            .await
    {
        return response;
    }

    let hours = query.hours.unwrap_or(24).clamp(1, 24 * 30);

    match crate::services::queue_history::history(&queue, hours).await {
        Ok(samples) => Json(samples).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Download a queue's sampled backlog as CSV.
pub async fn export_history(Params(queue): Params<String>, Query(query): Query<HistoryQuery>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Queue", "queues", &queue, crate::services::access::Access::View)
            .await
    {
        return response;
    }

    let hours = query.hours.unwrap_or(24).clamp(1, 24 * 30);
    let samples = match crate::services::queue_history::history(&queue, hours).await {
        Ok(samples) => samples,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let mut csv = String::from("sampled_at,depth\n");
    for sample in samples {
        csv.push_str(&format!("{},{}\n", sample.sampled_at, sample.depth));
    }

    let mut response = csv.into_response();
    let headers = response.headers_mut();
    headers.insert("content-type", "text/csv; charset=utf-8".parse().expect("valid header"));
    headers.insert(
        "content-disposition",
        format!("attachment; filename=\"{queue}-history.csv\"")
            .parse()
            .expect("valid header"),
    );

    response
}

/// Send queue backlog alerts now.
pub async fn alerts() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::services::queue_alerts::send_alerts().await {
        Ok(sent) => {
            crate::services::audit::record("queue.alerts_sent", "queue", "alerts", json!({ "sent": sent })).await;

            Json(json!({ "sent": sent })).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::query]
pub struct QueueAlertStateQuery {
    /// Required for destructive clears.
    confirm: Option<bool>,
}

/// List queue backlog alert dedupe windows.
pub async fn alert_states() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match QueueAlertState::query()
        .order_by(QueueAlertState::alerted_at.desc())
        .get()
        .await
    {
        Ok(states) => Json(json!({ "states": states })).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

/// Download queue backlog alert dedupe windows as CSV.
pub async fn export_alert_states() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }
    let states = match QueueAlertState::query()
        .order_by(QueueAlertState::alerted_at.desc())
        .get()
        .await
    {
        Ok(states) => states,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut csv = String::from("queue,alerted_at\n");
    for state in states {
        csv.push_str(&format!(
            "{},{}\n",
            crate::services::exports::csv_field(&state.queue),
            state
                .alerted_at
                .as_ref()
                .map(|alerted| crate::services::exports::csv_field(&alerted.to_string()))
                .unwrap_or_default(),
        ));
    }

    crate::services::exports::csv_download(csv, "queue-alert-states.csv")
}

/// Clear one queue's backlog alert dedupe window (admin).
pub async fn clear_alert_state(Params(queue): Params<String>, Query(query): Query<QueueAlertStateQuery>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }
    if !query.confirm.unwrap_or(false) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm is required").into_response();
    }

    match QueueAlertState::query()
        .filter(QueueAlertState::queue.eq(queue.clone()))
        .delete()
        .await
    {
        Ok(deleted) => {
            crate::services::audit::record(
                "queue.alert_state_cleared",
                "queue",
                &queue,
                json!({ "deleted": deleted }),
            )
            .await;

            Json(json!({ "queue": queue, "deleted": deleted })).into_response()
        }
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

/// Clear every queue backlog alert dedupe window (admin).
pub async fn clear_all_alert_states(Query(query): Query<QueueAlertStateQuery>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }
    if !query.confirm.unwrap_or(false) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm is required").into_response();
    }

    match QueueAlertState::query().delete().await {
        Ok(deleted) => {
            crate::services::audit::record(
                "queue.alert_states_cleared",
                "queue",
                "alerts",
                json!({ "deleted": deleted }),
            )
            .await;

            Json(json!({ "deleted": deleted })).into_response()
        }
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct ClearQueueAlertStateForm {
    confirm: Option<bool>,
}

pub async fn clear_alert_state_web(
    Params(queue): Params<String>,
    Valid(form): Valid<ClearQueueAlertStateForm>,
) -> Response {
    let response = clear_alert_state(
        Params(queue.clone()),
        Query(QueueAlertStateQuery { confirm: form.confirm }),
    )
    .await;

    if response.status().is_success() {
        Redirect::to(format!("/queues/{queue}")).into_response()
    } else {
        response
    }
}

/// Sample every queue's depth now.
pub async fn sample() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::services::queue_history::sample().await {
        Ok(sampled) => Json(json!({ "sampled": sampled })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct PurgeQueue {
    /// Must be true; protects against accidental destructive calls.
    confirm: bool,
}

/// Drop every pending job in the queue's Valkey list.
pub async fn purge(Params(queue): Params<String>, Valid(form): Valid<PurgeQueue>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Queue", "queues", &queue, crate::services::access::Access::Write)
            .await
    {
        return response;
    }
    if !form.confirm {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm must be true").into_response();
    }
    let scope = match queue_scope(&queue).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    match purge_queue(&scope, &queue).await {
        Ok(deleted) => Json(json!({ "queue": queue, "purged": deleted })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Purge from the dashboard, then return to the queue page.
pub async fn purge_web(Params(queue): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Queue", "queues", &queue, crate::services::access::Access::Write)
            .await
    {
        return response;
    }
    let scope = match queue_scope(&queue).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    match purge_queue(&scope, &queue).await {
        Ok(_) => Redirect::to(format!("/queues/{queue}")).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

async fn purge_queue(scope: &crate::services::clusters::ResourceScope, queue: &str) -> Result<usize, String> {
    let target = scope.resources();
    let resource = target
        .get("Queue", "queues", queue)
        .await?
        .ok_or_else(|| "queue not found".to_string())?;
    let environment = resource
        .pointer("/spec/environment")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let queue_name = resource
        .pointer("/spec/name")
        .and_then(Value::as_str)
        .unwrap_or("default")
        .to_string();

    let environments = EnvironmentTarget::with_client(scope.client.clone(), scope.namespace.clone());
    let spec = environments.spec(&environment).await?;
    let env_from = crate::services::environments::env_from_sources(scope, &environment, &spec).await;
    let redis_url = match std::env::var("STRATUS_QUEUE_REDIS_URL")
        .ok()
        .filter(|url| !url.is_empty())
    {
        Some(url) => url,
        None => crate::services::environments::resolve_variable(&spec, "REDIS_URL", &env_from)
            .ok_or_else(|| "queue environment has no REDIS_URL".to_string())?,
    };
    let keys = crate::services::environments::queue_key_candidates(&spec, &env_from, &queue_name);

    let connection_name = format!("queue-purge-{queue}");
    redis::manager().add_connection(
        &connection_name,
        laravel::config::redis::ConnectionConfig::new(redis_url),
    );

    let result = async {
        let mut connection = redis::connection(&connection_name).map_err(|error| error.to_string())?;
        let mut pending = 0usize;
        for key in keys {
            let count: usize = connection.llen(&key).await.map_err(|error| error.to_string())?;
            connection.del(&key).await.map_err(|error| error.to_string())?;
            pending += count;
        }
        Ok::<usize, String>(pending)
    }
    .await;

    redis::manager().remove_connection(&connection_name);
    let deleted = result?;

    crate::services::audit::record(
        "queue.purged",
        "queue",
        queue,
        json!({ "deleted": deleted, "environment": environment }),
    )
    .await;

    Ok(deleted)
}

pub async fn depth(Params(queue): Params<String>) -> Response {
    let scope = match queue_scope(&queue).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let target = scope.resources();

    let resource = match target.get("Queue", "queues", &queue).await {
        Ok(Some(queue)) => queue,
        Ok(None) => return (StatusCode::NOT_FOUND, "queue not found").into_response(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let environment = resource
        .pointer("/spec/environment")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let queue_spec = resource.pointer("/spec").cloned().unwrap_or(Value::Null);

    let target = EnvironmentTarget::with_client(scope.client.clone(), scope.namespace.clone());
    let spec = match target.spec(environment).await {
        Ok(spec) => spec,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    match crate::services::autoscale::queue_depth(&scope, &queue, &queue_spec, &spec, environment).await {
        Ok(depth) => Json(json!({ "queue": queue, "depth": depth })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Delete from the dashboard, then return to the resources page.
/// Download the resource audit timeline as CSV.
pub async fn activity_csv(Params(queue): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Queue", "queues", &queue, crate::services::access::Access::View)
            .await
    {
        return response;
    }

    let csv = crate::services::audit::subject_csv("Queue", &queue, 500).await;
    crate::services::exports::csv_download(csv, &format!("{queue}-activity.csv"))
}

pub async fn destroy_web(Params(queue): Params<String>) -> Response {
    let application = resource_application("Queue", "queues", &queue).await;
    let response = destroy(Params(queue)).await;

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

pub async fn destroy(Params(queue): Params<String>) -> Response {
    if let Err(response) =
        crate::services::access::require_resource("Queue", "queues", &queue, crate::services::access::Access::Manage)
            .await
    {
        return response;
    }
    let scope = match queue_scope(&queue).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let target = scope.resources();

    match target.delete("Queue", "queues", &queue).await {
        Ok(()) => {
            // SQS credentials are not owned by the CR.
            let _ = scope.secrets().delete_named(&format!("{queue}-sqs")).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::default_queue_command;

    #[test]
    fn queue_commands_default_by_runtime_and_keep_explicit_overrides() {
        assert_eq!(
            default_queue_command("php-laravel", "notifications", None),
            vec!["php", "artisan", "queue:work", "--queue=notifications"]
        );
        assert_eq!(
            default_queue_command("laravel-rust", "default", None),
            Vec::<String>::new()
        );
        let explicit = vec!["php".to_string(), "artisan".to_string(), "horizon".to_string()];
        assert_eq!(
            default_queue_command("php-laravel", "default", Some(explicit.clone())),
            explicit
        );
        assert_eq!(
            default_queue_command("php-laravel", "default", Some(vec![])),
            vec!["php", "artisan", "queue:work", "--queue=default"]
        );
    }
}
