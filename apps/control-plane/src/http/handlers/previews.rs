use laravel::model::{create, update};
use laravel::prelude::*;

use std::collections::BTreeMap;

use crate::http::handlers::pagination::PageQuery;
use crate::models::{Application, Environment, Preview};
use crate::services::access::{self, Access};
use crate::services::audit;
use crate::services::environments::EnvironmentTarget;
use crate::services::notifications;
use crate::services::preview_branches::{
    BranchUrl, PreviewBranches, branch_database, branch_database_generation, is_branch_database,
};
use crate::services::previews::PreviewTarget;
use crate::services::quotas;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

#[laravel::input]
#[validate(anyone)]
pub struct UpdatePreview {
    #[validate(max_length(255))]
    branch: Option<String>,
    #[validate(max_length(255))]
    host: Option<String>,
    #[validate(max_length(255))]
    environment: Option<String>,
    #[validate(max_length(512))]
    image: Option<String>,
    env: Option<BTreeMap<String, String>>,
    #[validate(min_value(0))]
    replicas: Option<u32>,
    scale_to_zero: Option<bool>,
    #[validate(min_value(1))]
    sleep_timeout_seconds: Option<u32>,
}

#[laravel::input]
#[validate(anyone)]
pub struct PrunePreviews {
    #[validate(required, min_value(0), max_value(3650))]
    older_than_days: u32,
    #[validate(max_length(120))]
    application: Option<String>,
    pull_request: Option<i64>,
    dry_run: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct StorePreview {
    #[validate(required, min_value(1))]
    pull_request: i64,
    #[validate(required, max_length(255))]
    branch: String,
    #[validate(max_length(255))]
    environment: Option<String>,
    #[validate(max_length(512))]
    image: Option<String>,
    #[validate(max_length(255))]
    host: Option<String>,
    /// Copy the base environment's database into a per-preview branch.
    database_branch: Option<bool>,
    env: Option<std::collections::BTreeMap<String, String>>,
    #[validate(min_value(0))]
    replicas: Option<i64>,
    scale_to_zero: Option<bool>,
    #[validate(min_value(1))]
    sleep_timeout_seconds: Option<i64>,
}

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

fn environment_name(application: &Application, pull_request: i64) -> String {
    stratus_domain::preview::environment_name(&application.slug, pull_request as u64)
}

pub async fn index_json(
    application: Application,
    Query(page): Query<PageQuery>,
) -> laravel::Result<Json<Vec<Preview>>> {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this application",
        ));
    }

    let mut previews = Preview::query()
        .filter(Preview::application_id.eq(application.id))
        .order_by(Preview::pull_request.desc())
        .limit(page.limit())
        .offset(page.offset())
        .get()
        .await?;

    if let Ok(target) = PreviewTarget::connect(namespace()).await {
        for preview in &mut previews {
            let name = environment_name(&application, preview.pull_request);

            if let Ok(Some(status)) = target.status(&name).await
                && preview.status != status
            {
                let mut row = Preview::find_or_fail(preview.id).await?;
                update!(row { status: status.clone() }).await?;
                preview.status = status;
            }
        }
    }

    Ok(Json(previews))
}

/// Create a preview from the dashboard, then return to the application.
pub async fn store_web(application: Application, Valid(form): Valid<StorePreview>) -> Response {
    if let Err(error) = crate::services::clusters::ensure_local(&application, "previews") {
        return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response();
    }

    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    let slug = application.slug.clone();

    match create_preview(application, form).await {
        Ok(_) => Redirect::to(format!("/applications/{slug}")).into_response(),
        Err(ResponseError::Database(error)) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        Err(ResponseError::Cluster(error)) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        Err(ResponseError::Conflict(error)) => (StatusCode::CONFLICT, error).into_response(),
    }
}

