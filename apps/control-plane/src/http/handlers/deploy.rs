use std::path::PathBuf;

use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::jobs::deploy::{DeployJob, enqueue};
use crate::models::{Application, Deployment, Environment};
use crate::services::access::{self, Access};
use crate::services::audit;
use crate::services::build::{
    BASE_IMAGE_MANIFEST_ENV, BuildBackendKind, BuildKitBackend, PrebuiltBuildBackend, base_image_override,
    build_secret_values, plan_for_runtime_with_root, resolve_go_app_key, resolve_go_version, resolve_octane_workers,
    resolve_php_app_key, resolve_php_runtime, resolve_php_version, validate_base_image_manifest,
};
use crate::services::build_job::InClusterBuildBackend;
use crate::services::deployment::{DatabaseDeploymentStore, OperatorDeployTarget};
use crate::services::quotas;
use stratus_domain::DeploymentState;

#[laravel::input]
#[validate(anyone)]
pub struct DeployRequest {
    /// Deploy an existing image instead of building one.
    #[validate(max_length(512))]
    image: Option<String>,
    /// Build this commit instead of the branch head (git-source builds).
    #[validate(max_length(40))]
    commit: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct RollbackRequest {
    /// Release (succeeded deployment) to roll back to. Defaults to the latest.
    release: Option<i64>,
}

/// Deploy from the dashboard, then return to the environment page.
pub async fn store_web(environment: Environment, Valid(form): Valid<DeployRequest>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }
    if let Err(response) = enforce_compute(&environment).await {
        return response;
    }
    if let Err(response) = ensure_deployable(&environment).await {
        return response;
    }
    if let Err(response) = ensure_idle(&environment).await {
        return response;
    }

    if form
        .image
        .as_deref()
        .map(str::trim)
        .filter(|image| !image.is_empty())
        .is_none()
    {
        return (StatusCode::UNPROCESSABLE_ENTITY, "image is required").into_response();
    }

    let slug = environment.slug.clone();

    match deploy(environment, form, None).await {
        Ok(_) => Redirect::to(format!("/environments/{slug}")).into_response(),
        Err(response) => response,
    }
}

pub async fn store(
    environment: Environment,
    headers: laravel::axum::http::HeaderMap,
    Valid(form): Valid<DeployRequest>,
) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }
    let idempotency_key = headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|key| !key.is_empty() && key.len() <= 255)
        .map(ToString::to_string);
    if let Some(key) = &idempotency_key
        && let Ok(Some(existing)) = Deployment::query()
            .filter(Deployment::environment_id.eq(environment.id))
            .filter(Deployment::idempotency_key.eq(key.clone()))
            .first()
            .await
    {
        return Json(json!({
            "deployment_id": existing.id,
            "status": existing.status,
            "environment": environment.slug,
            "idempotent_replay": true,
        }))
        .into_response();
    }
    if let Err(response) = enforce_compute(&environment).await {
        return response;
    }
    if let Err(response) = ensure_deployable(&environment).await {
        return response;
    }
    if let Err(response) = ensure_idle(&environment).await {
        return response;
    }

    match deploy(environment, form, idempotency_key).await {
        Ok(body) => Json(body).into_response(),
        Err(response) => response,
    }
}

#[derive(serde::Deserialize)]
pub struct HookParams {
    token: String,
}

/// Trigger a deployment through a public deploy hook.
///
/// The URL is excluded from API auth (`/api/webhooks/`), like the Git
/// webhooks; the token is the credential. It runs the same guards as the
/// authenticated endpoint and builds the environment's configured branch.
#[derive(serde::Deserialize)]
pub struct HookBody {
    commit: Option<String>,
}

