use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::models::{Application, AuditLog, Deployment, Membership, Organization, Preview, User};
use crate::services::backups::BackupTarget;
use crate::services::environments::EnvironmentTarget;
use crate::services::logs::PodLogs;
use crate::services::{autoscale, resources::ResourceTarget as Resources};

/// Restore a backup over its database, then return to the backups page.
pub async fn restore_backup(Params((database, backup)): Params<(String, String)>) -> Response {
    let target = match BackupTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.restore(&database, &backup, None).await {
        Ok(_) => Redirect::to(&format!("/databases/{database}/backups")).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}
use crate::services::resources::ResourceTarget;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

pub async fn index() -> laravel::Result<Page> {
    let applications = Application::query().order_by(Application::name.asc()).get().await?;

    Ok(inertia::render("Dashboard", props! { applications }))
}

/// Managed databases, caches, and queues for one application.
pub async fn application_resources(application: Application) -> Page {
    let target = match ResourceTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(_) => {
            return inertia::render(
                "Applications/Resources",
                props! { application => application, databases => Vec::<serde_json::Value>::new(), caches => Vec::<serde_json::Value>::new(), queues => Vec::<serde_json::Value>::new() },
            );
        }
    };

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

    inertia::render(
        "Applications/Resources",
        props! { application => application, databases => databases, caches => caches, queues => queues },
    )
}

/// Organizations with application counts and quotas.
pub async fn organizations() -> laravel::Result<Page> {
    let organizations = Organization::query().order_by(Organization::name.asc()).get().await?;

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
    let backups = match BackupTarget::connect(namespace()).await {
        Ok(target) => target.list(&database).await.unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    let schedule = match Resources::connect(namespace()).await {
        Ok(target) => target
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
        Err(_) => None,
    };

    inertia::render(
        "Databases/Backups",
        props! { database => database, backups => backups, schedule => schedule },
    )
}

/// Restart an environment's Deployment from the dashboard.
pub async fn restart_environment(environment: crate::models::Environment) -> Response {
    let target = match EnvironmentTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match target.restart(&environment.slug).await {
        Ok(()) => Redirect::to(&format!("/environments/{}", environment.slug)).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Retry a deployment from the dashboard.
pub async fn retry_deployment(deployment: crate::models::Deployment) -> Response {
    let id = deployment.id;
    let response = crate::http::handlers::deploy::retry(deployment).await;

    if response.status().is_success() {
        Redirect::to(&format!("/deployments/{id}")).into_response()
    } else {
        response
    }
}

async fn set_paused(kind: &str, plural: &str, name: String, paused: bool) -> Response {
    let target = match Resources::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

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
        Ok(_) => Redirect::to(&format!("/applications/{application}/resources")).into_response(),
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
}

/// Recent audit events with optional action/actor filters.
pub async fn audit(Query(query): Query<AuditPageQuery>) -> laravel::Result<Page> {
    let mut events = AuditLog::query().order_by(AuditLog::id.desc()).limit(200);

    if let Some(action) = query.action.clone().filter(|action| !action.is_empty()) {
        events = events.filter(AuditLog::action.eq(action));
    }
    if let Some(actor) = query.actor.clone().filter(|actor| !actor.is_empty()) {
        events = events.filter(AuditLog::actor.eq(actor));
    }

    let events = events.get().await?;

    Ok(inertia::render(
        "Audit/Index",
        props! {
            events => events,
            action => query.action.unwrap_or_default(),
            actor => query.actor.unwrap_or_default(),
        },
    ))
}

/// Rollout and pod status for one environment.
pub async fn environment_metrics(environment: crate::models::Environment) -> Page {
    let status = match EnvironmentTarget::connect(namespace()).await {
        Ok(target) => target
            .deployment_status(&environment.slug)
            .await
            .unwrap_or_else(|_| serde_json::json!({ "found": false })),
        Err(_) => serde_json::json!({ "found": false }),
    };
    let pods = match PodLogs::connect(namespace()).await {
        Ok(logs) => logs.pods(&environment.slug).await.unwrap_or_default(),
        Err(_) => Vec::new(),
    };

    inertia::render(
        "Environments/Metrics",
        props! { environment => environment, status => status, pods => pods },
    )
}

/// Deployments for one environment, newest first.
pub async fn environment_deployments(environment: crate::models::Environment) -> laravel::Result<Page> {
    let deployments = Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .order_by(Deployment::id.desc())
        .limit(50)
        .get()
        .await?;

    Ok(inertia::render(
        "Environments/Deployments",
        props! { environment => environment, deployments => deployments },
    ))
}

/// One managed database with its spec and status.
pub async fn database_detail(Params(database): Params<String>) -> Response {
    let resource = match Resources::connect(namespace()).await {
        Ok(target) => target.get("Database", "databases", &database).await,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match resource {
        Ok(Some(resource)) => inertia::render("Databases/Show", props! { resource => resource }).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "database not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// One managed cache with its spec and status.
pub async fn cache_detail(Params(cache): Params<String>) -> Response {
    let resource = match Resources::connect(namespace()).await {
        Ok(target) => target.get("Cache", "caches", &cache).await,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match resource {
        Ok(Some(resource)) => inertia::render("Caches/Show", props! { resource => resource }).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "cache not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// One queue worker with its spec and status.
pub async fn queue_detail(Params(queue): Params<String>) -> Response {
    let resource = match Resources::connect(namespace()).await {
        Ok(target) => target.get("Queue", "queues", &queue).await,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match resource {
        Ok(Some(resource)) => inertia::render("Queues/Show", props! { resource => resource }).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "queue not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// One organization with its members, quotas, and applications.
pub async fn organization_detail(organization: Organization) -> laravel::Result<Page> {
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

    Ok(inertia::render(
        "Organizations/Show",
        props! { organization => organization, applications => applications, members => members },
    ))
}

/// One preview environment.
pub async fn preview_detail(preview: Preview) -> Page {
    inertia::render("Previews/Show", props! { preview => preview })
}
