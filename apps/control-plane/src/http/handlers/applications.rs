use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::http::handlers::pagination::PageQuery;
use crate::models::{
    Application, ApplicationMember, Deployment, Environment, NotificationDelivery, Organization, Preview,
};
use crate::services::access::{self, Access, ApplicationRole};
use crate::services::environments::EnvironmentTarget;
use crate::services::notifications;
use crate::services::quotas;
use crate::services::resources::ResourceTarget;
use crate::services::secrets::EnvironmentSecrets;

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

    Redirect::to(&format!("/applications/{}", application.slug)).into_response()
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

    Ok(inertia::render(
        "Applications/Show",
        props! { application => application, environments => environments, previews => previews, organizations => organizations, members => members, deliveries => deliveries },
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

/// Retry from the dashboard, then return to the application.
pub async fn retry_notification_web(Params(delivery): Params<i64>) -> Response {
    let application = NotificationDelivery::find_or_fail(delivery)
        .await
        .map(|delivery| delivery.application)
        .unwrap_or_default();
    let response = retry_notification(Params(delivery)).await;

    if response.status().is_success() {
        Redirect::to(&format!("/applications/{application}")).into_response()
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
        Redirect::to(&format!("/applications/{slug}")).into_response()
    } else {
        response
    }
}

/// Re-send a stored notification delivery.
pub async fn retry_notification(Params(delivery): Params<i64>) -> Response {
    let delivery = match NotificationDelivery::find_or_fail(delivery).await {
        Ok(delivery) => delivery,
        Err(_) => return (StatusCode::NOT_FOUND, "delivery not found").into_response(),
    };
    let application = match Application::query()
        .filter(Application::slug.eq(&delivery.application))
        .first()
        .await
    {
        Ok(Some(application)) => application,
        Ok(None) => return (StatusCode::NOT_FOUND, "application not found").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    if let Err(response) = access::require_application(&application, Access::Write).await {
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

    let (databases, caches, queues) = match ResourceTarget::connect(namespace()).await {
        Ok(resources) => {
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
    #[validate(max_length(120))]
    organization: Sometimes<Option<String>>,
    #[validate(max_length(255))]
    root_directory: Sometimes<Option<String>>,
    #[validate(max_length(64))]
    framework: Sometimes<Option<String>>,
    #[validate(max_length(4096))]
    build_commands: Sometimes<Option<String>>,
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
        Redirect::to(&format!("/applications/{slug}")).into_response()
    } else {
        response
    }
}

/// Remove an application member from the dashboard.
pub async fn destroy_member_web(application: Application, Params((_, member)): Params<(String, i64)>) -> Response {
    let slug = application.slug.clone();
    let response = destroy_member(application, Params((String::new(), member))).await;

    if response.status().is_success() {
        Redirect::to(&format!("/applications/{slug}")).into_response()
    } else {
        response
    }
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
    #[validate(max_length(255))]
    root_directory: Option<String>,
    #[validate(max_length(64))]
    framework: Option<String>,
    #[validate(max_length(4096))]
    build_commands: Option<String>,
}

/// Save repository, branch, and notification URL from the dashboard.
pub async fn settings_web(application: Application, Valid(form): Valid<ApplicationSettings>) -> Response {
    let slug = application.slug.clone();
    let response = update(
        application,
        Valid(UpdateApplication {
            repository: form.repository,
            branch: form.branch,
            notifications_url: Sometimes::Present(form.notifications_url.filter(|url| !url.trim().is_empty())),
            notifications_email: Sometimes::Present(form.notifications_email.filter(|email| !email.trim().is_empty())),
            organization: Sometimes::Missing,
            root_directory: Sometimes::Present(form.root_directory.filter(|value| !value.trim().is_empty())),
            framework: Sometimes::Present(form.framework.filter(|value| !value.trim().is_empty())),
            build_commands: Sometimes::Present(form.build_commands.filter(|value| !value.trim().is_empty())),
        }),
    )
    .await;

    if response.status().is_success() {
        Redirect::to(&format!("/applications/{slug}")).into_response()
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

pub async fn destroy(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::Manage).await {
        return response;
    }

    match crate::services::applications::delete_cascade(application).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn update(mut application: Application, Valid(form): Valid<UpdateApplication>) -> Response {
    if let Err(response) = access::require_application(&application, Access::Manage).await {
        return response;
    }

    if let Some(repository) = form.repository
        && let Err(error) = update!(application {
            repository: Some(repository)
        })
        .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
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

    Json(application).into_response()
}

pub async fn store(Valid(form): Valid<StoreApplication>) -> laravel::Result<Json<Application>> {
    if let Err(error) = quotas::enforce_applications(form.organization_id).await {
        return Err(laravel::abort_with(StatusCode::CONFLICT, error));
    }

    let application = create!(Application {
        organization_id: form.organization_id,
        name: form.name,
        slug: form.slug,
        region: form.region,
        repository: form.repository,
        branch: form.branch.unwrap_or_else(|| "main".to_string()),
        root_directory: None,
        framework: None,
        runtime: "laravel-rust".to_string(),
        notifications_url: None,
        notifications_email: None,
        build_commands: None,
    })
    .await?;

    Ok(Json(application))
}

pub async fn store_web(Valid(form): Valid<StoreApplication>) -> laravel::Result<Redirect> {
    if let Err(error) = quotas::enforce_applications(form.organization_id).await {
        return Err(laravel::abort_with(StatusCode::CONFLICT, error));
    }

    let _application = create!(Application {
        organization_id: form.organization_id,
        name: form.name,
        slug: form.slug,
        region: form.region,
        repository: form.repository,
        branch: form.branch.unwrap_or_else(|| "main".to_string()),
        root_directory: None,
        framework: None,
        runtime: "laravel-rust".to_string(),
        notifications_url: None,
        notifications_email: None,
        build_commands: None,
    })
    .await?;

    Ok(Redirect::to("/"))
}
