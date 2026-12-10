//! Two-step verification page and code checks.

use laravel::prelude::*;
use laravel::validation::invalid;

use crate::http::handlers::auth;
use crate::models::User;
use crate::services::two_factor;

pub const PENDING_KEY: &str = "stratus.dashboard.pending_user";

#[laravel::input]
#[validate(anyone)]
pub struct LoginCodeForm {
    #[validate(required, min_length(6), max_length(6))]
    code: String,
}

async fn pending_user(session: &Session) -> Option<User> {
    let id = session.get::<i64>(PENDING_KEY)?;

    User::find_or_fail(id).await.ok()
}

pub async fn show(session: Session) -> Response {
    let Some(user) = pending_user(&session).await else {
        return Redirect::to("/login").into_response();
    };

    view("auth.two-factor", data! { email => user.email }).into_response()
}

pub async fn verify(session: Session, Valid(form): Valid<LoginCodeForm>) -> laravel::Result<Response> {
    let Some(user) = pending_user(&session).await else {
        return Ok(Redirect::to("/login").into_response());
    };

    let valid = two_factor::verify(user.id, form.code.trim())
        .await
        .map_err(|error| laravel::abort_with(StatusCode::SERVICE_UNAVAILABLE, error))?;
    if !valid {
        invalid!(code => "That code is incorrect or has expired.");
    }

    session.regenerate()?;
    session.put(auth::SESSION_USER_KEY, user.id);
    session.put(auth::SESSION_VERSION_KEY, user.session_version);
    session.forget(PENDING_KEY);

    Ok(Redirect::to("/").into_response())
}

pub async fn resend(session: Session) -> laravel::Result<Redirect> {
    let Some(user) = pending_user(&session).await else {
        return Ok(Redirect::to("/login"));
    };

    if let Err(error) = two_factor::issue(&user).await {
        tracing::warn!(%error, "two-factor code resend failed");
    }

    Ok(Redirect::to("/two-factor"))
}

pub async fn cancel(session: Session) -> laravel::Result<Redirect> {
    session.invalidate()?;

    Ok(Redirect::to("/login"))
}