pub async fn hook(Params(params): Params<HookParams>, body: Option<laravel::axum::Json<HookBody>>) -> Response {
    use crate::services::deploy_hooks::{HookConsumption, consume};
    let commit = match body.as_ref().and_then(|body| body.0.commit.as_deref()) {
        Some(commit) if !valid_commit(commit) => {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                "commit must be a 7-40 character hex SHA",
            )
                .into_response();
        }
        Some(commit) => Some(commit.trim().to_string()),
        None => None,
    };

    let (environment, limit, remaining) = match consume(&params.token).await {
        Ok(HookConsumption::Allowed {
            environment,
            limit,
            remaining,
        }) => (*environment, limit, remaining),
        Ok(HookConsumption::RateLimited { retry_after }) => {
            let mut response = (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({ "error": "deploy hook rate limit exceeded", "retry_after": retry_after })),
            )
                .into_response();
            if let Ok(value) = retry_after.to_string().parse() {
                response.headers_mut().insert("retry-after", value);
            }
            return response;
        }
        Ok(HookConsumption::Unknown) => return (StatusCode::NOT_FOUND, "unknown deploy hook").into_response(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    if let Err(response) = enforce_compute(&environment).await {
        return with_rate_headers(response, limit, remaining);
    }
    if let Err(response) = ensure_deployable(&environment).await {
        return with_rate_headers(response, limit, remaining);
    }
    if let Err(response) = ensure_idle(&environment).await {
        return with_rate_headers(response, limit, remaining);
    }

    let response = match deploy(environment, DeployRequest { image: None, commit }, None).await {
        Ok(body) => Json(json!({ "hook": true, "deployment": body })).into_response(),
        Err(response) => response,
    };

    with_rate_headers(response, limit, remaining)
}

/// Tell the caller what is left of the hook's window, whatever the outcome.
fn with_rate_headers(mut response: Response, limit: i64, remaining: i64) -> Response {
    let headers = response.headers_mut();
    for (name, value) in [("x-ratelimit-limit", limit), ("x-ratelimit-remaining", remaining)] {
        if let Ok(value) = value.to_string().parse() {
            headers.insert(name, value);
        }
    }

    response
}

