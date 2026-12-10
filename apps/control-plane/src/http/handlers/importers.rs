//! Provider importers. A Forge token is used for one request and not stored.

use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::applications;
use crate::models::Organization;
use crate::services::access::{self, Role};
use crate::services::forge::{ForgeClient, manifest};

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
    if let Err(response) = access::authorize(organization.id, Role::Admin).await {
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
    if let Err(response) = access::authorize(organization.id, Role::Admin).await {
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
