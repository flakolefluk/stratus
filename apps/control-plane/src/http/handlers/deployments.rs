use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::http::handlers::pagination::PageQuery;
use crate::models::{Deployment, Environment};
use crate::services::access::{self, Access};
use crate::services::audit;
use crate::services::deployment_retention;

async fn authorize(deployment: &Deployment, access: Access) -> Result<(), Response> {
    let environment = Environment::find_or_fail(deployment.environment_id)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;
    access::require_environment(&environment, access).await
}

pub async fn index_json(
    environment: Environment,
    Query(page): Query<PageQuery>,
) -> laravel::Result<Json<Vec<Deployment>>> {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this environment",
        ));
    }
    let deployments = Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .order_by(Deployment::id.desc())
        .limit(page.limit())
        .offset(page.offset())
        .get()
        .await?;

    Ok(Json(deployments))
}

pub async fn show(deployment: Deployment) -> Response {
    if let Err(response) = authorize(&deployment, Access::View).await {
        return response;
    }
    inertia::render("Deployments/Show", props! { deployment }).into_response()
}

#[laravel::query]
pub struct CompareQuery {
    from: i64,
    to: i64,
}

/// Compare two deployments' image, digest, and commit.
pub async fn compare(Query(query): Query<CompareQuery>) -> Response {
    let from = match Deployment::find_or_fail(query.from).await {
        Ok(deployment) => deployment,
        Err(_) => return (StatusCode::NOT_FOUND, "from deployment not found").into_response(),
    };
    let to = match Deployment::find_or_fail(query.to).await {
        Ok(deployment) => deployment,
        Err(_) => return (StatusCode::NOT_FOUND, "to deployment not found").into_response(),
    };
    if let Err(response) = authorize(&from, Access::View).await {
        return response;
    }
    if let Err(response) = authorize(&to, Access::View).await {
        return response;
    }

    Json(crate::services::deployment_compare::comparison(&from, &to)).into_response()
}

pub async fn show_json(deployment: Deployment) -> Response {
    if let Err(response) = authorize(&deployment, Access::View).await {
        return response;
    }
    Json(deployment).into_response()
}

pub async fn logs_page(deployment: Deployment) -> Response {
    if let Err(response) = authorize(&deployment, Access::View).await {
        return response;
    }
    let logs = deployment.logs.clone().filter(|logs| !logs.trim().is_empty());

    inertia::render("Deployments/Logs", props! { deployment => deployment, logs => logs }).into_response()
}

/// Download the stored build logs as a text file.
pub async fn logs_download(deployment: Deployment) -> Response {
    if let Err(response) = authorize(&deployment, Access::View).await {
        return response;
    }
    let Some(logs) = deployment.logs.clone().filter(|logs| !logs.trim().is_empty()) else {
        return (StatusCode::NOT_FOUND, "no build logs for this deployment").into_response();
    };

    let mut response = logs.into_response();
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        "text/plain; charset=utf-8".parse().expect("valid header"),
    );
    headers.insert(
        "content-disposition",
        format!("attachment; filename=\"deployment-{}.log\"", deployment.id)
            .parse()
            .expect("valid header"),
    );

    response
}

pub async fn logs(deployment: Deployment) -> Response {
    if let Err(response) = authorize(&deployment, Access::View).await {
        return response;
    }
    match deployment.logs.filter(|logs| !logs.trim().is_empty()) {
        Some(logs) => (StatusCode::OK, logs).into_response(),
        None => (StatusCode::NOT_FOUND, "no build logs for this deployment").into_response(),
    }
}

pub async fn releases(environment: Environment) -> laravel::Result<Json<Vec<serde_json::Value>>> {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this environment",
        ));
    }
    let deployments = Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .filter(Deployment::status.eq("succeeded"))
        .order_by(Deployment::id.desc())
        .get()
        .await?;

    Ok(Json(
        deployments
            .into_iter()
            .map(|deployment| {
                serde_json::json!({
                    "id": deployment.id,
                    "image": deployment.image,
                    "digest": deployment.digest,
                    "commit_sha": deployment.commit_sha,
                    "created_at": deployment.created_at,
                })
            })
            .collect(),
    ))
}

/// Cancel from the dashboard, then return to the deployment.
pub async fn cancel_web(deployment: Deployment) -> Response {
    let id = deployment.id;
    let response = cancel(deployment).await;

    if response.status().is_success() {
        Redirect::to(&format!("/deployments/{id}")).into_response()
    } else {
        response
    }
}

pub async fn cancel(deployment: Deployment) -> Response {
    if let Err(response) = authorize(&deployment, Access::Write).await {
        return response;
    }

    let terminal = matches!(
        deployment.status.as_str(),
        "succeeded"
            | "build_failed"
            | "deploy_failed"
            | "health_failed"
            | "post_deploy_failed"
            | "cancelled"
            | "superseded"
    );

    if terminal {
        return (StatusCode::CONFLICT, "deployment is already terminal").into_response();
    }

    let mut deployment = deployment;
    if let Err(error) = update!(deployment {
        status: "cancelled".to_string(),
        failure_reason: Some("cancelled".to_string()),
        finished_at: Some(laravel::now()),
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "deployment.cancelled",
        "deployment",
        &deployment.id.to_string(),
        serde_json::json!({ "environment_id": deployment.environment_id }),
    )
    .await;

    Json(deployment).into_response()
}

#[laravel::input]
#[validate(anyone)]
pub struct PruneDeployments {
    older_than_days: Option<u32>,
    dry_run: Option<bool>,
}

/// Delete terminal deployment history older than the retention window.
pub async fn prune(Valid(form): Valid<PruneDeployments>) -> Response {
    let days = form
        .older_than_days
        .unwrap_or_else(deployment_retention::retention_days);
    let dry_run = form.dry_run.unwrap_or(false);

    match deployment_retention::prune(days, dry_run).await {
        Ok(result) => Json(result).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}
