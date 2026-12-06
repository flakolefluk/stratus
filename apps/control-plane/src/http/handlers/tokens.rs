use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::ApiToken;
use crate::services::{audit, tokens};

#[laravel::input]
#[validate(anyone)]
pub struct CreateToken {
    #[validate(required, max_length(100))]
    name: String,
    scopes: Option<Vec<String>>,
    #[validate(min_value(0), max_value(3650))]
    expires_in_days: Option<u32>,
    /// Bind the token to a user by id or email.
    #[validate(max_length(255))]
    user: Option<String>,
}

pub async fn store(Valid(form): Valid<CreateToken>) -> laravel::Result<Json<Value>> {
    let scopes = tokens::normalize_scopes(&form.scopes.unwrap_or_default())
        .map_err(|error| laravel::abort_with(StatusCode::UNPROCESSABLE_ENTITY, error))?;
    let expires_at = form
        .expires_in_days
        .map(|days| laravel::now().plus(i64::from(days).days()));
    let user_id = match &form.user {
        Some(reference) => match crate::http::handlers::users::resolve_user(reference).await? {
            Some(user) => Some(user.id),
            None => {
                return Err(laravel::abort_with(StatusCode::UNPROCESSABLE_ENTITY, "unknown user"));
            }
        },
        None => None,
    };
    let (plaintext, token_hash) = tokens::generate();
    let token = create!(ApiToken {
        name: form.name,
        token_hash,
        scopes: scopes.clone(),
        last_used_at: None,
        expires_at,
        user_id,
    })
    .await?;

    audit::record(
        "token.created",
        "api_token",
        &token.id.to_string(),
        json!({ "name": token.name, "scopes": scopes, "expires_at": token.expires_at }),
    )
    .await;

    Ok(Json(json!({
        "id": token.id,
        "name": token.name,
        "scopes": scopes,
        "expires_at": token.expires_at,
        "token": plaintext,
    })))
}

pub async fn index_json() -> laravel::Result<Json<Vec<Value>>> {
    let tokens = ApiToken::query().order_by(ApiToken::id.desc()).get().await?;

    Ok(Json(
        tokens
            .into_iter()
            .map(|token| {
                json!({
                    "id": token.id,
                    "name": token.name,
                    "scopes": token.scopes,
                    "last_used_at": token.last_used_at,
                    "expires_at": token.expires_at,
                    "created_at": token.created_at,
                })
            })
            .collect(),
    ))
}

pub async fn destroy(token: ApiToken) -> Response {
    let id = token.id;
    if let Err(error) = token.delete().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record("token.deleted", "api_token", &id.to_string(), json!({})).await;

    StatusCode::NO_CONTENT.into_response()
}

pub async fn rotate(mut token: ApiToken) -> Response {
    let (plaintext, token_hash) = tokens::generate();

    if let Err(error) = update!(token {
        token_hash,
        last_used_at: None,
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record("token.rotated", "api_token", &token.id.to_string(), json!({})).await;

    Json(json!({
        "id": token.id,
        "name": token.name,
        "scopes": token.scopes,
        "expires_at": token.expires_at,
        "token": plaintext,
    }))
    .into_response()
}