/// Delete a preview from the dashboard.
pub async fn destroy_web(preview: Preview) -> Response {
    let application = match Application::find_or_fail(preview.application_id).await {
        Ok(application) => application,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let slug = application.slug.clone();

    match delete_preview(&application, preview).await {
        Ok(()) => Redirect::to(format!("/applications/{slug}")).into_response(),
        Err(ResponseError::Database(error)) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        Err(ResponseError::Cluster(error)) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        Err(ResponseError::Conflict(error)) => (StatusCode::CONFLICT, error).into_response(),
    }
}

pub async fn store(application: Application, Valid(form): Valid<StorePreview>) -> Response {
    if let Err(error) = crate::services::clusters::ensure_local(&application, "previews") {
        return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response();
    }

    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    match create_preview(application, form).await {
        Ok(preview) => Json(preview).into_response(),
        Err(ResponseError::Database(error)) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        Err(ResponseError::Cluster(error)) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        Err(ResponseError::Conflict(error)) => (StatusCode::CONFLICT, error).into_response(),
    }
}

enum ResponseError {
    Database(laravel::Error),
    Cluster(String),
    Conflict(String),
}

impl From<laravel::Error> for ResponseError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

async fn create_preview(application: Application, form: StorePreview) -> Result<Preview, ResponseError> {
    let name = environment_name(&application, form.pull_request);
    let host = form
        .host
        .unwrap_or_else(|| stratus_domain::preview::host(None, &application.slug, form.pull_request as u64));
    let base_environment = form.environment.clone();

    let environment = match Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .filter(Environment::slug.eq(name.clone()))
        .first()
        .await?
    {
        Some(environment) => environment,
        None => {
            create!(Environment {
                application_id: application.id,
                name: format!("PR #{}", form.pull_request),
                slug: name.clone(),
                branch: form.branch.clone(),
                status: "preview".to_string(),
                settings: Some(
                    serde_json::json!({
                        "preview": true,
                        "baseEnvironment": base_environment,
                    })
                    .to_string(),
                ),
            })
            .await?
        }
    };

    let preview = match Preview::query()
        .filter(Preview::application_id.eq(application.id))
        .filter(Preview::pull_request.eq(form.pull_request))
        .first()
        .await?
    {
        Some(mut preview) => {
            update!(preview {
                environment_id: environment.id,
                branch: form.branch.clone(),
                host: host.clone(),
            })
            .await?;
            preview
        }
        None => {
            quotas::enforce_previews(&application)
                .await
                .map_err(ResponseError::Conflict)?;

            create!(Preview {
                application_id: application.id,
                environment_id: environment.id,
                pull_request: form.pull_request,
                branch: form.branch.clone(),
                host: host.clone(),
                status: "provisioning".to_string(),
                github_comment_id: None,
            })
            .await?
        }
    };

    let target = PreviewTarget::connect(namespace())
        .await
        .map_err(|error| ResponseError::Cluster(error.to_string()))?;

    let mut env = form.env.clone().unwrap_or_default();

    let database_branch = form.database_branch.unwrap_or_else(|| {
        application.preview_database_branch
            || std::env::var("STRATUS_PREVIEW_DATABASE_BRANCH")
                .ok()
                .is_some_and(|value| value == "true" || value == "1")
    });

    if database_branch {
        let base_name = base_environment
            .clone()
            .or_else(|| std::env::var("STRATUS_PREVIEW_BASE_ENV").ok())
            .unwrap_or_else(|| "production".to_string());
        let base_target = EnvironmentTarget::connect(namespace())
            .await
            .map_err(|error| ResponseError::Cluster(error.to_string()))?;
        let base_spec = base_target.spec(&base_name).await.map_err(ResponseError::Cluster)?;
        let base_url = base_spec
            .pointer("/env/DATABASE_URL")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| ResponseError::Cluster(format!("base environment `{base_name}` has no DATABASE_URL")))?;
        let parsed = BranchUrl::parse(base_url)
            .ok_or_else(|| ResponseError::Cluster("invalid base DATABASE_URL".to_string()))?;
        let database = branch_database(&parsed.database, form.pull_request);

        PreviewBranches::connect(namespace())
            .await
            .map_err(|error| ResponseError::Cluster(error.to_string()))?
            .create(&name, base_url, &database)
            .await
            .map_err(ResponseError::Cluster)?;

        env.insert("DATABASE_URL".to_string(), parsed.with_database(&database));
    }

    let env = (!env.is_empty()).then_some(env);
    let resources = crate::services::previews::attachable_resources(&application.slug)
        .await
        .map_err(ResponseError::Cluster)?;

    target
        .apply(crate::services::previews::PreviewSpecInput {
            name: &name,
            application: &application.slug,
            pull_request: form.pull_request,
            branch: &form.branch,
            host: &host,
            base_environment: base_environment.as_deref(),
            image: form.image.as_deref(),
            env: env.as_ref(),
            replicas: form.replicas,
            scale_to_zero: form.scale_to_zero,
            sleep_timeout_seconds: form.sleep_timeout_seconds,
            resources: Some(resources),
        })
        .await
        .map_err(ResponseError::Cluster)?;

    notifications::event(
        application.notifications_url.as_deref(),
        application.notifications_secret.as_deref(),
        serde_json::json!({
            "event": "preview.created",
            "application": application.slug,
            "pull_request": form.pull_request,
            "host": host,
        }),
    )
    .await;

    Ok(preview)
}

