//! SAML 2.0 login handlers.

use std::collections::HashMap;

use axum::Form;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::auth::{SESSION_USER_KEY, SESSION_VERSION_KEY};
use crate::models::{Membership, Organization, User};
use crate::services::access::Role;
use crate::services::{audit, saml};

const REQUEST_ID: &str = "stratus.saml.request_id";
const SLO_REQUEST_ID: &str = "stratus.saml.slo_request_id";
pub const NAME_ID_KEY: &str = "stratus.saml.name_id";
pub const SESSION_INDEX_KEY: &str = "stratus.saml.session_index";

/// `GET /auth/saml` — start SP-initiated login.
pub async fn start(session: Session) -> Response {
    let Some(config) = saml::config() else {
        return (StatusCode::NOT_FOUND, "SAML is not configured").into_response();
    };

    match saml::start(&config).await {
        Ok(started) => {
            session.put(REQUEST_ID, started.request_id);
            if let Some(url) = started.redirect_url {
                return Redirect::to(url).into_response();
            }
            if let (Some(action), false) = (started.form_action, started.form_fields.is_empty()) {
                return (
                    [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    post_form_page(&action, &started.form_fields),
                )
                    .into_response();
            }
            (
                StatusCode::BAD_GATEWAY,
                "the identity provider has no usable SSO endpoint",
            )
                .into_response()
        }
        Err(error) => {
            tracing::warn!(%error, "SAML start failed");
            Redirect::to("/login?saml_error=provider").into_response()
        }
    }
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn post_form_page(action: &str, fields: &[(String, String)]) -> String {
    let inputs = fields
        .iter()
        .map(|(name, value)| {
            format!(
                "<input type=\"hidden\" name=\"{}\" value=\"{}\">",
                escape(name),
                escape(value)
            )
        })
        .collect::<String>();
    format!(
        "<!doctype html><html><head><title>Signing in</title></head><body onload=\"document.forms[0].submit()\"><form method=\"post\" action=\"{}\">{inputs}<noscript><button type=\"submit\">Continue</button></noscript></form></body></html>",
        escape(action)
    )
}

/// `GET /auth/saml/metadata` — SP metadata for IdP import.
pub async fn metadata() -> Response {
    let Some(config) = saml::config() else {
        return (StatusCode::NOT_FOUND, "SAML is not configured").into_response();
    };

    match saml::metadata(&config) {
        Ok(xml) => (
            [(axum::http::header::CONTENT_TYPE, "application/samlmetadata+xml")],
            xml,
        )
            .into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    }
}

/// `GET /auth/saml/logout` — start SP-initiated logout at the IdP.
pub async fn start_logout(session: Session) -> Response {
    let Some(config) = saml::config() else {
        session.invalidate().ok();
        return Redirect::to("/login").into_response();
    };
    let Some(name_id) = session.get::<String>(NAME_ID_KEY) else {
        session.invalidate().ok();
        return Redirect::to("/login").into_response();
    };
    let session_index = session.get::<String>(SESSION_INDEX_KEY);

    match saml::start_logout(&config, &name_id, session_index).await {
        Ok(started) => {
            session.put(SLO_REQUEST_ID, started.request_id);
            if let Some(url) = started.redirect_url {
                return Redirect::to(url).into_response();
            }
            if let Some(action) = started.form_action {
                return (
                    [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    post_form_page(&action, &started.form_fields),
                )
                    .into_response();
            }
            (
                StatusCode::BAD_GATEWAY,
                "the identity provider has no usable SLO endpoint",
            )
                .into_response()
        }
        Err(error) => {
            tracing::warn!(%error, "SAML logout start failed");
            session.invalidate().ok();
            Redirect::to("/login").into_response()
        }
    }
}

/// `POST /auth/saml/slo` — IdP-initiated single logout.
pub async fn slo(session: Session, Form(form): Form<HashMap<String, String>>) -> Response {
    let Some(config) = saml::config() else {
        return (StatusCode::NOT_FOUND, "SAML is not configured").into_response();
    };

    let fields = form.into_iter().collect::<Vec<_>>();
    if let Some(request_id) = session.get::<String>(SLO_REQUEST_ID) {
        session.forget(SLO_REQUEST_ID);
        match saml::finish_logout_response(&config, fields, &request_id).await {
            Ok(()) => {
                session.invalidate().ok();
                return Redirect::to("/login?logged_out=1").into_response();
            }
            Err(error) => {
                tracing::warn!(%error, "SAML logout response rejected");
                return Redirect::to("/login?saml_error=provider").into_response();
            }
        }
    }

    match saml::respond_logout(&config, fields).await {
        Ok((Some(url), _, _)) => {
            session.invalidate().ok();
            Redirect::to(url).into_response()
        }
        Ok((None, action, fields)) => {
            session.invalidate().ok();
            (
                [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
                post_form_page(&action, &fields),
            )
                .into_response()
        }
        Err(error) => {
            tracing::warn!(%error, "SAML logout rejected");
            Redirect::to("/login?saml_error=provider").into_response()
        }
    }
}

/// `POST /auth/saml/acs` — assertion consumer service.
pub async fn acs(session: Session, Form(form): Form<HashMap<String, String>>) -> Response {
    let Some(config) = saml::config() else {
        return (StatusCode::NOT_FOUND, "SAML is not configured").into_response();
    };

    let request_id = session.get::<String>(REQUEST_ID);
    session.forget(REQUEST_ID);
    let idp_initiated = request_id.is_none();
    if idp_initiated && !saml::allow_idp_initiated() {
        return (StatusCode::BAD_REQUEST, "missing or expired SAML request").into_response();
    }

    let fields = form.into_iter().collect::<Vec<_>>();
    let verified = match &request_id {
        Some(request_id) => saml::finish_async(&config, fields, request_id).await,
        None => saml::finish_unsolicited_async(&config, fields).await,
    };
    let response = match verified {
        Ok(response) => response,
        Err(error) => {
            tracing::warn!(%error, idp_initiated, "SAML response rejected");
            return Redirect::to("/login?saml_error=provider").into_response();
        }
    };

    let attributes = response.attributes();
    let name_id = response.name_id().value();
    let email = email_from(name_id, attributes);
    let Some(email) = email else {
        return (
            StatusCode::BAD_GATEWAY,
            "the identity provider returned no email address",
        )
            .into_response();
    };
    let name = name_from(&email, attributes);
    let desired_role = role_from(&config, attributes);

    let organization = match organization_for(&config).await {
        Ok(Some(organization)) => organization,
        Ok(None) => {
            return (StatusCode::BAD_REQUEST, "create an organization before enabling SAML").into_response();
        }
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    };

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
                "user.saml_provisioned",
                "user",
                &email,
                json!({
                    "provider": config.idp_entity_id,
                    "organization": organization.slug,
                    "role": desired_role.as_str(),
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
            // Group claims promote a member; they never demote an existing
            // stronger role.
            let current = Role::parse(&membership.role);
            if current.is_none_or(|current| desired_role.rank() > current.rank()) {
                let mut membership = membership;
                if let Err(error) = update!(membership {
                    role: desired_role.as_str().to_string()
                })
                .await
                {
                    return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
                }
                audit::record(
                    "user.saml_role_updated",
                    "user",
                    &email,
                    json!({ "provider": config.idp_entity_id, "role": desired_role.as_str() }),
                )
                .await;
            }
        }
        Ok(None) => {
            if let Err(error) = create!(Membership {
                organization_id: organization.id,
                user_id: user.id,
                role: desired_role.as_str().to_string(),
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
    session.put(SESSION_VERSION_KEY, user.session_version);
    session.put(NAME_ID_KEY, response.name_id().value().to_string());
    if let Some(index) = response.authn_session().session_index() {
        session.put(SESSION_INDEX_KEY, index.as_str().to_string());
    }
    audit::record(
        "user.saml_login",
        "user",
        &email,
        json!({ "provider": config.idp_entity_id }),
    )
    .await;

    Redirect::to("/").into_response()
}

fn email_from(name_id: &str, attributes: &saml_rs::Attributes) -> Option<String> {
    let candidates = [
        Some(name_id.to_string()),
        attribute_value(attributes, "email"),
        attribute_value(attributes, "mail"),
        attribute_value(attributes, "urn:oid:0.9.2342.19200300.100.1.3"),
        attribute_value(
            attributes,
            "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/emailaddress",
        ),
    ];

    candidates
        .into_iter()
        .flatten()
        .map(|candidate| candidate.trim().to_string())
        .find(|candidate| candidate.contains('@'))
        .map(|candidate| candidate.to_ascii_lowercase())
}

fn name_from(email: &str, attributes: &saml_rs::Attributes) -> String {
    for key in ["displayName", "name", "cn"] {
        if let Some(value) = attribute_value(attributes, key).filter(|value| !value.is_empty()) {
            return value;
        }
    }

    email.split('@').next().unwrap_or(email).replace(['.', '_', '-'], " ")
}

fn attribute_value(attributes: &saml_rs::Attributes, name: &str) -> Option<String> {
    attributes
        .get(name)
        .and_then(|attribute| attribute.values().first())
        .map(|value| value.as_str().trim().to_string())
        .filter(|value| !value.is_empty())
}

fn role_from(config: &saml::Config, attributes: &saml_rs::Attributes) -> Role {
    let default = Role::parse(&config.default_role).unwrap_or(Role::Member);
    let Some(attribute) = attributes.get(&config.groups_attribute) else {
        return default;
    };

    attribute
        .values()
        .iter()
        .filter_map(|value| Role::parse(value.as_str().trim().to_ascii_lowercase().as_str()))
        .filter(|role| !matches!(role, Role::Owner | Role::Admin))
        .max_by_key(|role| role.rank())
        .unwrap_or(default)
}

async fn organization_for(config: &saml::Config) -> laravel::Result<Option<Organization>> {
    match config.organization.as_deref() {
        Some(slug) => {
            Organization::query()
                .filter(Organization::slug.eq(slug.to_string()))
                .first()
                .await
        }
        None => Organization::query().order_by(Organization::id.asc()).first().await,
    }
}

#[cfg(test)]
mod tests {
    use super::{email_from, name_from, role_from};
    use crate::services::access::Role;
    use crate::services::saml;
    use saml_rs::{Attribute, AttributeValue, Attributes};

    fn config() -> saml::Config {
        saml::Config {
            idp_entity_id: "https://idp.example.test/metadata".to_string(),
            idp_metadata: None,
            idp_metadata_file: None,
            idp_metadata_url: None,
            sp_entity_id: "https://sp.example.test/metadata".to_string(),
            acs_url: "https://sp.example.test/acs".to_string(),
            slo_url: "https://sp.example.test/slo".to_string(),
            sp_key: None,
            sp_cert: None,
            label: "SAML".to_string(),
            organization: None,
            default_role: "member".to_string(),
            groups_attribute: "groups".to_string(),
        }
    }

    fn attributes(pairs: &[(&str, &[&str])]) -> Attributes {
        Attributes::new(
            pairs
                .iter()
                .map(|(name, values)| {
                    Attribute::new(
                        *name,
                        None,
                        values.iter().map(|value| AttributeValue::new(*value)).collect(),
                    )
                })
                .collect(),
        )
    }

    #[test]
    fn reads_name_id_and_attribute_emails() {
        let attrs = attributes(&[("mail", &["Alice@Example.test"])]);
        assert_eq!(
            email_from("alice@example.test", &attributes(&[])).as_deref(),
            Some("alice@example.test")
        );
        assert_eq!(
            email_from("opaque-name-id", &attrs).as_deref(),
            Some("alice@example.test")
        );
    }

    #[test]
    fn reads_display_name_and_falls_back_to_email() {
        let attrs = attributes(&[("displayName", &["Alice Example"])]);
        assert_eq!(name_from("alice@example.test", &attrs), "Alice Example");
        assert_eq!(name_from("alice.smith@example.test", &attributes(&[])), "alice smith");
    }

    #[test]
    fn maps_group_claims_to_roles_without_admin_escalation() {
        let attrs = attributes(&[("groups", &["viewer", "manager", "admin", "owner"])]);
        assert_eq!(role_from(&config(), &attrs), Role::Manager);

        let attrs = attributes(&[("groups", &["viewer"])]);
        assert_eq!(role_from(&config(), &attrs), Role::Viewer);

        let attrs = attributes(&[("other", &["manager"])]);
        assert_eq!(role_from(&config(), &attrs), Role::Member);
    }
}
