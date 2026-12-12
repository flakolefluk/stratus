//! Managed Reverb endpoints.

use laravel::prelude::*;
use serde_json::json;

use crate::models::Environment;
use crate::services::access::{self, Access};
use crate::services::reverb::{self, AttachInput};

#[laravel::input]
#[validate(anyone)]
pub struct EnableReverb {
    #[validate(max_length(255))]
    host: Option<String>,
    #[validate(min_value(1), max_value(10))]
    replicas: Option<u32>,
    /// Comma-separated browser origins permitted to connect.
    #[validate(max_length(2048))]
    allowed_origins: Option<String>,
}

/// Current managed Reverb state for an environment.
pub async fn show(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    match reverb::status(&environment.slug).await {
        Ok(status) => Json(status).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Create the environment's Reverb CR and inject its variables.
pub async fn attach(environment: Environment, Valid(form): Valid<EnableReverb>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let application = match crate::models::Application::find_or_fail(environment.application_id).await {
        Ok(application) => application,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    if let Err(error) = crate::services::clusters::ensure_local(&application, "managed Reverb") {
        return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response();
    }

    let input = AttachInput {
        host: form.host.filter(|host| !host.trim().is_empty()),
        replicas: form.replicas,
        allowed_origins: form.allowed_origins.map(|origins| reverb::parse_origins(&origins)),
    };

    match reverb::attach(&environment.slug, input).await {
        Ok(status) => Json(status).into_response(),
        Err(error) if reverb::is_conflict(&error) => (StatusCode::CONFLICT, error).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Delete the environment's Reverb CR and remove its variables.
pub async fn detach(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    match reverb::detach(&environment.slug).await {
        Ok(status) => Json(status).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct ReverbAction {
    /// `enable` (default) or `disable`.
    action: Option<String>,
    #[validate(max_length(255))]
    host: Option<String>,
    #[validate(min_value(1), max_value(10))]
    replicas: Option<u32>,
    #[validate(max_length(2048))]
    allowed_origins: Option<String>,
}

/// Delete Reverb CRs whose environment no longer exists.
pub async fn prune() -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    match reverb::prune_orphans().await {
        Ok(removed) => Json(json!({ "removed": removed })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Enable or disable managed Reverb from the dashboard.
pub async fn update_web(environment: Environment, Valid(form): Valid<ReverbAction>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let result = if form.action.as_deref() == Some("disable") {
        reverb::detach(&environment.slug).await
    } else {
        reverb::attach(
            &environment.slug,
            AttachInput {
                host: form.host.filter(|host| !host.trim().is_empty()),
                replicas: form.replicas,
                allowed_origins: form.allowed_origins.map(|origins| reverb::parse_origins(&origins)),
            },
        )
        .await
    };

    if let Err(error) = result {
        let status = if reverb::is_conflict(&error) {
            StatusCode::CONFLICT
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        };
        return (status, error).into_response();
    }

    Redirect::to(format!("/environments/{}", environment.slug)).into_response()
}