/// Roll back from the dashboard, then return to the environment page.
pub async fn rollback_web(environment: Environment, Valid(form): Valid<RollbackRequest>) -> Response {
    let slug = environment.slug.clone();
    let response = rollback(environment, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn rollback(environment: Environment, Valid(form): Valid<RollbackRequest>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }
    if let Err(response) = enforce_compute(&environment).await {
        return response;
    }
    if let Err(response) = ensure_deployable(&environment).await {
        return response;
    }
    if let Err(response) = ensure_idle(&environment).await {
        return response;
    }

    let previous = match form.release {
        Some(release) => {
            let deployment = match Deployment::query()
                .filter(Deployment::id.eq(release))
                .filter(Deployment::environment_id.eq(environment.id))
                .first()
                .await
            {
                Ok(deployment) => deployment,
                Err(error) => {
                    return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
                }
            };

            match deployment {
                Some(deployment) => deployment,
                None => {
                    return (
                        StatusCode::NOT_FOUND,
                        format!("release {release} not found for this environment"),
                    )
                        .into_response();
                }
            }
        }
        None => {
            let deployments = match Deployment::query()
                .filter(Deployment::environment_id.eq(environment.id))
                .order_by(Deployment::id.desc())
                .get()
                .await
            {
                Ok(deployments) => deployments,
                Err(error) => {
                    return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
                }
            };

            let Some(previous) = deployments
                .into_iter()
                .find(|deployment| deployment.status == "succeeded" && deployment.image.is_some())
            else {
                return (StatusCode::CONFLICT, "no succeeded deployment with a stored image").into_response();
            };

            previous
        }
    };

    if previous.status != "succeeded" || previous.image.is_none() {
        return (
            StatusCode::CONFLICT,
            format!(
                "release {} is not a succeeded deployment with a stored image",
                previous.id
            ),
        )
            .into_response();
    }

    let image = previous.image;
    audit::record(
        "deployment.rollback",
        "environment",
        &environment.slug,
        json!({ "image": &image, "release": previous.id }),
    )
    .await;

    // Restore the release's configuration alongside its image. Releases from
    // before snapshots existed have none, so clear whatever is staged.
    let snapshot = previous
        .config
        .as_deref()
        .and_then(crate::services::snapshots::open_json)
        .unwrap_or_else(|| json!({}));
    if let Err(error) = crate::services::config_staging::replace(&environment, snapshot).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    match deploy(environment, DeployRequest { image, commit: None }, None).await {
        Ok(body) => Json(body).into_response(),
        Err(response) => response,
    }
}

pub async fn retry(deployment: Deployment) -> Response {
    if let Err(response) = access::require_deployment(&deployment, Access::Write).await {
        return response;
    }

    let environment = match Environment::find_or_fail(deployment.environment_id).await {
        Ok(environment) => environment,
        Err(error) => return (StatusCode::NOT_FOUND, error.to_string()).into_response(),
    };

    let Some(image) = deployment.image.clone() else {
        return (
            StatusCode::CONFLICT,
            "deployment has no stored image; start a new deploy instead",
        )
            .into_response();
    };

    if let Err(response) = enforce_compute(&environment).await {
        return response;
    }
    if let Err(response) = ensure_deployable(&environment).await {
        return response;
    }
    if let Err(response) = ensure_idle(&environment).await {
        return response;
    }

    audit::record(
        "deployment.retried",
        "deployment",
        &deployment.id.to_string(),
        json!({ "environment": environment.slug, "image": &image }),
    )
    .await;

    match deploy(
        environment,
        DeployRequest {
            image: Some(image),
            commit: None,
        },
        None,
    )
    .await
    {
        Ok(body) => Json(body).into_response(),
        Err(response) => response,
    }
}

/// Refuse a second concurrent deploy (or rollback/retry) for one environment.
async fn ensure_deployable(environment: &Environment) -> Result<(), Response> {
    let spec = crate::services::environments::EnvironmentTarget::for_environment(environment)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?
        .spec(&environment.slug)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?;

    if spec.get("paused").and_then(serde_json::Value::as_bool).unwrap_or(false) {
        return Err((
            StatusCode::CONFLICT,
            "environment is paused; resume it before deploying".to_string(),
        )
            .into_response());
    }

    if spec
        .get("deployLocked")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
    {
        return Err((
            StatusCode::CONFLICT,
            "deployments are locked for this environment; unlock it first".to_string(),
        )
            .into_response());
    }

    Ok(())
}

async fn ensure_idle(environment: &Environment) -> Result<(), Response> {
    let latest = Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .order_by(Deployment::id.desc())
        .first()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;

    if let Some(deployment) = latest
        && DeploymentState::parse(&deployment.status).is_some_and(|state| !state.is_terminal())
    {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "deployment {} is still {}; wait for it to finish or cancel it",
                deployment.id, deployment.status
            ),
        )
            .into_response());
    }

    Ok(())
}

async fn enforce_compute(environment: &Environment) -> Result<(), Response> {
    let application = crate::models::Application::find_or_fail(environment.application_id)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;

    quotas::enforce_usage(&application, quotas::UsageKind::Compute)
        .await
        .map_err(|error| (StatusCode::CONFLICT, error).into_response())
}

/// Whether the environment rejects images that are not digest-pinned.
fn require_image_digest(environment: &Environment) -> bool {
    environment
        .settings
        .as_deref()
        .and_then(|settings| serde_json::from_str::<serde_json::Value>(settings).ok())
        .and_then(|settings| settings.get("requireImageDigest").and_then(serde_json::Value::as_bool))
        .unwrap_or(false)
}

/// `repo@sha256:<64 hex>` is immutable; tags are not.
fn pinned_by_digest(image: &str) -> bool {
    let Some((_, digest)) = image.rsplit_once("@sha256:") else {
        return false;
    };
    digest.len() == 64 && digest.chars().all(|character| character.is_ascii_hexdigit())
}

