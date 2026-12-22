use k8s_openapi::ByteString;
use k8s_openapi::api::core::v1::Secret;
use kube::api::{Api, Patch, PatchParams};
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde_json::json;

use crate::http::handlers::pagination::PageQuery;
use crate::models::{
    Application, ApplicationMember, Bucket, Deployment, Domain, Environment, NotificationDelivery, Organization,
    Preview,
};
use crate::services::access::{self, Access, ApplicationRole};
use crate::services::environments::EnvironmentTarget;
use crate::services::notifications::{self, DeliveryOwner};
use crate::services::quotas;
use crate::services::resources::ResourceTarget;

use super::users::resolve_user;

#[laravel::input]
#[validate(anyone)]
pub struct StoreApplication {
    #[validate(required)]
    organization_id: i64,
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, max_length(255))]
    slug: String,
    #[validate(required, max_length(64))]
    region: String,
    #[validate(max_length(255))]
    repository: Option<String>,
    #[validate(max_length(255))]
    branch: Option<String>,
    /// Registered cluster to deploy this application into (empty = local).
    #[validate(max_length(120))]
    cluster: Option<String>,
    /// Runtime identifier: `laravel-rust` (default), `php-laravel`, or `laravel-go`.
    #[validate(max_length(64))]
    runtime: Option<String>,
}

pub async fn index_json(Query(page): Query<PageQuery>) -> laravel::Result<Json<Vec<Application>>> {
    let mut applications = Application::query().order_by(Application::name.asc()).get().await?;

    let mut visible = Vec::new();
    for application in applications.drain(..) {
        if access::can_view_application(&application).await? {
            visible.push(application);
        }
    }

    let offset = page.offset() as usize;
    Ok(Json(
        visible.into_iter().skip(offset).take(page.limit() as usize).collect(),
    ))
}

#[laravel::input]
#[validate(anyone)]
pub struct MoveApplication {
    #[validate(required, max_length(120))]
    organization: String,
}

