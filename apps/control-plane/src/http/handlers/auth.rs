//! Password-gated dashboard sessions.
//!
//! The dashboard is shared infrastructure, not a multi-user product, so a
//! single operator password is enough. `STRATUS_DASHBOARD_PASSWORD` disables
//! the gate when unset, which keeps local development frictionless.

use laravel::prelude::*;
use laravel::validation::invalid;

pub const SESSION_KEY: &str = "stratus.dashboard";

/// The configured dashboard password, if the gate is enabled.
pub fn password() -> Option<String> {
    std::env::var("STRATUS_DASHBOARD_PASSWORD")
        .ok()
        .filter(|password| !password.is_empty())
}

pub fn is_authenticated(session: &Session) -> bool {
    session.get::<bool>(SESSION_KEY).unwrap_or(false)
}

pub async fn show_login(session: Session) -> Response {
    if password().is_none() || is_authenticated(&session) {
        return Redirect::to("/").into_response();
    }

    view("auth.login", ()).into_response()
}

#[laravel::input]
#[validate(anyone)]
pub struct LoginRequest {
    #[validate(required)]
    password: String,
}

pub async fn login(session: Session, Valid(form): Valid<LoginRequest>) -> laravel::Result<Redirect> {
    let Some(expected) = password() else {
        return Ok(Redirect::to("/"));
    };

    if !constant_time_eq(&form.password, &expected) {
        invalid!(password => "Incorrect password.");
    }

    session.regenerate()?;
    session.put(SESSION_KEY, true);

    Ok(Redirect::to("/"))
}

pub async fn logout(session: Session) -> laravel::Result<Redirect> {
    session.invalidate()?;

    Ok(Redirect::to("/login"))
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    let mut difference = left.len() ^ right.len();

    for index in 0..left.len().max(right.len()) {
        let left = left.get(index).copied().unwrap_or(0);
        let right = right.get(index).copied().unwrap_or(0);
        difference |= usize::from(left ^ right);
    }

    difference == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_passwords_without_early_exit() {
        assert!(constant_time_eq("correct horse", "correct horse"));
        assert!(!constant_time_eq("correct horse", "correct hors"));
        assert!(!constant_time_eq("correct horse", "correct horsf"));
        assert!(constant_time_eq("", ""));
    }
}