async fn deploy(
    environment: Environment,
    form: DeployRequest,
    idempotency_key: Option<String>,
) -> Result<serde_json::Value, Response> {
    let application = Application::find_or_fail(environment.application_id)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;

    if require_image_digest(&environment)
        && let Some(image) = form.image.as_deref().map(str::trim).filter(|image| !image.is_empty())
        && !pinned_by_digest(image)
    {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "image must be pinned by digest (`@sha256:...`) for this environment".to_string(),
        )
            .into_response());
    }

    let cluster = crate::services::clusters::for_environment(&environment)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?;
    let spec = crate::services::environments::EnvironmentTarget::with_client(
        cluster.client.clone(),
        cluster.namespace.clone(),
    )
    .spec(&environment.slug)
    .await
    .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?;
    let requires_approval = spec
        .get("requireApproval")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let applied_variables = crate::services::environments::variables_from_spec(&spec);
    let staged = crate::services::config_staging::pending(&environment);
    let variables = crate::services::config_staging::effective_env(&applied_variables, &staged);
    let warnings: Vec<String> = prebuilt_deploy_warning(form.image.as_deref(), &staged, &spec)
        .into_iter()
        .collect();
    let secrets =
        crate::services::secrets::EnvironmentSecrets::with_client(cluster.client.clone(), cluster.namespace.clone());
    let secret_keys = crate::services::environments::env_from_secret_keys(&secrets, &environment.slug, &spec).await;
    let manifest_path = if base_image_override(&application.runtime, |key| std::env::var(key).ok()).is_some() {
        None
    } else {
        std::env::var(BASE_IMAGE_MANIFEST_ENV).ok()
    };
    for result in [
        resolve_php_version(&application.runtime, Some(&variables)).map(|_| ()),
        resolve_php_runtime(&application.runtime, Some(&variables)).map(|_| ()),
        resolve_octane_workers(&application.runtime, Some(&variables)).map(|_| ()),
        resolve_go_version(&application.runtime, Some(&variables)).map(|_| ()),
        resolve_php_app_key(&application.runtime, &variables, &secret_keys),
        resolve_go_app_key(&application.runtime, &variables, &secret_keys),
        validate_base_image_manifest(&application.runtime, Some(&variables), manifest_path.as_deref()),
    ] {
        if let Err(error) = result {
            return Err((StatusCode::UNPROCESSABLE_ENTITY, error).into_response());
        }
    }

    // Laravel Rust has no separate key-generation step: inject a per-environment
    // key into the environment Secret when the user did not provide one. Laravel
    // PHP and Go require the key up front and fail the preflight above if absent.
    if !matches!(
        stratus_domain::RuntimeKind::parse(&application.runtime),
        Some(stratus_domain::RuntimeKind::LaravelPhp | stratus_domain::RuntimeKind::LaravelGo)
    ) && let Err(error) =
        crate::services::environments::ensure_app_key(&secrets, &environment.slug, &variables, &secret_keys).await
    {
        return Err((StatusCode::SERVICE_UNAVAILABLE, error).into_response());
    }

    let commit = match form
        .commit
        .as_deref()
        .map(str::trim)
        .filter(|commit| !commit.is_empty())
    {
        Some(commit) if valid_commit(commit) => Some(commit.to_string()),
        Some(_) => {
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                "commit must be a 7-40 character hex SHA".to_string(),
            )
                .into_response());
        }
        None => None,
    };

    let deployment = match enqueue(
        environment.id,
        form.image.clone(),
        commit.clone(),
        idempotency_key.clone(),
    )
    .await
    {
        Ok(deployment) => deployment,
        Err(error) if laravel::db::is_unique_violation(&error) => {
            if let Some(key) = &idempotency_key
                && let Ok(Some(existing)) = Deployment::query()
                    .filter(Deployment::environment_id.eq(environment.id))
                    .filter(Deployment::idempotency_key.eq(key.clone()))
                    .first()
                    .await
            {
                return Ok(json!({
                    "deployment_id": existing.id,
                    "status": existing.status,
                    "environment": environment.slug,
                    "idempotent_replay": true,
                }));
            }

            return Err((
                StatusCode::CONFLICT,
                "another deployment is already in progress for this environment".to_string(),
            )
                .into_response());
        }
        Err(error) => {
            return Err((StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response());
        }
    };
    let deployment_id = deployment.id;

    if requires_approval {
        let approval = match crate::services::approvals::request_deployment(
            &deployment,
            &environment,
            &application.slug,
            audit::actor(),
        )
        .await
        {
            Ok(approval) => approval,
            Err(error) => {
                return Err((StatusCode::INTERNAL_SERVER_ERROR, error).into_response());
            }
        };

        audit::record(
            "deployment.awaiting_approval",
            "environment",
            &environment.slug,
            json!({
                "deployment_id": deployment_id,
                "approval_id": approval.id,
                "digest": approval.digest,
                "image": form.image,
                "commit": commit,
            }),
        )
        .await;

        if let Some(email) = application.notifications_email.as_deref()
            && let Err(error) = laravel::mail::to(email)
                .send(crate::mail::ApprovalMail {
                    application: application.name.clone(),
                    environment: environment.slug.clone(),
                    deployment_id,
                    url: crate::services::approvals::link(&approval),
                    summary: approval.summary.clone(),
                    digest: approval.digest.clone(),
                    expires_at: approval.expires_at.to_string(),
                })
                .await
        {
            tracing::warn!(%error, "approval email failed");
        }

        return Ok(json!({
            "deployment_id": deployment_id,
            "status": "awaiting_approval",
            "environment": environment.slug,
            "approval_id": approval.id,
            "approval_digest": approval.digest,
            "approval_expires_at": approval.expires_at,
            "warnings": warnings,
        }));
    }

    start_deployment(application, environment, deployment_id, form.image, commit, warnings).await
}

