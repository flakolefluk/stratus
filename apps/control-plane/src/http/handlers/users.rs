use laravel::inertia::{self, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{ApiToken, Membership, User};
use crate::services::access;
use crate::services::audit;

#[laravel::input]
#[validate(anyone)]
pub struct CreateUser {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, max_length(255))]
    email: String,
    /// Optional dashboard password (bcrypt-hashed).
    #[validate(min_length(8), max_length(72))]
    password: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateUser {
    #[validate(max_length(255))]
    name: Option<String>,
    #[validate(max_length(255))]
    email: Option<String>,
    #[validate(min_length(8), max_length(72))]
    password: Option<String>,
}

pub async fn index_json() -> laravel::Result<Json<Vec<User>>> {
    if let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }
    Ok(Json(User::query().order_by(User::name.asc()).get().await?))
}

/// Download the user directory as CSV.
pub async fn export() -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }
    let users = match User::query().order_by(User::name.asc()).get().await {
        Ok(users) => users,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut csv = String::from("id,name,email,two_factor_enabled,created_at\n");
    for user in users {
        csv.push_str(&format!(
            "{},{},{},{},{}\n",
            user.id,
            crate::services::exports::csv_field(&user.name),
            crate::services::exports::csv_field(&user.email),
            user.two_factor_enabled,
            crate::services::exports::csv_field(&user.created_at.to_string()),
        ));
    }

    crate::services::exports::csv_download(csv, "users.csv")
}

pub async fn store(Valid(form): Valid<CreateUser>) -> laravel::Result<Response> {
    if let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }
    if User::query()
        .filter(User::email.eq(form.email.clone()))
        .first()
        .await?
        .is_some()
    {
        return Ok((StatusCode::CONFLICT, "email is already registered").into_response());
    }

    let password_hash: Option<String> = match &form.password {
        Some(password) => Some(laravel::hash::make(password).await?.into()),
        None => None,
    };

    let user = create!(User {
        name: form.name,
        email: form.email,
        password_hash,
        two_factor_enabled: false,
        session_version: 0,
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

pub async fn show(user: User) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }
    Json(user).into_response()
}

pub async fn update(user: User, Valid(form): Valid<UpdateUser>) -> laravel::Result<Response> {
    if let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }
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
    if let Some(password) = form.password {
        let password_hash: String = laravel::hash::make(&password).await?.into();
        let version = User::next_session_version(user.session_version);
        update!(user {
            password_hash: Some(password_hash),
            session_version: version
        })
        .await?;
        audit::record(
            "user.password_updated",
            "user",
            &user.id.to_string(),
            json!({ "email": user.email, "session_version": version }),
        )
        .await;
    }

    Ok(Json(user).into_response())
}

/// Dashboard user list with password presence.
pub async fn index_page() -> laravel::Result<laravel::inertia::Page> {
    if let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }
    let users = User::query().order_by(User::name.asc()).get().await?;
    let rows = users
        .into_iter()
        .map(|user| {
            serde_json::json!({
                "id": user.id,
                "name": user.name,
                "email": user.email,
                "has_password": user.password_hash.is_some(),
                "sso": user.password_hash.is_none(),
                "two_factor": user.two_factor_enabled,
            })
        })
        .collect::<Vec<_>>();

    Ok(laravel::inertia::render(
        "Users/Index",
        laravel::inertia::props! { users => rows },
    ))
}

