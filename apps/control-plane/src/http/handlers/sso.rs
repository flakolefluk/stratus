//! OIDC login handlers.

use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::auth::SESSION_USER_KEY;
use crate::models::{Membership, Organization, User};
use crate::services::{audit, oidc};

const STATE: &str = "stratus.oidc.state";
const VERIFIER: &str = "stratus.oidc.verifier";

pub async fn start(session: Session) -> Response {
    let Some(config) = oidc::config() else {
        return (StatusCode::NOT_FOUND, "OIDC is not configured").into_response();
    };
    let discovery = match oidc::discover(&config).await {
        Ok(discovery) => discovery,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };

    let state = oidc::state();
    let verifier = oidc::verifier();
    let challenge = oidc::challenge(&verifier);
    session.put(STATE, state.clone());
    session.put(VERIFIER, verifier);

    Redirect::to(discovery.authorization_url(&config, &state, &challenge)).into_response()
}

#[laravel::query]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

pub async fn callback(session: Session, Query(query): Query<CallbackQuery>) -> Response {
    let Some(config) = oidc::config() else {
        return (StatusCode::NOT_FOUND, "OIDC is not configured").into_response();
    };

    if query.error.is_some() {
        session.forget(STATE);
        session.forget(VERIFIER);
        return Redirect::to("/login?oidc_error=provider").into_response();
    }

    let expected = session.get::<String>(STATE);
    let verifier = session.get::<String>(VERIFIER);
    session.forget(STATE);
    session.forget(VERIFIER);

    let (Some(expected), Some(verifier), Some(code), Some(returned)) = (expected, verifier, query.code, query.state)
    else {
        return (StatusCode::BAD_REQUEST, "missing or expired OIDC state").into_response();
    };
    if returned != expected {
        return (StatusCode::BAD_REQUEST, "OIDC state mismatch").into_response();
    }

    let discovery = match oidc::discover(&config).await {
        Ok(discovery) => discovery,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };
    let access_token = match oidc::exchange(&config, &discovery, &code, &verifier).await {
        Ok(token) => token,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };
    let info = match oidc::userinfo(&discovery, &access_token).await {
        Ok(info) => info,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };

    if info.get("email_verified").and_then(serde_json::Value::as_bool) == Some(false) {
        return (
            StatusCode::FORBIDDEN,
            "the identity provider has not verified this email",
        )
            .into_response();
    }
    let Some(email) = info
        .get("email")
        .and_then(serde_json::Value::as_str)
        .map(|email| email.trim().to_ascii_lowercase())
        .filter(|email| !email.is_empty())
    else {
        return (StatusCode::BAD_GATEWAY, "the identity provider returned no email").into_response();
    };
    let name = info
        .get("name")
        .or_else(|| info.get("preferred_username"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| email.split('@').next().unwrap_or("user"))
        .to_string();

    let organization = match config.organization.as_deref() {
        Some(slug) => match Organization::query()
            .filter(Organization::slug.eq(slug.to_string()))
            .first()
            .await
        {
            Ok(Some(organization)) => organization,
            Ok(None) => {
                return (StatusCode::BAD_REQUEST, format!("OIDC organization `{slug}` not found")).into_response();
            }
            Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        },
        None => match Organization::query().order_by(Organization::id.asc()).first().await {
            Ok(Some(organization)) => organization,
            Ok(None) => {
                return (StatusCode::BAD_REQUEST, "create an organization before enabling SSO").into_response();
            }
            Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        },
    };

    let admin = oidc::is_admin(&info);
    let desired_role = if admin { "admin" } else { "member" };

    let user = match User::query().filter(User::email.eq(email.clone())).first().await {
        Ok(Some(user)) => user,
        Ok(None) => {
            let user = match create!(User {
                name: name.clone(),
                email: email.clone(),
                password_hash: None,
                two_factor_enabled: false,
                session_version: 0,
            })
            .await
            {
                Ok(user) => user,
                Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
            };
            audit::record(
                "user.oidc_provisioned",
                "user",
                &email,
                json!({
                    "provider": config.issuer,
                    "organization": organization.slug,
                    "role": desired_role,
                }),
            )
            .await;
            user
        }
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    match Membership::query()
        .filter(Membership::organization_id.eq(organization.id))
        .filter(Membership::user_id.eq(user.id))
        .first()
        .await
    {
        Ok(Some(membership)) => {
            // The role claim can promote an existing member; it never demotes.
            if admin && membership.role != "admin" && membership.role != "owner" {
                let mut membership = membership;
                if let Err(error) = update!(membership {
                    role: "admin".to_string()
                })
                .await
                {
                    return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
                }
                audit::record(
                    "user.oidc_role_updated",
                    "user",
                    &email,
                    json!({ "provider": config.issuer, "role": "admin" }),
                )
                .await;
            }
        }
        Ok(None) => {
            if let Err(error) = create!(Membership {
                organization_id: organization.id,
                user_id: user.id,
                role: desired_role.to_string(),
            })
            .await
            {
                return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
            }
        }
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }

    if let Err(error) = session.regenerate() {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }
    session.put(SESSION_USER_KEY, user.id);
    session.put(crate::http::handlers::auth::SESSION_VERSION_KEY, user.session_version);
    audit::record("user.oidc_login", "user", &email, json!({ "provider": config.issuer })).await;

    Redirect::to("/").into_response()
}