pub async fn update(preview: Preview, Valid(form): Valid<UpdatePreview>) -> Response {
    if let Err(response) = access::require_preview(&preview, Access::Write).await {
        return response;
    }

    let application = match Application::find_or_fail(preview.application_id).await {
        Ok(application) => application,
        Err(error) => return (StatusCode::NOT_FOUND, error.to_string()).into_response(),
    };

    let name = environment_name(&application, preview.pull_request);

    let target = match PreviewTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    let mut spec = match target.spec(&name).await {
        Ok(Some(spec)) => spec,
        Ok(None) => return (StatusCode::NOT_FOUND, "preview not found").into_response(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let branch = form.branch.clone().unwrap_or_else(|| preview.branch.clone());
    let host = form.host.clone().unwrap_or_else(|| preview.host.clone());

    if form.branch.is_some() {
        spec["branch"] = serde_json::json!(branch);
    }
    if form.host.is_some() {
        spec["hosts"] = serde_json::json!([host]);
    }
    if let Some(environment) = &form.environment {
        spec["environment"] = serde_json::json!(environment);
    }
    if let Some(image) = &form.image {
        spec["image"] = serde_json::json!(image);
    }
    if let Some(env) = &form.env {
        let mut merged = spec
            .get("env")
            .and_then(serde_json::Value::as_object)
            .cloned()
            .unwrap_or_default();

        for (key, value) in env {
            merged.insert(key.clone(), serde_json::json!(value));
        }

        spec["env"] = serde_json::Value::Object(merged);
    }
    if let Some(replicas) = form.replicas {
        spec["replicas"] = serde_json::json!(replicas);
    }
    if let Some(scale_to_zero) = form.scale_to_zero {
        spec["scaleToZero"] = serde_json::json!(scale_to_zero);
    }
    if let Some(sleep_timeout_seconds) = form.sleep_timeout_seconds {
        spec["sleepTimeoutSeconds"] = serde_json::json!(sleep_timeout_seconds);
    }

    if let Err(error) = target.apply_spec(&name, spec).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    let mut preview = preview;
    if let Err(error) = update!(preview {
        branch: branch.clone(),
        host: host.clone(),
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    if form.branch.is_some()
        && let Ok(Some(mut environment)) = Environment::query()
            .filter(Environment::id.eq(preview.environment_id))
            .first()
            .await
    {
        let _ = update!(environment { branch: branch.clone() }).await;
    }

    audit::record(
        "preview.updated",
        "preview",
        &name,
        serde_json::json!({ "branch": branch, "host": host }),
    )
    .await;

    Json(preview).into_response()
}

/// Refresh the preview database from the dashboard.
pub async fn refresh_database_web(preview: Preview) -> Response {
    let id = preview.id;
    let response = refresh_database(preview).await;

    if response.status().is_success() {
        Redirect::to(format!("/previews/{id}")).into_response()
    } else {
        response
    }
}

pub async fn refresh_database(preview: Preview) -> Response {
    if let Err(response) = access::require_preview(&preview, Access::Write).await {
        return response;
    }

    let application = match Application::find_or_fail(preview.application_id).await {
        Ok(application) => application,
        Err(error) => return (StatusCode::NOT_FOUND, error.to_string()).into_response(),
    };
    let name = environment_name(&application, preview.pull_request);

    let target = match PreviewTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let mut spec = match target.spec(&name).await {
        Ok(Some(spec)) => spec,
        Ok(None) => return (StatusCode::NOT_FOUND, "preview not found").into_response(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let current_url = match spec.pointer("/env/DATABASE_URL").and_then(serde_json::Value::as_str) {
        Some(url) => url.to_string(),
        None => {
            return (StatusCode::CONFLICT, "preview has no database branch").into_response();
        }
    };
    let current = match BranchUrl::parse(&current_url) {
        Some(url) if is_branch_database(&url.database) => url,
        _ => {
            return (StatusCode::CONFLICT, "preview database is not a branch").into_response();
        }
    };

    let base_name = spec
        .get("environment")
        .and_then(serde_json::Value::as_str)
        .map(ToString::to_string)
        .or_else(|| std::env::var("STRATUS_PREVIEW_BASE_ENV").ok())
        .unwrap_or_else(|| "production".to_string());
    let base_target = match EnvironmentTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let base_spec = match base_target.spec(&base_name).await {
        Ok(spec) => spec,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let base_url = match base_spec
        .pointer("/env/DATABASE_URL")
        .and_then(serde_json::Value::as_str)
    {
        Some(url) => url.to_string(),
        None => {
            return (StatusCode::CONFLICT, "base environment has no DATABASE_URL").into_response();
        }
    };
    let base = match BranchUrl::parse(&base_url) {
        Some(url) => url,
        None => return (StatusCode::CONFLICT, "invalid base DATABASE_URL").into_response(),
    };

    let database = branch_database_generation(&base.database, preview.pull_request);
    let branches = match PreviewBranches::connect(namespace()).await {
        Ok(branches) => branches,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    if let Err(error) = branches.create(&name, &base_url, &database).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    spec["env"]["DATABASE_URL"] = serde_json::json!(base.with_database(&database));
    if let Err(error) = target.apply_spec(&name, spec).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    let _ = branches.drop_branch(&name, &current_url).await;

    audit::record(
        "preview.database_refreshed",
        "preview",
        &name,
        serde_json::json!({ "database": database, "previous": current.database }),
    )
    .await;

    Json(serde_json::json!({
        "preview": name,
        "database": database,
        "previous": current.database,
    }))
    .into_response()
}

pub async fn prune(Valid(form): Valid<PrunePreviews>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    let dry_run = form.dry_run.unwrap_or(true);

    match crate::services::previews::prune(
        form.older_than_days,
        form.application.as_deref(),
        form.pull_request,
        dry_run,
    )
    .await
    {
        Ok((count, previews)) => Json(serde_json::json!({
            "dry_run": dry_run,
            "older_than_days": form.older_than_days,
            "pruned": count,
            "previews": previews,
        }))
        .into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}

pub async fn destroy(preview: Preview) -> Response {
    if let Err(response) = access::require_preview(&preview, Access::Manage).await {
        return response;
    }

    let application = match Application::find_or_fail(preview.application_id).await {
        Ok(application) => application,
        Err(error) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    };

    match delete_preview(&application, preview).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(ResponseError::Database(error)) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        Err(ResponseError::Cluster(error)) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        Err(ResponseError::Conflict(error)) => (StatusCode::CONFLICT, error).into_response(),
    }
}

pub async fn delete_for_application(application: &Application) -> Result<(), String> {
    let previews = Preview::query()
        .filter(Preview::application_id.eq(application.id))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    for preview in previews {
        match delete_preview(application, preview).await {
            Ok(()) => {}
            Err(ResponseError::Database(error)) => return Err(error.to_string()),
            Err(ResponseError::Cluster(error)) => return Err(error),
            Err(ResponseError::Conflict(error)) => return Err(error),
        }
    }

    Ok(())
}

async fn delete_preview(application: &Application, preview: Preview) -> Result<(), ResponseError> {
    crate::services::previews::delete_preview(application, preview)
        .await
        .map_err(ResponseError::Cluster)
}

/// GitHub pull-request webhook.
///
/// `opened`, `reopened`, `synchronize`, and `ready_for_review` create or update
/// a preview; `closed` deletes it. Requests are authenticated with
/// `X-Hub-Signature-256` against `GITHUB_WEBHOOK_SECRET`.
pub async fn github_webhook(request: laravel::http::Request) -> Response {
    let (parts, body) = request.into_http().into_parts();
    let body = match axum::body::to_bytes(body, 1024 * 1024).await {
        Ok(body) => body,
        Err(error) => return (StatusCode::PAYLOAD_TOO_LARGE, error.to_string()).into_response(),
    };

    let Some(secret) = webhook_secret() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "GITHUB_WEBHOOK_SECRET is not configured",
        )
            .into_response();
    };

    let signature = parts
        .headers
        .get("x-hub-signature-256")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");

    if !verify_signature(&secret, signature, &body) {
        return (StatusCode::UNAUTHORIZED, "invalid webhook signature").into_response();
    }

    let event = parts
        .headers
        .get("x-github-event")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");

    if event == "ping" {
        return Json(serde_json::json!({ "status": "pong" })).into_response();
    }

    if event != "pull_request" {
        return (
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "status": "ignored", "event": event })),
        )
            .into_response();
    }

    let payload: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(payload) => payload,
        Err(error) => return (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
    };

    match handle_pull_request(payload).await {
        Ok(body) => Json(body).into_response(),
        Err(ResponseError::Database(error)) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        Err(ResponseError::Cluster(error)) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        Err(ResponseError::Conflict(error)) => (StatusCode::CONFLICT, error).into_response(),
    }
}

/// GitLab merge-request webhook. Authenticated with `X-Gitlab-Token`
/// against `GITLAB_WEBHOOK_SECRET`.
pub async fn gitlab_webhook(request: laravel::http::Request) -> Response {
    let (parts, body) = request.into_http().into_parts();
    let body = match axum::body::to_bytes(body, 1024 * 1024).await {
        Ok(body) => body,
        Err(error) => return (StatusCode::PAYLOAD_TOO_LARGE, error.to_string()).into_response(),
    };

    let Some(secret) = std::env::var("GITLAB_WEBHOOK_SECRET")
        .ok()
        .or_else(|| std::env::var("STRATUS_WEBHOOK_SECRET").ok())
        .filter(|secret| !secret.is_empty())
    else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "GITLAB_WEBHOOK_SECRET is not configured",
        )
            .into_response();
    };

    let token = parts
        .headers
        .get("x-gitlab-token")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");

    if !constant_time_eq(&secret, token) {
        return (StatusCode::UNAUTHORIZED, "invalid webhook token").into_response();
    }

    let event = parts
        .headers
        .get("x-gitlab-event")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");

    if event != "Merge Request Hook" {
        return (
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "status": "ignored", "event": event })),
        )
            .into_response();
    }

    let payload: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(payload) => payload,
        Err(error) => return (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
    };

    let action = payload["object_attributes"]["action"].as_str().unwrap_or("");
    let number = payload["object_attributes"]["iid"].as_i64().unwrap_or(0);
    let branch = payload["object_attributes"]["source_branch"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let repository = payload["project"]["path_with_namespace"]
        .as_str()
        .or_else(|| payload["project"]["name"].as_str())
        .unwrap_or("");
    let repository_name = payload["project"]["name"].as_str().unwrap_or(repository);

    let action = match action {
        "open" | "reopen" => "opened",
        "update" => "synchronize",
        "close" | "merge" => "closed",
        other => other,
    };

    if number <= 0 || repository.is_empty() {
        return Json(serde_json::json!({
            "status": "ignored",
            "reason": "missing iid or repository",
        }))
        .into_response();
    }

    let applications = match Application::query().get().await {
        Ok(applications) => applications,
        Err(error) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    };

    let application = applications.into_iter().find(|application| {
        application.repository.as_deref() == Some(repository)
            || application.slug == repository_name
            || application.slug == repository
    });

    let Some(application) = application else {
        return Json(serde_json::json!({
            "status": "ignored",
            "reason": "no application for repository",
            "repository": repository,
        }))
        .into_response();
    };

    match preview_event(application, action, number, branch, repository).await {
        Ok(body) => Json(body).into_response(),
        Err(ResponseError::Database(error)) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        Err(ResponseError::Cluster(error)) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        Err(ResponseError::Conflict(error)) => (StatusCode::CONFLICT, error).into_response(),
    }
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    left.len() == right.len()
        && left
            .bytes()
            .zip(right.bytes())
            .fold(0u8, |difference, (left, right)| difference | (left ^ right))
            == 0
}

