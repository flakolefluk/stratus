//! Password-gated dashboard sessions.
//!
//! The dashboard is shared infrastructure, not a multi-user product, so a
//! single operator password is enough. `STRATUS_DASHBOARD_PASSWORD` disables
//! the gate when unset, which keeps local development frictionless.

use laravel::axum::http::{HeaderMap, StatusCode};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::http::handlers::two_factor::PENDING_KEY;
use crate::models::{DashboardLoginAttempt, User};
use crate::services::two_factor;

pub const SESSION_KEY: &str = "stratus.dashboard";
pub const SESSION_USER_KEY: &str = "stratus.dashboard.user";
pub const SESSION_VERSION_KEY: &str = "stratus.dashboard.session_version";

/// Whether a dashboard session's stored version matches the user's current
/// one. Legacy sessions created before session versioning carry version 0.
pub fn session_version_matches(stored: Option<i64>, current: i64) -> bool {
    stored.unwrap_or(0) == current
}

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

const LOGIN_ATTEMPT_LIMIT: i64 = 10;
const LOGIN_ATTEMPT_WINDOW_MINUTES: i64 = 15;

/// The client address from the proxy headers; the framework strips
/// `x-forwarded-for`, so `x-real-ip` is the reliable source.
fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-real-ip")
        .or_else(|| headers.get("x-forwarded-for"))
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("unknown")
        .to_string()
}

async fn recent_attempts(ip: &str) -> laravel::Result<i64> {
    let cutoff = laravel::now().minus(LOGIN_ATTEMPT_WINDOW_MINUTES.minutes());
    DashboardLoginAttempt::query()
        .filter(DashboardLoginAttempt::ip.eq(ip.to_string()))
        .filter(DashboardLoginAttempt::created_at.gt(cutoff))
        .count()
        .await
        .map(|count| count as i64)
}

async fn record_failure(ip: &str) {
    let _ = create!(DashboardLoginAttempt { ip: ip.to_string() }).await;
    let cutoff = laravel::now().minus(LOGIN_ATTEMPT_WINDOW_MINUTES.minutes());
    let _ = DashboardLoginAttempt::query()
        .filter(DashboardLoginAttempt::created_at.lt(cutoff))
        .delete()
        .await;
}

async fn clear_attempts(ip: &str) {
    let _ = DashboardLoginAttempt::query()
        .filter(DashboardLoginAttempt::ip.eq(ip.to_string()))
        .delete()
        .await;
}

pub async fn login(
    session: Session,
    headers: HeaderMap,
    Valid(form): Valid<LoginRequest>,
) -> laravel::Result<Response> {
    let ip = client_ip(&headers);
    if recent_attempts(&ip).await? >= LOGIN_ATTEMPT_LIMIT {
        return Ok((
            StatusCode::TOO_MANY_REQUESTS,
            "Too many login attempts; try again later.",
        )
            .into_response());
    }

    if let Some(email) = form.email.as_deref().map(str::trim).filter(|email| !email.is_empty()) {
        let user = User::query().filter(User::email.eq(email.to_string())).first().await?;
        let Some(user) = user else {
            record_failure(&ip).await;
            invalid!(password => "Incorrect email or password.");
        };
        let Some(hash) = &user.password_hash else {
            record_failure(&ip).await;
            invalid!(password => "Incorrect email or password.");
        };
        if !laravel::hash::check(&form.password, hash).await {
            record_failure(&ip).await;
            invalid!(password => "Incorrect email or password.");
        }

        clear_attempts(&ip).await;
        session.regenerate()?;
        if user.two_factor_enabled {
            session.put(PENDING_KEY, user.id);
            if let Err(error) = two_factor::issue(&user).await {
                tracing::warn!(%error, "two-factor code email failed");
                invalid!(password => "Could not send a verification code; try again.");
            }

            return Ok(Redirect::to("/two-factor").into_response());
        }

        session.put(SESSION_USER_KEY, user.id);
        session.put(SESSION_VERSION_KEY, user.session_version);

        return Ok(Redirect::to("/").into_response());
    }

    let Some(expected) = password() else {
        return Ok(Redirect::to("/").into_response());
    };

    if !constant_time_eq(&form.password, &expected) {
        record_failure(&ip).await;
        invalid!(password => "Incorrect password.");
    }

    clear_attempts(&ip).await;
    session.regenerate()?;
    session.put(SESSION_KEY, true);

    Ok(Redirect::to("/").into_response())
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

    #[test]
    fn session_versions_must_match_the_current_user_version() {
        assert!(session_version_matches(None, 0));
        assert!(!session_version_matches(None, 1));
        assert!(session_version_matches(Some(2), 2));
        assert!(!session_version_matches(Some(2), 3));
    }
}
