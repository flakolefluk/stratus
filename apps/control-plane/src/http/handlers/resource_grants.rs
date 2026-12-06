use laravel::model::{create, update};
use laravel::prelude::*;

use crate::models::{ResourceGrant, User};
use crate::services::access::{self, ApplicationRole};

fn target(kind: &str) -> Option<(&'static str, &'static str)> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "database" | "databases" => Some(("Database", "databases")),
        "cache" | "caches" => Some(("Cache", "caches")),
        "queue" | "queues" => Some(("Queue", "queues")),
        _ => None,
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct AddResourceGrant {
    #[validate(required, max_length(255))]
    user: String,
    #[validate(max_length(16))]
    role: Option<String>,
}

fn rows(grants: Vec<ResourceGrant>, users: Vec<User>) -> Vec<serde_json::Value> {
    grants
        .into_iter()
        .map(|grant| {
            let user = users.iter().find(|user| user.id == grant.user_id);
            serde_json::json!({
                "id": grant.id,
                "user_id": grant.user_id,
                "role": grant.role,
                "user": user,
            })
        })
        .collect()
}

async fn grants(kind: &str, name: &str) -> Result<Vec<ResourceGrant>, String> {
    ResourceGrant::query()
        .filter(ResourceGrant::kind.eq(kind.to_string()))
        .filter(ResourceGrant::name.eq(name.to_string()))
        .order_by(ResourceGrant::id.asc())
        .get()
        .await
        .map_err(|error| error.to_string())
}

/// List explicit grants on a managed resource.
pub async fn index(Params((kind, name)): Params<(String, String)>) -> Response {
    let Some((kind, plural)) = target(&kind) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "kind must be database, cache, or queue",
        )
            .into_response();
    };

    if let Err(response) = access::require_resource_grants(kind, plural, &name).await {
        return response;
    }

    let grants = match grants(kind, &name).await {
        Ok(grants) => grants,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    };
    let users = match User::query().get().await {
        Ok(users) => users,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    Json(rows(grants, users)).into_response()
}

/// Grant or update access to one managed resource.
pub async fn store(Params((kind, name)): Params<(String, String)>, Valid(form): Valid<AddResourceGrant>) -> Response {
    let Some((kind, plural)) = target(&kind) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "kind must be database, cache, or queue",
        )
            .into_response();
    };

    if let Err(response) = access::require_resource_grants(kind, plural, &name).await {
        return response;
    }

    let role = match form.role.as_deref() {
        Some(value) => match ApplicationRole::parse(value) {
            Some(role) => role,
            None => {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "role must be viewer, developer, or admin",
                )
                    .into_response();
            }
        },
        None => ApplicationRole::Developer,
    };

    let Some(user) = (match crate::http::handlers::users::resolve_user(&form.user).await {
        Ok(user) => user,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }) else {
        return (StatusCode::NOT_FOUND, "user not found").into_response();
    };

    if let Ok(Some(mut existing)) = ResourceGrant::query()
        .filter(ResourceGrant::kind.eq(kind.to_string()))
        .filter(ResourceGrant::name.eq(name.clone()))
        .filter(ResourceGrant::user_id.eq(user.id))
        .first()
        .await
    {
        if let Err(error) = update!(existing {
            role: role.as_str().to_string()
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    } else if let Err(error) = create!(ResourceGrant {
        kind: kind.to_string(),
        name: name.clone(),
        user_id: user.id,
        role: role.as_str().to_string(),
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    crate::services::audit::record(
        "resource.grant_set",
        &kind.to_ascii_lowercase(),
        &name,
        serde_json::json!({ "user": user.email, "role": role.as_str() }),
    )
    .await;

    Json(serde_json::json!({ "user": user, "role": role.as_str() })).into_response()
}

/// Remove a managed-resource grant.
pub async fn destroy(Params((kind, name, grant)): Params<(String, String, i64)>) -> Response {
    let Some((kind, plural)) = target(&kind) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "kind must be database, cache, or queue",
        )
            .into_response();
    };

    if let Err(response) = access::require_resource_grants(kind, plural, &name).await {
        return response;
    }

    let grant = match ResourceGrant::query()
        .filter(ResourceGrant::kind.eq(kind.to_string()))
        .filter(ResourceGrant::name.eq(name.clone()))
        .filter(ResourceGrant::id.eq(grant))
        .first()
        .await
    {
        Ok(Some(grant)) => grant,
        Ok(None) => return (StatusCode::NOT_FOUND, "resource grant not found").into_response(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let user_id = grant.user_id;

    if let Err(error) = grant.delete().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    crate::services::audit::record(
        "resource.grant_removed",
        &kind.to_ascii_lowercase(),
        &name,
        serde_json::json!({ "user_id": user_id }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

pub async fn store_web(
    Params((kind, name)): Params<(String, String)>,
    Valid(form): Valid<AddResourceGrant>,
) -> Response {
    let response = store(Params((kind.clone(), name.clone())), Valid(form)).await;

    if response.status().is_success() {
        redirect_for(&kind, &name)
    } else {
        response
    }
}

pub async fn destroy_web(Params((kind, name, grant)): Params<(String, String, i64)>) -> Response {
    let response = destroy(Params((kind.clone(), name.clone(), grant))).await;

    if response.status().is_success() {
        redirect_for(&kind, &name)
    } else {
        response
    }
}

fn redirect_for(kind: &str, name: &str) -> Response {
    let path = match kind.trim().to_ascii_lowercase().as_str() {
        "database" | "databases" => format!("/databases/{name}"),
        "cache" | "caches" => format!("/caches/{name}"),
        "queue" | "queues" => format!("/queues/{name}"),
        _ => "/".to_string(),
    };

    Redirect::to(&path).into_response()
}