/// Warn when a prebuilt image is deployed without an explicit deploy command.
/// Prebuilt images are opt-in because their binary layout is unknown.
fn prebuilt_deploy_warning(
    image: Option<&str>,
    pending: &serde_json::Value,
    spec: &serde_json::Value,
) -> Option<String> {
    let image = image?.trim();
    if image.is_empty() {
        return None;
    }
    let has_command = match pending.get("deployCommand") {
        Some(serde_json::Value::String(command)) => !command.trim().is_empty(),
        Some(serde_json::Value::Null) => false,
        _ => spec
            .get("deployCommand")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|command| !command.trim().is_empty()),
    };
    if has_command {
        return None;
    }
    Some(format!(
        "Prebuilt image {image} has no deployCommand; migrations will not run before rollout. Set deployCommand on the environment if the app needs migrations."
    ))
}

/// Git commit SHAs are 7-40 hex characters.
fn valid_commit(commit: &str) -> bool {
    let commit = commit.trim();
    (7..=40).contains(&commit.len()) && commit.chars().all(|c| c.is_ascii_hexdigit())
}

/// A unique image tag per manual build. Reusing one tag makes the Deployment
/// spec identical after a rebuild, so the node keeps the cached digest.
fn build_tag(deployment_id: i64) -> String {
    format!("manual-{deployment_id}")
}

