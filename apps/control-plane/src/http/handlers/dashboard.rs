use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;

use k8s_openapi::api::core::v1::Secret;
use kube::api::Api;

use crate::models::{
    Application, AuditCheckpoint, AuditLog, AuditSubscription, Bucket, CacheStatSample, Deployment, Environment,
    Membership, Organization, OrganizationRole, Preview, QueueAlertState, QueueDepthSample, ResourceGrant, User,
};
use crate::services::environments::EnvironmentTarget;
use crate::services::logs::PodLogs;
use crate::services::{access, autoscale};

/// Restore a backup over its database, then return to the backups page.
pub async fn restore_backup(Params((database, backup)): Params<(String, String)>) -> Response {
    let scope = match resource_scope("Database", "databases", &database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let target = scope.backups();

    match target.restore(&database, &backup, None).await {
        Ok(_) => Redirect::to(format!("/databases/{database}/backups")).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

/// Resolve the cluster and namespace that hold a managed resource.
async fn resource_scope(
    kind: &str,
    plural: &str,
    name: &str,
) -> Result<crate::services::clusters::ResourceScope, Response> {
    match crate::services::clusters::ResourceScope::locate(kind, plural, name).await {
        Ok(Some(scope)) => Ok(scope),
        Ok(None) => Err((StatusCode::NOT_FOUND, format!("{} not found", kind.to_lowercase())).into_response()),
        Err(error) => Err((StatusCode::SERVICE_UNAVAILABLE, error).into_response()),
    }
}

pub async fn index() -> laravel::Result<Page> {
    let applications = Application::query().order_by(Application::name.asc()).get().await?;
    let allowed = crate::services::access::member_organization_ids().await?;
    let mut visible = Vec::new();

    for application in applications {
        if let Some(organizations) = &allowed
            && !organizations.contains(&application.organization_id)
        {
            continue;
        }
        if crate::services::access::can_view_application(&application).await? {
            visible.push(application);
        }
    }

    let applications = visible;
    let pending_approvals = crate::http::handlers::approvals::pending_count().await;

    let usage = crate::services::api_usage::report(1, None, None, None, None, None)
        .await
        .unwrap_or(crate::services::api_usage::ApiUsageReport {
            days: 1,
            requests: 0,
            tokens_used: 0,
            price_micros_per_1k_requests: crate::services::api_usage::price_micros_per_1k_requests(),
            cost_micros: 0,
            tokens: Vec::new(),
            clients: Vec::new(),
        });
    let spikes = crate::services::api_usage::spikes().await.unwrap_or_default().len();
    let agent_requests = usage
        .tokens
        .iter()
        .filter(|token| token.actor == "agent")
        .map(|token| token.requests)
        .sum::<i64>();
    let top_client = usage.clients.first().map(|client| client.client.clone());
    let fleet = serde_json::json!({
        "requests_24h": usage.requests,
        "agent_requests": agent_requests,
        "human_requests": (usage.requests - agent_requests).max(0),
        "tokens_used": usage.tokens_used,
        "top_client": top_client,
        "spikes": spikes,
    });

    Ok(inertia::render(
        "Dashboard",
        props! { applications, pending_approvals, fleet },
    ))
}

async fn bucket_credentials_ready(secrets: Option<&Api<Secret>>, name: &str) -> bool {
    let Some(secrets) = secrets else {
        return false;
    };
    let Ok(Some(secret)) = secrets.get_opt(&format!("{name}-env")).await else {
        return false;
    };
    let Some(data) = secret.data.as_ref() else {
        return false;
    };
    let present = |key: &str| data.get(key).map(|value| !value.0.is_empty()).unwrap_or(false);

    present("AWS_ACCESS_KEY_ID") && present("AWS_SECRET_ACCESS_KEY")
}

/// Managed databases, caches, and queues for one application.
pub async fn application_resources(application: Application) -> Page {
    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(_) => {
            return inertia::render(
                "Applications/Resources",
                props! { application => application, databases => Vec::<serde_json::Value>::new(), caches => Vec::<serde_json::Value>::new(), queues => Vec::<serde_json::Value>::new() },
            );
        }
    };
    let target = scope.resources();

    let databases = target
        .list("Database", "databases", &application.slug)
        .await
        .unwrap_or_default();
    let caches = target
        .list("Cache", "caches", &application.slug)
        .await
        .unwrap_or_default();
    let queues = target
        .list("Queue", "queues", &application.slug)
        .await
        .unwrap_or_default();
    let buckets = Bucket::query()
        .filter(Bucket::application_id.eq(application.id))
        .order_by(Bucket::name.asc())
        .get()
        .await
        .unwrap_or_default();
    let secrets = Some(Api::<Secret>::namespaced(scope.client.clone(), &scope.namespace));
    let mut bucket_rows = Vec::new();
    for bucket in buckets {
        let credentials_ready = bucket_credentials_ready(secrets.as_ref(), &bucket.name).await;
        bucket_rows.push(serde_json::json!({
            "id": bucket.id,
            "name": bucket.name,
            "endpoint": bucket.endpoint,
            "region": bucket.region,
            "bucket_name": bucket.bucket_name,
            "path_style": bucket.path_style,
            "credentials_ready": credentials_ready,
        }));
    }

    inertia::render(
        "Applications/Resources",
        props! { application => application, databases => databases, caches => caches, queues => queues, buckets => bucket_rows },
    )
}

/// Organizations with application counts and quotas.
pub async fn organizations() -> laravel::Result<Page> {
    let organizations = Organization::query().order_by(Organization::name.asc()).get().await?;
    let organizations = match crate::services::access::member_organization_ids().await? {
        Some(allowed) => organizations
            .into_iter()
            .filter(|organization| allowed.contains(&organization.id))
            .collect(),
        None => organizations,
    };

    let mut rows = Vec::new();
    for organization in &organizations {
        let applications = Application::query()
            .filter(Application::organization_id.eq(organization.id))
            .count()
            .await?;

        rows.push(serde_json::json!({
            "id": organization.id,
            "name": organization.name,
            "slug": organization.slug,
            "applications": applications,
            "quotas": {
                "applications": organization.max_applications,
                "environments": organization.max_environments,
                "databases": organization.max_databases,
                "caches": organization.max_caches,
                "queues": organization.max_queues,
                "previews": organization.max_previews,
            },
        }));
    }

    Ok(inertia::render("Organizations/Index", props! { organizations => rows }))
}

/// Backups for one managed database.
pub async fn database_backups(Params(database): Params<String>) -> Page {
    let scope = crate::services::clusters::ResourceScope::locate("Database", "databases", &database)
        .await
        .ok()
        .flatten();
    let backups = match &scope {
        Some(scope) => scope.backups().list(&database).await.unwrap_or_default(),
        None => Vec::new(),
    };
    let schedule = match &scope {
        Some(scope) => scope
            .resources()
            .get("Database", "databases", &database)
            .await
            .ok()
            .flatten()
            .and_then(|resource| {
                resource
                    .pointer("/spec/backupSchedule")
                    .and_then(|value| value.as_str())
                    .map(ToString::to_string)
            }),
        None => None,
    };

    inertia::render(
        "Databases/Backups",
        props! { database => database, backups => backups, schedule => schedule },
    )
}

/// Restart an environment's Deployment from the dashboard.
pub async fn restart_environment(environment: crate::models::Environment) -> Response {
    let target = match EnvironmentTarget::for_environment(&environment).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target.restart(&environment.slug).await {
        Ok(()) => Redirect::to(format!("/environments/{}", environment.slug)).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Retry a deployment from the dashboard.
pub async fn retry_deployment(deployment: crate::models::Deployment) -> Response {
    let id = deployment.id;
    let response = crate::http::handlers::deploy::retry(deployment).await;

    if response.status().is_success() {
        Redirect::to(format!("/deployments/{id}")).into_response()
    } else {
        response
    }
}

async fn set_paused(kind: &str, plural: &str, name: String, paused: bool) -> Response {
    let scope = match resource_scope(kind, plural, &name).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let target = scope.resources();

    if kind == "Cache"
        && let Ok(Some(resource)) = target.get(kind, plural, &name).await
        && resource
            .pointer("/spec/external")
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "external caches are not managed by Stratus",
        )
            .into_response();
    }

    let application = target
        .get(kind, plural, &name)
        .await
        .ok()
        .flatten()
        .and_then(|resource| {
            resource
                .pointer("/spec/application")
                .and_then(|value| value.as_str())
                .map(ToString::to_string)
        })
        .unwrap_or_default();

    match target
        .update(kind, plural, &name, serde_json::json!({ "paused": paused }))
        .await
    {
        Ok(_) => Redirect::to(format!("/applications/{application}/resources")).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn pause_database(Params(database): Params<String>) -> Response {
    set_paused("Database", "databases", database, true).await
}

pub async fn resume_database(Params(database): Params<String>) -> Response {
    set_paused("Database", "databases", database, false).await
}

pub async fn pause_cache(Params(cache): Params<String>) -> Response {
    set_paused("Cache", "caches", cache, true).await
}

pub async fn resume_cache(Params(cache): Params<String>) -> Response {
    set_paused("Cache", "caches", cache, false).await
}

/// Run the queue autoscaler now, then return to the dashboard.
pub async fn autoscale_queues_page() -> Response {
    match autoscale::apply(false).await {
        Ok(_) => Redirect::to("/").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::query]
pub struct AuditPageQuery {
    action: Option<String>,
    actor: Option<String>,
    subject_type: Option<String>,
    subject_id: Option<String>,
    days: Option<u32>,
    before_id: Option<i64>,
    /// Recompute the newest integrity checkpoint for this page load.
    verify: Option<bool>,
}

/// Recent audit events with optional action/actor filters.
pub async fn audit(Query(query): Query<AuditPageQuery>) -> laravel::Result<Page> {
    if let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }
    let mut events = AuditLog::query().order_by(AuditLog::id.desc()).limit(200);

    if let Some(action) = query.action.clone().filter(|action| !action.is_empty()) {
        events = match action.strip_suffix('*') {
            Some(prefix) => events.filter(AuditLog::action.like(format!("{prefix}%"))),
            None => events.filter(AuditLog::action.eq(action)),
        };
    }
    if let Some(actor) = query.actor.clone().filter(|actor| !actor.is_empty()) {
        events = match actor.strip_suffix('*') {
            Some(prefix) => events.filter(AuditLog::actor.like(format!("{prefix}%"))),
            None => events.filter(AuditLog::actor.eq(actor)),
        };
    }
    if let Some(subject_type) = query.subject_type.clone().filter(|value| !value.is_empty()) {
        events = match subject_type.strip_suffix('*') {
            Some(prefix) => events.filter(AuditLog::subject_type.like(format!("{prefix}%"))),
            None => events.filter(AuditLog::subject_type.eq(subject_type)),
        };
    }
    if let Some(subject_id) = query.subject_id.clone().filter(|value| !value.is_empty()) {
        events = match subject_id.strip_suffix('*') {
            Some(prefix) => events.filter(AuditLog::subject_id.like(format!("{prefix}%"))),
            None => events.filter(AuditLog::subject_id.eq(subject_id)),
        };
    }
    if let Some(days) = query.days.filter(|days| *days > 0) {
        let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
        events = events.filter(AuditLog::created_at.ge(cutoff));
    }
    if let Some(before_id) = query.before_id.filter(|id| *id > 0) {
        events = events.filter(AuditLog::id.lt(before_id));
    }

    let events = events.get().await?;
    let next_before = (events.len() >= 200)
        .then(|| events.last().map(|event| event.id))
        .flatten();

    let checkpoint = AuditCheckpoint::query()
        .order_by(AuditCheckpoint::id.desc())
        .first()
        .await?
        .map(|checkpoint| {
            serde_json::json!({
                "id": checkpoint.id,
                "up_to_id": checkpoint.up_to_id,
                "row_count": checkpoint.row_count,
                "digest": checkpoint.digest,
                "created_at": checkpoint.created_at,
                "age_seconds": laravel::now().timestamp().as_second() - checkpoint.created_at.as_second(),
            })
        });
    let verify = if query.verify.unwrap_or(false) {
        crate::services::audit_integrity::verify().await.ok()
    } else {
        None
    };

    Ok(inertia::render(
        "Audit/Index",
        props! {
            events => events,
            checkpoint => checkpoint,
            verify => verify,
            action => query.action.unwrap_or_default(),
            actor => query.actor.unwrap_or_default(),
            subject_type => query.subject_type.unwrap_or_default(),
            subject_id => query.subject_id.unwrap_or_default(),
            days => query.days.unwrap_or_default(),
            before_id => query.before_id,
            next_before => next_before,
        },
    ))
}

/// Admin view of the same gauges Prometheus scrapes.
pub async fn platform() -> laravel::Result<Page> {
    if let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }

    let applications = Application::query().count().await?;
    let environments = Environment::query().count().await?;
    let previews = Preview::query().count().await?;
    let deployments = Deployment::query().order_by(Deployment::id.desc()).get().await?;
    let mut statuses = std::collections::BTreeMap::new();
    for deployment in &deployments {
        *statuses.entry(deployment.status.clone()).or_insert(0i64) += 1;
    }
    let last_success = deployments
        .iter()
        .filter(|deployment| deployment.status == "succeeded")
        .filter_map(|deployment| deployment.finished_at.as_ref())
        .map(|finished| finished.as_second())
        .max();

    let checkpoint = AuditCheckpoint::query()
        .order_by(AuditCheckpoint::id.desc())
        .first()
        .await?
        .map(|checkpoint| {
            serde_json::json!({
                "id": checkpoint.id,
                "up_to_id": checkpoint.up_to_id,
                "row_count": checkpoint.row_count,
                "created_at": checkpoint.created_at,
                "age_seconds": laravel::now().timestamp().as_second() - checkpoint.created_at.as_second(),
            })
        });

    let mut seen = std::collections::BTreeSet::new();
    let caches = CacheStatSample::query()
        .order_by(CacheStatSample::sampled_at.desc())
        .limit(5_000)
        .get()
        .await?
        .into_iter()
        .filter(|sample| seen.insert(sample.cache.clone()))
        .map(|sample| {
            serde_json::json!({
                "cache": sample.cache,
                "memory_bytes": sample.memory_bytes,
                "keys": sample.keys,
                "connected_clients": sample.connected_clients,
            })
        })
        .collect::<Vec<_>>();

    let mut seen = std::collections::BTreeSet::new();
    let queues = QueueDepthSample::query()
        .order_by(QueueDepthSample::sampled_at.desc())
        .limit(5_000)
        .get()
        .await?
        .into_iter()
        .filter(|sample| seen.insert(sample.queue.clone()))
        .map(|sample| {
            serde_json::json!({
                "queue": sample.queue,
                "depth": sample.depth,
            })
        })
        .collect::<Vec<_>>();

    Ok(inertia::render(
        "Platform/Index",
        props! {
            applications => applications,
            environments => environments,
            previews => previews,
            deployments => statuses,
            last_success => last_success,
            checkpoint => checkpoint,
            caches => caches,
            queues => queues,
            rate_limit => crate::services::api_rate_limit::window_limit(),
        },
    ))
}

/// Create an audit integrity checkpoint from the dashboard.
pub async fn audit_checkpoint_web() -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    match crate::services::audit_integrity::checkpoint().await {
        Ok(_) => Redirect::to("/audit").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Rollout and pod status for one environment.
pub async fn environment_metrics(environment: crate::models::Environment) -> laravel::Result<Page> {
    if let Err(response) = access::require_environment(&environment, access::Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this environment",
        ));
    }
    let cluster = crate::services::clusters::for_environment(&environment).await.ok();
    let status = match &cluster {
        Some(cluster) => EnvironmentTarget::with_client(cluster.client.clone(), cluster.namespace.clone())
            .deployment_status(&environment.slug)
            .await
            .unwrap_or_else(|_| serde_json::json!({ "found": false })),
        None => serde_json::json!({ "found": false }),
    };
    let pods = match &cluster {
        Some(cluster) => PodLogs::with_client(cluster.client.clone(), cluster.namespace.clone())
            .pods(&environment.slug)
            .await
            .unwrap_or_default(),
        None => Vec::new(),
    };

    Ok(inertia::render(
        "Environments/Metrics",
        props! { environment => environment, status => status, pods => pods },
    ))
}

/// Deployments for one environment, newest first.
pub async fn environment_deployments(environment: crate::models::Environment) -> laravel::Result<Page> {
    if let Err(response) = access::require_environment(&environment, access::Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this environment",
        ));
    }
    let deployments = Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .order_by(Deployment::id.desc())
        .limit(50)
        .get()
        .await?;

    let durations = deployments
        .iter()
        .filter_map(crate::services::deployment::duration_seconds)
        .collect::<Vec<_>>();
    let duration_summary = crate::services::deployment::duration_summary(&durations);
    let deployments = deployments
        .iter()
        .map(crate::services::deployment::with_duration)
        .collect::<Vec<_>>();

    Ok(inertia::render(
        "Environments/Deployments",
        props! { environment => environment, deployments => deployments, duration_summary => duration_summary },
    ))
}

