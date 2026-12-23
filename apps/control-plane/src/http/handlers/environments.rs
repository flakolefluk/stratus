use std::collections::BTreeMap;

use serde_json::json;

use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::http::handlers::pagination::PageQuery;
use crate::models::{Application, Deployment, Domain, Environment, EnvironmentMember, User};
use crate::services::access::{self, Access};
use crate::services::audit;
use crate::services::build::runtime_health_defaults;
use crate::services::commands::CommandTarget;
use crate::services::environments::{EnvironmentInput, EnvironmentTarget, valid_cache_path, valid_cache_tag};
use crate::services::events::EnvironmentEvents;
use crate::services::logs::PodLogs;
use crate::services::quotas;
use crate::services::resources::ResourceTarget;
use crate::services::secrets::EnvironmentSecrets;

#[laravel::input]
#[validate(anyone)]
pub struct StoreEnvironment {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, max_length(255))]
    slug: String,
    #[validate(required, max_length(255))]
    branch: String,
    #[validate(max_length(255))]
    host: Option<String>,
    #[validate(max_length(512))]
    image: Option<String>,
    /// Reject images that are not pinned by digest.
    require_image_digest: Option<bool>,
    env: Option<BTreeMap<String, String>>,
    secrets: Option<BTreeMap<String, String>>,
    resources: Option<Vec<String>>,
    scheduler: Option<bool>,
    scheduler_command: Option<Vec<String>>,
    /// One-shot command run before the new image takes traffic.
    deploy_command: Option<String>,
    /// One-shot command run after the new image is live.
    post_deploy_command: Option<String>,
    #[validate(max_length(5))]
    awake_start_utc: Option<String>,
    #[validate(max_length(5))]
    awake_end_utc: Option<String>,
    #[validate(max_length(255))]
    health_path: Option<String>,
    #[validate(min_value(0))]
    health_initial_delay_seconds: Option<u32>,
    #[validate(min_value(1))]
    health_period_seconds: Option<u32>,
    #[validate(max_length(16))]
    cpu_request: Option<String>,
    #[validate(max_length(16))]
    cpu_limit: Option<String>,
    #[validate(max_length(16))]
    memory_request: Option<String>,
    #[validate(max_length(16))]
    memory_limit: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateEnvironment {
    #[validate(max_length(255))]
    branch: Option<String>,
    #[validate(max_length(512))]
    image: Option<String>,
    require_image_digest: Option<bool>,
    #[validate(max_length(255))]
    host: Option<String>,
    env: Option<BTreeMap<String, String>>,
    secrets: Option<BTreeMap<String, String>>,
    resources: Option<Vec<String>>,
    blocked_paths: Option<Vec<String>>,
    #[validate(min_value(0))]
    max_body_bytes: Option<u64>,
    scheduler: Option<bool>,
    scheduler_command: Option<Vec<String>>,
    /// One-shot command run before the new image takes traffic; null clears.
    deploy_command: Sometimes<Option<String>>,
    /// One-shot command run after the new image is live; null clears.
    post_deploy_command: Sometimes<Option<String>>,
    awake_start_utc: Sometimes<Option<String>>,
    awake_end_utc: Sometimes<Option<String>>,
    /// Replicas used inside the schedule window; 0 clears the schedule.
    #[validate(min_value(0))]
    scheduled_replicas: Option<u32>,
    #[validate(regex(r"^([01][0-9]|2[0-3]):[0-5][0-9]$"))]
    schedule_start_utc: Sometimes<Option<String>>,
    #[validate(regex(r"^([01][0-9]|2[0-3]):[0-5][0-9]$"))]
    schedule_end_utc: Sometimes<Option<String>>,
    #[validate(min_value(0))]
    replicas: Option<u32>,
    scale_to_zero: Option<bool>,
    #[validate(min_value(1))]
    sleep_timeout_seconds: Option<u32>,
    /// Hold deploys until approved.
    require_approval: Option<bool>,
    /// Send HSTS/nosniff/frame/referrer headers from the gateway.
    security_headers: Option<bool>,
    /// CIDRs allowed to reach the environment; empty clears the allowlist.
    allowed_cidrs: Sometimes<Option<Vec<String>>>,
    /// Requests per second for this environment (0 clears).
    rate_limit_per_second: Option<u32>,
    /// Token bucket burst for this environment.
    rate_limit_burst: Option<u32>,
    /// Redirect plain HTTP requests to HTTPS.
    force_https: Option<bool>,
    #[validate(min_value(0))]
    min_replicas: Option<u32>,
    #[validate(min_value(1))]
    max_replicas: Option<u32>,
    #[validate(min_value(1), max_value(100))]
    target_cpu_percent: Option<u32>,
    /// Set false to remove the autoscaler.
    autoscaling: Option<bool>,
    #[validate(max_length(255))]
    health_path: Option<String>,
    #[validate(min_value(0))]
    health_initial_delay_seconds: Option<u32>,
    #[validate(min_value(1))]
    health_period_seconds: Option<u32>,
    #[validate(max_length(16))]
    cpu_request: Sometimes<Option<String>>,
    #[validate(max_length(16))]
    cpu_limit: Sometimes<Option<String>>,
    #[validate(max_length(16))]
    memory_request: Sometimes<Option<String>>,
    #[validate(max_length(16))]
    memory_limit: Sometimes<Option<String>>,
}

#[laravel::input]
#[validate(anyone)]
pub struct CloneEnvironment {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, max_length(255))]
    slug: String,
    #[validate(max_length(255))]
    host: Option<String>,
    /// Copy the source `<env>-secrets` Secret into the clone.
    copy_secrets: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct VariablesRequest {
    variables: BTreeMap<String, String>,
}

#[derive(serde::Deserialize)]
pub struct KeyParams {
    key: String,
}

/// Pod log reader pinned to the environment's cluster.
async fn pod_logs(environment: &Environment) -> Result<PodLogs, String> {
    let target = crate::services::clusters::for_environment(environment).await?;

    Ok(PodLogs::with_client(target.client, target.namespace))
}

/// Event reader pinned to the environment's cluster.
async fn environment_events(environment: &Environment) -> Result<EnvironmentEvents, String> {
    let target = crate::services::clusters::for_environment(environment).await?;

    Ok(EnvironmentEvents::with_client(target.client, target.namespace))
}

fn default_host(slug: &str) -> String {
    let base = std::env::var("STRATUS_BASE_DOMAIN").unwrap_or_else(|_| "apps.local".to_string());
    format!("{slug}.{}", base.trim_start_matches('.'))
}

pub async fn index_json(
    application: Application,
    Query(page): Query<PageQuery>,
) -> laravel::Result<Json<Vec<Environment>>> {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this application",
        ));
    }

    let environments = Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .order_by(Environment::name.asc())
        .limit(page.limit())
        .offset(page.offset())
        .get()
        .await?;

    Ok(Json(environments))
}

/// Best-effort repository facts for PHP manifest doctor checks. Runs only when
/// the repository looks like `owner/name` and the organization has a GitHub
/// token; any failure simply skips repository checks.
async fn repository_facts_for(application: &Application) -> Option<crate::services::doctor::RepositoryFacts> {
    let repository = application.repository.as_deref()?.trim();
    if repository.is_empty() || !repository.contains('/') || repository.contains("://") {
        return None;
    }
    let token = crate::services::github::token_for(application.organization_id)
        .await
        .ok()
        .flatten()?;
    crate::services::github::GithubClient::new(token)
        .repository_facts(repository, application.root_directory.as_deref())
        .await
        .ok()
}

/// Whether the environment's spec image is prebuilt. Git-built environments
/// also store their built image on the spec after rollout, so the matching
/// deployment's digest decides provenance; an image with no matching
/// deployment was set directly on the spec and is prebuilt.
async fn spec_image_is_prebuilt(environment: &Environment, spec: &serde_json::Value) -> bool {
    let Some(image) = spec
        .get("image")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|image| !image.is_empty())
    else {
        return false;
    };
    let deployments = Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .filter(Deployment::image.eq(image.to_string()))
        .order_by(Deployment::id.desc())
        .get()
        .await
        .unwrap_or_default();
    crate::services::doctor::image_is_prebuilt(
        Some(image),
        deployments.iter().map(|deployment| deployment.digest.as_deref()),
    )
}

struct DoctorReport<'a> {
    runtime: &'a str,
    application_slug: &'a str,
    spec: &'a serde_json::Value,
    variables: &'a BTreeMap<String, String>,
    secret_keys: &'a [String],
    reverb_enabled: bool,
    repository: Option<&'a crate::services::doctor::RepositoryFacts>,
    prebuilt_image: bool,
}

/// Doctor report for an environment spec. Shared by the API and the page.
fn doctor_report(report: DoctorReport<'_>) -> serde_json::Value {
    let DoctorReport {
        runtime,
        application_slug,
        spec,
        variables,
        secret_keys,
        reverb_enabled,
        repository,
        prebuilt_image,
    } = report;
    let resources = spec
        .get("resources")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    let replicas = spec.get("replicas").and_then(serde_json::Value::as_u64).unwrap_or(1) as u32;
    let facts = crate::services::doctor::EnvironmentFacts {
        env: variables,
        secret_keys,
        replicas,
        resources,
        reverb_enabled,
        scheduler_enabled: spec
            .get("scheduler")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        image: spec
            .get("image")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|image| !image.is_empty()),
        prebuilt_image,
        deploy_command: spec.get("deployCommand").and_then(serde_json::Value::as_str),
        repository,
    };
    let checks = crate::services::doctor::diagnose_for(runtime, &facts);
    let count = |severity: &str| checks.iter().filter(|check| check.severity == severity).count();
    let runtime =
        crate::services::runtime_commands::runtime_summary(runtime, application_slug, spec, variables, prebuilt_image);

    json!({
        "status": crate::services::doctor::status(&checks),
        "counts": {
            "blockers": count("blocker"),
            "warnings": count("warning"),
            "info": count("info"),
        },
        "checks": checks,
        "runtime": runtime,
    })
}