async fn start_deployment(
    application: Application,
    environment: Environment,
    deployment_id: i64,
    image: Option<String>,
    commit: Option<String>,
    warnings: Vec<String>,
) -> Result<serde_json::Value, Response> {
    // Reload the row: a rollback stages the release's config just before this
    // call, and the release must capture it.
    let environment = match Environment::find_or_fail(environment.id).await {
        Ok(environment) => environment,
        Err(error) => return Err((StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()),
    };
    let cluster = crate::services::clusters::for_environment(&environment)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?;
    let namespace = cluster.namespace.clone();

    audit::record(
        "deployment.queued",
        "environment",
        &environment.slug,
        json!({ "deployment_id": deployment_id, "image": image, "commit": commit }),
    )
    .await;

    let registry = std::env::var("STRATUS_REGISTRY").unwrap_or_else(|_| "stratus-registry:5000".to_string());
    let base_image = base_image_override(&application.runtime, |key| std::env::var(key).ok());
    let commands = application.build_command_list().or_else(|| {
        std::env::var("STRATUS_BUILD_COMMANDS").ok().map(|commands| {
            commands
                .split(',')
                .map(str::trim)
                .filter(|command| !command.is_empty())
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        })
    });
    let tag = build_tag(deployment_id);
    let build_env = if matches!(
        stratus_domain::RuntimeKind::parse(&application.runtime),
        Some(stratus_domain::RuntimeKind::LaravelPhp | stratus_domain::RuntimeKind::LaravelGo)
    ) {
        let applied = crate::services::environments::EnvironmentTarget::with_client(
            cluster.client.clone(),
            cluster.namespace.clone(),
        )
        .variables(&environment.slug)
        .await
        .unwrap_or_default();
        crate::services::config_staging::effective_env(
            &applied,
            &crate::services::config_staging::pending(&environment),
        )
    } else {
        std::collections::BTreeMap::new()
    };
    let plan = match plan_for_runtime_with_root(
        &application.runtime,
        &application.slug,
        &tag,
        &application.slug,
        &registry,
        base_image.as_deref(),
        commands,
        (!build_env.is_empty()).then_some(&build_env),
        application.root_directory.as_deref(),
    ) {
        Ok(plan) => plan,
        Err(error) => return Err((StatusCode::UNPROCESSABLE_ENTITY, error).into_response()),
    };
    let build_secrets = build_secret_values(&plan.build_secrets, &build_env);
    let context = PathBuf::from(std::env::var("STRATUS_SOURCE_ROOT").unwrap_or_else(|_| "/workspace".to_string()));

    let build_mode = std::env::var("STRATUS_BUILD_IN_CLUSTER").unwrap_or_else(|_| "auto".to_string());
    let repository = application
        .repository
        .clone()
        .filter(|repository| !repository.trim().is_empty());
    let in_cluster = crate::services::build_job::wants_in_cluster(&build_mode, repository.as_deref());

    let application_buildkit = remote_buildkit(application.buildkit_addr.as_deref());

    let backend = match image {
        Some(image) => BuildBackendKind::Prebuilt(PrebuiltBuildBackend::new(image)),
        None if application_buildkit.is_some() => {
            BuildBackendKind::BuildKit(BuildKitBackend::new(application_buildkit.expect("checked above"), true))
        }
        None if in_cluster => {
            let Some(repository) = repository else {
                return Err((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "application has no repository; set one before deploying from git",
                )
                    .into_response());
            };
            let mut backend = InClusterBuildBackend::new(namespace.clone(), repository, environment.branch.clone())
                .with_commit(commit.clone())
                .with_build_secrets(build_secrets);
            // A connected GitHub/GitLab account supplies the clone token; the
            // global STRATUS_GIT_TOKEN remains the fallback for other providers.
            let token = match crate::services::github::token_for(application.organization_id).await {
                Ok(Some(token)) => Some(token),
                _ => match crate::services::gitlab::token_for(application.organization_id).await {
                    Ok(Some(token)) => Some(token),
                    _ => crate::services::bitbucket::token_for(application.organization_id)
                        .await
                        .ok()
                        .flatten(),
                },
            };
            if let Some(token) = token {
                backend.git_token = Some(token);
            }
            BuildBackendKind::InCluster(backend)
        }
        None => BuildBackendKind::BuildKit(BuildKitBackend::new(
            std::env::var("STRATUS_BUILDKIT_ADDR").unwrap_or_else(|_| "tcp://127.0.0.1:1234".to_string()),
            true,
        )),
    };
    let pending = crate::services::config_staging::pending(&environment);
    let target = OperatorDeployTarget::with_client(
        cluster.client.clone(),
        cluster.namespace.clone(),
        environment.slug.clone(),
        application.runtime.clone(),
        pending,
    );
    let store = DatabaseDeploymentStore;
    let previous = Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .filter(Deployment::status.eq("succeeded"))
        .order_by(Deployment::id.desc())
        .first()
        .await
        .ok()
        .flatten();
    let previous_image = previous.as_ref().and_then(|deployment| deployment.image.clone());
    let previous_config = previous
        .as_ref()
        .and_then(|deployment| deployment.config.as_deref())
        .and_then(crate::services::snapshots::open_json);
    let application_slug = application.slug.clone();
    let environment_slug = environment.slug.clone();
    let runtime = application.runtime.clone();
    let notifications_url = application.notifications_url.clone();
    let notifications_secret = application.notifications_secret.clone();
    let notifications_email = application.notifications_email.clone();
    let notifications_slack = application.notifications_slack_url.clone();

    laravel::task::spawn(async move {
        let job = DeployJob {
            deployment_id,
            application: &application_slug,
            environment: &environment_slug,
            runtime: &runtime,
            notifications_url: notifications_url.as_deref(),
            notifications_secret: notifications_secret.as_deref(),
            notifications_email: notifications_email.as_deref(),
            notifications_slack: notifications_slack.as_deref(),
            previous_image: previous_image.as_deref(),
            previous_config: previous_config.as_ref(),
            plan: &plan,
            context: &context,
            backend: &backend,
            target: &target,
            store: &store,
        };

        if let Err(error) = crate::services::audit::with_actor("system:deploy".to_string(), job.run()).await {
            tracing::error!(%error, deployment_id, "deploy job failed");
        } else {
            crate::services::certificates::kick_backfill();
        }
    });

    Ok(json!({
        "deployment_id": deployment_id,
        "status": "queued",
        "environment": environment.slug,
        "warnings": warnings,
    }))
}

/// Trigger a git build/deploy from a signed GitHub push webhook. Uses the
/// same approval/paused/lock/active checks as a manual deploy.
pub(crate) async fn webhook_deploy(environment: Environment, commit: String) -> Result<serde_json::Value, Response> {
    enforce_compute(&environment).await?;
    ensure_deployable(&environment).await?;
    ensure_idle(&environment).await?;

    let commit = Some(commit);
    deploy(environment, DeployRequest { image: None, commit }, None).await
}

pub async fn approve(Params(deployment): Params<String>) -> Response {
    let Some(mut deployment) = (match Deployment::query()
        .filter(Deployment::id.eq(deployment.parse::<i64>().unwrap_or(0)))
        .first()
        .await
    {
        Ok(deployment) => deployment,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }) else {
        return (StatusCode::NOT_FOUND, "deployment not found").into_response();
    };

    let environment = match Environment::find_or_fail(deployment.environment_id).await {
        Ok(environment) => environment,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    if deployment.status != "queued" || deployment.approved_at.is_some() {
        return (StatusCode::CONFLICT, "deployment is not awaiting approval".to_string()).into_response();
    }

    let application = match Application::find_or_fail(environment.application_id).await {
        Ok(application) => application,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let image = deployment.image.clone();
    let commit = (deployment.commit_sha != "HEAD").then(|| deployment.commit_sha.clone());

    if let Some(approval) = crate::services::approvals::pending_for_deployment(deployment.id).await {
        if crate::services::approvals::is_expired(&approval) {
            return (StatusCode::CONFLICT, "approval has expired".to_string()).into_response();
        }
        if approval.digest != crate::services::approvals::deployment_digest(&deployment) {
            return (
                StatusCode::CONFLICT,
                "approval digest does not match the deployment".to_string(),
            )
                .into_response();
        }
        if let Err(error) =
            crate::services::approvals::decide(approval, crate::services::approvals::APPROVED, audit::actor(), None)
                .await
        {
            return (StatusCode::CONFLICT, error).into_response();
        }
    }

    if let Err(error) = update!(deployment {
        approved_at: Some(laravel::now()),
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "deployment.approved",
        "environment",
        &environment.slug,
        json!({ "deployment_id": deployment.id }),
    )
    .await;

    match start_deployment(application, environment, deployment.id, image, commit, Vec::new()).await {
        Ok(body) => Json(body).into_response(),
        Err(response) => response,
    }
}

pub async fn reject(Params(deployment): Params<String>) -> Response {
    let Some(mut deployment) = (match Deployment::query()
        .filter(Deployment::id.eq(deployment.parse::<i64>().unwrap_or(0)))
        .first()
        .await
    {
        Ok(deployment) => deployment,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }) else {
        return (StatusCode::NOT_FOUND, "deployment not found").into_response();
    };

    let environment = match Environment::find_or_fail(deployment.environment_id).await {
        Ok(environment) => environment,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    if deployment.status != "queued" || deployment.approved_at.is_some() {
        return (StatusCode::CONFLICT, "deployment is not awaiting approval".to_string()).into_response();
    }

    if let Some(approval) = crate::services::approvals::pending_for_deployment(deployment.id).await
        && let Err(error) =
            crate::services::approvals::decide(approval, crate::services::approvals::REJECTED, audit::actor(), None)
                .await
    {
        return (StatusCode::CONFLICT, error).into_response();
    }

    if let Err(error) = update!(deployment {
        status: DeploymentState::Cancelled.as_str().to_string(),
        failure_reason: Some("rejected by approver".to_string()),
        finished_at: Some(laravel::now()),
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "deployment.rejected",
        "environment",
        &environment.slug,
        json!({ "deployment_id": deployment.id }),
    )
    .await;

    Json(json!({ "deployment_id": deployment.id, "status": "cancelled" })).into_response()
}

pub async fn approve_web(Params(deployment): Params<String>) -> Response {
    let response = approve(Params(deployment)).await;

    if response.status().is_success() {
        Redirect::to("/").into_response()
    } else {
        response
    }
}

pub async fn reject_web(Params(deployment): Params<String>) -> Response {
    let response = reject(Params(deployment)).await;

    if response.status().is_success() {
        Redirect::to("/").into_response()
    } else {
        response
    }
}

#[cfg(test)]
mod digest_tests {
    use super::pinned_by_digest;

    #[test]
    fn accepts_only_fully_pinned_digests() {
        let pinned = format!("siren@sha256:{}", "a".repeat(64));
        assert!(pinned_by_digest(&pinned));
        assert!(!pinned_by_digest("siren:linux"));
        assert!(!pinned_by_digest("siren@sha256:short"));
        assert!(!pinned_by_digest(&format!("siren@sha256:{}g", "a".repeat(63))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_build_tags_are_unique_per_deployment() {
        assert_eq!(build_tag(7), "manual-7");
        assert_ne!(build_tag(7), build_tag(8));
    }

    #[test]
    fn commits_must_be_hex_shas() {
        assert!(valid_commit("ad74f58"));
        assert!(valid_commit("ad74f58d1daf540db845f69daa83703877524521"));
        assert!(valid_commit("  ad74f58  "));
        assert!(!valid_commit("HEAD"));
        assert!(!valid_commit("ad74f5"));
        assert!(!valid_commit("zad74f58"));
        assert!(!valid_commit(""));
    }

    #[test]
    fn prebuilt_deploy_warns_without_an_explicit_command() {
        let spec = json!({});
        let pending = json!({});
        assert!(prebuilt_deploy_warning(Some("registry/siren:1"), &pending, &spec).is_some());
        assert!(prebuilt_deploy_warning(None, &pending, &spec).is_none());

        let with_command = json!({ "deployCommand": "/usr/local/bin/siren migrate --force" });
        assert!(prebuilt_deploy_warning(Some("registry/siren:1"), &pending, &with_command).is_none());

        let staged = json!({ "deployCommand": "php artisan migrate --force" });
        assert!(prebuilt_deploy_warning(Some("registry/siren:1"), &staged, &spec).is_none());

        let cleared = json!({ "deployCommand": null });
        assert!(prebuilt_deploy_warning(Some("registry/siren:1"), &cleared, &with_command).is_some());
    }

    #[test]
    fn application_builder_address_is_optional_and_trimmed() {
        assert_eq!(remote_buildkit(None), None);
        assert_eq!(remote_buildkit(Some("  ")), None);
        assert_eq!(
            remote_buildkit(Some(" tcp://builder:1234 ")),
            Some("tcp://builder:1234".to_string())
        );
    }
}

/// Trim a configured application builder address; empty means "not set".
fn remote_buildkit(configured: Option<&str>) -> Option<String> {
    configured
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}