#[laravel::query]
pub struct DeploymentCompareQuery {
    from: i64,
    to: i64,
}

/// Dashboard comparison of two deployments in one environment.
pub async fn compare_deployments(
    environment: crate::models::Environment,
    Query(query): Query<DeploymentCompareQuery>,
) -> Response {
    if let Err(response) = access::require_environment(&environment, access::Access::View).await {
        return response;
    }

    let from = match Deployment::query()
        .filter(Deployment::id.eq(query.from))
        .filter(Deployment::environment_id.eq(environment.id))
        .first()
        .await
    {
        Ok(Some(deployment)) => deployment,
        Ok(None) => return (StatusCode::NOT_FOUND, "from deployment not found").into_response(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let to = match Deployment::query()
        .filter(Deployment::id.eq(query.to))
        .filter(Deployment::environment_id.eq(environment.id))
        .first()
        .await
    {
        Ok(Some(deployment)) => deployment,
        Ok(None) => return (StatusCode::NOT_FOUND, "to deployment not found").into_response(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let comparison = crate::services::deployment_compare::comparison(&from, &to);

    inertia::render(
        "Environments/Compare",
        props! { environment => environment, from => from, to => to, comparison => comparison },
    )
    .into_response()
}

async fn resource_grants(kind: &str, plural: &str, name: &str) -> (Vec<serde_json::Value>, bool) {
    let can_manage = access::require_resource_grants(kind, plural, name).await.is_ok();
    if !can_manage {
        return (Vec::new(), false);
    }

    let grants = ResourceGrant::query()
        .filter(ResourceGrant::kind.eq(kind.to_string()))
        .filter(ResourceGrant::name.eq(name.to_string()))
        .get()
        .await
        .unwrap_or_default();
    let users = User::query().get().await.unwrap_or_default();
    let rows = grants
        .into_iter()
        .map(|grant| {
            let user = users.iter().find(|user| user.id == grant.user_id);
            serde_json::json!({
                "id": grant.id,
                "user_id": grant.user_id,
                "role": grant.role,
                "user": user,
            })
        })
        .collect();

    (rows, true)
}

/// One managed database with its spec and status.
pub async fn database_detail(Params(database): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, access::Access::View).await {
        return response;
    }

    let scope = match resource_scope("Database", "databases", &database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let resource = scope.resources().get("Database", "databases", &database).await;

    match resource {
        Ok(Some(resource)) => {
            let (grants, can_manage_grants) = resource_grants("Database", "databases", &database).await;
            let can_manage_users = access::require_resource("Database", "databases", &database, access::Access::Write)
                .await
                .is_ok();
            let users = if can_manage_users {
                crate::http::handlers::database_users::summary(&database).await
            } else {
                serde_json::json!([])
            };
            let stats_target = scope.stats();
            let stats = stats_target.stats(&database).await.ok();
            let tables = stats_target.tables(&database).await.unwrap_or_default();
            let extensions = stats_target.extensions(&database).await.unwrap_or_default();
            let activity = if can_manage_users {
                stats_target.activity(&database).await.unwrap_or_default()
            } else {
                Vec::new()
            };
            let slow_queries = stats_target.slow_queries(&database, 10).await.ok();
            let parameters = stats_target.parameters(&database).await.unwrap_or_default();
            let parameter_changes = crate::services::audit::history("database.parameter_set", &database, 10).await;
            let audit = crate::services::audit::subject_history("Database", &database, 20).await;
            inertia::render(
                "Databases/Show",
                props! { resource => resource, grants => grants, can_manage_grants => can_manage_grants, users => users, can_manage_users => can_manage_users, stats => stats, tables => tables, extensions => extensions, activity => activity, slow_queries => slow_queries, parameters => parameters, parameter_changes => parameter_changes, audit => audit },
            )
            .into_response()
        }
        Ok(None) => (StatusCode::NOT_FOUND, "database not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// One managed cache with its spec and status.
#[laravel::query]
pub struct CacheDetailQuery {
    pattern: Option<String>,
    key: Option<String>,
}

pub async fn cache_detail(Params(cache): Params<String>, Query(query): Query<CacheDetailQuery>) -> Response {
    if let Err(response) = access::require_resource("Cache", "caches", &cache, access::Access::View).await {
        return response;
    }

    let scope = match resource_scope("Cache", "caches", &cache).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let resource = scope.resources().get("Cache", "caches", &cache).await;

    match resource {
        Ok(Some(resource)) => {
            let (grants, can_manage_grants) = resource_grants("Cache", "caches", &cache).await;
            let pattern = query.pattern.unwrap_or_else(|| "*".to_string());
            let external = resource
                .pointer("/spec/external")
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            let valkey = scope.valkey();
            let keys = if external {
                Vec::new()
            } else {
                valkey.keys(&cache, &pattern, 50).await.unwrap_or_default()
            };
            let history = crate::services::cache_history::history(&cache, 24)
                .await
                .unwrap_or_else(|_| serde_json::json!({ "samples": [] }));
            let value = match query.key.as_deref().filter(|key| !key.is_empty()) {
                Some(key) if !external => valkey.value(&cache, key).await.ok(),
                _ => None,
            };
            let stats = if external {
                None
            } else {
                valkey.stats(&cache).await.ok()
            };
            let audit = crate::services::audit::subject_history("Cache", &cache, 20).await;
            inertia::render(
                "Caches/Show",
                props! { resource => resource, grants => grants, can_manage_grants => can_manage_grants, stats => stats, keys => keys, pattern => pattern, value => value, history => history, audit => audit },
            )
            .into_response()
        }
        Ok(None) => (StatusCode::NOT_FOUND, "cache not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// One queue worker with its spec and status.
pub async fn queue_detail(Params(queue): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Queue", "queues", &queue, access::Access::View).await {
        return response;
    }

    let scope = match crate::services::clusters::ResourceScope::locate("Queue", "queues", &queue).await {
        Ok(Some(scope)) => scope,
        Ok(None) => return (StatusCode::NOT_FOUND, "queue not found").into_response(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let resource = scope.resources().get("Queue", "queues", &queue).await;

    match resource {
        Ok(Some(resource)) => {
            let (grants, can_manage_grants) = resource_grants("Queue", "queues", &queue).await;
            let history = crate::services::queue_history::history(&queue, 24)
                .await
                .unwrap_or_default();
            let hint = crate::services::autoscale::hint(&scope, &queue).await.ok();
            let alert_state = QueueAlertState::query()
                .filter(QueueAlertState::queue.eq(queue.clone()))
                .first()
                .await
                .ok()
                .flatten()
                .map(|state| serde_json::json!({ "alerted_at": state.alerted_at }));
            let audit = crate::services::audit::subject_history("Queue", &queue, 20).await;
            inertia::render(
                "Queues/Show",
                props! { resource => resource, history => history, hint => hint, alert_state => alert_state, grants => grants, can_manage_grants => can_manage_grants, audit => audit },
            )
            .into_response()
        }
        Ok(None) => (StatusCode::NOT_FOUND, "queue not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateQuotas {
    max_applications: Option<String>,
    max_environments: Option<String>,
    max_databases: Option<String>,
    max_caches: Option<String>,
    max_queues: Option<String>,
    max_previews: Option<String>,
    max_compute_seconds: Option<String>,
    max_database_gib_seconds: Option<String>,
    max_cache_mib_seconds: Option<String>,
    max_queue_worker_seconds: Option<String>,
    notification_url: Option<String>,
    notification_email: Option<String>,
    usage_alert_threshold: Option<String>,
    export_bucket: Option<String>,
    /// Blank clears the organization override (platform default).
    audit_retention_days: Option<String>,
    /// Named retention tier; blank uses the platform default.
    retention_tier: Option<String>,
    /// Blank clears the organization usage retention override.
    usage_retention_days: Option<String>,
}

/// Update an organization's quotas from the dashboard (blank = unlimited).
pub async fn update_quotas(organization: Organization, Valid(form): Valid<UpdateQuotas>) -> laravel::Result<Response> {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::BillingManage).await {
        return Ok(response);
    }
    let parse = |value: &Option<String>| -> Result<Option<i32>, String> {
        match value.as_deref().map(str::trim) {
            None | Some("") => Ok(None),
            Some(raw) => raw
                .parse::<i32>()
                .map(Some)
                .map_err(|_| format!("`{raw}` is not a number")),
        }
    };

    let parse_i64 = |value: &Option<String>| -> Result<Option<i64>, String> {
        match value.as_deref().map(str::trim) {
            None | Some("") => Ok(None),
            Some(raw) => raw
                .parse::<i64>()
                .map(Some)
                .map_err(|_| format!("`{raw}` is not a number")),
        }
    };

    let quotas = [
        parse(&form.max_applications),
        parse(&form.max_environments),
        parse(&form.max_databases),
        parse(&form.max_caches),
        parse(&form.max_queues),
        parse(&form.max_previews),
    ];
    let [
        max_applications,
        max_environments,
        max_databases,
        max_caches,
        max_queues,
        max_previews,
    ] = quotas;

    for quota in [
        max_applications.clone(),
        max_environments.clone(),
        max_databases.clone(),
        max_caches.clone(),
        max_queues.clone(),
        max_previews.clone(),
    ] {
        match quota {
            Ok(Some(value)) if value < 0 => {
                return Ok((StatusCode::UNPROCESSABLE_ENTITY, "quotas cannot be negative").into_response());
            }
            Err(error) => return Ok((StatusCode::UNPROCESSABLE_ENTITY, error).into_response()),
            _ => {}
        }
    }

    let usage_limits = (
        parse_i64(&form.max_compute_seconds),
        parse_i64(&form.max_database_gib_seconds),
        parse_i64(&form.max_cache_mib_seconds),
        parse_i64(&form.max_queue_worker_seconds),
    );
    for quota in [&usage_limits.0, &usage_limits.1, &usage_limits.2, &usage_limits.3] {
        match quota {
            Ok(Some(value)) if *value < 0 => {
                return Ok((StatusCode::UNPROCESSABLE_ENTITY, "quotas cannot be negative").into_response());
            }
            Err(error) => return Ok((StatusCode::UNPROCESSABLE_ENTITY, error.clone()).into_response()),
            _ => {}
        }
    }

    let threshold = match form.usage_alert_threshold.as_deref().map(str::trim) {
        None | Some("") => organization.usage_alert_threshold,
        Some(raw) => match raw.parse::<i32>() {
            Ok(value) => value.clamp(0, 100),
            Err(_) => {
                return Ok((StatusCode::UNPROCESSABLE_ENTITY, "alert threshold must be 0-100").into_response());
            }
        },
    };

    let audit_retention_days = match form.audit_retention_days.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => match raw.parse::<u32>() {
            Ok(value) if value >= 1 && value <= crate::services::retention::platform_audit_max_days() => {
                Some(value as i32)
            }
            _ => {
                return Ok((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!(
                        "audit retention must be 1-{} days",
                        crate::services::retention::platform_audit_max_days()
                    ),
                )
                    .into_response());
            }
        },
    };
    let usage_retention_days = match form.usage_retention_days.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => match raw.parse::<u32>() {
            Ok(value) if value >= 1 && value <= crate::services::retention::platform_usage_max_days() => {
                Some(value as i32)
            }
            _ => {
                return Ok((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!(
                        "usage retention must be 1-{} days",
                        crate::services::retention::platform_usage_max_days()
                    ),
                )
                    .into_response());
            }
        },
    };
    let retention_tier = match form
        .retention_tier
        .as_deref()
        .map(str::trim)
        .filter(|tier| !tier.is_empty())
    {
        None => None,
        Some(tier) if crate::services::retention::valid_tier(tier) => Some(tier.to_ascii_lowercase()),
        Some(tier) => {
            return Ok((
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("unknown retention tier `{tier}`; use standard, extended, or compliance"),
            )
                .into_response());
        }
    };

    let mut organization = organization;
    update!(organization {
        max_applications: max_applications.unwrap_or(None),
        max_environments: max_environments.unwrap_or(None),
        max_databases: max_databases.unwrap_or(None),
        max_caches: max_caches.unwrap_or(None),
        max_queues: max_queues.unwrap_or(None),
        max_previews: max_previews.unwrap_or(None),
        max_compute_seconds: usage_limits.0.unwrap_or(None),
        max_database_gib_seconds: usage_limits.1.unwrap_or(None),
        max_cache_mib_seconds: usage_limits.2.unwrap_or(None),
        max_queue_worker_seconds: usage_limits.3.unwrap_or(None),
        notification_url: form
            .notification_url
            .map(|url| url.trim().to_string())
            .filter(|url| !url.is_empty()),
        notification_email: form
            .notification_email
            .map(|email| email.trim().to_string())
            .filter(|email| !email.is_empty()),
        usage_alert_threshold: threshold,
        export_bucket: form
            .export_bucket
            .map(|bucket| bucket.trim().to_string())
            .filter(|bucket| !bucket.is_empty()),
        audit_retention_days,
        retention_tier,
        usage_retention_days,
    })
    .await?;

    Ok(Redirect::to(format!("/organizations/{}", organization.slug)).into_response())
}

/// One organization with its members, quotas, and applications.
/// Download the organization's audit stream as CSV.
pub async fn organization_activity_csv(organization: Organization) -> Response {
    if let Err(response) = crate::services::access::require_membership(organization.id).await {
        return response;
    }

    match crate::services::audit_subscriptions::organization_csv(organization.id, 500).await {
        Ok(csv) => crate::services::exports::csv_download(csv, &format!("{}-activity.csv", organization.slug)),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn organization_detail(
    organization: Organization,
    Query(query): Query<crate::http::handlers::invitations::InviteQuery>,
) -> laravel::Result<Page> {
    if let Err(response) = crate::services::access::require_membership(organization.id).await {
        return Err(laravel::abort_with(
            response.status(),
            "you are not a member of this organization",
        ));
    }

    let applications = Application::query()
        .filter(Application::organization_id.eq(organization.id))
        .order_by(Application::name.asc())
        .get()
        .await?;
    let memberships = Membership::query()
        .filter(Membership::organization_id.eq(organization.id))
        .get()
        .await?;

    let mut members = Vec::new();
    for membership in memberships {
        let user = User::query().filter(User::id.eq(membership.user_id)).first().await?;

        members.push(serde_json::json!({
            "id": membership.id,
            "role": membership.role,
            "user": user,
        }));
    }

    let roles = OrganizationRole::query()
        .filter(OrganizationRole::organization_id.eq(organization.id))
        .order_by(OrganizationRole::name.asc())
        .get()
        .await?
        .into_iter()
        .map(|role| {
            serde_json::json!({
                "id": role.id,
                "name": role.name,
                "slug": role.slug,
                "role": format!("custom:{}", role.slug),
                "base_role": role.base_role,
            })
        })
        .collect::<Vec<_>>();

    let usage = crate::services::quotas::usage_summary(organization.id)
        .await
        .unwrap_or_default();

    let invitations = crate::models::Invitation::query()
        .filter(crate::models::Invitation::organization_id.eq(organization.id))
        .order_by(crate::models::Invitation::id.desc())
        .get()
        .await?
        .into_iter()
        .filter(|invitation| invitation.accepted_at.is_none())
        .map(|invitation| {
            serde_json::json!({
                "id": invitation.id,
                "email": invitation.email,
                "role": invitation.role,
                "expires_at": invitation.expires_at,
            })
        })
        .collect::<Vec<_>>();
    let can_invite = matches!(
        crate::services::access::role_in(organization.id).await,
        Ok(Some(role)) if role.at_least(crate::services::access::Role::Admin)
    );
    let can_manage_subscriptions = access::current_user().is_none() || can_invite;
    let can_manage_secrets = access::current_user().is_none() || can_invite;
    let org_secrets = if can_manage_secrets {
        match crate::services::secrets::EnvironmentSecrets::connect(namespace()).await {
            Ok(store) => store
                .keys_named(&crate::services::secrets::org_secret_name(&organization.slug))
                .await
                .unwrap_or_default(),
            Err(_) => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let subscriptions = AuditSubscription::query()
        .filter(AuditSubscription::organization_id.eq(organization.id))
        .order_by(AuditSubscription::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|subscription| {
            serde_json::json!({
                "id": subscription.id,
                "url": subscription.url,
                "actions": subscription.actions,
                "active": subscription.active,
                "has_secret": subscription
                    .secret
                    .as_deref()
                    .is_some_and(|secret| !secret.is_empty()),
                "last_delivered_at": subscription.last_delivered_at,
            })
        })
        .collect::<Vec<_>>();
    let invitation_url = query
        .invite
        .as_deref()
        .map(crate::http::handlers::invitations::invite_url);
    let exports = AuditLog::query()
        .filter(AuditLog::action.eq("exports.organization_uploaded"))
        .filter(AuditLog::subject_id.eq(organization.slug.clone()))
        .order_by(AuditLog::id.desc())
        .limit(5)
        .get()
        .await?
        .into_iter()
        .map(|entry| {
            let metadata = entry
                .metadata
                .as_deref()
                .and_then(|metadata| serde_json::from_str::<serde_json::Value>(metadata).ok())
                .unwrap_or(serde_json::Value::Null);
            serde_json::json!({
                "id": entry.id,
                "created_at": entry.created_at,
                "bucket": metadata.get("bucket").cloned().unwrap_or(serde_json::Value::Null),
                "usage": metadata.get("usage").cloned().unwrap_or(serde_json::Value::Null),
                "audit": metadata.get("audit").cloned().unwrap_or(serde_json::Value::Null),
                "records": metadata.get("records").cloned().unwrap_or(serde_json::Value::Null),
                "audit_events": metadata.get("audit_events").cloned().unwrap_or(serde_json::Value::Null),
                "days": metadata.get("days").cloned().unwrap_or(serde_json::Value::Null),
            })
        })
        .collect::<Vec<_>>();
    let subscription_ids = subscriptions
        .iter()
        .filter_map(|subscription| subscription["id"].as_u64().map(|id| id.to_string()))
        .collect::<Vec<_>>();
    let audit_deliveries = if subscription_ids.is_empty() {
        Vec::new()
    } else {
        AuditLog::query()
            .filter(AuditLog::subject_type.eq("audit_subscription"))
            .filter(AuditLog::subject_id.is_in(subscription_ids.clone()))
            .filter(AuditLog::action.is_in(vec![
                "audit.subscription_delivered".to_string(),
                "audit.subscription_failed".to_string(),
            ]))
            .order_by(AuditLog::id.desc())
            .limit(10)
            .get()
            .await?
            .into_iter()
            .map(|log| {
                let metadata = log
                    .metadata
                    .as_deref()
                    .and_then(|metadata| serde_json::from_str::<serde_json::Value>(metadata).ok())
                    .unwrap_or(serde_json::Value::Null);
                serde_json::json!({
                    "id": log.id,
                    "subscription_id": log.subject_id.parse::<i64>().ok(),
                    "event": if log.action == "audit.subscription_delivered" { "delivered" } else { "failed" },
                    "status": metadata.get("status").cloned().unwrap_or(serde_json::Value::Null),
                    "events": metadata.get("events").cloned().unwrap_or(serde_json::Value::Null),
                    "error": metadata.get("error").cloned().unwrap_or(serde_json::Value::Null),
                    "created_at": log.created_at,
                })
            })
            .collect::<Vec<_>>()
    };

    let activity = crate::services::audit_subscriptions::organization_history(organization.id, 20)
        .await
        .unwrap_or_default();
    let github = serde_json::json!({
        "connected": organization.github_token.is_some(),
        "login": organization.github_login,
        "oauth": crate::services::github::oauth_config().is_some(),
    });
    let gitlab = serde_json::json!({
        "connected": organization.gitlab_token.is_some(),
        "login": organization.gitlab_login,
        "oauth": crate::services::gitlab::oauth_config().is_some(),
    });
    let bitbucket = serde_json::json!({
        "connected": organization.bitbucket_token.is_some(),
        "login": organization.bitbucket_login,
        "oauth": crate::services::bitbucket::oauth_config().is_some(),
    });

    Ok(inertia::render(
        "Organizations/Show",
        props! { org_secrets => org_secrets, can_manage_secrets => can_manage_secrets, organization => organization, applications => applications, members => members, roles => roles, usage => usage, invitations => invitations, can_invite => can_invite, invitation_url => invitation_url, exports => exports, subscriptions => subscriptions, audit_deliveries => audit_deliveries, can_manage_subscriptions => can_manage_subscriptions, activity => activity, github => github, gitlab => gitlab, bitbucket => bitbucket },
    ))
}

/// One attached bucket with its object listing.
pub async fn bucket_detail(
    bucket: Bucket,
    Query(query): Query<crate::http::handlers::buckets::ObjectQuery>,
) -> laravel::Result<Page> {
    let application = Application::find_or_fail(bucket.application_id).await?;
    if let Err(response) =
        crate::services::access::require_application(&application, crate::services::access::Access::View).await
    {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this application",
        ));
    }

    let scope = crate::services::clusters::ResourceScope::for_application(&application)
        .await
        .ok();
    let credentials_ready = match &scope {
        Some(scope) => {
            let secrets = Api::<Secret>::namespaced(scope.client.clone(), &scope.namespace);
            bucket_credentials_ready(Some(&secrets), &bucket.name).await
        }
        None => false,
    };
    let prefix = query.prefix.clone().unwrap_or_default();
    let continuation = query.continuation_token.clone();
    let (objects, next_token, error) = match &scope {
        Some(scope) => {
            match crate::services::s3::S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name)
                .await
            {
                Ok(target) => match target.list(&prefix, continuation.as_deref(), 100).await {
                    Ok((objects, next_token)) => (objects, next_token, None),
                    Err(error) => (Vec::new(), None, Some(error)),
                },
                Err(error) => (Vec::new(), None, Some(error)),
            }
        }
        None => (Vec::new(), None, Some("bucket cluster is unreachable".to_string())),
    };

    let audit = crate::services::audit::subject_history("bucket", &bucket.name, 20).await;

    Ok(inertia::render(
        "Buckets/Show",
        props! { bucket => bucket, application => application, objects => objects, prefix => prefix, next_token => next_token, error => error, credentials_ready => credentials_ready, audit => audit },
    ))
}

/// One preview environment.
pub async fn preview_detail(preview: Preview) -> Page {
    let database = preview_database(&preview).await;
    inertia::render("Previews/Show", props! { preview => preview, database => database })
}

async fn preview_database(preview: &Preview) -> serde_json::Value {
    let Ok(environment) = Environment::find_or_fail(preview.environment_id).await else {
        return serde_json::Value::Null;
    };
    let Ok(target) = crate::services::environments::EnvironmentTarget::for_environment(&environment).await else {
        return serde_json::Value::Null;
    };
    let Ok(spec) = target.spec(&environment.slug).await else {
        return serde_json::Value::Null;
    };
    let Some(url) = spec.pointer("/env/DATABASE_URL").and_then(serde_json::Value::as_str) else {
        return serde_json::Value::Null;
    };
    let Some(parsed) = crate::services::preview_branches::BranchUrl::parse(url) else {
        return serde_json::Value::Null;
    };

    serde_json::json!({
        "name": parsed.database,
        "branched": crate::services::preview_branches::is_branch_database(&parsed.database),
    })
}

#[laravel::input]
#[validate(anyone)]
pub struct OrgSecretForm {
    #[validate(required, max_length(255))]
    key: String,
    #[validate(max_length(4096))]
    value: String,
}

#[derive(serde::Deserialize)]
pub struct OrgSecretKey {
    key: String,
}

/// Add or replace one organization-wide secret from the dashboard.
pub async fn add_org_secret(organization: crate::models::Organization, Valid(form): Valid<OrgSecretForm>) -> Response {
    if let Err(response) = crate::services::access::authorize_permission(
        organization.id,
        crate::services::access::Permission::SecretsManage,
    )
    .await
    {
        return response;
    }
    if let Some(reason) = crate::services::environments::invalid_variable_key(&form.key) {
        return (StatusCode::UNPROCESSABLE_ENTITY, reason).into_response();
    }

    let store = match crate::services::secrets::EnvironmentSecrets::connect(namespace()).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let values = std::collections::BTreeMap::from([(form.key.clone(), form.value)]);
    if let Err(error) = store
        .apply_named(&crate::services::secrets::org_secret_name(&organization.slug), &values)
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }
    if let Err(error) = crate::services::secrets::replicate_org_secret(&organization).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    crate::services::audit::record(
        "organization.secret_set",
        "organization",
        &organization.slug,
        serde_json::json!({ "key": form.key }),
    )
    .await;

    Redirect::to(format!("/organizations/{}", organization.slug)).into_response()
}

/// Remove one organization-wide secret from the dashboard.
pub async fn remove_org_secret(
    organization: crate::models::Organization,
    Params(OrgSecretKey { key }): Params<OrgSecretKey>,
) -> Response {
    if let Err(response) = crate::services::access::authorize_permission(
        organization.id,
        crate::services::access::Permission::SecretsManage,
    )
    .await
    {
        return response;
    }
    if let Some(reason) = crate::services::environments::invalid_variable_key(&key) {
        return (StatusCode::UNPROCESSABLE_ENTITY, reason).into_response();
    }

    let store = match crate::services::secrets::EnvironmentSecrets::connect(namespace()).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    if let Err(error) = store
        .remove_named(&crate::services::secrets::org_secret_name(&organization.slug), &key)
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }
    if let Err(error) = crate::services::secrets::replicate_org_secret(&organization).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    crate::services::audit::record(
        "organization.secret_removed",
        "organization",
        &organization.slug,
        serde_json::json!({ "key": key }),
    )
    .await;

    Redirect::to(format!("/organizations/{}", organization.slug)).into_response()
}

/// Browsable API reference rendered from the embedded OpenAPI document.
pub async fn api_docs() -> Response {
    let html = crate::services::api_docs::page(&crate::services::api_docs::document());

    let mut response = html.into_response();
    response.headers_mut().insert(
        "content-type",
        "text/html; charset=utf-8".parse().expect("valid header"),
    );

    response
}

/// The raw OpenAPI document, for clients and generators.
pub async fn openapi() -> Response {
    let mut response = crate::services::api_docs::SPEC.into_response();
    let headers = response.headers_mut();
    headers.insert("content-type", "application/yaml".parse().expect("valid header"));
    headers.insert(
        "content-disposition",
        "inline; filename=\"openapi.yaml\"".parse().expect("valid header"),
    );

    response
}
