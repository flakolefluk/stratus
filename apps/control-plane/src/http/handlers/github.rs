//! GitHub connection and repository discovery.

use laravel::model::update;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{Application, Organization};
use crate::services::access::{self, Access};
use crate::services::audit;
use crate::services::github::{GithubClient, oauth_config, oauth_token, token_for};

#[laravel::input]
#[validate(anyone)]
pub struct ConnectGithub {
    #[validate(required, max_length(255))]
    token: String,
}

/// Connection status; never returns the token.
pub async fn status(organization: Organization) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    Json(json!({
        "organization": organization.slug,
        "connected": organization.github_token.is_some(),
        "login": organization.github_login,
        "api_url": crate::services::github::api_base(),
    }))
    .into_response()
}

/// Validate the token against the API, then store it sealed.
pub async fn connect(organization: Organization, Valid(form): Valid<ConnectGithub>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let token = form.token.trim().to_string();
    if token.is_empty() {
        return (StatusCode::UNPROCESSABLE_ENTITY, "a GitHub token is required").into_response();
    }

    let login = match GithubClient::new(&token).login().await {
        Ok(login) => login,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    };

    let replaced = organization.github_token.is_some();
    let mut organization = organization;
    if let Err(error) = update!(organization {
        github_token: Some(stratus_secrets::seal(&token)),
        github_login: Some(login.clone()),
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "organization.github_connected",
        "organization",
        &organization.slug,
        json!({ "login": login, "replaced": replaced }),
    )
    .await;

    // Register the preview/deploy webhook on any application repositories that
    // already use this organization. Failures stay non-fatal; `stratus
    // previews-setup` reports them explicitly.
    let applications = Application::query()
        .filter(Application::organization_id.eq(organization.id))
        .get()
        .await
        .unwrap_or_default();
    let mut webhooks_configured = 0;
    for application in applications {
        if crate::services::github::auto_configure_webhook(&application).await {
            webhooks_configured += 1;
        }
    }

    Json(json!({
        "connected": true,
        "login": login,
        "webhooks_configured": webhooks_configured,
    }))
    .into_response()
}

pub async fn connect_web(organization: Organization, Valid(form): Valid<ConnectGithub>) -> Response {
    let slug = organization.slug.clone();
    let response = connect(organization, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/organizations/{slug}")).into_response()
    } else {
        response
    }
}

/// Forget the token and login.
pub async fn disconnect(organization: Organization) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let mut organization = organization;
    if let Err(error) = update!(organization {
        github_token: None::<String>,
        github_login: None::<String>,
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "organization.github_disconnected",
        "organization",
        &organization.slug,
        json!({}),
    )
    .await;

    Json(json!({ "connected": false })).into_response()
}

pub async fn disconnect_web(organization: Organization) -> Response {
    let slug = organization.slug.clone();
    let response = disconnect(organization).await;

    if response.status().is_success() {
        Redirect::to(format!("/organizations/{slug}")).into_response()
    } else {
        response
    }
}

/// Repositories the connected token can push to.
pub async fn repositories(organization: Organization) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let token = match token_for(organization.id).await {
        Ok(Some(token)) => token,
        Ok(None) => return (StatusCode::UNPROCESSABLE_ENTITY, "GitHub is not connected").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    };

    match GithubClient::new(token).repositories().await {
        Ok(repositories) => Json(json!({
            "organization": organization.slug,
            "repositories": repositories,
        }))
        .into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

#[laravel::query]
pub struct BranchesQuery {
    /// Repository as `owner/name`.
    repository: String,
}

/// Branches for one repository.
pub async fn branches(organization: Organization, Query(query): Query<BranchesQuery>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let token = match token_for(organization.id).await {
        Ok(Some(token)) => token,
        Ok(None) => return (StatusCode::UNPROCESSABLE_ENTITY, "GitHub is not connected").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    };

    match GithubClient::new(token).branches(&query.repository).await {
        Ok(branches) => Json(json!({
            "organization": organization.slug,
            "repository": query.repository,
            "branches": branches,
        }))
        .into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

#[laravel::query]
pub struct RepositoryQuery {
    /// Repository as `owner/name`.
    repository: String,
    /// Optional monorepo subdirectory containing the application.
    #[validate(max_length(255))]
    root_directory: Option<String>,
}

/// Detect the runtime from the repository root.
pub async fn detection(organization: Organization, Query(query): Query<RepositoryQuery>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let token = match token_for(organization.id).await {
        Ok(Some(token)) => token,
        Ok(None) => return (StatusCode::UNPROCESSABLE_ENTITY, "GitHub is not connected").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    };

    match GithubClient::new(token)
        .detect(&query.repository, query.root_directory.as_deref())
        .await
    {
        Ok(detection) => Json(detection).into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct ChooseRepository {
    #[validate(required, max_length(255))]
    repository: String,
    #[validate(max_length(255))]
    branch: Option<String>,
}

/// Point an application at a repository from the connected account.
pub async fn set_repository_web(application: Application, Valid(form): Valid<ChooseRepository>) -> Response {
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    let token = match token_for(application.organization_id).await {
        Ok(Some(token)) => token,
        Ok(None) => return (StatusCode::UNPROCESSABLE_ENTITY, "GitHub is not connected").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    };

    let repository = form.repository.trim().trim_end_matches(".git").to_string();
    let client = GithubClient::new(token);
    let branch = match form
        .branch
        .map(|branch| branch.trim().to_string())
        .filter(|branch| !branch.is_empty())
    {
        Some(branch) => branch,
        None => match client.repository(&repository).await {
            Ok(repo) => repo
                .get("default_branch")
                .and_then(Value::as_str)
                .unwrap_or("main")
                .to_string(),
            Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
        },
    };

    let detection = client
        .detect(&repository, application.root_directory.as_deref())
        .await
        .unwrap_or_else(|_| serde_json::json!({}));
    let framework = detection
        .get("framework")
        .and_then(Value::as_str)
        .filter(|framework| *framework != "unknown")
        .map(ToString::to_string)
        .or_else(|| application.framework.clone());

    let mut application = application;
    let slug = application.slug.clone();
    if let Err(error) = update!(application {
        repository: Some(repository.clone()),
        branch: branch.clone(),
        framework: framework.clone()
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "application.repository_set",
        "application",
        &slug,
        json!({ "repository": repository, "branch": branch, "source": "github" }),
    )
    .await;

    application.repository = Some(repository);
    crate::services::github::auto_configure_webhook(&application).await;

    Redirect::to(format!("/applications/{slug}")).into_response()
}

/// Configure (create or update) the GitHub webhook for an application's
/// repository using the organization's connected GitHub token and the
/// control plane's `GITHUB_WEBHOOK_SECRET`. Idempotent: re-running updates the
/// existing Stratus webhook in place.
pub async fn setup_preview_webhook(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    match crate::services::github::configure_application_webhook(&application).await {
        Ok(result) => {
            crate::services::audit::record(
                "application.preview_webhook_configured",
                "application",
                &application.slug,
                result.clone(),
            )
            .await;
            let mut body = result;
            if let Some(object) = body.as_object_mut() {
                object.insert("application".to_string(), json!(application.slug));
            }
            Json(body).into_response()
        }
        Err(error) => {
            let status = if error.contains("not configured")
                || error.contains("not connected")
                || error.contains("owner/name")
                || error.contains("APP_URL")
            {
                StatusCode::UNPROCESSABLE_ENTITY
            } else {
                StatusCode::BAD_GATEWAY
            };
            (status, error).into_response()
        }
    }
}

const OAUTH_STATE: &str = "stratus.github.oauth.state";
const OAUTH_ORG: &str = "stratus.github.oauth.org";

#[laravel::query]
pub struct OAuthStart {
    organization: String,
}

/// Start the GitHub OAuth App install for an organization.
pub async fn oauth_start(session: Session, Query(query): Query<OAuthStart>) -> Response {
    let Some(config) = oauth_config() else {
        return (StatusCode::NOT_FOUND, "GitHub OAuth is not configured").into_response();
    };
    let organization = match Organization::query()
        .filter(Organization::slug.eq(query.organization.clone()))
        .first()
        .await
    {
        Ok(Some(organization)) => organization,
        _ => return (StatusCode::NOT_FOUND, "organization not found").into_response(),
    };
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let state = crate::services::oidc::state();
    session.put(OAUTH_STATE, state.clone());
    session.put(OAUTH_ORG, organization.slug.clone());

    Redirect::to(config.authorize_url(&state)).into_response()
}

#[laravel::query]
pub struct OAuthCallback {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// Finish the GitHub OAuth App install and store the token sealed.
pub async fn oauth_callback(session: Session, Query(query): Query<OAuthCallback>) -> Response {
    let Some(config) = oauth_config() else {
        return (StatusCode::NOT_FOUND, "GitHub OAuth is not configured").into_response();
    };

    let expected = session.get::<String>(OAUTH_STATE);
    let slug = session.get::<String>(OAUTH_ORG);
    session.forget(OAUTH_STATE);
    session.forget(OAUTH_ORG);

    let (Some(expected), Some(slug), Some(code), Some(returned)) = (expected, slug, query.code, query.state) else {
        return (StatusCode::BAD_REQUEST, "missing or expired GitHub OAuth state").into_response();
    };
    if returned != expected {
        return (StatusCode::BAD_REQUEST, "GitHub OAuth state mismatch").into_response();
    }
    if query.error.is_some() {
        return Redirect::to(format!("/organizations/{slug}?github_error=denied")).into_response();
    }

    let token = match oauth_token(&config, &code).await {
        Ok(token) => token,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };
    let login = match GithubClient::new(&token).login().await {
        Ok(login) => login,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };

    let mut organization = match Organization::query()
        .filter(Organization::slug.eq(slug.clone()))
        .first()
        .await
    {
        Ok(Some(organization)) => organization,
        _ => return (StatusCode::NOT_FOUND, "organization not found").into_response(),
    };
    let replaced = organization.github_token.is_some();
    if let Err(error) = update!(organization {
        github_token: Some(stratus_secrets::seal(&token)),
        github_login: Some(login.clone()),
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "organization.github_connected",
        "organization",
        &slug,
        json!({ "login": login, "source": "oauth", "replaced": replaced }),
    )
    .await;

    Redirect::to(format!("/organizations/{slug}")).into_response()
}
