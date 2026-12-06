use laravel::model::create;
use laravel::model::update;
use laravel::prelude::*;

use crate::models::{Domain, Environment};
use crate::services::environments::EnvironmentTarget;

#[laravel::input]
#[validate(anyone)]
pub struct StoreDomain {
    #[validate(required, max_length(255))]
    hostname: String,
}

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

pub async fn index_json(environment: Environment) -> laravel::Result<Json<Vec<Domain>>> {
    let domains = Domain::query()
        .filter(Domain::environment_id.eq(environment.id))
        .order_by(Domain::hostname.asc())
        .get()
        .await?;

    Ok(Json(domains))
}

pub async fn store(environment: Environment, Valid(form): Valid<StoreDomain>) -> Response {
    let domain = match create!(Domain {
        environment_id: environment.id,
        hostname: form.hostname,
        kind: "custom".to_string(),
        status: "active".to_string(),
    })
    .await
    {
        Ok(domain) => domain,
        Err(error) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    };

    let target = match EnvironmentTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => {
            return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response();
        }
    };

    if let Err(error) = target.add_host(&environment.slug, &domain.hostname).await {
        let _ = Domain::query().filter(Domain::id.eq(domain.id)).delete().await;
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    Json(domain).into_response()
}

pub async fn verify(mut domain: Domain) -> Response {
    let resolved = tokio::net::lookup_host((domain.hostname.as_str(), 80))
        .await
        .map(|mut addresses| addresses.next().is_some())
        .unwrap_or(false);
    let status = if resolved { "verified" } else { "pending" };

    if let Err(error) = update!(domain {
        status: status.to_string()
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    Json(domain).into_response()
}

pub async fn destroy(domain: Domain) -> Response {
    let environment = match Environment::find_or_fail(domain.environment_id).await {
        Ok(environment) => environment,
        Err(error) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    };

    if let Ok(target) = EnvironmentTarget::connect(namespace()).await
        && let Err(error) = target.remove_host(&environment.slug, &domain.hostname).await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    if let Err(error) = domain.delete().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    StatusCode::NO_CONTENT.into_response()
}