async fn handle_pull_request(payload: serde_json::Value) -> Result<serde_json::Value, ResponseError> {
    let action = payload["action"].as_str().unwrap_or("");
    let number = payload["number"]
        .as_i64()
        .or_else(|| payload["pull_request"]["number"].as_i64())
        .unwrap_or(0);
    let repository = payload["repository"]["full_name"]
        .as_str()
        .or_else(|| payload["repository"]["name"].as_str())
        .unwrap_or("");
    let repository_name = payload["repository"]["name"].as_str().unwrap_or(repository);
    let branch = payload["pull_request"]["head"]["ref"]
        .as_str()
        .unwrap_or("")
        .to_string();

    if number <= 0 || repository.is_empty() {
        return Ok(serde_json::json!({ "status": "ignored", "reason": "missing number or repository" }));
    }

    let applications = Application::query().get().await?;
    let application = applications.into_iter().find(|application| {
        application.repository.as_deref() == Some(repository)
            || application.slug == repository_name
            || application.slug == repository
    });

    let Some(application) = application else {
        return Ok(serde_json::json!({
            "status": "ignored",
            "reason": "no application for repository",
            "repository": repository,
        }));
    };

    preview_event(application, action, number, branch, repository).await
}

async fn preview_event(
    application: Application,
    action: &str,
    number: i64,
    branch: String,
    repository: &str,
) -> Result<serde_json::Value, ResponseError> {
    let host = webhook_host(&application, number);
    let environment = std::env::var("STRATUS_PREVIEW_BASE_ENV").ok();
    let image = std::env::var("STRATUS_PREVIEW_IMAGE").ok();
    let env = webhook_env(&host);

    match action {
        "opened" | "reopened" | "synchronize" | "ready_for_review" => {
            let preview = create_preview(
                application,
                StorePreview {
                    pull_request: number,
                    branch,
                    environment,
                    image,
                    host: Some(host.clone()),
                    database_branch: None,
                    env,
                    replicas: None,
                    scale_to_zero: Some(true),
                    sleep_timeout_seconds: None,
                },
            )
            .await?;

            // Every push updates the same comment; a new one is posted only
            // when there is no comment yet (first preview or a deleted one).
            let url = preview_url(&host);
            let body = format!("Stratus preview: {url}");
            match preview.github_comment_id {
                Some(id) => {
                    if !update_comment(repository, id, body.clone()).await
                        && let Some(id) = comment(repository, number, body).await
                    {
                        remember_comment(&preview, id).await;
                    }
                }
                None => {
                    if let Some(id) = comment(repository, number, body).await {
                        remember_comment(&preview, id).await;
                    }
                }
            }

            Ok(serde_json::json!({
                "status": "preview_created",
                "preview_id": preview.id,
                "environment": host,
                "pull_request": number,
            }))
        }
        "closed" => {
            let preview = Preview::query()
                .filter(Preview::application_id.eq(application.id))
                .filter(Preview::pull_request.eq(number))
                .first()
                .await?;

            let body = "Stratus preview removed.".to_string();
            match preview.as_ref().and_then(|preview| preview.github_comment_id) {
                Some(id) => {
                    update_comment(repository, id, body).await;
                }
                None => {
                    comment(repository, number, body).await;
                }
            }

            if let Some(preview) = preview {
                delete_preview(&application, preview).await?;
            }

            Ok(serde_json::json!({
                "status": "preview_deleted",
                "pull_request": number,
            }))
        }
        other => Ok(serde_json::json!({
            "status": "ignored",
            "action": other,
        })),
    }
}

