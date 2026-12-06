use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Membership, User};
use crate::services::audit;

#[laravel::input]
#[validate(anyone)]
pub struct CreateUser {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, max_length(255))]
    email: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateUser {
    #[validate(max_length(255))]
    name: Option<String>,
    #[validate(max_length(255))]
    email: Option<String>,
}

pub async fn index_json() -> laravel::Result<Json<Vec<User>>> {
    Ok(Json(User::query().order_by(User::name.asc()).get().await?))
}

pub async fn store(Valid(form): Valid<CreateUser>) -> laravel::Result<Response> {
    if User::query()
        .filter(User::email.eq(form.email.clone()))
        .first()
        .await?
        .is_some()
    {
        return Ok((StatusCode::CONFLICT, "email is already registered").into_response());
    }

    let user = create!(User {
        name: form.name,
        email: form.email,
    })
    .await?;

    audit::record(
        "user.created",
        "user",
        &user.id.to_string(),
        json!({ "email": user.email }),
    )
    .await;

    Ok(Json(user).into_response())
}

pub async fn show(user: User) -> Json<User> {
    Json(user)
}

pub async fn update(user: User, Valid(form): Valid<UpdateUser>) -> laravel::Result<Response> {
    if let Some(email) = &form.email
        && let Some(existing) = User::query().filter(User::email.eq(email.clone())).first().await?
        && existing.id != user.id
    {
        return Ok((StatusCode::CONFLICT, "email is already registered").into_response());
    }

    let mut user = user;

    if let Some(name) = form.name {
        update!(user { name }).await?;
    }
    if let Some(email) = form.email {
        update!(user { email }).await?;
    }

    Ok(Json(user).into_response())
}

pub async fn destroy(user: User) -> laravel::Result<Response> {
    let id = user.id;
    let email = user.email.clone();

    Membership::query().filter(Membership::user_id.eq(id)).delete().await?;
    user.delete().await?;

    audit::record("user.deleted", "user", &id.to_string(), json!({ "email": email })).await;

    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Resolve a user by numeric id or email address.
pub async fn resolve_user(reference: &str) -> laravel::Result<Option<User>> {
    if let Ok(id) = reference.parse::<i64>() {
        return User::query().filter(User::id.eq(id)).first().await;
    }

    User::query()
        .filter(User::email.eq(reference.to_string()))
        .first()
        .await
}
