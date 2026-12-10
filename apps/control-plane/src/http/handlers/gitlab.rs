//! GitLab connection and repository discovery.

use laravel::model::update;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{Application, Organization};
use crate::services::access::{self, Access, Role};
use crate::services::audit;
use crate::services::gitlab::{GitlabClient, clone_url, token_for};

#[laravel::input]
#[validate(anyone)]
pub struct ConnectGitlab {
    #[validate(required, max_length(255))]
    token: String,
}

pub async fn status(organization: Organization) -> Response {
    if let Err(response) = access::authorize(organization.id, Role::Admin).await {
        return response;
    }

    Json(json!({
        "organization": organization.slug,
        "connected": organization.gitlab_token.is_some(),
        "login": organization.gitlab_login,
        "api_url": crate::services::gitlab::api_base(),
    }))
    .into_response()
}

pub async fn connect(organization: Organization, Valid(form): Valid<ConnectGitlab>) -> Response {
    if let Err(response) = access::authorize(organization.id, Role::Admin).await {
        return response;
    }

    let token = form.token.trim().to_string();
    if token.is_empty() {
        return (StatusCode::UNPROCESSABLE_ENTITY, "a GitLab token is required").into_response();
    }
    let login = match GitlabClient::new(&token).login().await {
        Ok(login) => login,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    };

    let mut organization = organization;
    if let Err(error) = update!(organization {
        gitlab_token: Some(stratus_secrets::seal(&token)),
        gitlab_login: Some(login.clone()),
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "organization.gitlab_connected",
        "organization",
        &organization.slug,
        json!({ "login": login }),
    )
    .await;

    Json(json!({ "connected": true, "login": login })).into_response()
}

pub async fn connect_web(organization: Organization, Valid(form): Valid<ConnectGitlab>) -> Response {
    let slug = organization.slug.clone();
    let response = connect(organization, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/organizations/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn disconnect(organization: Organization) -> Response {
    if let Err(response) = access::authorize(organization.id, Role::Admin).await {
        return response;
    }

    let mut organization = organization;
    if let Err(error) = update!(organization {
        gitlab_token: None::<String>,
        gitlab_login: None::<String>,
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "organization.gitlab_disconnected",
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

pub async fn projects(organization: Organization) -> Response {
    if let Err(response) = access::authorize(organization.id, Role::Admin).await {
        return response;
    }

    let token = match token_for(organization.id).await {
        Ok(Some(token)) => token,
        Ok(None) => return (StatusCode::UNPROCESSABLE_ENTITY, "GitLab is not connected").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    };

    match GitlabClient::new(token).projects().await {
        Ok(projects) => Json(json!({
            "organization": organization.slug,
            "projects": projects,
        }))
        .into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

#[laravel::query]
pub struct BranchesQuery {
    /// Project path with namespace, e.g. `group/project`.
    project: String,
}

pub async fn branches(organization: Organization, Query(query): Query<BranchesQuery>) -> Response {
    if let Err(response) = access::authorize(organization.id, Role::Admin).await {
        return response;
    }

    let token = match token_for(organization.id).await {
        Ok(Some(token)) => token,
        Ok(None) => return (StatusCode::UNPROCESSABLE_ENTITY, "GitLab is not connected").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    };

    match GitlabClient::new(token).branches(&query.project).await {
        Ok(branches) => Json(json!({
            "organization": organization.slug,
            "project": query.project,
            "branches": branches,
        }))
        .into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct ChooseProject {
    #[validate(required, max_length(255))]
    project: String,
    #[validate(max_length(255))]
    branch: Option<String>,
}

/// Point an application at a GitLab project.
pub async fn set_project_web(application: Application, Valid(form): Valid<ChooseProject>) -> Response {
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    let token = match token_for(application.organization_id).await {
        Ok(Some(token)) => token,
        Ok(None) => return (StatusCode::UNPROCESSABLE_ENTITY, "GitLab is not connected").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    };

    let client = GitlabClient::new(token);
    let project = form.project.trim().trim_end_matches(".git").to_string();
    let branch = match form
        .branch
        .map(|branch| branch.trim().to_string())
        .filter(|branch| !branch.is_empty())
    {
        Some(branch) => branch,
        None => match client.project(&project).await {
            Ok(project) => project
                .get("default_branch")
                .and_then(Value::as_str)
                .unwrap_or("main")
                .to_string(),
            Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
        },
    };

    let mut application = application;
    let slug = application.slug.clone();
    if let Err(error) = update!(application {
        repository: Some(clone_url(&project)),
        branch: branch.clone()
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "application.repository_set",
        "application",
        &slug,
        json!({ "repository": project, "branch": branch, "source": "gitlab" }),
    )
    .await;

    Redirect::to(format!("/applications/{slug}")).into_response()
}