/// Move an application to another organization from the dashboard.
pub async fn move_web(mut application: Application, Valid(form): Valid<MoveApplication>) -> Response {
    if let Err(response) = access::require_application(&application, Access::Manage).await {
        return response;
    }

    let organization = match Organization::query()
        .filter(Organization::slug.eq(form.organization))
        .first()
        .await
    {
        Ok(Some(organization)) => organization,
        Ok(None) => return (StatusCode::NOT_FOUND, "organization not found").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    if let Err(response) = crate::services::access::require_membership(organization.id).await {
        return response;
    }

    if let Err(error) = update!(application {
        organization_id: organization.id
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    Redirect::to(format!("/applications/{}", application.slug)).into_response()
}

/// Download the application audit timeline as CSV.
pub async fn activity_csv(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    let csv = crate::services::audit::subject_csv("application", &application.slug, 500).await;
    crate::services::exports::csv_download(csv, &format!("{}-activity.csv", application.slug))
}

/// Download the visible applications as CSV.
pub async fn export_applications() -> Response {
    let allowed = match access::member_organization_ids().await {
        Ok(allowed) => allowed,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let applications = match Application::query().order_by(Application::name.asc()).get().await {
        Ok(applications) => applications,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let organizations = Organization::query().get().await.unwrap_or_default();

    let mut csv = String::from("name,slug,organization,region,runtime,branch,repository\n");
    for application in applications {
        if let Some(allowed) = &allowed
            && !allowed.contains(&application.organization_id)
        {
            continue;
        }
        let organization = organizations
            .iter()
            .find(|organization| organization.id == application.organization_id)
            .map(|organization| organization.slug.as_str())
            .unwrap_or_default();
        csv.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            crate::services::exports::csv_field(&application.name),
            crate::services::exports::csv_field(&application.slug),
            crate::services::exports::csv_field(organization),
            crate::services::exports::csv_field(&application.region),
            crate::services::exports::csv_field(&application.runtime),
            crate::services::exports::csv_field(&application.branch),
            crate::services::exports::csv_field(application.repository.as_deref().unwrap_or_default()),
        ));
    }

    crate::services::exports::csv_download(csv, "applications.csv")
}

pub async fn show(application: Application) -> laravel::Result<Page> {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this application",
        ));
    }

    let environments = Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .order_by(Environment::name.asc())
        .get()
        .await?;
    let previews = Preview::query()
        .filter(Preview::application_id.eq(application.id))
        .order_by(Preview::pull_request.desc())
        .get()
        .await?;

    let organizations = Organization::query().order_by(Organization::name.asc()).get().await?;
    let organizations = match crate::services::access::member_organization_ids().await? {
        Some(allowed) => organizations
            .into_iter()
            .filter(|organization| allowed.contains(&organization.id))
            .collect(),
        None => organizations,
    };

    let mut members = Vec::new();
    for member in ApplicationMember::query()
        .filter(ApplicationMember::application_id.eq(application.id))
        .get()
        .await?
    {
        let user = crate::models::User::query()
            .filter(crate::models::User::id.eq(member.user_id))
            .first()
            .await?;

        members.push(serde_json::json!({
            "id": member.id,
            "role": member.role,
            "user_id": member.user_id,
            "user": user,
        }));
    }

    let deliveries = NotificationDelivery::query()
        .filter(NotificationDelivery::application.eq(&application.slug))
        .order_by(NotificationDelivery::id.desc())
        .limit(20)
        .get()
        .await?;

    let has_notifications_secret = application.notifications_secret.is_some();
    let has_approval_webhook_secret = application.approval_webhook_secret.is_some();
    let bitbucket_repositories = match crate::services::bitbucket::token_for(application.organization_id).await {
        Ok(Some(token)) => crate::services::bitbucket::BitbucketClient::new(token)
            .repositories()
            .await
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let gitlab_projects = match crate::services::gitlab::token_for(application.organization_id).await {
        Ok(Some(token)) => crate::services::gitlab::GitlabClient::new(token)
            .projects()
            .await
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let github_repositories = match crate::services::github::token_for(application.organization_id).await {
        Ok(Some(token)) => crate::services::github::GithubClient::new(token)
            .repositories()
            .await
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let activity = crate::services::audit::subject_history("application", &application.slug, 20).await;

    let pending = environments
        .iter()
        .filter_map(|environment| {
            let pending = crate::services::config_staging::pending(environment);
            let summary = crate::services::config_staging::summary(&pending);
            let total = summary["total"].as_i64().unwrap_or(0);
            (total > 0).then(|| (environment.slug.clone(), serde_json::json!(total)))
        })
        .collect::<serde_json::Map<String, serde_json::Value>>();

    Ok(inertia::render(
        "Applications/Show",
        props! { application => application, environments => environments, previews => previews, organizations => organizations, members => members, deliveries => deliveries, has_notifications_secret => has_notifications_secret, has_approval_webhook_secret => has_approval_webhook_secret, activity => activity, pending => pending, github_repositories => github_repositories, gitlab_projects => gitlab_projects, bitbucket_repositories => bitbucket_repositories },
    ))
}

#[laravel::query]
pub struct ExportQuery {
    /// Include credential-like values instead of redacting them.
    include_secrets: Option<bool>,
}

fn export_response(manifest: serde_json::Value, slug: &str) -> Response {
    let mut response = Json(manifest).into_response();
    let headers = response.headers_mut();
    headers.insert("content-type", "application/json".parse().expect("valid header"));
    headers.insert(
        "content-disposition",
        format!("attachment; filename=\"{slug}-export.json\"")
            .parse()
            .expect("valid header"),
    );

    response
}

/// Portable manifest of the application, its environments, and resources.
pub async fn export(application: Application, Query(query): Query<ExportQuery>) -> Response {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    match crate::services::application_export::build(&application, query.include_secrets.unwrap_or(false)).await {
        Ok(manifest) => export_response(manifest, &application.slug),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Export from the dashboard; secrets stay redacted.
pub async fn export_web(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    match crate::services::application_export::build(&application, false).await {
        Ok(manifest) => export_response(manifest, &application.slug),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::query]
pub struct RetryNotificationQuery {
    #[validate(max_length(64))]
    return_to: Option<String>,
}

fn retry_redirect(application: &str, return_to: Option<&str>) -> String {
    match return_to.map(str::trim) {
        Some("notifications") => "/notifications".to_string(),
        _ => format!("/applications/{application}"),
    }
}

fn retry_target(application: &str, event: &str, return_to: Option<&str>) -> String {
    if notifications::delivery_owner(event) == DeliveryOwner::Organization {
        "/notifications".to_string()
    } else {
        retry_redirect(application, return_to)
    }
}

/// Retry from the dashboard, then return to the application or deliveries view.
pub async fn retry_notification_web(
    Params(delivery): Params<i64>,
    Query(query): Query<RetryNotificationQuery>,
) -> Response {
    let target = NotificationDelivery::find_or_fail(delivery)
        .await
        .ok()
        .map(|delivery| retry_target(&delivery.application, &delivery.event, query.return_to.as_deref()))
        .unwrap_or_else(|| "/notifications".to_string());
    let response = retry_notification(Params(delivery)).await;

    if response.status().is_success() {
        Redirect::to(&target).into_response()
    } else {
        response
    }
}

#[laravel::query]
pub struct NotificationQuery {
    #[default = 50]
    #[validate(min_value(1), max_value(500))]
    limit: u32,
    #[default = 0]
    offset: u64,
    /// `delivered` or `failed`.
    status: Option<String>,
    #[validate(max_length(128))]
    event: Option<String>,
    /// Only deliveries from the last N days.
    #[validate(min_value(1), max_value(3650))]
    days: Option<u32>,
}

fn valid_notification_status(status: &str) -> bool {
    status.is_empty() || status == "delivered" || status == "failed"
}

async fn filtered_notifications(
    application: &Application,
    query: &NotificationQuery,
) -> laravel::Result<Vec<NotificationDelivery>> {
    let mut deliveries = NotificationDelivery::query()
        .filter(NotificationDelivery::application.eq(&application.slug))
        .order_by(NotificationDelivery::id.desc())
        .limit(u64::from(query.limit))
        .offset(query.offset);

    if let Some(status) = query.status.as_deref().filter(|status| !status.is_empty()) {
        deliveries = deliveries.filter(NotificationDelivery::status.eq(status.to_string()));
    }
    if let Some(event) = query.event.as_deref().filter(|event| !event.is_empty()) {
        deliveries = deliveries.filter(NotificationDelivery::event.eq(event.to_string()));
    }
    if let Some(days) = query.days {
        let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
        deliveries = deliveries.filter(NotificationDelivery::created_at.ge(cutoff));
    }

    deliveries.get().await
}

async fn notification_total(application: &Application, query: &NotificationQuery) -> laravel::Result<u64> {
    let mut deliveries = NotificationDelivery::query().filter(NotificationDelivery::application.eq(&application.slug));

    if let Some(status) = query.status.as_deref().filter(|status| !status.is_empty()) {
        deliveries = deliveries.filter(NotificationDelivery::status.eq(status.to_string()));
    }
    if let Some(event) = query.event.as_deref().filter(|event| !event.is_empty()) {
        deliveries = deliveries.filter(NotificationDelivery::event.eq(event.to_string()));
    }
    if let Some(days) = query.days {
        let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
        deliveries = deliveries.filter(NotificationDelivery::created_at.ge(cutoff));
    }

    deliveries.count().await
}

pub async fn notifications(application: Application, Query(query): Query<NotificationQuery>) -> Response {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }
    if query
        .status
        .as_deref()
        .is_some_and(|status| !valid_notification_status(status))
    {
        return (StatusCode::UNPROCESSABLE_ENTITY, "status must be delivered or failed").into_response();
    }

    let deliveries = match filtered_notifications(&application, &query).await {
        Ok(deliveries) => deliveries,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let total = notification_total(&application, &query).await.unwrap_or(0);

    let mut response = Json(deliveries).into_response();
    if let Ok(value) = total.to_string().parse() {
        response.headers_mut().insert("x-total-count", value);
    }

    response
}

/// Export the filtered delivery log as CSV.
pub async fn notifications_export(application: Application, Query(query): Query<NotificationQuery>) -> Response {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }
    if query
        .status
        .as_deref()
        .is_some_and(|status| !valid_notification_status(status))
    {
        return (StatusCode::UNPROCESSABLE_ENTITY, "status must be delivered or failed").into_response();
    }

    let mut export = NotificationQuery {
        limit: 10_000,
        offset: 0,
        status: query.status,
        event: query.event,
        days: query.days,
    };
    export.limit = 10_000;
    let deliveries = match filtered_notifications(&application, &export).await {
        Ok(deliveries) => deliveries,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let field = |value: &str| {
        if value.contains(',') || value.contains('"') || value.contains('\n') {
            format!("\"{}\"", value.replace('"', "\"\""))
        } else {
            value.to_string()
        }
    };
    let mut csv = String::from("id,event,status,attempts,response_code,error,created_at\n");
    for delivery in deliveries {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            delivery.id,
            field(&delivery.event),
            field(&delivery.status),
            delivery.attempts,
            delivery.response_code.map(|code| code.to_string()).unwrap_or_default(),
            field(delivery.error.as_deref().unwrap_or_default()),
            field(&delivery.created_at.to_string()),
        ));
    }

    let mut response = csv.into_response();
    let headers = response.headers_mut();
    headers.insert("content-type", "text/csv; charset=utf-8".parse().expect("valid header"));
    headers.insert(
        "content-disposition",
        format!("attachment; filename=\"{}-notifications.csv\"", application.slug)
            .parse()
            .expect("valid header"),
    );

    response
}

/// Dashboard page with notification filters and pagination.
pub async fn notifications_page(application: Application, Query(query): Query<NotificationQuery>) -> Response {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }
    if query
        .status
        .as_deref()
        .is_some_and(|status| !valid_notification_status(status))
    {
        return (StatusCode::UNPROCESSABLE_ENTITY, "status must be delivered or failed").into_response();
    }

    let deliveries = match filtered_notifications(&application, &query).await {
        Ok(deliveries) => deliveries,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let total = notification_total(&application, &query).await.unwrap_or(0);

    inertia::render(
        "Applications/Notifications",
        props! {
            application => application,
            deliveries => deliveries,
            total => total,
            limit => query.limit,
            offset => query.offset,
            status => query.status,
            event => query.event,
            days => query.days
        },
    )
    .into_response()
}

/// Send a test webhook/email for the application's notification settings.
pub async fn test_notification(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    match notifications::test(&application).await {
        Ok(delivered) => Json(delivered).into_response(),
        Err(error) => (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    }
}

/// Test from the dashboard, then return to the application.
pub async fn test_notification_web(application: Application) -> Response {
    let slug = application.slug.clone();
    let response = test_notification(application).await;

    if response.status().is_success() {
        Redirect::to(format!("/applications/{slug}")).into_response()
    } else {
        response
    }
}

async fn authorize_delivery_retry(delivery: &NotificationDelivery) -> Result<(), Response> {
    let owner = notifications::delivery_owner(&delivery.event);

    if owner != DeliveryOwner::Organization {
        let application = match Application::query()
            .filter(Application::slug.eq(&delivery.application))
            .first()
            .await
        {
            Ok(application) => application,
            Err(error) => return Err((StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()),
        };
        if let Some(application) = application {
            return access::require_application(&application, Access::Write).await;
        }
        if owner == DeliveryOwner::Application {
            return Err((StatusCode::NOT_FOUND, "application not found").into_response());
        }
    }

    let organization = match Organization::query()
        .filter(Organization::slug.eq(&delivery.application))
        .first()
        .await
    {
        Ok(Some(organization)) => organization,
        Ok(None) if owner == DeliveryOwner::Either => {
            return Err((StatusCode::NOT_FOUND, "application not found").into_response());
        }
        Ok(None) => return Err((StatusCode::NOT_FOUND, "organization not found").into_response()),
        Err(error) => return Err((StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()),
    };
    access::authorize_permission(organization.id, access::Permission::OrganizationManage).await
}

/// Re-send a stored notification delivery.
pub async fn retry_notification(Params(delivery): Params<i64>) -> Response {
    let delivery = match NotificationDelivery::find_or_fail(delivery).await {
        Ok(delivery) => delivery,
        Err(_) => return (StatusCode::NOT_FOUND, "delivery not found").into_response(),
    };

    if let Err(response) = authorize_delivery_retry(&delivery).await {
        return response;
    }

    match notifications::retry(&delivery).await {
        Ok(id) => Json(serde_json::json!({
            "delivery": id,
            "retried": delivery.id,
            "url": delivery.url,
            "event": delivery.event,
        }))
        .into_response(),
        Err(error) => (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    }
}

pub async fn overview(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    let environments = match Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .get()
        .await
    {
        Ok(environments) => environments,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let environment_ids = environments
        .iter()
        .map(|environment| environment.id)
        .collect::<Vec<_>>();

    let previews = match Preview::query()
        .filter(Preview::application_id.eq(application.id))
        .count()
        .await
    {
        Ok(previews) => previews,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let deployments = match Deployment::query().get().await {
        Ok(deployments) => deployments
            .into_iter()
            .filter(|deployment| environment_ids.contains(&deployment.environment_id))
            .collect::<Vec<_>>(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let succeeded = deployments
        .iter()
        .filter(|deployment| deployment.status == "succeeded")
        .count();
    let failed = deployments
        .iter()
        .filter(|deployment| deployment.status.ends_with("_failed"))
        .count();
    let latest = deployments.iter().max_by_key(|deployment| deployment.id);

    let (databases, caches, queues) =
        match crate::services::clusters::ResourceScope::for_application(&application).await {
            Ok(scope) => {
                let resources = scope.resources();
                let databases = resources
                    .list("Database", "databases", &application.slug)
                    .await
                    .map(|items| items.len())
                    .unwrap_or(0);
                let caches = resources
                    .list("Cache", "caches", &application.slug)
                    .await
                    .map(|items| items.len())
                    .unwrap_or(0);
                let queues = resources
                    .list("Queue", "queues", &application.slug)
                    .await
                    .map(|items| items.len())
                    .unwrap_or(0);

                (databases, caches, queues)
            }
            Err(_) => (0, 0, 0),
        };

    Json(serde_json::json!({
        "application": {
            "slug": application.slug,
            "name": application.name,
            "notifications_url": application.notifications_url,
        },
        "environments": environments
            .iter()
            .map(|environment| serde_json::json!({
                "slug": environment.slug,
                "branch": environment.branch,
                "status": environment.status,
            }))
            .collect::<Vec<_>>(),
        "previews": previews,
        "deployments": {
            "total": deployments.len(),
            "succeeded": succeeded,
            "failed": failed,
            "latest": latest.map(|deployment| serde_json::json!({
                "id": deployment.id,
                "status": deployment.status,
                "image": deployment.image,
            })),
        },
        "resources": {
            "databases": databases,
            "caches": caches,
            "queues": queues,
        },
    }))
    .into_response()
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateApplication {
    #[validate(max_length(255))]
    repository: Option<String>,
    #[validate(max_length(255))]
    branch: Option<String>,
    #[validate(max_length(2048))]
    notifications_url: Sometimes<Option<String>>,
    #[validate(max_length(255))]
    notifications_email: Sometimes<Option<String>>,
    #[validate(max_length(2048))]
    notifications_slack_url: Sometimes<Option<String>>,
    #[validate(max_length(2048))]
    log_drain_url: Sometimes<Option<String>>,
    /// HMAC secret for notification webhooks; empty clears it.
    #[validate(max_length(255))]
    notifications_secret: Sometimes<Option<String>>,
    /// Per-application webhook URL for approval events; null falls back to the organization's.
    #[validate(max_length(2048))]
    approval_webhook_url: Sometimes<Option<String>>,
    /// HMAC secret for approval webhooks; empty clears it.
    #[validate(max_length(255))]
    approval_webhook_secret: Sometimes<Option<String>>,
    #[validate(max_length(120))]
    organization: Sometimes<Option<String>>,
    #[validate(max_length(255))]
    root_directory: Sometimes<Option<String>>,
    #[validate(max_length(64))]
    framework: Sometimes<Option<String>>,
    #[validate(max_length(4096))]
    build_commands: Sometimes<Option<String>>,
    traffic_alert_5xx: Sometimes<Option<u32>>,
    wake_alert_ms: Sometimes<Option<u64>>,
    /// Branch the base database for every new preview.
    preview_database_branch: Option<bool>,
    /// Remote BuildKit address for this application's builds.
    #[validate(max_length(255))]
    buildkit_addr: Sometimes<Option<String>>,
    /// Registered cluster to deploy this application into (empty = local).
    #[validate(max_length(120))]
    cluster: Sometimes<Option<String>>,
    /// Runtime identifier: `laravel-rust`, `php-laravel`, or `laravel-go`.
    #[validate(max_length(64))]
    runtime: Sometimes<Option<String>>,
}

#[laravel::input]
#[validate(anyone)]
pub struct PreviewResource {
    preview: bool,
}

/// Toggle whether a managed resource is attached to preview environments.
pub async fn resource_preview(
    application: Application,
    Params((_, kind, name)): Params<(String, String, String)>,
    Valid(form): Valid<PreviewResource>,
) -> Response {
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }
    let (kind, plural) = match kind.as_str() {
        "databases" => ("Database", "databases"),
        "caches" => ("Cache", "caches"),
        "queues" => ("Queue", "queues"),
        _ => return (StatusCode::UNPROCESSABLE_ENTITY, "unknown resource kind").into_response(),
    };

    let target = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope.resources(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let Some(resource) = target.get(kind, plural, &name).await.ok().flatten() else {
        return (StatusCode::NOT_FOUND, "resource not found").into_response();
    };
    if resource
        .pointer("/spec/application")
        .and_then(serde_json::Value::as_str)
        != Some(&application.slug)
    {
        return (StatusCode::NOT_FOUND, "resource not found").into_response();
    }

    match target
        .update(kind, plural, &name, serde_json::json!({ "preview": form.preview }))
        .await
    {
        Ok(Some(resource)) => Json(resource).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "resource not found").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn resource_preview_web(
    application: Application,
    Params((organization, kind, name)): Params<(String, String, String)>,
    Valid(form): Valid<PreviewResource>,
) -> Response {
    let slug = application.slug.clone();
    let response = resource_preview(application, Params((organization, kind, name)), Valid(form)).await;
    if response.status().is_success() {
        Redirect::to(format!("/applications/{slug}/resources")).into_response()
    } else {
        response
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct DuplicateApplication {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, max_length(63))]
    slug: String,
}

/// Copy an application's configuration and environments (resources, domains,
/// previews, and Reverbs are not duplicated).
pub async fn duplicate(application: Application, Valid(form): Valid<DuplicateApplication>) -> Response {
    if let Err(response) = access::require_application(&application, Access::Manage).await {
        return response;
    }
    if !valid_import_slug(&form.slug) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "slug must be lowercase letters, digits, or hyphens",
        )
            .into_response();
    }
    match Application::query()
        .filter(Application::slug.eq(form.slug.clone()))
        .first()
        .await
    {
        Ok(Some(_)) => return (StatusCode::CONFLICT, "application slug is already used").into_response(),
        Ok(None) => {}
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }

    let mut manifest = match crate::services::application_export::build(&application, true).await {
        Ok(manifest) => manifest,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let Some(object) = manifest.as_object_mut() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "export produced no manifest").into_response();
    };
    object.insert(
        "application".to_string(),
        json!({
            "name": form.name,
            "slug": form.slug,
            "region": application.region,
            "repository": application.repository,
            "branch": application.branch,
            "root_directory": application.root_directory,
            "framework": application.framework,
            "runtime": application.runtime,
            "build_commands": application.build_command_list(),
        }),
    );
    if let Some(environments) = object.get_mut("environments").and_then(serde_json::Value::as_array_mut) {
        for environment in environments {
            environment["domains"] = json!([]);
        }
    }
    object.insert(
        "resources".to_string(),
        json!({ "databases": [], "caches": [], "queues": [], "buckets": [] }),
    );
    // Keep `previews` so the importer skips preview-derived environments.
    object.insert("reverbs".to_string(), json!([]));

    import_manifest(application.organization_id, serde_json::Value::Object(object.clone())).await
}

#[laravel::input]
#[validate(anyone)]
pub struct AddApplicationMember {
    #[validate(required, max_length(255))]
    user: String,
    #[validate(max_length(16))]
    role: Option<String>,
}

fn member_rows(members: Vec<ApplicationMember>) -> Vec<serde_json::Value> {
    members
        .into_iter()
        .map(|member| {
            serde_json::json!({
                "id": member.id,
                "user_id": member.user_id,
                "role": member.role,
            })
        })
        .collect()
}

/// List explicit application members.
pub async fn index_members(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    match ApplicationMember::query()
        .filter(ApplicationMember::application_id.eq(application.id))
        .get()
        .await
    {
        Ok(members) => Json(member_rows(members)).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

/// Add or update an application member from the API.
pub async fn store_member(application: Application, Valid(form): Valid<AddApplicationMember>) -> Response {
    if let Err(response) = access::require_application(&application, Access::Manage).await {
        return response;
    }

    let role = match form.role.as_deref() {
        Some(value) => match ApplicationRole::parse(value) {
            Some(role) => role,
            None => {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "role must be viewer, developer, or admin",
                )
                    .into_response();
            }
        },
        None => ApplicationRole::Developer,
    };

    let Some(user) = (match resolve_user(&form.user).await {
        Ok(user) => user,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }) else {
        return (StatusCode::NOT_FOUND, "user not found").into_response();
    };

    if let Ok(Some(mut existing)) = ApplicationMember::query()
        .filter(ApplicationMember::application_id.eq(application.id))
        .filter(ApplicationMember::user_id.eq(user.id))
        .first()
        .await
    {
        if let Err(error) = update!(existing {
            role: role.as_str().to_string()
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    } else if let Err(error) = create!(ApplicationMember {
        application_id: application.id,
        user_id: user.id,
        role: role.as_str().to_string(),
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    crate::services::audit::record(
        "application.member_set",
        "application",
        &application.slug,
        serde_json::json!({ "user": user.email, "role": role.as_str() }),
    )
    .await;

    Json(serde_json::json!({ "user": user, "role": role.as_str() })).into_response()
}

/// Remove an application member.
pub async fn destroy_member(application: Application, Params((_, member)): Params<(String, i64)>) -> Response {
    if let Err(response) = access::require_application(&application, Access::Manage).await {
        return response;
    }

    let member = match ApplicationMember::query()
        .filter(ApplicationMember::application_id.eq(application.id))
        .filter(ApplicationMember::id.eq(member))
        .first()
        .await
    {
        Ok(Some(member)) => member,
        Ok(None) => return (StatusCode::NOT_FOUND, "application member not found").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let user_id = member.user_id;

    if let Err(error) = member.delete().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    crate::services::audit::record(
        "application.member_removed",
        "application",
        &application.slug,
        serde_json::json!({ "user_id": user_id }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

/// Add or update an application member from the dashboard.
pub async fn store_member_web(application: Application, Valid(form): Valid<AddApplicationMember>) -> Response {
    let slug = application.slug.clone();
    let response = store_member(application, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/applications/{slug}")).into_response()
    } else {
        response
    }
}

/// Remove an application member from the dashboard.
pub async fn destroy_member_web(application: Application, Params((_, member)): Params<(String, i64)>) -> Response {
    let slug = application.slug.clone();
    let response = destroy_member(application, Params((String::new(), member))).await;

    if response.status().is_success() {
        Redirect::to(format!("/applications/{slug}")).into_response()
    } else {
        response
    }
}

fn parse_alert_threshold(value: &Option<String>, max: u64) -> Result<Option<u64>, Response> {
    let Some(value) = value.as_deref().map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let Ok(parsed) = value.parse::<u64>() else {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "alert threshold must be a number").into_response());
    };
    if parsed > max {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "alert threshold is too large").into_response());
    }

    Ok((parsed > 0).then_some(parsed))
}

#[laravel::input]
#[validate(anyone)]
pub struct ApplicationSettings {
    #[validate(max_length(255))]
    repository: Option<String>,
    #[validate(max_length(255))]
    branch: Option<String>,
    #[validate(max_length(2048))]
    notifications_url: Option<String>,
    #[validate(max_length(255))]
    notifications_email: Option<String>,
    #[validate(max_length(2048))]
    notifications_slack_url: Option<String>,
    #[validate(max_length(2048))]
    log_drain_url: Option<String>,
    #[validate(max_length(255))]
    notifications_secret: Option<String>,
    clear_notifications_secret: Option<bool>,
    #[validate(max_length(2048))]
    approval_webhook_url: Option<String>,
    #[validate(max_length(255))]
    approval_webhook_secret: Option<String>,
    clear_approval_webhook_secret: Option<bool>,
    #[validate(max_length(255))]
    root_directory: Option<String>,
    #[validate(max_length(64))]
    framework: Option<String>,
    #[validate(max_length(64))]
    runtime: Option<String>,
    #[validate(max_length(4096))]
    build_commands: Option<String>,
    traffic_alert_5xx: Option<String>,
    wake_alert_ms: Option<String>,
    preview_database_branch: Option<bool>,
    buildkit_addr: Option<String>,
}

/// Send a sample route alert to the application's configured channels.
pub async fn test_route_alert(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::Manage).await {
        return response;
    }

    let webhook = application
        .notifications_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty());
    let email = application
        .notifications_email
        .as_deref()
        .map(str::trim)
        .filter(|email| !email.is_empty());
    if webhook.is_none() && email.is_none() {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "set a notification URL or email first",
        )
            .into_response();
    }

    let payload = serde_json::json!({
        "application": application.slug,
        "event": "route.alert_test",
        "host": "test.siren.local",
        "errors_5xx": 1,
        "wake_ms": application.wake_alert_ms,
        "threshold": application.traffic_alert_5xx.unwrap_or(1),
    });
    let mut delivered = serde_json::json!({});

    if let Some(url) = webhook {
        crate::services::notifications::event(Some(url), application.notifications_secret.as_deref(), payload).await;
        delivered["webhook"] = serde_json::json!(url);
    }
    if let Some(email) = email {
        if let Err(error) = laravel::mail::to(email)
            .send(crate::mail::RouteAlertMail {
                host: "test.siren.local".to_string(),
                application: application.name.clone(),
                kind: "errors_5xx".to_string(),
                value: 1,
                threshold: application.traffic_alert_5xx.unwrap_or(1) as i64,
            })
            .await
        {
            return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response();
        }
        delivered["email"] = serde_json::json!(email);
    }

    crate::services::audit::record(
        "route.alert_tested",
        "application",
        &application.slug,
        delivered.clone(),
    )
    .await;

    Json(delivered).into_response()
}

pub async fn test_route_alert_web(application: Application) -> Response {
    let slug = application.slug.clone();
    let response = test_route_alert(application).await;

    if response.status().is_success() {
        Redirect::to(format!("/applications/{slug}")).into_response()
    } else {
        response
    }
}

/// Save repository, branch, and notification URL from the dashboard.
pub async fn settings_web(application: Application, Valid(form): Valid<ApplicationSettings>) -> Response {
    let slug = application.slug.clone();
    let traffic_alert_5xx = match parse_alert_threshold(&form.traffic_alert_5xx, 1_000_000) {
        Ok(value) => Sometimes::Present(value.map(|value| value as u32)),
        Err(response) => return response,
    };
    let wake_alert_ms = match parse_alert_threshold(&form.wake_alert_ms, 600_000) {
        Ok(value) => Sometimes::Present(value),
        Err(response) => return response,
    };
    let response = update(
        application,
        Valid(UpdateApplication {
            repository: form.repository,
            branch: form.branch,
            notifications_url: Sometimes::Present(form.notifications_url.filter(|url| !url.trim().is_empty())),
            notifications_email: Sometimes::Present(form.notifications_email.filter(|email| !email.trim().is_empty())),
            notifications_slack_url: Sometimes::Present(
                form.notifications_slack_url.filter(|url| !url.trim().is_empty()),
            ),
            log_drain_url: Sometimes::Present(form.log_drain_url.filter(|url| !url.trim().is_empty())),
            notifications_secret: if form.clear_notifications_secret.unwrap_or(false) {
                Sometimes::Present(None)
            } else {
                match form
                    .notifications_secret
                    .map(|secret| secret.trim().to_string())
                    .filter(|secret| !secret.is_empty())
                {
                    Some(secret) => Sometimes::Present(Some(secret)),
                    None => Sometimes::Missing,
                }
            },
            approval_webhook_url: Sometimes::Present(form.approval_webhook_url.filter(|url| !url.trim().is_empty())),
            approval_webhook_secret: if form.clear_approval_webhook_secret.unwrap_or(false) {
                Sometimes::Present(None)
            } else {
                match form
                    .approval_webhook_secret
                    .map(|secret| secret.trim().to_string())
                    .filter(|secret| !secret.is_empty())
                {
                    Some(secret) => Sometimes::Present(Some(secret)),
                    None => Sometimes::Missing,
                }
            },
            organization: Sometimes::Missing,
            root_directory: Sometimes::Present(form.root_directory.filter(|value| !value.trim().is_empty())),
            framework: Sometimes::Present(form.framework.filter(|value| !value.trim().is_empty())),
            runtime: Sometimes::Present(form.runtime.filter(|value| !value.trim().is_empty())),
            build_commands: Sometimes::Present(form.build_commands.filter(|value| !value.trim().is_empty())),
            traffic_alert_5xx,
            wake_alert_ms,
            preview_database_branch: form.preview_database_branch,
            buildkit_addr: Sometimes::Present(form.buildkit_addr.filter(|value| !value.trim().is_empty())),
            cluster: Sometimes::Missing,
        }),
    )
    .await;

    if response.status().is_success() {
        Redirect::to(format!("/applications/{slug}")).into_response()
    } else {
        response
    }
}

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

/// Delete from the dashboard, then return to the dashboard.
pub async fn destroy_web(application: Application) -> Response {
    let response = destroy(application).await;

    if response.status().is_success() {
        Redirect::to("/").into_response()
    } else {
        response
    }
}

/// Ship the application's buffered logs to its drain URL right now.
pub async fn run_log_drain(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::Manage).await {
        return response;
    }

    if application
        .log_drain_url
        .as_deref()
        .is_none_or(|url| url.trim().is_empty())
    {
        return (StatusCode::UNPROCESSABLE_ENTITY, "set a log drain URL first").into_response();
    }

    match crate::services::log_drain::drain(&application).await {
        Ok(lines) => Json(json!({ "application": application.slug, "lines": lines })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn run_log_drain_web(application: Application) -> Response {
    let slug = application.slug.clone();
    let response = run_log_drain(application).await;

    if response.status().is_success() {
        Redirect::to(format!("/applications/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn destroy(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::Manage).await {
        return response;
    }
    let slug = application.slug.clone();

    match crate::services::applications::delete_cascade(application).await {
        Ok(()) => {
            crate::services::audit::record("application.deleted", "application", &slug, json!({ "cascaded": true }))
                .await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn update(mut application: Application, Valid(form): Valid<UpdateApplication>) -> Response {
    if let Err(response) = access::require_application(&application, Access::Manage).await {
        return response;
    }

    let mut changes = serde_json::Map::new();
    if let Some(repository) = &form.repository {
        changes.insert("repository".to_string(), json!(repository));
    }
    if let Some(branch) = &form.branch {
        changes.insert("branch".to_string(), json!(branch));
    }
    if let Sometimes::Present(url) = &form.notifications_url {
        changes.insert("notifications_url".to_string(), json!(url));
    }
    if let Sometimes::Present(email) = &form.notifications_email {
        changes.insert("notifications_email".to_string(), json!(email));
    }
    if let Sometimes::Present(url) = &form.notifications_slack_url {
        changes.insert("notifications_slack_url".to_string(), json!(url));
    }
    if let Sometimes::Present(url) = &form.log_drain_url {
        changes.insert("log_drain_url".to_string(), json!(url));
    }
    if let Sometimes::Present(secret) = &form.notifications_secret {
        changes.insert(
            "notifications_secret".to_string(),
            json!(secret.as_deref().is_some_and(|secret| !secret.trim().is_empty())),
        );
    }
    if let Sometimes::Present(url) = &form.approval_webhook_url {
        changes.insert("approval_webhook_url".to_string(), json!(url));
    }
    if let Sometimes::Present(secret) = &form.approval_webhook_secret {
        changes.insert(
            "approval_webhook_secret".to_string(),
            json!(secret.as_deref().is_some_and(|secret| !secret.trim().is_empty())),
        );
    }
    if let Sometimes::Present(value) = &form.traffic_alert_5xx {
        changes.insert("traffic_alert_5xx".to_string(), json!(value));
    }
    if let Sometimes::Present(value) = &form.wake_alert_ms {
        changes.insert("wake_alert_ms".to_string(), json!(value));
    }
    if let Sometimes::Present(value) = &form.buildkit_addr {
        changes.insert("buildkit_addr".to_string(), json!(value));
    }
    for (field, key) in [
        (&form.root_directory, "root_directory"),
        (&form.framework, "framework"),
        (&form.build_commands, "build_commands"),
    ] {
        if let Sometimes::Present(value) = field {
            changes.insert(key.to_string(), json!(value));
        }
    }
    if let Sometimes::Present(Some(slug)) = &form.organization {
        changes.insert("organization".to_string(), json!(slug));
    }

    if let Some(repository) = form.repository {
        if let Err(error) = update!(application {
            repository: Some(repository.clone())
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
        application.repository = Some(repository);
        crate::services::github::auto_configure_webhook(&application).await;
    }

    if let Some(branch) = form.branch
        && let Err(error) = update!(application { branch: branch }).await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    if let Sometimes::Present(url) = form.notifications_url {
        let url = url.map(|url| url.trim().to_string()).filter(|url| !url.is_empty());

        if let Err(error) = update!(application { notifications_url: url }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(url) = form.notifications_slack_url {
        let url = url.map(|url| url.trim().to_string()).filter(|url| !url.is_empty());

        if let Err(error) = update!(application {
            notifications_slack_url: url
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(url) = form.log_drain_url {
        let url = url.map(|url| url.trim().to_string()).filter(|url| !url.is_empty());

        if let Err(error) = update!(application { log_drain_url: url }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(email) = form.notifications_email {
        let email = email
            .map(|email| email.trim().to_string())
            .filter(|email| !email.is_empty());

        if let Err(error) = update!(application {
            notifications_email: email
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(secret) = form.notifications_secret {
        let secret = secret
            .map(|secret| secret.trim().to_string())
            .filter(|secret| !secret.is_empty());

        if let Err(error) = update!(application {
            notifications_secret: secret
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(url) = form.approval_webhook_url {
        let url = url.map(|url| url.trim().to_string()).filter(|url| !url.is_empty());
        if let Some(url) = url.as_deref()
            && !super::organizations::valid_webhook_url(url)
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                "approval_webhook_url must be an http(s) URL",
            )
                .into_response();
        }
        if let Err(error) = update!(application {
            approval_webhook_url: url
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(secret) = form.approval_webhook_secret {
        let secret = secret
            .map(|secret| secret.trim().to_string())
            .filter(|secret| !secret.is_empty())
            .map(|secret| stratus_secrets::seal(&secret));

        if let Err(error) = update!(application {
            approval_webhook_secret: secret
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(value) = form.traffic_alert_5xx
        && let Err(error) = update!(application {
            traffic_alert_5xx: value.map(|value| value as i32)
        })
        .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    if let Sometimes::Present(value) = form.wake_alert_ms
        && let Err(error) = update!(application {
            wake_alert_ms: value.map(|value| value as i64)
        })
        .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    if let Some(branch) = form.preview_database_branch
        && let Err(error) = update!(application {
            preview_database_branch: branch
        })
        .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    if let Sometimes::Present(value) = form.buildkit_addr {
        let value = value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);
        if let Err(error) = update!(application { buildkit_addr: value }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(value) = form.cluster {
        let value = value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);

        if let Some(cluster) = &value {
            match crate::services::clusters::exists(cluster).await {
                Ok(true) => {}
                Ok(false) => {
                    return (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        format!("cluster `{cluster}` is not registered"),
                    )
                        .into_response();
                }
                Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
            }
        }

        changes.insert("cluster".to_string(), json!(value));
        if let Err(error) = update!(application { cluster: value }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(value) = &form.runtime {
        let raw = value.as_deref().map(str::trim).unwrap_or_default();
        if raw.is_empty() {
            return (StatusCode::UNPROCESSABLE_ENTITY, "runtime is required").into_response();
        }
        let runtime = match validate_runtime(raw) {
            Ok(runtime) => runtime,
            Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
        };
        changes.insert("runtime".to_string(), json!(runtime));
        if let Err(error) = update!(application {
            runtime: runtime.clone()
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    for (field, key) in [
        (&form.root_directory, "root_directory"),
        (&form.framework, "framework"),
        (&form.build_commands, "build_commands"),
    ] {
        if let Sometimes::Present(value) = field {
            let value = value
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToString::to_string);

            let result = match key {
                "root_directory" => update!(application { root_directory: value }).await,
                "framework" => update!(application { framework: value }).await,
                _ => update!(application { build_commands: value }).await,
            };

            if let Err(error) = result {
                return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
            }
        }
    }

    if let Sometimes::Present(Some(slug)) = form.organization {
        let organization = match Organization::query().filter(Organization::slug.eq(slug)).first().await {
            Ok(Some(organization)) => organization,
            Ok(None) => return (StatusCode::NOT_FOUND, "organization not found").into_response(),
            Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        };

        if let Err(error) = update!(application {
            organization_id: organization.id
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if !changes.is_empty() {
        crate::services::audit::record(
            "application.updated",
            "application",
            &application.slug,
            json!({ "changes": changes }),
        )
        .await;
    }

    Json(application).into_response()
}

#[laravel::input]
#[validate(anyone)]
pub struct ImportApplication {
    organization_id: i64,
    manifest: serde_json::Value,
    #[validate(max_length(63))]
    slug: Option<String>,
    #[validate(max_length(255))]
    name: Option<String>,
    /// Prefix for imported environment slugs; defaults to `<slug>-`.
    #[validate(max_length(32))]
    prefix: Option<String>,
    /// Must be true; creates an application and paused environments.
    confirm: bool,
}

fn validate_runtime(value: &str) -> Result<String, String> {
    let value = value.trim();
    match stratus_domain::RuntimeKind::parse(value) {
        Some(runtime) => Ok(runtime.as_str().to_string()),
        None => Err(stratus_domain::RuntimeKind::unsupported_message(value)),
    }
}

fn default_runtime() -> String {
    stratus_domain::RuntimeKind::DEFAULT.as_str().to_string()
}

fn validate_manifest_runtime(manifest_application: &serde_json::Value) -> Result<String, String> {
    let Some(value) = manifest_application.get("runtime") else {
        return Ok(default_runtime());
    };
    let Some(value) = value.as_str() else {
        return Err("manifest runtime must be a string".to_string());
    };
    if value.trim().is_empty() {
        return Ok(default_runtime());
    }
    validate_runtime(value)
}

fn valid_import_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 63
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-')
}

fn import_host(slug: &str) -> String {
    let base = std::env::var("STRATUS_BASE_DOMAIN").unwrap_or_else(|_| "apps.local".to_string());
    format!("{slug}.{}", base.trim_start_matches('.'))
}

fn import_slug(manifest_application: &serde_json::Value, requested: Option<&str>) -> String {
    requested
        .map(str::trim)
        .filter(|slug| !slug.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            manifest_application
                .get("slug")
                .and_then(serde_json::Value::as_str)
                .map(ToString::to_string)
        })
        .unwrap_or_default()
}

fn import_prefix(slug: &str, requested: Option<&str>) -> String {
    requested
        .map(str::trim)
        .filter(|prefix| !prefix.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("{slug}-"))
}

async fn rollback_import(
    target: &EnvironmentTarget,
    resources: &ResourceTarget,
    application: &Application,
    environments: &[Environment],
    created_resources: &[(String, String, String)],
) {
    for (kind, plural, name) in created_resources.iter().rev() {
        let _ = resources.delete(kind, plural, name).await;
    }
    for environment in environments {
        let _ = crate::services::reverb::remove_for(environment).await;
        let _ = target.delete(&environment.slug).await;
        let _ = environment.clone().delete().await;
    }
    if let Ok(buckets) = Bucket::query()
        .filter(Bucket::application_id.eq(application.id))
        .get()
        .await
        && let Ok(client) = kube::Client::try_default().await
    {
        let secrets: Api<Secret> = Api::namespaced(client, &namespace());
        for bucket in buckets {
            let _ = secrets
                .delete(&format!("{}-env", bucket.name), &Default::default())
                .await;
            let _ = bucket.delete().await;
        }
    }
    let _ = application.clone().delete().await;
}

#[laravel::input]
#[validate(anyone)]
pub struct WebImport {
    organization_id: i64,
    #[validate(required, max_length(10_000_000))]
    manifest: String,
    #[validate(max_length(63))]
    slug: Option<String>,
    #[validate(max_length(255))]
    name: Option<String>,
    #[validate(max_length(32))]
    prefix: Option<String>,
}

async fn import_organizations() -> Result<Vec<Organization>, Response> {
    let allowed = access::member_organization_ids()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;
    Organization::query()
        .order_by(Organization::name.asc())
        .get()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())
        .map(|organizations| {
            organizations
                .into_iter()
                .filter(|organization| {
                    allowed
                        .as_ref()
                        .is_none_or(|allowed| allowed.contains(&organization.id))
                })
                .collect()
        })
}

pub async fn import_page() -> Response {
    let organizations = match import_organizations().await {
        Ok(organizations) => organizations,
        Err(response) => return response,
    };

    let organization_id = organizations.first().map(|organization| organization.id).unwrap_or(0);
    inertia::render(
        "Applications/Import",
        props! { organizations => organizations, organization_id => organization_id, plan => None::<serde_json::Value>, manifest => "", slug => None::<String>, name => None::<String>, prefix => None::<String> },
    )
    .into_response()
}

/// Run the dry-run preview handler and return its JSON plan or its error response.
async fn preview_plan(form: PreviewImport) -> Result<serde_json::Value, Response> {
    let response = import_preview(Valid(form)).await;
    if !response.status().is_success() {
        return Err(response);
    }
    let body = axum::body::to_bytes(response.into_http().into_body(), 8 * 1024 * 1024)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;
    serde_json::from_slice(&body)
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())
}

fn preview_form(form: &WebImport) -> Result<PreviewImport, Response> {
    let manifest = serde_json::from_str::<serde_json::Value>(&form.manifest)
        .map_err(|_| (StatusCode::UNPROCESSABLE_ENTITY, "manifest must be valid JSON").into_response())?;

    Ok(PreviewImport {
        organization_id: form.organization_id,
        manifest,
        slug: form.slug.clone(),
        name: form.name.clone(),
        prefix: form.prefix.clone(),
    })
}

pub async fn import_preview_web(Valid(form): Valid<WebImport>) -> Response {
    let organizations = match import_organizations().await {
        Ok(organizations) => organizations,
        Err(response) => return response,
    };
    let plan = match preview_plan(match preview_form(&form) {
        Ok(preview) => preview,
        Err(response) => return response,
    })
    .await
    {
        Ok(plan) => plan,
        Err(response) => return response,
    };

    inertia::render(
        "Applications/Import",
        props! { organizations => organizations, organization_id => form.organization_id, plan => plan, manifest => form.manifest, slug => form.slug, name => form.name, prefix => form.prefix },
    )
    .into_response()
}

/// Download the dry-run plan as a JSON attachment.
pub async fn import_preview_download(Valid(form): Valid<WebImport>) -> Response {
    let plan = match preview_plan(match preview_form(&form) {
        Ok(preview) => preview,
        Err(response) => return response,
    })
    .await
    {
        Ok(plan) => plan,
        Err(response) => return response,
    };

    let mut response = Json(plan).into_response();
    let headers = response.headers_mut();
    headers.insert(
        "content-disposition",
        "attachment; filename=\"import-plan.json\""
            .parse()
            .expect("valid header"),
    );
    response
}

pub async fn import_execute_web(Valid(form): Valid<WebImport>) -> Response {
    let manifest = match serde_json::from_str::<serde_json::Value>(&form.manifest) {
        Ok(manifest) => manifest,
        Err(_) => return (StatusCode::UNPROCESSABLE_ENTITY, "manifest must be valid JSON").into_response(),
    };
    let slug = form
        .slug
        .as_deref()
        .map(str::trim)
        .filter(|slug| !slug.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            manifest
                .pointer("/application/slug")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        });

    let response = import(Valid(ImportApplication {
        organization_id: form.organization_id,
        manifest,
        slug: form.slug,
        name: form.name,
        prefix: form.prefix,
        confirm: true,
    }))
    .await;

    if response.status().is_success() {
        Redirect::to(format!("/applications/{slug}")).into_response()
    } else {
        response
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct PreviewImport {
    organization_id: i64,
    manifest: serde_json::Value,
    #[validate(max_length(63))]
    slug: Option<String>,
    #[validate(max_length(255))]
    name: Option<String>,
    #[validate(max_length(32))]
    prefix: Option<String>,
}

/// Environment slugs that belong to ephemeral previews and must not be imported.
fn preview_environment_slugs(manifest: &serde_json::Value) -> std::collections::HashSet<String> {
    manifest
        .get("previews")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|preview| preview.get("environment").and_then(serde_json::Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// Dry-run an import: report every planned name and collision without writing.
pub async fn import_preview(Valid(form): Valid<PreviewImport>) -> Response {
    if form.manifest.get("version").and_then(serde_json::Value::as_u64) != Some(1) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "unsupported manifest version").into_response();
    }
    let Some(manifest_application) = form.manifest.get("application") else {
        return (StatusCode::UNPROCESSABLE_ENTITY, "manifest has no application").into_response();
    };
    if let Err(error) = validate_manifest_runtime(manifest_application) {
        return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response();
    }
    let slug = import_slug(manifest_application, form.slug.as_deref());
    if !valid_import_slug(&slug) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "slug must be lowercase letters, digits, or hyphens",
        )
            .into_response();
    }
    let name = form
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            manifest_application
                .get("name")
                .and_then(serde_json::Value::as_str)
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| slug.clone());
    let prefix = import_prefix(&slug, form.prefix.as_deref());
    if !valid_import_slug(prefix.trim_end_matches('-'))
        || !prefix
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "prefix must be lowercase letters, digits, or hyphens",
        )
            .into_response();
    }

    if let Err(response) = access::require_membership(form.organization_id).await {
        return response;
    }

    let mut conflicts = Vec::new();
    let application_exists = matches!(
        Application::query()
            .filter(Application::slug.eq(slug.clone()))
            .first()
            .await,
        Ok(Some(_))
    );
    if application_exists {
        conflicts.push(format!("application {slug} exists"));
    }

    let preview_slugs = preview_environment_slugs(&form.manifest);
    let mut skipped_previews = Vec::new();
    let mut environments = Vec::new();
    for environment in form
        .manifest
        .get("environments")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(old_slug) = environment.get("slug").and_then(serde_json::Value::as_str) else {
            conflicts.push("environment without a slug".to_string());
            continue;
        };
        if preview_slugs.contains(old_slug) {
            skipped_previews.push(old_slug.to_string());
            continue;
        }
        let new_slug = format!("{prefix}{old_slug}");
        let exists = valid_import_slug(&new_slug)
            && matches!(
                Environment::query()
                    .filter(Environment::slug.eq(new_slug.clone()))
                    .first()
                    .await,
                Ok(Some(_))
            );
        if !valid_import_slug(&new_slug) {
            conflicts.push(format!("invalid environment slug {new_slug}"));
        } else if exists {
            conflicts.push(format!("environment {new_slug} exists"));
        }

        let mut domains = Vec::new();
        for domain in environment
            .get("domains")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(hostname) = domain.get("hostname").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let hostname = hostname.trim().trim_end_matches('.').to_ascii_lowercase();
            let domain_exists = matches!(
                Domain::query()
                    .filter(Domain::hostname.eq(hostname.clone()))
                    .first()
                    .await,
                Ok(Some(_))
            );
            if domain_exists {
                conflicts.push(format!("domain {hostname} exists"));
            }
            domains.push(serde_json::json!({ "hostname": hostname, "exists": domain_exists }));
        }

        environments.push(serde_json::json!({
            "old_slug": old_slug,
            "slug": new_slug,
            "host": import_host(&format!("{prefix}{old_slug}")),
            "exists": exists,
            "domains": domains,
        }));
    }

    let resources = match ResourceTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let mut planned_resources = serde_json::Map::new();
    for (kind, plural, key) in [
        ("Database", "databases", "databases"),
        ("Cache", "caches", "caches"),
        ("Queue", "queues", "queues"),
    ] {
        let mut rows = Vec::new();
        for object in form
            .manifest
            .get("resources")
            .and_then(|resources| resources.get(key))
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(old_name) = object.get("name").and_then(serde_json::Value::as_str) else {
                conflicts.push(format!("{kind} without a name"));
                continue;
            };
            let new_name = format!("{prefix}{old_name}");
            let exists = matches!(resources.get(kind, plural, &new_name).await, Ok(Some(_)));
            if exists {
                conflicts.push(format!("{kind} {new_name} exists"));
            }
            rows.push(serde_json::json!({ "old": old_name, "name": new_name, "exists": exists }));
        }
        planned_resources.insert(key.to_string(), serde_json::json!(rows));
    }

    let mut buckets = Vec::new();
    for object in form
        .manifest
        .get("resources")
        .and_then(|resources| resources.get("buckets"))
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(old_name) = object.get("name").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let new_name = format!("{prefix}{old_name}");
        let exists = matches!(
            Bucket::query().filter(Bucket::name.eq(new_name.clone())).first().await,
            Ok(Some(_))
        );
        if exists {
            conflicts.push(format!("bucket {new_name} exists"));
        }
        let credentials = object.get("access_key_id").is_some() && object.get("secret_access_key").is_some();
        buckets.push(serde_json::json!({
            "old": old_name,
            "name": new_name,
            "exists": exists,
            "credentials": credentials,
        }));
    }

    let existing_reverbs = resources.list_all("Reverb", "reverbs").await.unwrap_or_default();
    let mut reverbs = Vec::new();
    for plan in crate::services::application_import::reverb_plans(&form.manifest) {
        let new_slug = format!("{prefix}{}", plan.environment);
        let name = crate::services::reverb::reverb_name(&new_slug);
        let exists = existing_reverbs
            .iter()
            .any(|reverb| reverb.get("name").and_then(serde_json::Value::as_str) == Some(name.as_str()));
        let host = plan.hosts.first().cloned();
        let host_conflict = host
            .as_deref()
            .is_some_and(|host| crate::services::reverb::host_claimant(&existing_reverbs, &name, host).is_some());
        if exists {
            conflicts.push(format!("Reverb {name} exists"));
        }
        reverbs.push(serde_json::json!({
            "environment": new_slug,
            "name": name,
            "host": host,
            "host_conflict": host_conflict,
            "replicas": plan.replicas,
            "exists": exists,
        }));
    }

    Json(serde_json::json!({
        "application": { "slug": slug, "name": name, "exists": application_exists },
        "environments": environments,
        "skipped_previews": skipped_previews,
        "resources": planned_resources,
        "buckets": buckets,
        "reverbs": reverbs,
        "conflicts": conflicts,
        "creatable": conflicts.is_empty(),
    }))
    .into_response()
}

/// Import an application manifest: app config plus paused environments.
/// Managed resources and domains are reported as skipped.
/// Import a manifest built by a provider importer (Forge, ...).
pub async fn import_manifest(organization_id: i64, manifest: serde_json::Value) -> Response {
    import(Valid(ImportApplication {
        organization_id,
        manifest,
        slug: None,
        name: None,
        prefix: None,
        confirm: true,
    }))
    .await
}

pub async fn import(Valid(form): Valid<ImportApplication>) -> Response {
    if !form.confirm {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm must be true").into_response();
    }
    if form.manifest.get("version").and_then(serde_json::Value::as_u64) != Some(1) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "unsupported manifest version").into_response();
    }
    let Some(manifest_application) = form.manifest.get("application") else {
        return (StatusCode::UNPROCESSABLE_ENTITY, "manifest has no application").into_response();
    };
    let runtime = match validate_manifest_runtime(manifest_application) {
        Ok(runtime) => runtime,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    };
    let slug = import_slug(manifest_application, form.slug.as_deref());
    if !valid_import_slug(&slug) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "slug must be lowercase letters, digits, or hyphens",
        )
            .into_response();
    }
    let name = form
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            manifest_application
                .get("name")
                .and_then(serde_json::Value::as_str)
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| slug.clone());
    let prefix = import_prefix(&slug, form.prefix.as_deref());
    if !valid_import_slug(prefix.trim_end_matches('-'))
        || !prefix
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "prefix must be lowercase letters, digits, or hyphens",
        )
            .into_response();
    }

    if let Err(response) = access::require_membership(form.organization_id).await {
        return response;
    }
    let organization = match Organization::query()
        .filter(Organization::id.eq(form.organization_id))
        .first()
        .await
    {
        Ok(Some(organization)) => organization,
        Ok(None) => return (StatusCode::NOT_FOUND, "organization not found").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    if let Err(error) = quotas::enforce_applications(organization.id).await {
        return (StatusCode::CONFLICT, error).into_response();
    }

    match Application::query()
        .filter(Application::slug.eq(slug.clone()))
        .first()
        .await
    {
        Ok(Some(_)) => return (StatusCode::CONFLICT, format!("application {slug} already exists")).into_response(),
        Ok(None) => {}
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }

    let manifest_environments = form
        .manifest
        .get("environments")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let preview_slugs = preview_environment_slugs(&form.manifest);
    let mut skipped_previews = Vec::new();
    let mut planned = Vec::new();
    for environment in &manifest_environments {
        let Some(old_slug) = environment.get("slug").and_then(serde_json::Value::as_str) else {
            return (StatusCode::UNPROCESSABLE_ENTITY, "environment is missing slug").into_response();
        };
        if preview_slugs.contains(old_slug) {
            skipped_previews.push(old_slug.to_string());
            continue;
        }
        let new_slug = format!("{prefix}{old_slug}");
        if !valid_import_slug(&new_slug) {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("invalid environment slug {new_slug}"),
            )
                .into_response();
        }
        match Environment::query()
            .filter(Environment::slug.eq(new_slug.clone()))
            .first()
            .await
        {
            Ok(Some(_)) => {
                return (StatusCode::CONFLICT, format!("environment {new_slug} already exists")).into_response();
            }
            Ok(None) => {}
            Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        }
        planned.push((environment.clone(), new_slug));
    }

    let env_renames = planned
        .iter()
        .filter_map(|(environment, new_slug)| {
            environment
                .get("slug")
                .and_then(serde_json::Value::as_str)
                .map(|old_slug| (old_slug.to_string(), new_slug.clone()))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let reverb_plan = crate::services::application_import::reverb_plans(&form.manifest);

    let resources_target = match ResourceTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let mut resource_plan = Vec::new();
    for (kind, plural, key, usage) in [
        ("Database", "databases", "databases", Some(quotas::UsageKind::Database)),
        ("Cache", "caches", "caches", Some(quotas::UsageKind::Cache)),
        ("Queue", "queues", "queues", Some(quotas::UsageKind::Queue)),
    ] {
        let Some(objects) = form
            .manifest
            .get("resources")
            .and_then(|resources| resources.get(key))
            .and_then(serde_json::Value::as_array)
        else {
            continue;
        };

        for object in objects {
            let Some(old_name) = object.get("name").and_then(serde_json::Value::as_str) else {
                return (StatusCode::UNPROCESSABLE_ENTITY, format!("{kind} is missing a name")).into_response();
            };
            let new_name = format!("{prefix}{old_name}");
            if !valid_import_slug(&new_name) {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!("invalid {kind} name {new_name}"),
                )
                    .into_response();
            }
            match resources_target.get(kind, plural, &new_name).await {
                Ok(Some(_)) => {
                    return (StatusCode::CONFLICT, format!("{kind} {new_name} already exists")).into_response();
                }
                Ok(None) => {}
                Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
            }

            let Some(mut spec) = object.get("spec").cloned().filter(|spec| spec.is_object()) else {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!("{kind} {old_name} has no spec"),
                )
                    .into_response();
            };
            spec["application"] = serde_json::json!(slug);
            if kind == "Queue"
                && let Some(old_env) = spec.get("environment").and_then(serde_json::Value::as_str)
                && let Some(new_env) = env_renames.get(old_env)
            {
                spec["environment"] = serde_json::json!(new_env);
            }
            resource_plan.push((kind, plural, old_name.to_string(), new_name, spec, usage));
        }
    }

    let build_commands = manifest_application
        .get("build_commands")
        .and_then(serde_json::Value::as_array)
        .map(|commands| {
            commands
                .iter()
                .filter_map(serde_json::Value::as_str)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .filter(|commands| !commands.is_empty());
    let application = match create!(Application {
        organization_id: organization.id,
        name: name,
        slug: slug.clone(),
        region: manifest_application
            .get("region")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("local")
            .to_string(),
        repository: manifest_application
            .get("repository")
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string),
        branch: manifest_application
            .get("branch")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("main")
            .to_string(),
        root_directory: manifest_application
            .get("root_directory")
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string),
        framework: manifest_application
            .get("framework")
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string),
        runtime,
        notifications_url: None,
        notifications_email: manifest_application
            .get("notifications_email")
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string),
        notifications_secret: None,
        approval_webhook_url: None,
        approval_webhook_secret: None,
        build_commands: build_commands,
        preview_database_branch: false,
        buildkit_addr: None,
        idempotency_key: None,
    })
    .await
    {
        Ok(application) => application,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let target = match EnvironmentTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => {
            let _ = application.delete().await;
            return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response();
        }
    };
    let mut created = Vec::new();
    let mut created_resources: Vec<(String, String, String)> = Vec::new();
    let mut resource_renames = std::collections::BTreeMap::new();
    let mut imported_resources: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    let mut skipped_env_keys: Vec<String> = Vec::new();
    let mut imported_domains = 0;
    let mut skipped_domains = 0;
    let mut imported_buckets = 0;
    let mut pending_buckets = 0;
    let mut imported_reverbs = 0;
    let mut skipped_buckets = 0;
    if let Some(objects) = form
        .manifest
        .get("resources")
        .and_then(|resources| resources.get("buckets"))
        .and_then(serde_json::Value::as_array)
    {
        let client = match kube::Client::try_default().await {
            Ok(client) => client,
            Err(error) => {
                let _ = application.clone().delete().await;
                return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response();
            }
        };
        let secrets: Api<Secret> = Api::namespaced(client, &namespace());

        for object in objects {
            let Some(old_name) = object.get("name").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let new_name = format!("{prefix}{old_name}");
            if !valid_import_slug(&new_name) {
                rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!("invalid bucket name {new_name}"),
                )
                    .into_response();
            }
            let (Some(endpoint), Some(bucket_name)) = (
                object.get("endpoint").and_then(serde_json::Value::as_str),
                object.get("bucket_name").and_then(serde_json::Value::as_str),
            ) else {
                skipped_buckets += 1;
                continue;
            };
            let credentials = match (
                object.get("access_key_id").and_then(serde_json::Value::as_str),
                object.get("secret_access_key").and_then(serde_json::Value::as_str),
            ) {
                (Some(access_key_id), Some(secret_access_key)) => Some((access_key_id, secret_access_key)),
                _ => None,
            };

            match Bucket::query().filter(Bucket::name.eq(new_name.clone())).first().await {
                Ok(Some(_)) => {
                    rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
                    return (StatusCode::CONFLICT, format!("bucket {new_name} already exists")).into_response();
                }
                Ok(None) => {}
                Err(error) => {
                    rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
                    return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
                }
            }

            let region = object
                .get("region")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("us-east-1")
                .to_string();
            let path_style = object
                .get("path_style")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            if let Some((access_key_id, secret_access_key)) = credentials {
                let mut data = std::collections::BTreeMap::new();
                for (key, value) in [
                    ("AWS_ACCESS_KEY_ID", access_key_id.to_string()),
                    ("AWS_SECRET_ACCESS_KEY", secret_access_key.to_string()),
                    ("AWS_DEFAULT_REGION", region.clone()),
                    ("AWS_ENDPOINT_URL", endpoint.trim_end_matches('/').to_string()),
                    ("AWS_BUCKET", bucket_name.to_string()),
                    ("AWS_USE_PATH_STYLE_ENDPOINT", path_style.to_string()),
                ] {
                    data.insert(key.to_string(), ByteString(value.into_bytes()));
                }
                if let Err(error) = secrets
                    .patch(
                        &format!("{new_name}-env"),
                        &PatchParams::apply("stratus-control-plane").force(),
                        &Patch::Apply(Secret {
                            metadata: k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta {
                                name: Some(format!("{new_name}-env")),
                                namespace: Some(namespace()),
                                ..Default::default()
                            },
                            data: Some(data),
                            type_: Some("Opaque".to_string()),
                            ..Default::default()
                        }),
                    )
                    .await
                {
                    rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
                    return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response();
                }
            } else {
                pending_buckets += 1;
            }

            if let Err(error) = create!(Bucket {
                application_id: application.id,
                name: new_name.clone(),
                endpoint: endpoint.trim_end_matches('/').to_string(),
                region: region,
                bucket_name: bucket_name.to_string(),
                path_style: path_style,
            })
            .await
            {
                let _ = secrets.delete(&format!("{new_name}-env"), &Default::default()).await;
                rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
                return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
            }
            imported_buckets += 1;
        }
    }

    for (kind, plural, old_name, new_name, spec, usage) in resource_plan {
        if let Some(usage) = usage
            && let Err(error) = quotas::enforce_usage(&application, usage).await
        {
            rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
            return (StatusCode::CONFLICT, error).into_response();
        }
        if let Err(error) = quotas::enforce_resources(&application, kind).await {
            rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
            return (StatusCode::CONFLICT, error).into_response();
        }
        if let Err(error) = resources_target.apply(kind, plural, &new_name, spec).await {
            rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
            return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
        }

        resource_renames.insert(old_name, new_name.clone());
        *imported_resources.entry(kind).or_default() += 1;
        created_resources.push((kind.to_string(), plural.to_string(), new_name));
    }

    for (environment, new_slug) in planned {
        if let Err(error) = quotas::enforce_environments(&application).await {
            rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
            return (StatusCode::CONFLICT, error).into_response();
        }

        let old_name = environment
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&new_slug)
            .to_string();
        let old_slug = environment
            .get("slug")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&new_slug)
            .to_string();
        let branch = environment
            .get("spec")
            .and_then(|spec| spec.get("branch"))
            .and_then(serde_json::Value::as_str)
            .or_else(|| environment.get("branch").and_then(serde_json::Value::as_str))
            .unwrap_or("main")
            .to_string();
        let host = import_host(&new_slug);
        let mut hosts = vec![host.clone()];
        let mut domain_hosts = Vec::new();
        for domain in environment
            .get("domains")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(hostname) = domain.get("hostname").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let hostname = hostname.trim().trim_end_matches('.').to_ascii_lowercase();
            if hostname.is_empty() || hostname.contains('/') {
                skipped_domains += 1;
                continue;
            }
            match Domain::query()
                .filter(Domain::hostname.eq(hostname.clone()))
                .first()
                .await
            {
                Ok(Some(_)) => {
                    skipped_domains += 1;
                    continue;
                }
                Ok(None) => {}
                Err(error) => {
                    rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
                    return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
                }
            }
            hosts.push(hostname.clone());
            domain_hosts.push(hostname);
        }

        let spec = environment.get("spec").cloned().unwrap_or(serde_json::Value::Null);
        let (mut spec, redacted) = crate::services::application_import::env_spec(spec, &host);
        crate::services::application_import::rewrite_env_links(&mut spec, &resource_renames);
        // Reverb variables belong to the source server; the imported environment
        // gets its own CR (with fresh credentials) below.
        crate::services::reverb::strip_managed_env(&mut spec);
        spec["hosts"] = serde_json::json!(hosts);
        spec["application"] = serde_json::json!(slug);
        spec["branch"] = serde_json::json!(branch);
        skipped_env_keys.extend(redacted);

        let image = spec
            .get("image")
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string);
        let record = match create!(Environment {
            application_id: application.id,
            name: format!("{old_name} (imported)"),
            slug: new_slug.clone(),
            branch: branch.clone(),
            status: "active".to_string(),
            settings: Some(serde_json::json!({ "host": host, "image": image }).to_string()),
        })
        .await
        {
            Ok(environment) => environment,
            Err(error) => {
                rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
                return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
            }
        };

        for hostname in domain_hosts {
            match create!(Domain {
                environment_id: record.id,
                hostname: hostname.clone(),
                kind: "custom".to_string(),
                status: "pending".to_string(),
            })
            .await
            {
                Ok(_) => imported_domains += 1,
                Err(error) => {
                    let _ = record.clone().delete().await;
                    rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
                    return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
                }
            }
        }

        if let Err(error) = target.apply_spec(&new_slug, spec).await {
            let _ = record.delete().await;
            rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
            return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
        }

        if let Some(reverb) = reverb_plan.iter().find(|reverb| reverb.environment == old_slug) {
            let input = crate::services::reverb::AttachInput {
                host: reverb.hosts.first().cloned(),
                replicas: Some(reverb.replicas),
                allowed_origins: None,
            };
            let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
                Ok(scope) => scope,
                Err(error) => {
                    rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
                    return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
                }
            };
            let attached = match crate::services::reverb::attach(&scope, &new_slug, &application.runtime, input).await {
                Err(error) if crate::services::reverb::is_conflict(&error) => {
                    crate::services::reverb::attach(
                        &scope,
                        &new_slug,
                        &application.runtime,
                        crate::services::reverb::AttachInput {
                            host: None,
                            replicas: Some(reverb.replicas),
                            allowed_origins: None,
                        },
                    )
                    .await
                }
                other => other,
            };
            if let Err(error) = attached {
                let _ = record.delete().await;
                rollback_import(&target, &resources_target, &application, &created, &created_resources).await;
                return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
            }
            imported_reverbs += 1;
        }

        created.push(record);
    }

    crate::services::audit::record(
        "application.imported",
        "application",
        &slug,
        serde_json::json!({
            "environments": created.iter().map(|environment| environment.slug.clone()).collect::<Vec<_>>(),
            "imported_resources": imported_resources,
            "imported_domains": imported_domains,
            "imported_buckets": imported_buckets,
            "imported_reverbs": imported_reverbs,
            "pending_bucket_credentials": pending_buckets,
            "skipped_domains": skipped_domains,
            "skipped_buckets": skipped_buckets,
            "skipped_previews": skipped_previews,
        }),
    )
    .await;

    Json(serde_json::json!({
        "application": application,
        "environments": created.iter().map(|environment| environment.slug.clone()).collect::<Vec<_>>(),
        "resources": imported_resources,
        "domains": imported_domains,
        "buckets": imported_buckets,
        "reverbs": imported_reverbs,
        "pending_bucket_credentials": pending_buckets,
        "skipped": {
            "domains": skipped_domains,
            "buckets": skipped_buckets,
            "previews": skipped_previews,
            "redacted_env_keys": skipped_env_keys,
        },
    }))
    .into_response()
}

pub async fn store(
    headers: laravel::axum::http::HeaderMap,
    Valid(form): Valid<StoreApplication>,
) -> laravel::Result<Json<Application>> {
    if let Err(response) = access::require_membership(form.organization_id).await {
        return Err(laravel::abort_with(
            response.status(),
            "you are not a member of this organization",
        ));
    }
    let idempotency_key = headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|key| !key.is_empty() && key.len() <= 255)
        .map(ToString::to_string);
    if let Some(key) = &idempotency_key
        && let Some(existing) = Application::query()
            .filter(Application::organization_id.eq(form.organization_id))
            .filter(Application::idempotency_key.eq(key.clone()))
            .first()
            .await?
    {
        return Ok(Json(existing));
    }
    if let Err(error) = quotas::enforce_applications(form.organization_id).await {
        return Err(laravel::abort_with(StatusCode::CONFLICT, error));
    }

    let runtime = match form.runtime.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => {
            validate_runtime(value).map_err(|error| laravel::abort_with(StatusCode::UNPROCESSABLE_ENTITY, error))?
        }
        None => default_runtime(),
    };
    let cluster = form
        .cluster
        .as_deref()
        .map(str::trim)
        .filter(|cluster| !cluster.is_empty())
        .map(ToString::to_string);
    if let Some(cluster) = &cluster
        && !crate::services::clusters::exists(cluster)
            .await
            .map_err(|error| laravel::abort_with(StatusCode::INTERNAL_SERVER_ERROR, error))?
    {
        return Err(laravel::abort_with(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("cluster `{cluster}` is not registered"),
        ));
    }

    let application = match create!(Application {
        organization_id: form.organization_id,
        name: form.name,
        slug: form.slug,
        region: form.region,
        repository: form.repository,
        branch: form.branch.unwrap_or_else(|| "main".to_string()),
        root_directory: None,
        framework: None,
        runtime,
        notifications_url: None,
        notifications_email: None,
        notifications_secret: None,
        approval_webhook_url: None,
        approval_webhook_secret: None,
        build_commands: None,
        preview_database_branch: false,
        cluster,
        buildkit_addr: None,
        idempotency_key,
    })
    .await
    {
        Ok(application) => application,
        Err(error) if laravel::db::is_unique_violation(&error) => {
            if let Some(key) = headers
                .get("idempotency-key")
                .and_then(|value| value.to_str().ok())
                .map(str::trim)
                && let Some(existing) = Application::query()
                    .filter(Application::organization_id.eq(form.organization_id))
                    .filter(Application::idempotency_key.eq(key.to_string()))
                    .first()
                    .await?
            {
                return Ok(Json(existing));
            }

            return Err(laravel::abort_with(StatusCode::CONFLICT, "application already exists"));
        }
        Err(error) => {
            return Err(laravel::abort_with(
                StatusCode::INTERNAL_SERVER_ERROR,
                error.to_string(),
            ));
        }
    };

    crate::services::audit::record(
        "application.created",
        "application",
        &application.slug,
        json!({
            "name": application.name,
            "repository": application.repository,
            "region": application.region,
        }),
    )
    .await;

    crate::services::github::auto_configure_webhook(&application).await;

    Ok(Json(application))
}

pub async fn store_web(Valid(form): Valid<StoreApplication>) -> laravel::Result<Redirect> {
    if let Err(response) = access::require_membership(form.organization_id).await {
        return Err(laravel::abort_with(
            response.status(),
            "you are not a member of this organization",
        ));
    }
    if let Err(error) = quotas::enforce_applications(form.organization_id).await {
        return Err(laravel::abort_with(StatusCode::CONFLICT, error));
    }

    let runtime = match form.runtime.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => {
            validate_runtime(value).map_err(|error| laravel::abort_with(StatusCode::UNPROCESSABLE_ENTITY, error))?
        }
        None => default_runtime(),
    };
    let application = create!(Application {
        organization_id: form.organization_id,
        name: form.name,
        slug: form.slug,
        region: form.region,
        repository: form.repository,
        branch: form.branch.unwrap_or_else(|| "main".to_string()),
        root_directory: None,
        framework: None,
        runtime,
        notifications_url: None,
        notifications_email: None,
        notifications_secret: None,
        approval_webhook_url: None,
        approval_webhook_secret: None,
        build_commands: None,
        preview_database_branch: false,
        buildkit_addr: None,
        idempotency_key: None,
    })
    .await?;

    crate::services::github::auto_configure_webhook(&application).await;

    Ok(Redirect::to("/"))
}

#[cfg(test)]
mod tests {
    use super::{retry_redirect, retry_target, validate_manifest_runtime, validate_runtime};
    use serde_json::json;

    #[test]
    fn runtime_validation_accepts_known_and_rejects_unknown() {
        assert_eq!(validate_runtime("laravel-rust").unwrap(), "laravel-rust");
        assert_eq!(validate_runtime(" php-laravel ").unwrap(), "php-laravel");
        assert_eq!(validate_runtime("laravel-go").unwrap(), "laravel-go");
        let error = validate_runtime("node").unwrap_err();
        assert!(error.contains("unsupported runtime"));
        assert!(error.contains("php-laravel"));
        assert!(error.contains("laravel-go"));
    }

    #[test]
    fn manifest_runtime_defaults_and_validates() {
        assert_eq!(validate_manifest_runtime(&json!({})).unwrap(), "laravel-rust");
        assert_eq!(
            validate_manifest_runtime(&json!({ "runtime": "php-laravel" })).unwrap(),
            "php-laravel"
        );
        assert_eq!(
            validate_manifest_runtime(&json!({ "runtime": "laravel-go" })).unwrap(),
            "laravel-go"
        );
        assert_eq!(
            validate_manifest_runtime(&json!({ "runtime": "" })).unwrap(),
            "laravel-rust"
        );
        assert!(validate_manifest_runtime(&json!({ "runtime": "python" })).is_err());
        assert!(validate_manifest_runtime(&json!({ "runtime": 3 })).is_err());
    }

    #[test]
    fn retry_redirects_to_app_by_default() {
        assert_eq!(retry_redirect("siren", None), "/applications/siren");
        assert_eq!(retry_redirect("siren", Some("elsewhere")), "/applications/siren");
    }

    #[test]
    fn retry_redirects_to_deliveries_view_when_requested() {
        assert_eq!(retry_redirect("siren", Some("notifications")), "/notifications");
    }

    #[test]
    fn organization_deliveries_redirect_to_the_deliveries_view() {
        assert_eq!(retry_target("local", "organization.test", None), "/notifications");
        assert_eq!(retry_target("local", "api_usage.spike", None), "/notifications");
        assert_eq!(
            retry_target("siren", "deployment.succeeded", None),
            "/applications/siren"
        );
    }
}
