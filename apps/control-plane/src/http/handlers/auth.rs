//! Password-gated dashboard sessions.
//!
//! The dashboard is shared infrastructure, not a multi-user product, so a
//! single operator password is enough. `STRATUS_DASHBOARD_PASSWORD` disables
//! the gate when unset, which keeps local development frictionless.

use laravel::prelude::*;
use laravel::validation::invalid;

use crate::http::handlers::two_factor::PENDING_KEY;
use crate::models::User;
use crate::services::two_factor;

pub const SESSION_KEY: &str = "stratus.dashboard";
pub const SESSION_USER_KEY: &str = "stratus.dashboard.user";
pub const SESSION_VERSION_KEY: &str = "stratus.dashboard.session_version";

/// The configured dashboard password, if the gate is enabled.
pub fn password() -> Option<String> {
    std::env::var("STRATUS_DASHBOARD_PASSWORD")
        .ok()
        .filter(|password| !password.is_empty())
}

pub fn current_user_id(session: &Session) -> Option<i64> {
    session.get::<i64>(SESSION_USER_KEY)
}

pub fn is_authenticated(session: &Session) -> bool {
    current_user_id(session).is_some() || session.get::<bool>(SESSION_KEY).unwrap_or(false)
}

#[laravel::query]
pub struct LoginQuery {
    /// Set after a successful password reset.
    #[validate(max_length(10))]
    reset: Option<String>,
    /// Set when the OIDC callback failed.
    #[validate(max_length(64))]
    oidc_error: Option<String>,
    /// Set when the SAML callback failed.
    #[validate(max_length(64))]
    saml_error: Option<String>,
}

pub async fn show_login(session: Session, Query(query): Query<LoginQuery>) -> Response {
    if password().is_none() || is_authenticated(&session) {
        return Redirect::to("/").into_response();
    }
    if session.get::<i64>(PENDING_KEY).is_some() {
        return Redirect::to("/two-factor").into_response();
    }

    let sso = crate::services::oidc::config();
    let saml = crate::services::saml::config();
    view(
        "auth.login",
        data! {
            reset => query.reset.is_some(),
            sso_enabled => sso.is_some(),
            sso_label => sso.map(|config| config.label).unwrap_or_default(),
            sso_error => query.oidc_error.is_some(),
            saml_enabled => saml.is_some(),
            saml_label => saml.map(|config| config.label).unwrap_or_default(),
            saml_error => query.saml_error.is_some()
        },
    )
    .into_response()
}

#[laravel::input]
#[validate(anyone)]
pub struct LoginRequest {
    #[validate(max_length(255))]
    email: Option<String>,
    #[validate(required)]
    password: String,
}

pub async fn login(session: Session, Valid(form): Valid<LoginRequest>) -> laravel::Result<Redirect> {
    if let Some(email) = form.email.as_deref().map(str::trim).filter(|email| !email.is_empty()) {
        let user = User::query().filter(User::email.eq(email.to_string())).first().await?;
        let Some(user) = user else {
            invalid!(password => "Incorrect email or password.");
        };
        let Some(hash) = &user.password_hash else {
            invalid!(password => "Incorrect email or password.");
        };
        if !laravel::hash::check(&form.password, hash).await {
            invalid!(password => "Incorrect email or password.");
        }

        session.regenerate()?;
        if user.two_factor_enabled {
            session.put(PENDING_KEY, user.id);
            if let Err(error) = two_factor::issue(&user).await {
                tracing::warn!(%error, "two-factor code email failed");
                invalid!(password => "Could not send a verification code; try again.");
            }

            return Ok(Redirect::to("/two-factor"));
        }

        session.put(SESSION_USER_KEY, user.id);

        return Ok(Redirect::to("/"));
    }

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
    // A SAML session logs out at the IdP first; the SLO response clears the
    // local session. If SAML is disabled the local session is cleared now.
    if session
        .get::<String>(crate::http::handlers::saml::NAME_ID_KEY)
        .is_some()
        && crate::services::saml::config().is_some()
    {
        return Ok(Redirect::to("/auth/saml/logout"));
    }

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