/// Configuration checks for an environment.
pub async fn doctor(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let spec = match target.spec(&environment.slug).await {
        Ok(spec) => spec,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let applied_variables = crate::services::environments::variables_from_spec(&spec);
    let variables = crate::services::config_staging::effective_env(
        &applied_variables,
        &crate::services::config_staging::pending(&environment),
    );
    let reverb_enabled = crate::services::reverb::status_for(&environment)
        .await
        .ok()
        .and_then(|status| status.get("enabled").and_then(serde_json::Value::as_bool))
        .unwrap_or(false);
    let secret_keys = match EnvironmentSecrets::for_environment(&environment).await {
        Ok(store) => crate::services::environments::env_from_secret_keys(&store, &environment.slug, &spec).await,
        Err(_) => Vec::new(),
    };
    let application = Application::query()
        .filter(Application::id.eq(environment.application_id))
        .first()
        .await
        .ok()
        .flatten();
    let runtime = application
        .as_ref()
        .map(|application| application.runtime.clone())
        .unwrap_or_else(|| "laravel-rust".to_string());
    let application_slug = application
        .as_ref()
        .map(|application| application.slug.clone())
        .unwrap_or_default();
    let repository = match &application {
        Some(application) => repository_facts_for(application).await,
        None => None,
    };
    let prebuilt_image = spec_image_is_prebuilt(&environment, &spec).await;
    let report = doctor_report(DoctorReport {
        runtime: &runtime,
        application_slug: &application_slug,
        spec: &spec,
        variables: &variables,
        secret_keys: &secret_keys,
        reverb_enabled,
        repository: repository.as_ref(),
        prebuilt_image,
    });

    Json(json!({ "environment": environment.slug, "doctor": report })).into_response()
}

pub async fn show(environment: Environment, Query(query): Query<VariablesQuery>) -> laravel::Result<Page> {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this environment",
        ));
    }

    let can_reveal = access::require_environment(&environment, Access::Manage).await.is_ok();
    let reveal = query.reveal.unwrap_or(false) && can_reveal;
    if query.reveal.unwrap_or(false) && !can_reveal {
        return Err(laravel::abort_with(
            StatusCode::FORBIDDEN,
            "manage access is required to reveal values",
        ));
    }

    let releases = Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .filter(Deployment::status.eq("succeeded"))
        .order_by(Deployment::id.desc())
        .limit(10)
        .get()
        .await?;
    let applied_variables = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target.variables(&environment.slug).await.unwrap_or_default(),
        Err(_) => BTreeMap::new(),
    };
    let variables = mask_variables(&applied_variables, reveal);
    let domains = Domain::query()
        .filter(Domain::environment_id.eq(environment.id))
        .order_by(Domain::hostname.asc())
        .get()
        .await?;
    let target = EnvironmentTarget::for_environment(&environment).await.ok();
    let deployment = match &target {
        Some(target) => target
            .deployment_status(&environment.slug)
            .await
            .unwrap_or_else(|_| serde_json::json!({})),
        None => serde_json::json!({}),
    };
    let spec = match &target {
        Some(target) => target
            .spec(&environment.slug)
            .await
            .unwrap_or_else(|_| serde_json::json!({})),
        None => serde_json::json!({}),
    };
    let resources = spec
        .get("resources")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let canary_ready = match &target {
        Some(target) => target
            .cr_status(&environment.slug)
            .await
            .ok()
            .and_then(|status| status.get("canaryReadyReplicas").and_then(serde_json::Value::as_u64))
            .unwrap_or(0),
        None => 0,
    };
    let commands = match &target {
        Some(_) => match CommandTarget::for_environment(&environment).await {
            Ok(commands) => commands.list(&environment.slug).await.unwrap_or_default(),
            Err(_) => Vec::new(),
        },
        None => Vec::new(),
    };
    let can_manage_members = access::require_environment_members(&environment).await.is_ok();
    let mut members = Vec::new();

    if can_manage_members {
        for member in EnvironmentMember::query()
            .filter(EnvironmentMember::environment_id.eq(environment.id))
            .get()
            .await?
        {
            let user = User::query().filter(User::id.eq(member.user_id)).first().await?;
            members.push(serde_json::json!({
                "id": member.id,
                "user_id": member.user_id,
                "role": member.role,
                "user": user,
            }));
        }
    }

    let health = crate::services::environment_health::history(&environment.slug, 24)
        .await
        .unwrap_or_else(|_| json!({ "samples": [], "uptime_percent": null }));
    let mut certificates = Vec::with_capacity(domains.len());
    for domain in &domains {
        let certificate = crate::services::certificates::show(&domain.hostname)
            .await
            .ok()
            .flatten();
        certificates.push(crate::services::certificates::summary(
            &domain.hostname,
            certificate.as_ref(),
        ));
    }

    let failed_jobs = match spec.pointer("/env/DATABASE_URL").and_then(serde_json::Value::as_str) {
        Some(url) => match crate::services::clusters::for_environment(&environment)
            .await
            .map(|target| crate::services::failed_jobs::FailedJobs::with_client(target.client, target.namespace))
        {
            Ok(jobs) => jobs
                .list(url, 10)
                .await
                .unwrap_or_else(|error| json!({ "available": false, "total": 0, "jobs": [], "error": error })),
            Err(error) => json!({ "available": false, "total": 0, "jobs": [], "error": error.to_string() }),
        },
        None => json!({ "available": false, "total": 0, "jobs": [] }),
    };

    let reverb = crate::services::reverb::status_for(&environment)
        .await
        .unwrap_or_else(|_| json!({ "enabled": false }));
    let deploy_hook = crate::services::deploy_hooks::status(&environment)
        .await
        .unwrap_or_else(|_| json!({ "enabled": false, "url": null }));
    let activity = audit::subject_history("environment", &environment.slug, 20).await;
    let pending = mask_pending(&crate::services::config_staging::pending(&environment), reveal);
    if reveal {
        audit::record(
            "environment.variables_revealed",
            "environment",
            &environment.slug,
            json!({ "surface": "dashboard" }),
        )
        .await;
    }
    let doctor_variables = crate::services::config_staging::effective_env(
        &applied_variables,
        &crate::services::config_staging::pending(&environment),
    );
    let secret_keys = match EnvironmentSecrets::for_environment(&environment).await {
        Ok(store) => crate::services::environments::env_from_secret_keys(&store, &environment.slug, &spec).await,
        Err(_) => Vec::new(),
    };
    let registry = match EnvironmentSecrets::for_environment(&environment).await {
        Ok(store) => store.registry_server(&environment.slug).await,
        Err(_) => None,
    };
    let application = Application::query()
        .filter(Application::id.eq(environment.application_id))
        .first()
        .await
        .ok()
        .flatten();
    let runtime = application
        .as_ref()
        .map(|application| application.runtime.clone())
        .unwrap_or_else(|| "laravel-rust".to_string());
    let application_slug = application
        .as_ref()
        .map(|application| application.slug.clone())
        .unwrap_or_default();
    let repository = match &application {
        Some(application) => repository_facts_for(application).await,
        None => None,
    };
    let prebuilt_image = spec_image_is_prebuilt(&environment, &spec).await;
    let doctor = doctor_report(DoctorReport {
        runtime: &runtime,
        application_slug: &application_slug,
        spec: &spec,
        variables: &doctor_variables,
        secret_keys: &secret_keys,
        reverb_enabled: reverb
            .get("enabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        repository: repository.as_ref(),
        prebuilt_image,
    });
    let schedule_wake_times = crate::services::environments::schedule_wake_times_from_spec(&spec);
    let schedule_next_wake_at =
        crate::services::environments::schedule_next_wake_at_from_spec(&spec, laravel::now().timestamp().as_second());
    let canary_analysis = if spec.get("canaryImage").and_then(serde_json::Value::as_str).is_some() {
        let traffic = crate::services::route_traffic::current().await;
        crate::services::canary_analysis::analysis_for(&spec, &traffic)
    } else {
        None
    };

    Ok(inertia::render(
        "Environments/Show",
        props! { environment => environment, releases => releases, variables => variables, domains => domains, members => members, can_manage_members => can_manage_members, deployment => deployment, resources => resources, spec => spec, schedule_wake_times => schedule_wake_times, schedule_next_wake_at => schedule_next_wake_at, commands => commands, canary_ready => canary_ready, canary_analysis => canary_analysis, health => health, failed_jobs => failed_jobs, certificates => certificates, reverb => reverb, deploy_hook => deploy_hook, activity => activity, doctor => doctor, pending => pending, can_reveal => can_reveal, revealed => reveal, registry => registry },
    ))
}

/// Download one application's environments as CSV.
pub async fn export_environments(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }
    let environments = match Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .order_by(Environment::name.asc())
        .get()
        .await
    {
        Ok(environments) => environments,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut csv = String::from("name,slug,branch,status,created_at\n");
    for environment in environments {
        csv.push_str(&format!(
            "{},{},{},{},{}\n",
            crate::services::exports::csv_field(&environment.name),
            crate::services::exports::csv_field(&environment.slug),
            crate::services::exports::csv_field(&environment.branch),
            crate::services::exports::csv_field(&environment.status),
            crate::services::exports::csv_field(&environment.created_at.to_string()),
        ));
    }

    crate::services::exports::csv_download(csv, &format!("{}-environments.csv", application.slug))
}

#[laravel::query]
pub struct EventQuery {
    #[default = 100]
    #[validate(min_value(1), max_value(500))]
    limit: u32,
}

/// Download the environment audit timeline as CSV.
pub async fn activity_csv(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let csv = audit::subject_csv("environment", &environment.slug, 500).await;
    crate::services::exports::csv_download(csv, &format!("{}-activity.csv", environment.slug))
}

/// Recent Kubernetes events involving this environment's objects.
pub async fn events_json(environment: Environment, Query(query): Query<EventQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let target = match environment_events(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target.list(&environment.slug, query.limit as usize).await {
        Ok(events) => Json(events).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Events page for the dashboard.
pub async fn events_page(environment: Environment, Query(query): Query<EventQuery>) -> laravel::Result<Page> {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this environment",
        ));
    }

    let events = match environment_events(&environment).await {
        Ok(target) => target
            .list(&environment.slug, query.limit as usize)
            .await
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    };

    Ok(inertia::render(
        "Environments/Events",
        props! { environment => environment, events => events, limit => query.limit },
    ))
}

#[laravel::query]
pub struct LogArchiveSearchQuery {
    #[validate(required, max_length(255))]
    q: String,
    #[default = 20]
    limit: i64,
}

#[laravel::query]
pub struct LogQuery {
    #[default = 200]
    tail: i64,
    container: Option<String>,
    /// Restrict to this many seconds of history.
    since_seconds: Option<i64>,
    /// Case-insensitive substring filter.
    #[validate(max_length(255))]
    grep: Option<String>,
    /// Search the retained archive instead of (or as well as) live logs.
    #[validate(max_length(255))]
    archive_q: Option<String>,
}