fn webhook_secret() -> Option<String> {
    std::env::var("GITHUB_WEBHOOK_SECRET")
        .ok()
        .or_else(|| std::env::var("STRATUS_WEBHOOK_SECRET").ok())
        .filter(|secret| !secret.is_empty())
}

fn verify_signature(secret: &str, header: &str, body: &[u8]) -> bool {
    let Some(encoded) = header.strip_prefix("sha256=") else {
        return false;
    };
    let Ok(expected) = hex::decode(encoded) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };

    mac.update(body);
    mac.verify_slice(&expected).is_ok()
}

/// Public URL for a preview host, for links back to the pull request.
fn preview_url(host: &str) -> String {
    let scheme = std::env::var("STRATUS_PREVIEW_URL_SCHEME").unwrap_or_else(|_| "https".to_string());

    match std::env::var("STRATUS_PREVIEW_URL_PORT") {
        Ok(port) => format!("{scheme}://{host}:{port}"),
        Err(_) => format!("{scheme}://{host}"),
    }
}

fn github_token() -> Option<String> {
    std::env::var("STRATUS_GITHUB_TOKEN")
        .ok()
        .filter(|token| !token.is_empty())
}

fn github_api() -> String {
    std::env::var("STRATUS_GITHUB_API")
        .unwrap_or_else(|_| "https://api.github.com".to_string())
        .trim_end_matches('/')
        .to_string()
}

