use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::http::handlers::pagination::PageQuery;
use crate::models::{Application, Deployment, Environment, NotificationDelivery, Organization, Preview};
use crate::services::environments::EnvironmentTarget;
use crate::services::quotas;
use crate::services::resources::ResourceTarget;
use crate::services::secrets::EnvironmentSecrets;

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
    let applications = Application::query()
        .order_by(Application::name.asc())
        .limit(page.limit())
        .offset(page.offset())
        .get()
        .await?;

    Ok(Json(applications))
}

#[laravel::input]
#[validate(anyone)]
pub struct MoveApplication {
    #[validate(required, max_length(120))]
    organization: String,
}

/// Move an application to another organization from the dashboard.
pub async fn move_web(mut application: Application, Valid(form): Valid<MoveApplication>) -> Response {
    if let Err(response) =
        crate::services::access::authorize(application.organization_id, crate::services::access::Role::Admin).await
    {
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
    if let Err(response) = crate::services::access::require_membership(application.organization_id).await {
        return Err(laravel::abort_with(
            response.status(),
            "you are not a member of this organization",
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

    Ok(inertia::render(
        "Applications/Show",
        props! { application => application, environments => environments, previews => previews, organizations => organizations },
    ))
}

pub async fn notifications(
    application: Application,
    Query(page): Query<PageQuery>,
) -> laravel::Result<Json<Vec<NotificationDelivery>>> {
    let deliveries = NotificationDelivery::query()
        .filter(NotificationDelivery::application.eq(application.slug))
        .order_by(NotificationDelivery::id.desc())
        .limit(page.limit())
        .offset(page.offset())
        .get()
        .await?;

    Ok(Json(deliveries))
}

pub async fn overview(application: Application) -> Response {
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
    #[validate(max_length(120))]
    organization: Sometimes<Option<String>>,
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
    if let Err(response) =
        crate::services::access::authorize(application.organization_id, crate::services::access::Role::Admin).await
    {
        return response;
    }

    match crate::services::applications::delete_cascade(application).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn update(mut application: Application, Valid(form): Valid<UpdateApplication>) -> Response {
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
    })
    .await?;

    Ok(Redirect::to("/"))
}