pub async fn logs_stream(environment: Environment, Query(query): Query<LogQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let container = query.container.as_deref().unwrap_or("app");
    let target = match pod_logs(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target
        .stream(&environment.slug, container, query.tail.clamp(1, 2000))
        .await
    {
        Ok(reader) => match laravel::axum::response::Response::builder()
            .header("content-type", "text/plain; charset=utf-8")
            .header("cache-control", "no-store")
            .header("x-accel-buffering", "no")
            .body(laravel::axum::body::Body::from_stream(
                tokio_util::io::ReaderStream::new(reader),
            )) {
            Ok(response) => laravel::http::Response::from_http(response),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        },
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn logs(environment: Environment, Query(query): Query<LogQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let container = query.container.as_deref().unwrap_or("app");

    let target = match pod_logs(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target
        .tail_filtered(
            &environment.slug,
            container,
            query.tail,
            query.since_seconds,
            query.grep.as_deref(),
        )
        .await
    {
        Ok(logs) => (StatusCode::OK, logs).into_response(),
        Err(error) if error.starts_with("no pods") => (StatusCode::NOT_FOUND, error).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::query]
pub struct LogArchiveQuery {
    #[default = 20]
    limit: i64,
}

#[laravel::query]
pub struct LogArchivePruneQuery {
    #[default = 7]
    older_than_days: u32,
}

/// Capture the environment's current container logs into the archive.
pub async fn logs_archive(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    match crate::services::log_archive::capture(&environment.slug).await {
        Ok(report) => {
            audit::record(
                "logs.archived",
                "environment",
                &environment.slug,
                json!({ "chunks": report.chunks, "bytes": report.bytes }),
            )
            .await;
            Json(report).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// List archived log chunks (metadata only) for an environment.
pub async fn logs_archive_index(environment: Environment, Query(query): Query<LogArchiveQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    match crate::services::log_archive::list(&environment.slug, query.limit).await {
        Ok(archives) => Json(json!({
            "environment": environment.slug,
            "archives": archives
                .iter()
                .map(|archive| json!({
                    "id": archive.id,
                    "source": archive.source,
                    "container": archive.container,
                    "captured_at": archive.captured_at,
                    "bytes": archive.content.len(),
                }))
                .collect::<Vec<_>>(),
        }))
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Download retained chunks as newline-delimited JSON, newest first.
pub async fn logs_archive_export(environment: Environment, Query(query): Query<LogArchiveQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let archives = match crate::services::log_archive::list(&environment.slug, query.limit).await {
        Ok(archives) => archives,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let mut body = String::new();
    for archive in archives {
        let line = json!({
            "captured_at": archive.captured_at,
            "source": archive.source,
            "container": archive.container,
            "content": archive.content,
        });
        body.push_str(&serde_json::to_string(&line).unwrap_or_default());
        body.push('\n');
    }

    let mut response = body.into_response();
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        "application/x-ndjson; charset=utf-8".parse().expect("valid header"),
    );
    headers.insert(
        "content-disposition",
        format!("attachment; filename=\"{}-logs.ndjson\"", environment.slug)
            .parse()
            .expect("valid header"),
    );
    response
}

/// Search retained chunks for a case-insensitive substring.
pub async fn logs_archive_search(environment: Environment, Query(query): Query<LogArchiveSearchQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    match crate::services::log_archive::search(&environment.slug, &query.q, query.limit).await {
        Ok(archives) => Json(json!({
            "environment": environment.slug,
            "query": query.q,
            "hits": archives
                .iter()
                .map(|archive| crate::services::log_archive::hit(archive, &query.q))
                .collect::<Vec<_>>(),
        }))
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Read one archived chunk.
pub async fn logs_archive_show(environment: Environment, Params((_, archive)): Params<(String, i64)>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    match crate::services::log_archive::find(&environment.slug, archive).await {
        Ok(Some(archive)) => Json(json!({
            "id": archive.id,
            "source": archive.source,
            "container": archive.container,
            "captured_at": archive.captured_at,
            "content": archive.content,
        }))
        .into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "archive not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Delete archived chunks older than a retention window.
pub async fn logs_archive_prune(environment: Environment, Query(query): Query<LogArchivePruneQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }
    if query.older_than_days == 0 {
        return (StatusCode::UNPROCESSABLE_ENTITY, "older_than_days must be at least 1").into_response();
    }

    match crate::services::log_archive::prune_environment(&environment.slug, query.older_than_days).await {
        Ok(deleted) => {
            audit::record(
                "logs.archives_pruned",
                "environment",
                &environment.slug,
                json!({ "deleted": deleted, "older_than_days": query.older_than_days }),
            )
            .await;
            Json(json!({
                "environment": environment.slug,
                "deleted": deleted,
                "older_than_days": query.older_than_days,
            }))
            .into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Environment logs page with the same filters as the API.
pub async fn logs_page(environment: Environment, Query(query): Query<LogQuery>) -> laravel::Result<Page> {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this environment",
        ));
    }

    let container = query.container.clone().unwrap_or_else(|| "app".to_string());
    let logs = match pod_logs(&environment).await {
        Ok(target) => target
            .tail_filtered(
                &environment.slug,
                &container,
                query.tail,
                query.since_seconds,
                query.grep.as_deref(),
            )
            .await
            .unwrap_or_else(|error| format!("No logs: {error}")),
        Err(error) => format!("No logs: {error}"),
    };

    let archives = crate::services::log_archive::list(&environment.slug, 10)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|archive| {
            json!({
                "id": archive.id,
                "source": archive.source,
                "container": archive.container,
                "captured_at": archive.captured_at,
                "bytes": archive.content.len(),
            })
        })
        .collect::<Vec<_>>();
    let retention_days = crate::services::log_archive::retention_days();
    let archive_query = query
        .archive_q
        .as_deref()
        .map(str::trim)
        .filter(|query| !query.is_empty());
    let archive_hits = match archive_query {
        Some(query) => crate::services::log_archive::search(&environment.slug, query, 20)
            .await
            .unwrap_or_default()
            .iter()
            .map(|archive| crate::services::log_archive::hit(archive, query))
            .collect::<Vec<_>>(),
        None => Vec::new(),
    };

    Ok(inertia::render(
        "Environments/Logs",
        props! { environment => environment, logs => logs, container => container, tail => query.tail, grep => query.grep, since_seconds => query.since_seconds, archives => archives, retention_days => retention_days, archive_q => archive_query, archive_hits => archive_hits },
    ))
}

/// Capture logs from the dashboard, then return to the logs page.
pub async fn logs_archive_web(environment: Environment) -> laravel::Result<Redirect> {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this environment",
        ));
    }

    match crate::services::log_archive::capture(&environment.slug).await {
        Ok(_) => Ok(Redirect::to(format!("/environments/{}/logs", environment.slug))),
        Err(error) => Err(laravel::abort_with(StatusCode::SERVICE_UNAVAILABLE, error)),
    }
}

/// Read one archived chunk as plain text from the dashboard.
pub async fn logs_archive_content_web(
    environment: Environment,
    Params((_, archive)): Params<(String, i64)>,
) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    match crate::services::log_archive::find(&environment.slug, archive).await {
        Ok(Some(archive)) => {
            let mut response = archive.content.into_response();
            response.headers_mut().insert(
                "content-type",
                "text/plain; charset=utf-8".parse().expect("valid header"),
            );
            response
        }
        Ok(None) => (StatusCode::NOT_FOUND, "archive not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn metrics(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    let deployment = match target.deployment_status(&environment.slug).await {
        Ok(status) => status,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let pods = match pod_logs(&environment).await {
        Ok(logs) => logs.pods(&environment.slug).await.unwrap_or_default(),
        Err(_) => Vec::new(),
    };

    let ready_pods = pods
        .iter()
        .filter(|pod| pod.get("ready").and_then(serde_json::Value::as_bool) == Some(true))
        .count();
    let restarts = pods
        .iter()
        .filter_map(|pod| pod.get("restarts").and_then(serde_json::Value::as_i64))
        .sum::<i64>();

    let latest = Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .order_by(Deployment::id.desc())
        .first()
        .await
        .ok()
        .flatten();

    Json(serde_json::json!({
        "environment": environment.slug,
        "pods": {
            "total": pods.len(),
            "ready": ready_pods,
            "restarts": restarts,
        },
        "deployment": deployment,
        "latest_deployment": latest.map(|deployment| serde_json::json!({
            "id": deployment.id,
            "status": deployment.status,
            "image": deployment.image,
        })),
        "generated_at": laravel::now(),
    }))
    .into_response()
}

pub async fn pods(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let target = match pod_logs(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target.pods(&environment.slug).await {
        Ok(pods) => Json(pods).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn store(application: Application, Valid(form): Valid<StoreEnvironment>) -> Response {
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    match create_environment(application, form).await {
        Ok(environment) => Json(environment).into_response(),
        Err(ResponseError::Database(error)) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        Err(ResponseError::Cluster(error)) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        Err(ResponseError::Conflict(error)) => (StatusCode::CONFLICT, error).into_response(),
        Err(ResponseError::Invalid(error)) => (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    }
}

pub async fn store_web(application: Application, Valid(form): Valid<StoreEnvironment>) -> laravel::Result<Redirect> {
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this application",
        ));
    }

    let slug = application.slug.clone();

    match create_environment(application, form).await {
        Ok(_) => Ok(Redirect::to(format!("/applications/{slug}"))),
        Err(ResponseError::Database(error)) => Err(error),
        Err(ResponseError::Cluster(error)) => Err(laravel::abort_with(StatusCode::SERVICE_UNAVAILABLE, error)),
        Err(ResponseError::Conflict(error)) => Err(laravel::abort_with(StatusCode::CONFLICT, error)),
        Err(ResponseError::Invalid(error)) => Err(laravel::abort_with(StatusCode::UNPROCESSABLE_ENTITY, error)),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateResources {
    /// Comma-separated managed resource names.
    #[validate(max_length(2048))]
    resources: Option<String>,
}

/// Link managed resources from the dashboard.
pub async fn update_resources_web(environment: Environment, Valid(form): Valid<UpdateResources>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let resources = form
        .resources
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
        .collect::<Vec<_>>();

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = target
        .update(&environment.slug, serde_json::json!({ "resources": resources }))
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    Redirect::to(format!("/environments/{}", environment.slug)).into_response()
}

/// Update from the dashboard, then return to the environment page.
#[laravel::input]
#[validate(anyone)]
pub struct UpdateCidrs {
    #[validate(max_length(2048))]
    allowed_cidrs: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateBlockedPaths {
    #[validate(max_length(2048))]
    blocked_paths: String,
}

/// Update edge-blocked path prefixes from the dashboard.
pub async fn update_blocked_paths_web(environment: Environment, Valid(form): Valid<UpdateBlockedPaths>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let paths = form
        .blocked_paths
        .split(',')
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let spec = if paths.is_empty() {
        serde_json::json!({ "blockedPaths": serde_json::Value::Null })
    } else {
        serde_json::json!({ "blockedPaths": paths })
    };

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    if let Err(error) = target.update(&environment.slug, spec).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    Redirect::to(format!("/environments/{}", environment.slug)).into_response()
}

/// Update the allowlist from the dashboard, then return to the environment.
pub async fn update_cidrs_web(environment: Environment, Valid(form): Valid<UpdateCidrs>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let cidrs = form
        .allowed_cidrs
        .split(',')
        .map(str::trim)
        .filter(|cidr| !cidr.is_empty())
        .map(ToString::to_string)
        .collect::<Vec<_>>();

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let spec = if cidrs.is_empty() {
        json!({ "allowedCidrs": serde_json::Value::Null })
    } else {
        json!({ "allowedCidrs": cidrs })
    };

    match target.update(&environment.slug, spec).await {
        Ok(_) => Redirect::to(format!("/environments/{}", environment.slug)).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn update_web(environment: Environment, Valid(form): Valid<UpdateEnvironment>) -> Response {
    let slug = environment.slug.clone();
    let response = update(environment, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn update(environment: Environment, Valid(form): Valid<UpdateEnvironment>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    match update_environment(environment, form).await {
        Ok(environment) => Json(environment).into_response(),
        Err(ResponseError::Database(error)) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        Err(ResponseError::Cluster(error)) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        Err(ResponseError::Conflict(error)) => (StatusCode::CONFLICT, error).into_response(),
        Err(ResponseError::Invalid(error)) => (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    }
}

async fn update_environment(
    mut environment: Environment,
    form: UpdateEnvironment,
) -> Result<Environment, ResponseError> {
    let mut settings: serde_json::Value = environment
        .settings
        .as_deref()
        .and_then(|settings| serde_json::from_str(settings).ok())
        .unwrap_or_else(|| serde_json::json!({}));

    if let Some(host) = &form.host {
        settings["host"] = serde_json::json!(host);
    }
    if let Some(image) = &form.image {
        settings["image"] = serde_json::json!(image);
    }
    if let Some(require) = form.require_image_digest {
        settings["requireImageDigest"] = serde_json::json!(require);
    }

    let branch = form.branch.clone().unwrap_or_else(|| environment.branch.clone());
    let settings = settings.to_string();

    update!(environment {
        branch: branch.clone(),
        settings: Some(settings.clone()),
    })
    .await?;

    let host = serde_json::from_str::<serde_json::Value>(&settings)
        .ok()
        .and_then(|settings| {
            settings
                .get("host")
                .and_then(|host| host.as_str())
                .map(ToString::to_string)
        })
        .unwrap_or_default();
    let image = serde_json::from_str::<serde_json::Value>(&settings)
        .ok()
        .and_then(|settings| {
            settings
                .get("image")
                .and_then(|image| image.as_str())
                .map(ToString::to_string)
        });

    let mut spec = serde_json::json!({});

    if form.branch.is_some() {
        spec["branch"] = serde_json::json!(branch);
    }
    if form.image.is_some()
        && let Some(image) = image
    {
        spec["image"] = serde_json::json!(image);
    }
    if form.host.is_some() && !host.is_empty() {
        spec["hosts"] = serde_json::json!([host]);
    }
    if let Some(env) = &form.env {
        spec["env"] = serde_json::json!(crate::services::secrets_at_rest::seal_env(env));
    }
    if let Some(resources) = &form.resources {
        spec["resources"] = serde_json::json!(resources);
    }
    if let Some(scheduler) = form.scheduler {
        spec["scheduler"] = serde_json::json!(scheduler);
    }
    if let Some(scheduler_command) = &form.scheduler_command {
        spec["schedulerCommand"] = serde_json::json!(scheduler_command);
    }
    for (field, key) in [
        (&form.deploy_command, "deployCommand"),
        (&form.post_deploy_command, "postDeployCommand"),
    ] {
        if let Sometimes::Present(command) = field {
            match command.as_deref().map(str::trim).filter(|command| !command.is_empty()) {
                Some(command) => spec[key] = serde_json::json!(command),
                None => spec[key] = serde_json::Value::Null,
            }
        }
    }
    for (field, key) in [
        (&form.awake_start_utc, "awakeStartUtc"),
        (&form.awake_end_utc, "awakeEndUtc"),
    ] {
        if let Sometimes::Present(value) = field {
            match value.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
                Some(value) => spec[key] = serde_json::json!(value),
                None => spec[key] = serde_json::Value::Null,
            }
        }
    }
    if let Some(replicas) = form.replicas {
        spec["replicas"] = serde_json::json!(replicas);
    }
    if let Some(replicas) = form.scheduled_replicas {
        if replicas == 0 {
            spec["scheduledReplicas"] = serde_json::Value::Null;
            spec["scheduleStartUtc"] = serde_json::Value::Null;
            spec["scheduleEndUtc"] = serde_json::Value::Null;
        } else {
            spec["scheduledReplicas"] = serde_json::json!(replicas);
        }
    }
    for (field, key) in [
        (&form.schedule_start_utc, "scheduleStartUtc"),
        (&form.schedule_end_utc, "scheduleEndUtc"),
    ] {
        if let Sometimes::Present(value) = field {
            match value.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
                Some(value) => spec[key] = serde_json::json!(value),
                None => spec[key] = serde_json::Value::Null,
            }
        }
    }
    if let Some(scale_to_zero) = form.scale_to_zero {
        spec["scaleToZero"] = serde_json::json!(scale_to_zero);
    }
    if let Some(require_approval) = form.require_approval {
        spec["requireApproval"] = serde_json::json!(require_approval);
    }
    if let Some(security_headers) = form.security_headers {
        spec["securityHeaders"] = serde_json::json!(security_headers);
    }
    if let Some(rate) = form.rate_limit_per_second {
        spec["rateLimitPerSecond"] = if rate == 0 {
            serde_json::Value::Null
        } else {
            serde_json::json!(rate)
        };
    }
    if let Some(force_https) = form.force_https {
        spec["forceHttps"] = serde_json::json!(force_https);
    }
    if let Some(burst) = form.rate_limit_burst {
        spec["rateLimitBurst"] = if burst == 0 {
            serde_json::Value::Null
        } else {
            serde_json::json!(burst)
        };
    }
    if let Sometimes::Present(cidrs) = form.allowed_cidrs {
        match cidrs.filter(|cidrs| !cidrs.is_empty()) {
            Some(cidrs) => spec["allowedCidrs"] = serde_json::json!(cidrs),
            None => spec["allowedCidrs"] = serde_json::Value::Null,
        }
    }
    if let Some(limit) = form.max_body_bytes {
        spec["maxBodyBytes"] = if limit == 0 {
            serde_json::Value::Null
        } else {
            serde_json::json!(limit)
        };
    }
    if let Some(paths) = form.blocked_paths {
        if paths.is_empty() {
            spec["blockedPaths"] = serde_json::Value::Null;
        } else {
            spec["blockedPaths"] = serde_json::json!(paths);
        }
    }
    if let Some(sleep_timeout_seconds) = form.sleep_timeout_seconds {
        spec["sleepTimeoutSeconds"] = serde_json::json!(sleep_timeout_seconds);
    }
    if let Some(min_replicas) = form.min_replicas {
        spec["minReplicas"] = serde_json::json!(min_replicas);
    }
    if let Some(max_replicas) = form.max_replicas {
        spec["maxReplicas"] = serde_json::json!(max_replicas);
    }
    if let Some(target_cpu_percent) = form.target_cpu_percent {
        spec["targetCpuPercent"] = serde_json::json!(target_cpu_percent);
    }
    if let Some(false) = form.autoscaling {
        spec["minReplicas"] = serde_json::Value::Null;
        spec["maxReplicas"] = serde_json::Value::Null;
        spec["targetCpuPercent"] = serde_json::Value::Null;
    }
    for (field, key) in [
        (&form.cpu_request, "cpuRequest"),
        (&form.cpu_limit, "cpuLimit"),
        (&form.memory_request, "memoryRequest"),
        (&form.memory_limit, "memoryLimit"),
    ] {
        if let Sometimes::Present(value) = field {
            match value.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
                Some(value) => {
                    if !valid_quantity(value) {
                        return Err(ResponseError::Invalid(format!(
                            "{key} must be a Kubernetes quantity like 250m, 1, or 512Mi"
                        )));
                    }
                    spec[key] = serde_json::json!(value);
                }
                None => spec[key] = serde_json::Value::Null,
            }
        }
    }
    if let Some(health_path) = &form.health_path {
        spec["healthPath"] = serde_json::json!(health_path);
    }
    if let Some(health_initial_delay_seconds) = form.health_initial_delay_seconds {
        spec["healthInitialDelaySeconds"] = serde_json::json!(health_initial_delay_seconds);
    }
    if let Some(health_period_seconds) = form.health_period_seconds {
        spec["healthPeriodSeconds"] = serde_json::json!(health_period_seconds);
    }

    if spec.as_object().is_some_and(|spec| !spec.is_empty()) {
        let target = EnvironmentTarget::for_environment(&environment)
            .await
            .map_err(|error| ResponseError::Cluster(error.to_string()))?;
        let applied_spec = target.spec(&environment.slug).await.unwrap_or_else(|_| json!({}));

        if let Some(env) = &form.env {
            let current = target.variables(&environment.slug).await.unwrap_or_default();
            let mut changes = env
                .iter()
                .map(|(key, value)| (key.clone(), Some(value.clone())))
                .collect::<BTreeMap<_, _>>();
            for key in current.keys() {
                changes.entry(key.clone()).or_insert(None);
            }
            crate::services::config_staging::stage_env(&environment, &current, &changes)
                .await
                .map_err(ResponseError::Cluster)?;
            if let Some(object) = spec.as_object_mut() {
                object.remove("env");
            }
        }

        // Settings that need new pods are staged until the next deploy;
        // operational and edge switches still apply immediately.
        let mut immediate = serde_json::Map::new();
        let mut staged = serde_json::Map::new();
        for (key, value) in spec.as_object().cloned().unwrap_or_default() {
            if crate::services::config_staging::CONFIG_KEYS.contains(&key.as_str()) {
                staged.insert(key, value);
            } else {
                immediate.insert(key, value);
            }
        }

        if !staged.is_empty() {
            crate::services::config_staging::stage_spec(&environment, &applied_spec, &staged)
                .await
                .map_err(ResponseError::Cluster)?;
        }
        if !immediate.is_empty() {
            target
                .update(&environment.slug, serde_json::Value::Object(immediate))
                .await
                .map_err(ResponseError::Cluster)?;
        }
    }

    if let Some(secrets) = &form.secrets {
        let store = EnvironmentSecrets::for_environment(&environment)
            .await
            .map_err(|error| ResponseError::Cluster(error.to_string()))?;
        store
            .apply(&environment.slug, secrets)
            .await
            .map_err(ResponseError::Cluster)?;

        let target = EnvironmentTarget::for_environment(&environment)
            .await
            .map_err(|error| ResponseError::Cluster(error.to_string()))?;
        target
            .restart(&environment.slug)
            .await
            .map_err(ResponseError::Cluster)?;
    }

    Ok(environment)
}

/// Clone from the dashboard, then return to the application.
pub async fn clone_web(environment: Environment, Valid(form): Valid<CloneEnvironment>) -> Response {
    let application_id = environment.application_id;
    let response = clone(environment, Valid(form)).await;

    if !response.status().is_success() {
        return response;
    }

    match crate::models::Application::find_or_fail(application_id).await {
        Ok(application) => Redirect::to(format!("/applications/{}", application.slug)).into_response(),
        Err(_) => Redirect::to("/").into_response(),
    }
}

pub async fn clone(environment: Environment, Valid(form): Valid<CloneEnvironment>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    match clone_environment(environment, form).await {
        Ok(environment) => Json(environment).into_response(),
        Err(ResponseError::Database(error)) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        Err(ResponseError::Cluster(error)) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        Err(ResponseError::Conflict(error)) => (StatusCode::CONFLICT, error).into_response(),
        Err(ResponseError::Invalid(error)) => (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    }
}

async fn clone_environment(source: Environment, form: CloneEnvironment) -> Result<Environment, ResponseError> {
    let application = Application::find_or_fail(source.application_id).await?;

    let conflict = Environment::query()
        .filter(Environment::slug.eq(form.slug.clone()))
        .get()
        .await?
        .into_iter()
        .next();

    if conflict.is_some() {
        return Err(ResponseError::Conflict(format!(
            "environment slug `{}` is already used",
            form.slug
        )));
    }

    let target = EnvironmentTarget::for_application(&application)
        .await
        .map_err(ResponseError::Cluster)?;
    let mut spec = target.spec(&source.slug).await.map_err(ResponseError::Cluster)?;
    let reverb_replicas = match crate::services::reverb::status_for(&source).await {
        Ok(status) if status["enabled"].as_bool() == Some(true) => {
            let replicas = status["replicas"].as_u64().unwrap_or(1) as u32;
            crate::services::reverb::strip_managed_env(&mut spec);
            Some(replicas)
        }
        _ => None,
    };

    let host = form.host.unwrap_or_else(|| default_host(&form.slug));
    spec["hosts"] = serde_json::json!([host]);
    spec["replicas"] = serde_json::json!(1);
    spec["paused"] = serde_json::json!(false);
    spec["deployLocked"] = serde_json::json!(false);
    spec["maintenance"] = serde_json::json!(false);
    if let Some(spec) = spec.as_object_mut() {
        spec.remove("maintenanceMessage");
        spec.remove("canaryImage");
        spec.remove("canaryReplicas");
    }

    let image = spec
        .get("image")
        .and_then(serde_json::Value::as_str)
        .map(ToString::to_string);

    let environment = create!(Environment {
        application_id: application.id,
        name: form.name,
        slug: form.slug.clone(),
        branch: source.branch.clone(),
        status: "active".to_string(),
        settings: Some(
            serde_json::json!({
                "host": host,
                "image": image,
            })
            .to_string(),
        ),
    })
    .await?;

    if let Err(error) = target.apply_spec(&environment.slug, spec).await {
        let _ = environment.delete().await;
        return Err(ResponseError::Cluster(error));
    }

    if let Some(replicas) = reverb_replicas
        && let Err(error) = crate::services::reverb::attach_for(
            &environment,
            crate::services::reverb::AttachInput {
                host: Some(crate::services::reverb::clone_host(&environment.slug)),
                replicas: Some(replicas),
                allowed_origins: None,
            },
        )
        .await
    {
        let _ = target.delete(&environment.slug).await;
        let _ = environment.delete().await;
        return Err(ResponseError::Cluster(error));
    }

    if form.copy_secrets.unwrap_or(false)
        && let Ok(store) = EnvironmentSecrets::for_environment(&environment).await
        && let Ok(values) = store.values(&source.slug).await
        && !values.is_empty()
        && let Err(error) = store.apply(&environment.slug, &values).await
    {
        let _ = environment.delete().await;
        return Err(ResponseError::Cluster(error));
    }

    audit::record(
        "environment.cloned",
        "environment",
        &environment.slug,
        serde_json::json!({ "source": source.slug }),
    )
    .await;

    Ok(environment)
}

#[laravel::query]
pub struct VariablesQuery {
    /// Show real values for sensitive keys; requires manage access.
    reveal: Option<bool>,
}

const MASKED: &str = "••••••••";

fn mask_variables(variables: &BTreeMap<String, String>, reveal: bool) -> BTreeMap<String, String> {
    if reveal {
        return variables.clone();
    }

    variables
        .iter()
        .map(|(key, value)| {
            (
                key.clone(),
                if crate::services::application_export::sensitive_key(key) {
                    MASKED.to_string()
                } else {
                    value.clone()
                },
            )
        })
        .collect()
}

fn mask_pending(pending: &serde_json::Value, reveal: bool) -> serde_json::Value {
    let mut sections = pending.as_object().cloned().unwrap_or_default();

    if let Some(env) = pending.get("env").and_then(serde_json::Value::as_object) {
        sections.insert(
            "env".to_string(),
            serde_json::Value::Object(
                env.iter()
                    .map(|(key, value)| {
                        let value = match value {
                            serde_json::Value::String(value)
                                if !reveal && crate::services::application_export::sensitive_key(key) =>
                            {
                                json!(MASKED)
                            }
                            serde_json::Value::String(value) => {
                                json!(crate::services::secrets_at_rest::open_value(value))
                            }
                            other => other.clone(),
                        };
                        (key.clone(), value)
                    })
                    .collect(),
            ),
        );
    }

    serde_json::Value::Object(sections)
}

fn merge_variable_changes(variables: &BTreeMap<String, String>) -> BTreeMap<String, Option<String>> {
    variables
        .iter()
        .map(|(key, value)| (key.clone(), Some(value.clone())))
        .collect()
}

async fn applied_variables(environment: &Environment) -> Result<BTreeMap<String, String>, Response> {
    let target = EnvironmentTarget::for_environment(environment)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response())?;

    target
        .variables(&environment.slug)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())
}

async fn stage_variables(
    environment: &Environment,
    applied: &BTreeMap<String, String>,
    changes: &BTreeMap<String, Option<String>>,
) -> Result<serde_json::Value, Response> {
    let (secrets, plain) = crate::services::config_staging::split_changes(changes);
    let unavailable = |error: String| (StatusCode::SERVICE_UNAVAILABLE, error).into_response();

    if !secrets.is_empty() {
        let store = EnvironmentSecrets::for_environment(environment)
            .await
            .map_err(|error| unavailable(error.to_string()))?;

        let mut values = BTreeMap::new();
        let mut names = BTreeMap::new();
        for (key, change) in &secrets {
            match change {
                Some(value) => {
                    values.insert(key.clone(), value.clone());
                }
                None => {
                    store.remove(&environment.slug, key).await.map_err(unavailable)?;
                }
            }
            names.insert(key.clone(), true);
        }

        if !values.is_empty() {
            store.apply(&environment.slug, &values).await.map_err(unavailable)?;
        }

        crate::services::config_staging::stage_secret_keys(environment, &names)
            .await
            .map_err(unavailable)?;
    }

    crate::services::config_staging::stage_env(environment, applied, &plain)
        .await
        .map_err(unavailable)
}

pub async fn index_variables(environment: Environment, Query(query): Query<VariablesQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let reveal = query.reveal.unwrap_or(false);
    if reveal && access::require_environment(&environment, Access::Manage).await.is_err() {
        return (StatusCode::FORBIDDEN, "manage access is required to reveal values").into_response();
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.variables(&environment.slug).await {
        Ok(variables) => {
            if reveal {
                audit::record(
                    "environment.variables_revealed",
                    "environment",
                    &environment.slug,
                    json!({}),
                )
                .await;
            }

            variables_response(
                &environment,
                variables,
                crate::services::config_staging::pending(&environment),
                reveal,
            )
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn update_variables(environment: Environment, Valid(form): Valid<VariablesRequest>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    if let Some((key, reason)) = form
        .variables
        .keys()
        .find_map(|key| crate::services::environments::invalid_variable_key(key).map(|reason| (key, reason)))
    {
        return (StatusCode::UNPROCESSABLE_ENTITY, format!("`{key}`: {reason}")).into_response();
    }

    let applied = match applied_variables(&environment).await {
        Ok(applied) => applied,
        Err(response) => return response,
    };

    let changes = merge_variable_changes(&form.variables);

    match stage_variables(&environment, &applied, &changes).await {
        Ok(pending) => variables_response(&environment, applied, pending, false),
        Err(response) => response,
    }
}

#[laravel::query]
pub struct VariablesDiffQuery {
    /// Slug of the environment to compare against.
    #[validate(max_length(255))]
    with: Option<String>,
}

/// Compare two variable maps, returning entries only in the left, only in the
/// right, changed values, and a count of identical keys.
pub(crate) fn variable_diff(left: &BTreeMap<String, String>, right: &BTreeMap<String, String>) -> serde_json::Value {
    let mut only_left = Vec::new();
    let mut only_right = Vec::new();
    let mut changed = Vec::new();
    let mut same_count = 0;

    for (key, value) in left {
        match right.get(key) {
            Some(other) if other == value => same_count += 1,
            Some(other) => changed.push(serde_json::json!({ "key": key, "left": value, "right": other })),
            None => only_left.push(serde_json::json!({ "key": key, "value": value })),
        }
    }
    for (key, value) in right {
        if !left.contains_key(key) {
            only_right.push(serde_json::json!({ "key": key, "value": value }));
        }
    }

    let differences = only_left.len() + only_right.len() + changed.len();

    serde_json::json!({
        "only_left": only_left,
        "only_right": only_right,
        "changed": changed,
        "same_count": same_count,
        "differences": differences,
    })
}

async fn load_comparison(with: &str) -> Result<Environment, Response> {
    let other = Environment::query()
        .filter(Environment::slug.eq(with.to_string()))
        .first()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "environment not found").into_response())?;
    access::require_environment(&other, Access::View).await?;

    Ok(other)
}

/// Compare secret names only; values are never loaded or returned.
pub(crate) fn secret_diff(left: &[String], right: &[String]) -> serde_json::Value {
    let mut only_left = Vec::new();
    let mut only_right = Vec::new();
    let mut same_count = 0;

    for key in left {
        if right.contains(key) {
            same_count += 1;
        } else {
            only_left.push(key.clone());
        }
    }
    for key in right {
        if !left.contains(key) {
            only_right.push(key.clone());
        }
    }

    serde_json::json!({
        "only_left": only_left,
        "only_right": only_right,
        "same_count": same_count,
        "differences": only_left.len() + only_right.len(),
    })
}

async fn secret_keys_for(environment: &Environment) -> Result<Vec<String>, Response> {
    let store = EnvironmentSecrets::for_environment(environment)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response())?;

    store
        .keys(&environment.slug)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())
}

async fn variables_for(environment: &Environment) -> Result<BTreeMap<String, String>, Response> {
    let target = EnvironmentTarget::for_environment(environment)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response())?;

    target
        .variables(&environment.slug)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())
}

/// Compare the environment's variables with another environment's.
pub async fn diff_variables(environment: Environment, Query(query): Query<VariablesDiffQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }
    let Some(with) = query.with.as_deref().map(str::trim).filter(|value| !value.is_empty()) else {
        return (StatusCode::UNPROCESSABLE_ENTITY, "with is required").into_response();
    };
    let other = match load_comparison(with).await {
        Ok(other) => other,
        Err(response) => return response,
    };
    let left = match variables_for(&environment).await {
        Ok(variables) => variables,
        Err(response) => return response,
    };
    let right = match variables_for(&other).await {
        Ok(variables) => variables,
        Err(response) => return response,
    };
    let left_secrets = match secret_keys_for(&environment).await {
        Ok(keys) => keys,
        Err(response) => return response,
    };
    let right_secrets = match secret_keys_for(&other).await {
        Ok(keys) => keys,
        Err(response) => return response,
    };

    let mut diff = variable_diff(&left, &right);
    if let Some(object) = diff.as_object_mut() {
        object.insert("environment".to_string(), serde_json::json!(environment.slug));
        object.insert("with".to_string(), serde_json::json!(other.slug));
        object.insert("secrets".to_string(), secret_diff(&left_secrets, &right_secrets));
    }

    Json(diff).into_response()
}

/// Dashboard page comparing variables with another environment.
pub async fn variables_diff_page(environment: Environment, Query(query): Query<VariablesDiffQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let environments = Environment::query()
        .filter(Environment::application_id.eq(environment.application_id))
        .filter(Environment::id.ne(environment.id))
        .order_by(Environment::slug.asc())
        .get()
        .await
        .unwrap_or_default();

    let with = query.with.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let mut other = None;
    let mut diff = None;

    if let Some(with) = with {
        match load_comparison(with).await {
            Ok(compared) => {
                let left = variables_for(&environment).await;
                let right = variables_for(&compared).await;
                if let (Ok(left), Ok(right)) = (left, right) {
                    let left_secrets = secret_keys_for(&environment).await.unwrap_or_default();
                    let right_secrets = secret_keys_for(&compared).await.unwrap_or_default();
                    let mut value = variable_diff(&left, &right);
                    if let Some(object) = value.as_object_mut() {
                        object.insert("environment".to_string(), serde_json::json!(environment.slug));
                        object.insert("with".to_string(), serde_json::json!(compared.slug));
                        object.insert("secrets".to_string(), secret_diff(&left_secrets, &right_secrets));
                    }
                    diff = Some(value);
                }
                other = Some(compared);
            }
            Err(response) if response.status() == StatusCode::NOT_FOUND => {
                return (StatusCode::NOT_FOUND, "environment not found").into_response();
            }
            Err(response) => return response,
        }
    }

    inertia::render(
        "Environments/VariablesDiff",
        props! {
            environment => environment,
            environments => environments,
            with => with,
            other => other,
            diff => diff
        },
    )
    .into_response()
}

/// Download non-secret variables as a `.env` file.
pub async fn export_variables(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.variables(&environment.slug).await {
        Ok(variables) => {
            let mut response = crate::services::env_file::render(&variables).into_response();
            let headers = response.headers_mut();
            headers.insert(
                "content-type",
                "text/plain; charset=utf-8".parse().expect("valid header"),
            );
            headers.insert(
                "content-disposition",
                format!("attachment; filename=\"{}.env\"", environment.slug)
                    .parse()
                    .expect("valid header"),
            );

            response
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct ImportVariables {
    #[validate(required, max_length(65536))]
    content: String,
}

/// Import from the dashboard, then return to the environment page.
pub async fn import_variables_web(environment: Environment, Valid(form): Valid<ImportVariables>) -> Response {
    let slug = environment.slug.clone();
    let response = import_variables(environment, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

/// Merge a `.env` file's variables into the environment.
pub async fn import_variables(environment: Environment, Valid(form): Valid<ImportVariables>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let variables = match crate::services::env_file::parse(&form.content) {
        Ok(variables) => variables,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    };

    if variables.is_empty() {
        return (StatusCode::UNPROCESSABLE_ENTITY, "no variables found").into_response();
    }

    if let Some((key, reason)) = variables
        .keys()
        .find_map(|key| crate::services::environments::invalid_variable_key(key).map(|reason| (key, reason)))
    {
        return (StatusCode::UNPROCESSABLE_ENTITY, format!("`{key}`: {reason}")).into_response();
    }

    let applied = match applied_variables(&environment).await {
        Ok(applied) => applied,
        Err(response) => return response,
    };

    let changes = merge_variable_changes(&variables);

    match stage_variables(&environment, &applied, &changes).await {
        Ok(pending) => variables_response(&environment, applied, pending, false),
        Err(response) => response,
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct AddVariable {
    #[validate(required, max_length(255))]
    key: String,
    #[validate(max_length(4096))]
    value: String,
}

/// Add or replace one variable from the dashboard.
pub async fn add_variable_web(environment: Environment, Valid(form): Valid<AddVariable>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    if let Some(reason) = crate::services::environments::invalid_variable_key(&form.key) {
        return (StatusCode::UNPROCESSABLE_ENTITY, reason).into_response();
    }

    let applied = match applied_variables(&environment).await {
        Ok(applied) => applied,
        Err(response) => return response,
    };
    let changes = BTreeMap::from([(form.key, Some(form.value))]);

    if let Err(response) = stage_variables(&environment, &applied, &changes).await {
        return response;
    }

    Redirect::to(format!("/environments/{}", environment.slug)).into_response()
}

/// Remove one variable from the dashboard.
pub async fn destroy_variable_web(environment: Environment, Params(KeyParams { key }): Params<KeyParams>) -> Response {
    if let Some(reason) = crate::services::environments::invalid_variable_key(&key) {
        return (StatusCode::UNPROCESSABLE_ENTITY, reason).into_response();
    }

    let applied = match applied_variables(&environment).await {
        Ok(applied) => applied,
        Err(response) => return response,
    };
    let changes = BTreeMap::from([(key, None)]);

    if let Err(response) = stage_variables(&environment, &applied, &changes).await {
        return response;
    }

    Redirect::to(format!("/environments/{}", environment.slug)).into_response()
}

pub async fn destroy_variable(environment: Environment, Params(params): Params<KeyParams>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let key = params.key;
    if let Some(reason) = crate::services::environments::invalid_variable_key(&key) {
        return (StatusCode::UNPROCESSABLE_ENTITY, reason).into_response();
    }

    let applied = match applied_variables(&environment).await {
        Ok(applied) => applied,
        Err(response) => return response,
    };
    let changes = BTreeMap::from([(key, None)]);

    match stage_variables(&environment, &applied, &changes).await {
        Ok(pending) => variables_response(&environment, applied, pending, false),
        Err(response) => response,
    }
}

fn variables_response(
    environment: &Environment,
    variables: BTreeMap<String, String>,
    pending: serde_json::Value,
    reveal: bool,
) -> Response {
    let effective = crate::services::config_staging::effective_env(&variables, &pending);
    let masked = variables
        .keys()
        .filter(|key| crate::services::application_export::sensitive_key(key))
        .cloned()
        .collect::<Vec<_>>();

    Json(serde_json::json!({
        "environment": environment.slug,
        "variables": mask_variables(&variables, reveal),
        "effective": mask_variables(&effective, reveal),
        "pending": mask_pending(&pending, reveal),
        "summary": crate::services::config_staging::summary(&pending),
        "revealed": reveal,
        "masked_keys": masked,
        "pending_secrets": crate::services::config_staging::pending_secrets(&pending)
            .into_iter()
            .collect::<Vec<_>>(),
    }))
    .into_response()
}

/// Staged configuration waiting for the next deployment.
pub async fn pending_changes(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let pending = crate::services::config_staging::pending(&environment);
    Json(json!({
        "environment": environment.slug,
        "pending": mask_pending(&pending, false),
        "summary": crate::services::config_staging::summary(&pending),
    }))
    .into_response()
}

/// Drop every staged change.
pub async fn discard_pending(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    if let Err(error) = crate::services::config_staging::clear(&environment).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        "environment.pending_discarded",
        "environment",
        &environment.slug,
        json!({}),
    )
    .await;

    Json(json!({ "environment": environment.slug, "discarded": true })).into_response()
}

/// Move sensitive spec values into the environment's Kubernetes Secret.
pub async fn promote_secrets(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Manage).await {
        return response;
    }

    let applied = match applied_variables(&environment).await {
        Ok(applied) => applied,
        Err(response) => return response,
    };
    let secrets = applied
        .iter()
        .filter(|(key, _)| crate::services::application_export::sensitive_key(key))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<BTreeMap<_, _>>();

    if secrets.is_empty() {
        return Json(json!({
            "environment": environment.slug,
            "promoted": [],
            "pending": false,
        }))
        .into_response();
    }

    let store = match EnvironmentSecrets::for_environment(&environment).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    if let Err(error) = store.apply(&environment.slug, &secrets).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    // Stage the removal from the spec and mark the keys as Secret-backed; do
    // not go through `stage_variables`, which would treat the null as a
    // request to delete the Secret value we just wrote.
    let changes = crate::services::config_staging::promote_changes(&applied);
    if let Err(error) = crate::services::config_staging::stage_env(&environment, &applied, &changes).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }
    let names = changes
        .keys()
        .map(|key| (key.clone(), true))
        .collect::<BTreeMap<_, _>>();
    if let Err(error) = crate::services::config_staging::stage_secret_keys(&environment, &names).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    let promoted = secrets.keys().cloned().collect::<Vec<_>>();
    audit::record(
        "environment.secrets_promoted",
        "environment",
        &environment.slug,
        json!({ "keys": promoted }),
    )
    .await;

    Json(json!({
        "environment": environment.slug,
        "promoted": promoted,
        "pending": true,
    }))
    .into_response()
}

pub async fn promote_secrets_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = promote_secrets(environment).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn discard_pending_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = discard_pending(environment).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct SecretsRequest {
    secrets: BTreeMap<String, String>,
}

fn invalid_secret_key(secrets: &BTreeMap<String, String>) -> Option<(String, &'static str)> {
    secrets.iter().find_map(|(key, _)| {
        crate::services::environments::invalid_variable_key(key).map(|reason| (key.clone(), reason))
    })
}

fn secrets_response(environment: &Environment, keys: Vec<String>) -> Response {
    Json(serde_json::json!({
        "environment": environment.slug,
        "keys": keys,
    }))
    .into_response()
}

pub async fn index_secrets(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let store = match EnvironmentSecrets::for_environment(&environment).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match store.keys(&environment.slug).await {
        Ok(keys) => secrets_response(&environment, keys),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn update_secrets(environment: Environment, Valid(form): Valid<SecretsRequest>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    if let Some((key, reason)) = invalid_secret_key(&form.secrets) {
        return (StatusCode::UNPROCESSABLE_ENTITY, format!("`{key}`: {reason}")).into_response();
    }

    let store = match EnvironmentSecrets::for_environment(&environment).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = store.apply(&environment.slug, &form.secrets).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = target.restart(&environment.slug).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        "environment.secrets_updated",
        "environment",
        &environment.slug,
        serde_json::json!({ "keys": form.secrets.keys().collect::<Vec<_>>() }),
    )
    .await;

    match store.keys(&environment.slug).await {
        Ok(keys) => secrets_response(&environment, keys),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn destroy_secret(environment: Environment, Params(params): Params<KeyParams>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let key = params.key;
    if let Some(reason) = crate::services::environments::invalid_variable_key(&key) {
        return (StatusCode::UNPROCESSABLE_ENTITY, reason).into_response();
    }

    let store = match EnvironmentSecrets::for_environment(&environment).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = store.remove(&environment.slug, &key).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = target.restart(&environment.slug).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        "environment.secret_removed",
        "environment",
        &environment.slug,
        serde_json::json!({ "key": key }),
    )
    .await;

    match store.keys(&environment.slug).await {
        Ok(keys) => secrets_response(&environment, keys),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn status(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    let spec = match target.spec(&environment.slug).await {
        Ok(spec) => spec,
        Err(error) => return (StatusCode::NOT_FOUND, error).into_response(),
    };

    let deployment = match target.deployment_status(&environment.slug).await {
        Ok(status) => status,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let mut resources = Vec::new();

    if let Some(names) = spec.get("resources").and_then(serde_json::Value::as_array)
        && let Ok(resource_target) = crate::services::clusters::for_environment(&environment).await
    {
        let resource_reader = ResourceTarget::with_client(resource_target.client, resource_target.namespace);
        for name in names.iter().filter_map(serde_json::Value::as_str) {
            for (kind, plural) in [("Database", "databases"), ("Cache", "caches"), ("Queue", "queues")] {
                if let Ok(Some(resource)) = resource_reader.get(kind, plural, name).await {
                    resources.push(serde_json::json!({
                        "kind": kind,
                        "name": name,
                        "ready": resource
                            .pointer("/status/ready")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false),
                        "status": resource.get("status").cloned().unwrap_or(serde_json::Value::Null),
                    }));
                }
            }
        }
    }

    let resources_ready = resources
        .iter()
        .all(|resource| resource.get("ready").and_then(serde_json::Value::as_bool) == Some(true));
    let schedule_wake_times = crate::services::environments::schedule_wake_times_from_spec(&spec);
    let schedule_wake_count = schedule_wake_times.len();
    let schedule_next_wake_at =
        crate::services::environments::schedule_next_wake_at_from_spec(&spec, laravel::now().timestamp().as_second());
    let deployment_ready = deployment
        .get("ready")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);

    Json(serde_json::json!({
        "environment": environment.slug,
        "ready": deployment_ready && resources_ready,
        "hosts": spec.get("hosts").cloned().unwrap_or_else(|| serde_json::json!([])),
        "url": spec.pointer("/hosts/0").cloned().unwrap_or(serde_json::Value::Null),
        "replicas": {
            "desired": spec.get("replicas").and_then(serde_json::Value::as_u64).unwrap_or(1),
            "scale_to_zero": spec.get("scaleToZero").and_then(serde_json::Value::as_bool).unwrap_or(false),
        },
        "schedule_wake_times": schedule_wake_times,
        "schedule_wake_count": schedule_wake_count,
        "schedule_next_wake_at": schedule_next_wake_at,
        "deployment": deployment,
        "resources": resources,
    }))
    .into_response()
}

#[laravel::query]
pub struct HealthQuery {
    #[default = 24]
    #[validate(min_value(1), max_value(720))]
    hours: u32,
}

pub async fn health_history(environment: Environment, Query(query): Query<HealthQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    match crate::services::environment_health::history(&environment.slug, query.hours).await {
        Ok(history) => Json(history).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Download readiness samples for one environment as CSV.
pub async fn health_export(environment: Environment, Query(query): Query<HealthQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    match crate::services::environment_health::history_csv(&environment.slug, query.hours).await {
        Ok(csv) => crate::services::exports::csv_download(csv, &format!("{}-health.csv", environment.slug)),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Download Kubernetes events for one environment as CSV.
pub async fn events_export(environment: Environment, Query(query): Query<EventQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }
    let target = match environment_events(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let events = match target.list(&environment.slug, query.limit as usize).await {
        Ok(events) => events,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let mut csv = String::from("name,type,reason,message,count,involved_kind,involved_name,first_seen,last_seen\n");
    for event in events {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            crate::services::exports::csv_field(event["name"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(event["type"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(event["reason"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(event["message"].as_str().unwrap_or_default()),
            event["count"].as_u64().unwrap_or(0),
            crate::services::exports::csv_field(event["involved_kind"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(event["involved_name"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(event["first_seen"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(event["last_seen"].as_str().unwrap_or_default()),
        ));
    }

    crate::services::exports::csv_download(csv, &format!("{}-events.csv", environment.slug))
}

/// Sample every environment's readiness now.
pub async fn sample_health() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::services::environment_health::sample().await {
        Ok(sampled) => Json(json!({ "sampled": sampled })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn restart(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.restart(&environment.slug).await {
        Ok(()) => Json(serde_json::json!({ "status": "restarting", "environment": environment.slug })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::query]
pub struct PurgeCacheQuery {
    /// Purge only entries carrying this tag instead of the whole host.
    tag: Option<String>,
    /// Purge one URL (path and query) instead of the whole host.
    path: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct PurgeCacheForm {
    #[validate(max_length(64))]
    tag: Option<String>,
    #[validate(max_length(512))]
    path: Option<String>,
}

async fn request_purge(environment: Environment, tag: Option<&str>, path: Option<&str>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    if tag.is_some() && path.is_some() {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "pass either a tag or a path, not both",
        )
            .into_response();
    }

    if let Some(tag) = tag
        && !valid_cache_tag(tag)
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "tag may contain only letters, digits, '-', '_', '.', ':' and must be 1-64 characters",
        )
            .into_response();
    }

    if let Some(path) = path
        && !valid_cache_path(path)
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "path must start with '/', stay under 512 characters, and contain no whitespace",
        )
            .into_response();
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.purge_cache(&environment.slug, tag, path).await {
        Ok(()) => Json(json!({
            "purged": true,
            "environment": environment.slug,
            "tag": tag,
            "path": path,
        }))
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Purge the gateway's cached responses for an environment.
pub async fn purge_cache(environment: Environment, Query(query): Query<PurgeCacheQuery>) -> Response {
    let tag = query.tag.as_deref().map(str::trim).filter(|tag| !tag.is_empty());
    let path = query.path.as_deref().map(str::trim).filter(|path| !path.is_empty());
    request_purge(environment, tag, path).await
}

pub async fn purge_cache_web(environment: Environment, Valid(form): Valid<PurgeCacheForm>) -> Response {
    let tag = form.tag.as_deref().map(str::trim).filter(|tag| !tag.is_empty());
    let path = form.path.as_deref().map(str::trim).filter(|path| !path.is_empty());
    let slug = environment.slug.clone();
    let response = request_purge(environment, tag, path).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

/// Run the environment's schedule:run command as a one-off Job.
pub async fn run_scheduler(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let spec = match target.spec(&environment.slug).await {
        Ok(spec) => spec,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let commands = match CommandTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    let application = match Application::find_or_fail(environment.application_id).await {
        Ok(application) => application,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let command = crate::services::runtime_commands::scheduler_run_command(&application.runtime, &spec);

    match commands.run(&environment.slug, &spec, &command).await {
        Ok(job) => {
            audit::record(
                "scheduler.ran",
                "environment",
                &environment.slug,
                json!({ "command": command, "job": job }),
            )
            .await;

            Json(json!({ "status": "queued", "job": job, "command": command })).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Run the scheduler from the dashboard, then return to the environment.
pub async fn run_scheduler_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = run_scheduler(environment).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

/// Delete from the dashboard, then return to the application.
pub async fn destroy_web(environment: Environment) -> Response {
    let application_id = environment.application_id;
    let response = destroy(environment).await;

    if !response.status().is_success() {
        return response;
    }

    match crate::models::Application::find_or_fail(application_id).await {
        Ok(application) => Redirect::to(format!("/applications/{}", application.slug)).into_response(),
        Err(_) => Redirect::to("/").into_response(),
    }
}

pub async fn destroy(environment: Environment) -> Response {
    let name = environment.slug.clone();

    if let Err(response) = access::require_environment(&environment, Access::Manage).await {
        return response;
    }

    if let Ok(target) = EnvironmentTarget::for_environment(&environment).await
        && let Err(error) = target.delete(&name).await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    let _ = crate::services::deploy_hooks::delete_for(environment.id).await;

    if let Ok(commands) = crate::services::commands::CommandTarget::for_environment(&environment).await {
        let _ = commands.delete_for(&name).await;
    }

    if let Ok(store) = EnvironmentSecrets::for_environment(&environment).await {
        let _ = store.delete(&name).await;
    }

    if let Ok(domains) = Domain::query()
        .filter(Domain::environment_id.eq(environment.id))
        .get()
        .await
    {
        for domain in domains {
            if let Err(error) = crate::services::certificates::remove(&domain.hostname).await {
                tracing::warn!(%error, hostname = %domain.hostname, "certificate removal failed");
            }
        }
    }

    // The Reverb CR is not owned by the Environment, so delete it explicitly.
    // The hourly orphan sweep catches anything left behind by a failed call.
    let _ = crate::services::reverb::remove_for(&environment).await;

    if let Err(error) = environment.delete().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    StatusCode::NO_CONTENT.into_response()
}

fn valid_quantity(value: &str) -> bool {
    let suffix_len = value.len()
        - value
            .trim_end_matches(|character: char| character.is_ascii_alphabetic())
            .len();
    let (number, suffix) = value.split_at(value.len() - suffix_len);

    !number.is_empty()
        && number.parse::<f64>().is_ok_and(|number| number > 0.0)
        && matches!(suffix, "" | "m" | "M" | "G" | "Mi" | "Gi")
}

fn check_quantities(values: &[(&str, Option<&str>)]) -> Result<(), ResponseError> {
    for (name, value) in values {
        if let Some(value) = value {
            let value = value.trim();
            if !valid_quantity(value) {
                return Err(ResponseError::Invalid(format!(
                    "{name} must be a Kubernetes quantity like 250m, 1, or 512Mi"
                )));
            }
        }
    }

    Ok(())
}

enum ResponseError {
    Database(laravel::Error),
    Cluster(String),
    Conflict(String),
    Invalid(String),
}

impl From<laravel::Error> for ResponseError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

async fn create_environment(application: Application, form: StoreEnvironment) -> Result<Environment, ResponseError> {
    check_quantities(&[
        ("cpu_request", form.cpu_request.as_deref()),
        ("cpu_limit", form.cpu_limit.as_deref()),
        ("memory_request", form.memory_request.as_deref()),
        ("memory_limit", form.memory_limit.as_deref()),
    ])?;

    quotas::enforce_environments(&application)
        .await
        .map_err(ResponseError::Conflict)?;

    let conflict = Environment::query()
        .filter(Environment::slug.eq(form.slug.clone()))
        .get()
        .await?
        .into_iter()
        .find(|environment| environment.application_id != application.id);

    if conflict.is_some() {
        return Err(ResponseError::Conflict(format!(
            "environment slug `{}` is already used by another application",
            form.slug
        )));
    }

    let host = form.host.clone().unwrap_or_else(|| default_host(&form.slug));
    let image = form.image.clone();
    let (default_health_delay, default_health_period) = runtime_health_defaults(&application.runtime);
    let default_scheduler_command = crate::services::runtime_commands::scheduler_command(&application.runtime);
    let mut environment_env = crate::services::environments::runtime_env_defaults(&application.runtime, &host);
    if let Some(env) = &form.env {
        environment_env.extend(env.clone());
    }
    let mut environment_secrets = form.secrets.clone().unwrap_or_default();
    let has_key = environment_env
        .get("APP_KEY")
        .is_some_and(|value| !value.trim().is_empty())
        || environment_secrets
            .get("APP_KEY")
            .is_some_and(|value| !value.trim().is_empty());
    if !has_key {
        environment_secrets.insert("APP_KEY".to_string(), crate::services::environments::generate_app_key());
    }

    let environment = create!(Environment {
        application_id: application.id,
        name: form.name,
        slug: form.slug.clone(),
        branch: form.branch.clone(),
        status: "active".to_string(),
        settings: Some(
            serde_json::json!({
                "host": host,
                "image": image,
                "requireImageDigest": form.require_image_digest.unwrap_or(false),
            })
            .to_string(),
        ),
    })
    .await?;

    let target = EnvironmentTarget::for_environment(&environment)
        .await
        .map_err(|error| ResponseError::Cluster(error.to_string()))?;
    let organization = crate::models::Organization::find_or_fail(application.organization_id)
        .await
        .map_err(ResponseError::Database)?;
    // The CR references the organization's shared secret in its own namespace.
    if let Ok(scope) = crate::services::clusters::ResourceScope::for_application(&application).await {
        let _ = crate::services::secrets::copy_org_secret(&organization.slug, &scope).await;
    }

    if !environment_secrets.is_empty() {
        let store = EnvironmentSecrets::for_environment(&environment)
            .await
            .map_err(|error| ResponseError::Cluster(error.to_string()))?;
        if let Err(error) = store.apply(&environment.slug, &environment_secrets).await {
            let _ = environment.delete().await;
            return Err(ResponseError::Cluster(error));
        }
    }

    if let Err(error) = target
        .apply(EnvironmentInput {
            name: &environment.slug,
            application: &application.slug,
            organization: Some(&organization.slug),
            branch: &environment.branch,
            host: &host,
            image: image.as_deref(),
            env: Some(&environment_env),
            resources: form.resources.as_deref(),
            scheduler: form.scheduler,
            scheduler_command: form
                .scheduler_command
                .as_deref()
                .or(default_scheduler_command.as_deref()),
            deploy_command: form.deploy_command.as_deref(),
            post_deploy_command: form.post_deploy_command.as_deref(),
            awake_start_utc: form.awake_start_utc.as_deref(),
            awake_end_utc: form.awake_end_utc.as_deref(),
            health_path: form.health_path.as_deref(),
            health_initial_delay_seconds: form.health_initial_delay_seconds.or(default_health_delay),
            health_period_seconds: form.health_period_seconds.or(default_health_period),
            cpu_request: form.cpu_request.as_deref(),
            cpu_limit: form.cpu_limit.as_deref(),
            memory_request: form.memory_request.as_deref(),
            memory_limit: form.memory_limit.as_deref(),
        })
        .await
    {
        let _ = environment.delete().await;
        return Err(ResponseError::Cluster(error));
    }

    Ok(environment)
}

#[laravel::input]
#[validate(anyone)]
pub struct ProtectEnvironment {
    #[validate(required, max_length(64))]
    username: String,
    #[validate(required, min_length(6), max_length(128))]
    password: String,
}

/// Protect from the dashboard, then return to the environment page.
pub async fn protect_web(environment: Environment, Valid(form): Valid<ProtectEnvironment>) -> Response {
    let slug = environment.slug.clone();
    let response = protect(environment, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn unprotect_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = unprotect(environment).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

/// Require HTTP Basic auth for every host of this environment.
pub async fn protect(environment: Environment, Valid(form): Valid<ProtectEnvironment>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Manage).await {
        return response;
    }

    let store = match EnvironmentSecrets::for_environment(&environment).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = store
        .apply_basic_auth(&environment.slug, &form.username, &form.password)
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    let secret = format!("{}-basic-auth", environment.slug);
    match target
        .update(&environment.slug, json!({ "basicAuthSecret": secret }))
        .await
    {
        Ok(()) => Json(json!({
            "protected": true,
            "username": form.username,
            "secret": secret,
        }))
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn unprotect(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Manage).await {
        return response;
    }

    let store = match EnvironmentSecrets::for_environment(&environment).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = store.delete_basic_auth(&environment.slug).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target
        .update(&environment.slug, json!({ "basicAuthSecret": null }))
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct RegistryCredentials {
    /// Registry host, e.g. `ghcr.io` or `registry.example.com:5000`.
    #[validate(required, max_length(255))]
    server: String,
    #[validate(required, max_length(128))]
    username: String,
    #[validate(required, max_length(512))]
    password: String,
}

/// Store registry credentials from the dashboard, then return to the page.
pub async fn set_registry_web(environment: Environment, Valid(form): Valid<RegistryCredentials>) -> Response {
    let slug = environment.slug.clone();
    let response = set_registry(environment, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn clear_registry_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = clear_registry(environment).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

/// Attach docker-registry credentials so the environment can pull a private image.
pub async fn set_registry(environment: Environment, Valid(form): Valid<RegistryCredentials>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Manage).await {
        return response;
    }

    let server = form.server.trim().to_string();
    if !valid_registry_server(&server) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "server must be a registry host").into_response();
    }

    let store = match EnvironmentSecrets::for_environment(&environment).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = store
        .apply_registry(&environment.slug, &server, &form.username, &form.password)
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    let secret = format!("{}-registry", environment.slug);
    if let Err(error) = target
        .update(&environment.slug, json!({ "imagePullSecrets": [secret] }))
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        "environment.registry_credentials_set",
        "environment",
        &environment.slug,
        json!({ "server": server, "username": form.username }),
    )
    .await;

    Json(json!({ "server": server, "secret": secret })).into_response()
}

#[laravel::input]
#[validate(anyone)]
pub struct EcrRegistryCredentials {
    /// AWS region of the registry, e.g. `us-east-1`.
    #[validate(required, max_length(64))]
    region: String,
    /// Registry host, e.g. `123456789012.dkr.ecr.us-east-1.amazonaws.com`.
    #[validate(required, max_length(255))]
    server: String,
    #[validate(required, max_length(128))]
    access_key_id: String,
    #[validate(required, max_length(512))]
    secret_access_key: String,
    /// Temporary session token, for assumed roles.
    #[validate(max_length(2048))]
    session_token: Option<String>,
}

/// Attach ECR credentials and fetch the first temporary token.
pub async fn set_registry_ecr(environment: Environment, Valid(form): Valid<EcrRegistryCredentials>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Manage).await {
        return response;
    }

    let region = form.region.trim().to_string();
    if !valid_region(&region) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "region must be an AWS region name").into_response();
    }

    let server = form.server.trim().to_string();
    if !valid_registry_server(&server) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "server must be a registry host").into_response();
    }

    let token = match crate::services::ecr::fetch_token(
        &region,
        form.access_key_id.trim(),
        form.secret_access_key.trim(),
        form.session_token.as_deref(),
    )
    .await
    {
        Ok(token) => token,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };

    let store = match EnvironmentSecrets::for_environment(&environment).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = store
        .apply_registry(&environment.slug, &server, &token.username, &token.password)
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    if let Err(error) = store
        .apply_ecr(
            &environment.slug,
            &server,
            &region,
            form.access_key_id.trim(),
            form.secret_access_key.trim(),
            form.session_token.as_deref(),
            token.expires_at,
        )
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    let secret = format!("{}-registry", environment.slug);
    if let Err(error) = target
        .update(&environment.slug, json!({ "imagePullSecrets": [secret] }))
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        "environment.registry_ecr_set",
        "environment",
        &environment.slug,
        json!({ "server": server, "region": region, "expires_at": token.expires_at }),
    )
    .await;

    Json(json!({
        "server": server,
        "region": region,
        "secret": secret,
        "expires_at": token.expires_at,
    }))
    .into_response()
}

/// An AWS region is lowercase letters, digits, and hyphens.
fn valid_region(region: &str) -> bool {
    !region.is_empty()
        && region.len() <= 63
        && region
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-')
}

/// A registry host is `host` or `host:port`, without a scheme or path.
fn valid_registry_server(server: &str) -> bool {
    !server.is_empty() && !server.contains(char::is_whitespace) && !server.contains("://") && !server.contains('/')
}

/// Remove the environment's registry credentials.
pub async fn clear_registry(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Manage).await {
        return response;
    }

    let store = match EnvironmentSecrets::for_environment(&environment).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = store.delete_registry(&environment.slug).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    if let Err(error) = store.delete_ecr(&environment.slug).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = target
        .update(&environment.slug, json!({ "imagePullSecrets": null }))
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        "environment.registry_credentials_cleared",
        "environment",
        &environment.slug,
        json!({}),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

pub async fn pause(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = target
        .update(&environment.slug, serde_json::json!({ "paused": true }))
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        "environment.paused",
        "environment",
        &environment.slug,
        serde_json::json!({}),
    )
    .await;

    Json(serde_json::json!({ "environment": environment.slug, "paused": true })).into_response()
}

pub async fn resume(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = target
        .update(&environment.slug, serde_json::json!({ "paused": false }))
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        "environment.resumed",
        "environment",
        &environment.slug,
        serde_json::json!({}),
    )
    .await;

    Json(serde_json::json!({ "environment": environment.slug, "paused": false })).into_response()
}

pub async fn pause_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = pause(environment).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn resume_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = resume(environment).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn lock(environment: Environment) -> Response {
    set_deploy_locked(environment, true).await
}

pub async fn unlock(environment: Environment) -> Response {
    set_deploy_locked(environment, false).await
}

async fn set_deploy_locked(environment: Environment, locked: bool) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    if let Err(error) = target
        .update(&environment.slug, serde_json::json!({ "deployLocked": locked }))
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        if locked {
            "environment.locked"
        } else {
            "environment.unlocked"
        },
        "environment",
        &environment.slug,
        serde_json::json!({}),
    )
    .await;

    Json(serde_json::json!({ "environment": environment.slug, "deploy_locked": locked })).into_response()
}

pub async fn lock_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = lock(environment).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn unlock_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = unlock(environment).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

/// Alert application owners when environments stay unready.
pub async fn health_alerts() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::services::environment_health::send_alerts().await {
        Ok(sent) => Json(serde_json::json!({ "sent": sent })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn diffs_variables_by_presence_and_value() {
        let left = map(&[("SHARED", "1"), ("LEFT_ONLY", "a"), ("CHANGED", "old")]);
        let right = map(&[("SHARED", "1"), ("RIGHT_ONLY", "b"), ("CHANGED", "new")]);
        let diff = variable_diff(&left, &right);

        assert_eq!(diff["same_count"], 1);
        assert_eq!(diff["differences"], 3);
        assert_eq!(diff["only_left"][0]["key"], "LEFT_ONLY");
        assert_eq!(diff["only_right"][0]["key"], "RIGHT_ONLY");
        assert_eq!(diff["changed"][0]["left"], "old");
        assert_eq!(diff["changed"][0]["right"], "new");
    }

    #[test]
    fn merges_variables_without_staging_removals() {
        let applied = map(&[("APP_ENV", "production"), ("OLD", "1")]);
        let changes = merge_variable_changes(&map(&[("NEW", "2")]));
        let patch = crate::services::config_staging::stage(serde_json::json!({}), &applied, &changes);

        assert_eq!(patch, serde_json::json!({ "env": { "NEW": "2" } }));
    }

    #[test]
    fn accepts_only_registry_hosts_as_servers() {
        assert!(valid_registry_server("ghcr.io"));
        assert!(valid_registry_server("registry.example.com:5000"));
        assert!(!valid_registry_server("https://ghcr.io"));
        assert!(!valid_registry_server("ghcr.io/owner"));
        assert!(!valid_registry_server("ghcr io"));
        assert!(!valid_registry_server(""));
    }

    #[test]
    fn accepts_only_aws_region_names() {
        assert!(valid_region("us-east-1"));
        assert!(valid_region("eu-west-3"));
        assert!(valid_region("ap-southeast-2"));
        assert!(!valid_region("US-EAST-1"));
        assert!(!valid_region("us_east_1"));
        assert!(!valid_region(""));
    }

    #[test]
    fn compares_secret_names_without_values() {
        let left = vec!["API_TOKEN".to_string(), "SHARED".to_string()];
        let right = vec!["SHARED".to_string(), "STRIPE_KEY".to_string()];
        let diff = secret_diff(&left, &right);

        assert_eq!(diff["same_count"], 1);
        assert_eq!(diff["differences"], 2);
        assert_eq!(diff["only_left"][0], "API_TOKEN");
        assert_eq!(diff["only_right"][0], "STRIPE_KEY");
    }

    #[test]
    fn masks_sensitive_values_unless_revealed() {
        let variables = map(&[("APP_KEY", "base64:secret"), ("APP_ENV", "production")]);

        let masked = mask_variables(&variables, false);
        assert_eq!(masked.get("APP_KEY").map(String::as_str), Some(MASKED));
        assert_eq!(masked.get("APP_ENV").map(String::as_str), Some("production"));

        assert_eq!(mask_variables(&variables, true), variables);
    }

    #[test]
    fn masks_pending_sensitive_values_and_keeps_other_sections() {
        let pending = serde_json::json!({
            "env": { "DB_PASSWORD": "hunter2", "APP_ENV": "staging" },
            "hosts": ["app.local", "new.local"],
        });
        let masked = mask_pending(&pending, false);

        assert_eq!(masked["env"]["DB_PASSWORD"], MASKED);
        assert_eq!(masked["env"]["APP_ENV"], "staging");
        assert_eq!(masked["hosts"][1], "new.local");
        assert_eq!(mask_pending(&pending, true)["env"]["DB_PASSWORD"], "hunter2");
    }

    #[test]
    fn identical_maps_have_no_differences() {
        let left = map(&[("A", "1"), ("B", "2")]);
        let diff = variable_diff(&left, &left);

        assert_eq!(diff["same_count"], 2);
        assert_eq!(diff["differences"], 0);
    }
}