pub async fn store_web(Valid(form): Valid<CreateUser>) -> laravel::Result<Response> {
    let response = store(Valid(form)).await?;

    if response.status().is_success() {
        Ok(Redirect::to("/users").into_response())
    } else {
        Ok(response)
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct SetPassword {
    #[validate(required, min_length(8), max_length(72))]
    password: String,
}

pub async fn password_web(user: User, Valid(form): Valid<SetPassword>) -> laravel::Result<Response> {
    let response = update(
        user,
        Valid(UpdateUser {
            name: None,
            email: None,
            password: Some(form.password),
        }),
    )
    .await?;

    if response.status().is_success() {
        Ok(Redirect::to("/users").into_response())
    } else {
        Ok(response)
    }
}

pub async fn destroy_web(user: User) -> laravel::Result<Response> {
    let response = destroy(user).await?;

    if response.status().is_success() {
        Ok(Redirect::to("/users").into_response())
    } else {
        Ok(response)
    }
}

pub async fn destroy(user: User) -> laravel::Result<Response> {
    if let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }
    let id = user.id;
    let email = user.email.clone();

    let revoked_tokens = ApiToken::query()
        .filter(ApiToken::user_id.eq(id))
        .count()
        .await
        .unwrap_or(0);
    ApiToken::query().filter(ApiToken::user_id.eq(id)).delete().await?;
    Membership::query().filter(Membership::user_id.eq(id)).delete().await?;
    user.delete().await?;

    audit::record(
        "user.deleted",
        "user",
        &id.to_string(),
        json!({ "email": email, "revoked_tokens": revoked_tokens }),
    )
    .await;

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

#[laravel::input]
#[validate(anyone)]
pub struct ChangePassword {
    #[validate(required)]
    current_password: String,
    #[validate(required, min_length(8), max_length(72))]
    password: String,
    #[validate(required)]
    password_confirmation: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ToggleTwoFactor {
    enabled: bool,
}

pub async fn toggle_two_factor_web(session: Session, Valid(form): Valid<ToggleTwoFactor>) -> laravel::Result<Response> {
    let Some(id) = crate::http::handlers::auth::current_user_id(&session) else {
        return Ok(Redirect::to("/login").into_response());
    };
    let mut user = User::find_or_fail(id).await?;

    update!(user {
        two_factor_enabled: form.enabled
    })
    .await?;
    if !form.enabled {
        crate::services::two_factor::clear(id).await;
    }

    audit::record(
        if form.enabled {
            "user.two_factor_enabled"
        } else {
            "user.two_factor_disabled"
        },
        "user",
        &id.to_string(),
        json!({ "email": user.email }),
    )
    .await;

    Ok(Redirect::to("/profile").into_response())
}

pub async fn profile_page(session: Session) -> Response {
    let Some(id) = crate::http::handlers::auth::current_user_id(&session) else {
        return Redirect::to("/login").into_response();
    };
    let user = match User::find_or_fail(id).await {
        Ok(user) => user,
        Err(_) => return Redirect::to("/login").into_response(),
    };

    let activity = crate::services::audit::actor_history(&user.email, 20).await;

    inertia::render("Profile", props! { user => user, activity => activity }).into_response()
}

/// Revoke every dashboard session for the signed-in user.
pub async fn sign_out_everywhere(session: Session) -> Response {
    let Some(id) = crate::http::handlers::auth::current_user_id(&session) else {
        return Redirect::to("/login").into_response();
    };
    let mut user = match User::find_or_fail(id).await {
        Ok(user) => user,
        Err(_) => return Redirect::to("/login").into_response(),
    };
    let version = User::next_session_version(user.session_version);
    if let Err(error) = update!(user {
        session_version: version
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }
    audit::record(
        "user.sessions_revoked",
        "user",
        &user.email,
        json!({ "session_version": version }),
    )
    .await;
    session.invalidate().ok();

    Redirect::to("/login").into_response()
}

/// Download the signed-in user's audit trail as CSV.
pub async fn profile_activity_csv(session: Session) -> Response {
    let Some(id) = crate::http::handlers::auth::current_user_id(&session) else {
        return (StatusCode::UNAUTHORIZED, "sign in to download your activity").into_response();
    };
    let Ok(user) = User::find_or_fail(id).await else {
        return (StatusCode::NOT_FOUND, "user not found").into_response();
    };

    let csv = crate::services::audit::actor_csv(&user.email, 500).await;
    crate::services::exports::csv_download(csv, &format!("user-{}-activity.csv", user.id))
}

pub async fn change_password_web(session: Session, Valid(form): Valid<ChangePassword>) -> laravel::Result<Response> {
    let Some(id) = crate::http::handlers::auth::current_user_id(&session) else {
        return Ok(Redirect::to("/login").into_response());
    };
    let mut user = User::find_or_fail(id).await?;

    let Some(hash) = user.password_hash.clone() else {
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, "this account has no password").into_response());
    };
    if !laravel::hash::check(&form.current_password, &hash).await {
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, "current password is incorrect").into_response());
    }
    if form.password != form.password_confirmation {
        return Ok((StatusCode::UNPROCESSABLE_ENTITY, "passwords do not match").into_response());
    }

    let password_hash: String = laravel::hash::make(&form.password).await?.into();
    let version = User::next_session_version(user.session_version);
    update!(user {
        password_hash: Some(password_hash),
        session_version: version
    })
    .await?;
    // Keep this session signed in while revoking every other one.
    session.put(crate::http::handlers::auth::SESSION_VERSION_KEY, version);
    audit::record(
        "user.password_changed",
        "user",
        &id.to_string(),
        json!({ "session_version": version }),
    )
    .await;

    Ok(Redirect::to("/profile").into_response())
}