/// Post a comment on a pull request and return its id.
///
/// Failures are logged and swallowed: a webhook must not fail because GitHub
/// is unreachable. `STRATUS_GITHUB_API` overrides the API base for tests.
async fn comment(repository: &str, number: i64, body: String) -> Option<i64> {
    let token = github_token()?;
    let url = format!("{}/repos/{repository}/issues/{number}/comments", github_api());

    match laravel::http::client::post(url)
        .header("authorization", format!("Bearer {token}"))
        .header("accept", "application/vnd.github+json")
        .header("user-agent", "stratus")
        .json(serde_json::json!({ "body": body }))
        .timeout(5.seconds())
        .await
    {
        Ok(response) if response.status().is_success() => response
            .json::<serde_json::Value>()
            .ok()
            .and_then(|body| body.get("id").and_then(serde_json::Value::as_i64)),
        Ok(response) => {
            tracing::warn!(status = %response.status(), "github comment failed");
            None
        }
        Err(error) => {
            tracing::warn!(%error, "github comment failed");
            None
        }
    }
}

/// Edit an existing pull-request comment; false when it no longer exists.
async fn update_comment(repository: &str, id: i64, body: String) -> bool {
    let Some(token) = github_token() else {
        return false;
    };
    let url = format!("{}/repos/{repository}/issues/comments/{id}", github_api());

    match laravel::http::client::patch(url)
        .header("authorization", format!("Bearer {token}"))
        .header("accept", "application/vnd.github+json")
        .header("user-agent", "stratus")
        .json(serde_json::json!({ "body": body }))
        .timeout(5.seconds())
        .await
    {
        Ok(response) if response.status().is_success() => true,
        Ok(response) => {
            tracing::warn!(status = %response.status(), comment = id, "github comment update failed");
            false
        }
        Err(error) => {
            tracing::warn!(%error, comment = id, "github comment update failed");
            false
        }
    }
}

