use laravel::prelude::*;
use serde_json::json;

use crate::services::access::{self, Access};
use crate::services::database_users::{Privileges, valid_name};

#[laravel::input]
#[validate(anyone)]
pub struct CreateDatabaseUser {
    #[validate(required, max_length(32))]
    name: String,
    #[validate(required, max_length(16))]
    privileges: String,
}

/// Resolve the cluster and namespace that hold the database's users.
async fn database_scope(database: &str) -> Result<crate::services::clusters::ResourceScope, Response> {
    match crate::services::clusters::locate_resource("Database", "databases", database).await {
        Ok(Some(located)) => {
            let mysql = located
                .object
                .pointer("/spec/engine")
                .and_then(|engine| engine.as_str())
                .is_some_and(|engine| engine.eq_ignore_ascii_case("mysql"));
            if mysql {
                return Err((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "database users are not available for bundled MySQL yet",
                )
                    .into_response());
            }

            Ok(located.scope)
        }
        Ok(None) => Err((StatusCode::NOT_FOUND, "database not found").into_response()),
        Err(error) => Err((StatusCode::SERVICE_UNAVAILABLE, error).into_response()),
    }
}

pub async fn index(Params(database): Params<String>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::Write).await {
        return response;
    }

    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let users = scope.users();

    match users.list(&database).await {
        Ok(rows) => Json(rows).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn store(Params(database): Params<String>, Valid(form): Valid<CreateDatabaseUser>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::Write).await {
        return response;
    }

    let name = form.name.trim().to_ascii_lowercase();
    if !valid_name(&name) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "name must be lowercase letters, digits, or underscores (max 32)",
        )
            .into_response();
    }
    let Some(privileges) = Privileges::parse(&form.privileges) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "privileges must be read-only or read-write",
        )
            .into_response();
    };

    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let users = scope.users();

    match users.create(&database, &name, privileges).await {
        Ok(user) => {
            crate::services::audit::record(
                "database.user_created",
                "database",
                &database,
                json!({ "user": name, "privileges": privileges.as_str() }),
            )
            .await;
            Json(user).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn rotate(Params((database, user)): Params<(String, String)>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::Write).await {
        return response;
    }

    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let users = scope.users();

    match users.rotate(&database, &user).await {
        Ok(rotated) => {
            crate::services::audit::record("database.user_rotated", "database", &database, json!({ "user": user }))
                .await;
            Json(rotated).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn destroy(Params((database, user)): Params<(String, String)>) -> Response {
    if let Err(response) = access::require_resource("Database", "databases", &database, Access::Write).await {
        return response;
    }

    let scope = match database_scope(&database).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let users = scope.users();

    match users.delete(&database, &user).await {
        Ok(()) => {
            crate::services::audit::record("database.user_deleted", "database", &database, json!({ "user": user }))
                .await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn store_web(Params(database): Params<String>, Valid(form): Valid<CreateDatabaseUser>) -> Response {
    let response = store(Params(database.clone()), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}")).into_response()
    } else {
        response
    }
}

pub async fn rotate_web(Params((database, user)): Params<(String, String)>) -> Response {
    let response = rotate(Params((database.clone(), user))).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}")).into_response()
    } else {
        response
    }
}

pub async fn destroy_web(Params((database, user)): Params<(String, String)>) -> Response {
    let response = destroy(Params((database.clone(), user))).await;

    if response.status().is_success() {
        Redirect::to(format!("/databases/{database}")).into_response()
    } else {
        response
    }
}

pub async fn summary(database: &str) -> serde_json::Value {
    match database_scope(database).await {
        Ok(scope) => scope
            .users()
            .list(database)
            .await
            .map(|rows| json!(rows))
            .unwrap_or_else(|_| json!([])),
        Err(_) => json!([]),
    }
}
