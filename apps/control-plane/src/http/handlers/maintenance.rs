use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::Environment;
use crate::services::access::{self, Access};
use crate::services::audit;
use crate::services::environments::EnvironmentTarget;

#[laravel::input]
#[validate(anyone)]
pub struct EnableMaintenance {
    #[validate(max_length(255))]
    message: Option<String>,
}

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

async fn target(environment: &Environment) -> Result<EnvironmentTarget, Response> {
    EnvironmentTarget::connect(namespace())
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response())
}

pub async fn show(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let target = match target(&environment).await {
        Ok(target) => target,
        Err(response) => return response,
    };
    let spec = match target.spec(&environment.slug).await {
        Ok(spec) => spec,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    Json(json!({
        "environment": environment.slug,
        "enabled": spec.get("maintenance").and_then(Value::as_bool).unwrap_or(false),
        "message": spec.get("maintenanceMessage").and_then(Value::as_str),
    }))
    .into_response()
}

pub async fn enable(environment: Environment, Valid(form): Valid<EnableMaintenance>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let target = match target(&environment).await {
        Ok(target) => target,
        Err(response) => return response,
    };
    let message = form
        .message
        .as_deref()
        .map(str::trim)
        .filter(|message| !message.is_empty());

    if let Err(error) = target
        .update(
            &environment.slug,
            json!({ "maintenance": true, "maintenanceMessage": message }),
        )
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        "environment.maintenance_started",
        "environment",
        &environment.slug,
        json!({ "message": message }),
    )
    .await;

    Json(json!({
        "environment": environment.slug,
        "enabled": true,
        "message": message,
    }))
    .into_response()
}

pub async fn disable(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let target = match target(&environment).await {
        Ok(target) => target,
        Err(response) => return response,
    };

    if let Err(error) = target
        .update(
            &environment.slug,
            json!({ "maintenance": false, "maintenanceMessage": null }),
        )
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        "environment.maintenance_ended",
        "environment",
        &environment.slug,
        json!({}),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

pub async fn enable_web(environment: Environment, Valid(form): Valid<EnableMaintenance>) -> Response {
    let slug = environment.slug.clone();
    let response = enable(environment, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(&format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn disable_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = disable(environment).await;

    if response.status().is_success() {
        Redirect::to(&format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}
