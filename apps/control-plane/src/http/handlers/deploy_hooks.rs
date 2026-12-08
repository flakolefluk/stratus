//! Deploy hook management endpoints.

use laravel::prelude::*;

use crate::models::Environment;
use crate::services::access::{self, Access};
use crate::services::deploy_hooks;

/// Current hook for an environment.
pub async fn show(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    match deploy_hooks::status(&environment).await {
        Ok(status) => Json(status).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Create the hook, or replace its token.
pub async fn rotate(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    match deploy_hooks::rotate(&environment).await {
        Ok(status) => Json(status).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn revoke(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    match deploy_hooks::revoke(&environment).await {
        Ok(status) => Json(status).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct HookAction {
    /// `rotate` (default) or `revoke`.
    action: Option<String>,
}

/// Rotate or revoke the hook from the dashboard.
pub async fn update_web(environment: Environment, Valid(form): Valid<HookAction>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let result = if form.action.as_deref() == Some("revoke") {
        deploy_hooks::revoke(&environment).await
    } else {
        deploy_hooks::rotate(&environment).await
    };

    if let Err(error) = result {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    Redirect::to(format!("/environments/{}", environment.slug)).into_response()
}
