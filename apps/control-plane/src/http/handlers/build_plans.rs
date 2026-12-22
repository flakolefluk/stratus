use std::collections::BTreeMap;

use laravel::prelude::*;

use crate::models::{Application, Environment};
use crate::services::build::{base_image_override, plan_for_runtime_with_root};
use crate::services::environments::EnvironmentTarget;

#[laravel::query]
pub struct BuildPlanQuery {
    /// Include that environment's non-secret variables in the PHP/Go build `.env`.
    #[validate(max_length(255))]
    environment: Option<String>,
}

/// Show the deterministic build plan for an application.
///
/// M1 uses this in the deploy job; exposing it makes the contract debuggable.
/// With `?environment=<slug>`, PHP and Go plans include only that environment's
/// non-secret variables as the build-time `.env`.
pub async fn show(application: Application, Query(query): Query<BuildPlanQuery>) -> Response {
    let mut variables = BTreeMap::new();
    if let Some(slug) = query
        .environment
        .as_deref()
        .map(str::trim)
        .filter(|slug| !slug.is_empty())
    {
        let environment = match Environment::query()
            .filter(Environment::application_id.eq(application.id))
            .filter(Environment::slug.eq(slug))
            .first()
            .await
        {
            Ok(Some(environment)) => environment,
            Ok(None) => {
                return (StatusCode::NOT_FOUND, format!("environment {slug} not found")).into_response();
            }
            Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        };
        let target = match EnvironmentTarget::for_environment(&environment).await {
            Ok(target) => target,
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        };
        variables = match target.variables(&environment.slug).await {
            Ok(variables) => variables,
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        };
    }

    let base_image = base_image_override(&application.runtime, |key| std::env::var(key).ok());
    let registry = crate::services::registry::host();
    match plan_for_runtime_with_root(
        &application.runtime,
        &application.slug,
        "HEAD",
        &application.slug,
        &registry,
        base_image.as_deref(),
        application.build_command_list(),
        (!variables.is_empty()).then_some(&variables),
        application.root_directory.as_deref(),
    ) {
        Ok(plan) => Json(plan).into_response(),
        Err(error) => (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    }
}