async fn remember_comment(preview: &Preview, id: i64) {
    let mut preview = preview.clone();
    if let Err(error) = update!(preview {
        github_comment_id: Some(id)
    })
    .await
    {
        tracing::warn!(%error, "failed to store github comment id");
    }
}

fn webhook_host(application: &Application, pull_request: i64) -> String {
    match std::env::var("STRATUS_PREVIEW_HOST_SUFFIX") {
        Ok(suffix) => format!("pr-{pull_request}.{}", suffix.trim_start_matches('.')),
        Err(_) => stratus_domain::preview::host(None, &application.slug, pull_request as u64),
    }
}

fn webhook_env(host: &str) -> Option<std::collections::BTreeMap<String, String>> {
    let port = std::env::var("STRATUS_PREVIEW_URL_PORT").ok()?;
    let scheme = std::env::var("STRATUS_PREVIEW_URL_SCHEME").unwrap_or_else(|_| "http".to_string());
    let mut env = std::collections::BTreeMap::new();
    env.insert("APP_URL".to_string(), format!("{scheme}://{host}:{port}"));
    Some(env)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_github_signatures() {
        let secret = "test-secret";
        let body = br#"{"action":"opened"}"#;
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac");
        mac.update(body);
        let signature = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));

        assert!(verify_signature(secret, &signature, body));
        assert!(!verify_signature(secret, "sha256=00", body));
        assert!(!verify_signature("other-secret", &signature, body));
        assert!(!verify_signature(secret, "md5=abc", body));
    }
}

