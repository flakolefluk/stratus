//! Provider importers. A Forge token is used for one request and not stored.

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::applications;
use crate::models::Organization;
use crate::services::access;
use crate::services::forge::{ForgeClient, manifest};
use crate::services::heroku::{HerokuClient, manifest as heroku_manifest};
use crate::services::laravel_cloud::{CloudClient, manifest as cloud_manifest};

#[laravel::input]
#[validate(anyone)]
pub struct ForgePreview {
    #[validate(required, max_length(255))]
    token: String,
    #[validate(required, max_length(255))]
    server: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ForgeImport {
    #[validate(required, max_length(255))]
    token: String,
    #[validate(required, max_length(255))]
    server: String,
    #[validate(required)]
    site: i64,
}

/// Sites on a Forge server, with their repository and env key count.
pub async fn forge_preview(organization: Organization, Valid(form): Valid<ForgePreview>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }
    let client = ForgeClient::new(form.token.trim());
    let sites = match client.sites(&form.server).await {
        Ok(sites) => sites,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };

    let mut report = Vec::new();
    for site in sites {
        let id = site.get("id").and_then(Value::as_i64);
        let env_keys = match id {
            Some(id) => client.environment(&form.server, id).await.map(|env| env.len()).ok(),
            None => None,
        };
        report.push(json!({
            "id": id,
            "name": site.get("name"),
            "repository": site.get("repository"),
            "branch": site.get("branch"),
            "project_type": site.get("project_type"),
            "env_keys": env_keys,
        }));
    }

    Json(json!({
        "organization": organization.slug,
        "server": form.server,
        "sites": report,
    }))
    .into_response()
}

/// Import one Forge site as an application with a paused environment.
pub async fn forge_import(organization: Organization, Valid(form): Valid<ForgeImport>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let client = ForgeClient::new(form.token.trim());
    let sites = match client.sites(&form.server).await {
        Ok(sites) => sites,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };
    let Some(site) = sites
        .into_iter()
        .find(|site| site.get("id").and_then(Value::as_i64) == Some(form.site))
    else {
        return (StatusCode::NOT_FOUND, "Forge site not found on that server").into_response();
    };

    let env = match client.environment(&form.server, form.site).await {
        Ok(env) => env,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };

    applications::import_manifest(organization.id, manifest(&site, env)).await
}

#[laravel::input]
#[validate(anyone)]
pub struct HerokuPreview {
    #[validate(required, max_length(255))]
    token: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct HerokuImport {
    #[validate(required, max_length(255))]
    token: String,
    /// Heroku app id or name.
    #[validate(required, max_length(255))]
    app: String,
}

/// Apps the token can see, with config var counts.
pub async fn heroku_preview(organization: Organization, Valid(form): Valid<HerokuPreview>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let client = HerokuClient::new(form.token.trim());
    let apps = match client.apps().await {
        Ok(apps) => apps,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };

    let mut report = Vec::new();
    for app in apps {
        let id = app.get("id").and_then(Value::as_str);
        let env_keys = match id {
            Some(id) => client.config_vars(id).await.map(|env| env.len()).ok(),
            None => None,
        };
        report.push(json!({
            "id": id,
            "name": app.get("name"),
            "region": app.get("region"),
            "stack": app.get("stack"),
            "web_url": app.get("web_url"),
            "env_keys": env_keys,
        }));
    }

    Json(json!({
        "organization": organization.slug,
        "apps": report,
    }))
    .into_response()
}

/// Import one Heroku app with its config vars.
pub async fn heroku_import(organization: Organization, Valid(form): Valid<HerokuImport>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let client = HerokuClient::new(form.token.trim());
    let apps = match client.apps().await {
        Ok(apps) => apps,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };
    let Some(app) = apps.into_iter().find(|app| {
        app.get("id").and_then(Value::as_str) == Some(form.app.as_str())
            || app.get("name").and_then(Value::as_str) == Some(form.app.as_str())
    }) else {
        return (StatusCode::NOT_FOUND, "Heroku app not found").into_response();
    };
    let Some(id) = app.get("id").and_then(Value::as_str).map(ToString::to_string) else {
        return (StatusCode::BAD_GATEWAY, "Heroku app has no id").into_response();
    };

    let env = match client.config_vars(&id).await {
        Ok(env) => env,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };

    applications::import_manifest(organization.id, heroku_manifest(&app, env)).await
}

#[laravel::input]
#[validate(anyone)]
pub struct CloudPreview {
    #[validate(required, max_length(255))]
    token: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct CloudImport {
    #[validate(required, max_length(255))]
    token: String,
    /// Laravel Cloud application id or slug.
    #[validate(required, max_length(255))]
    application: String,
}

/// Applications in the token's Laravel Cloud organization.
pub async fn cloud_preview(organization: Organization, Valid(form): Valid<CloudPreview>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let client = CloudClient::new(form.token.trim());
    let applications = match client.applications().await {
        Ok(applications) => applications,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };

    let mut report = Vec::new();
    for application in applications {
        let id = application.get("id").and_then(Value::as_str);
        let environments = match id {
            Some(id) => client.environments(id).await.map(|envs| envs.len()).ok(),
            None => None,
        };
        report.push(json!({
            "id": id,
            "name": application.get("name"),
            "slug": application.get("slug"),
            "region": application.get("region"),
            "repository": application.get("repository"),
            "framework": application.get("framework"),
            "environments": environments,
        }));
    }

    Json(json!({
        "organization": organization.slug,
        "applications": report,
    }))
    .into_response()
}

/// Import one Laravel Cloud application with its environments and variables.
pub async fn cloud_import(organization: Organization, Valid(form): Valid<CloudImport>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let client = CloudClient::new(form.token.trim());
    let applications = match client.applications().await {
        Ok(applications) => applications,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };
    let Some(application) = applications.into_iter().find(|application| {
        application.get("id").and_then(Value::as_str) == Some(form.application.as_str())
            || application.get("slug").and_then(Value::as_str) == Some(form.application.as_str())
    }) else {
        return (StatusCode::NOT_FOUND, "Laravel Cloud application not found").into_response();
    };
    let Some(id) = application.get("id").and_then(Value::as_str).map(ToString::to_string) else {
        return (StatusCode::BAD_GATEWAY, "Laravel Cloud application has no id").into_response();
    };

    let environments = match client.environments(&id).await {
        Ok(environments) => environments,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };
    let manifest = match cloud_manifest(&application, &environments) {
        Ok(manifest) => manifest,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    };

    applications::import_manifest(organization.id, manifest).await
}