#[derive(serde::Deserialize)]
pub struct BitbucketToken {
    token: String,
}

/// Bitbucket Cloud pull-request webhook. The URL token is compared with
/// `BITBUCKET_WEBHOOK_SECRET` (or `STRATUS_WEBHOOK_SECRET`).
pub async fn bitbucket_webhook(Params(params): Params<BitbucketToken>, request: laravel::http::Request) -> Response {
    let (parts, body) = request.into_http().into_parts();
    let body = match axum::body::to_bytes(body, 1024 * 1024).await {
        Ok(body) => body,
        Err(error) => return (StatusCode::PAYLOAD_TOO_LARGE, error.to_string()).into_response(),
    };

    let Some(secret) = std::env::var("BITBUCKET_WEBHOOK_SECRET")
        .ok()
        .or_else(|| std::env::var("STRATUS_WEBHOOK_SECRET").ok())
        .filter(|secret| !secret.is_empty())
    else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "BITBUCKET_WEBHOOK_SECRET is not configured",
        )
            .into_response();
    };
    if !constant_time_eq(&secret, &params.token) {
        return (StatusCode::UNAUTHORIZED, "invalid webhook token").into_response();
    }

    let event = parts
        .headers
        .get("x-event-key")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");

    let action = match event {
        "pullrequest:created" => "opened",
        "pullrequest:updated" => "synchronize",
        "pullrequest:fulfilled" | "pullrequest:rejected" => "closed",
        other => {
            return (
                StatusCode::ACCEPTED,
                Json(serde_json::json!({ "status": "ignored", "event": other })),
            )
                .into_response();
        }
    };

    let payload: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(payload) => payload,
        Err(error) => return (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
    };

    let number = payload["pullrequest"]["id"].as_i64().unwrap_or(0);
    let branch = payload["pullrequest"]["source"]["branch"]["name"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let repository = payload["repository"]["full_name"]
        .as_str()
        .or_else(|| payload["repository"]["name"].as_str())
        .unwrap_or("");
    let repository_name = payload["repository"]["name"].as_str().unwrap_or(repository);

    if number <= 0 || repository.is_empty() {
        return Json(serde_json::json!({
            "status": "ignored",
            "reason": "missing id or repository",
        }))
        .into_response();
    }

    let applications = match Application::query().get().await {
        Ok(applications) => applications,
        Err(error) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    };
    let application = applications.into_iter().find(|application| {
        application.repository.as_deref() == Some(repository)
            || application.slug == repository_name
            || application.slug == repository
    });
    let Some(application) = application else {
        return Json(serde_json::json!({
            "status": "ignored",
            "reason": "no application for repository",
            "repository": repository,
        }))
        .into_response();
    };

    match preview_event(application, action, number, branch, repository).await {
        Ok(body) => Json(body).into_response(),
        Err(ResponseError::Database(error)) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        Err(ResponseError::Cluster(error)) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        Err(ResponseError::Conflict(error)) => (StatusCode::CONFLICT, error).into_response(),
    }
}
