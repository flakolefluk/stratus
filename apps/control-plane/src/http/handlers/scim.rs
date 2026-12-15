//! SCIM 2.0 provisioning for organization members.
//!
//! Enabled by `STRATUS_SCIM_TOKEN`; every request must send it as a bearer
//! token. Provisioned users join `STRATUS_SCIM_ORGANIZATION` (or the first
//! organization) with `STRATUS_SCIM_DEFAULT_ROLE` (default `member`) unless a
//! role group is requested in the payload. SCIM-created users have no password
//! and sign in through SSO.

use axum::body::Bytes;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::models::{ApiToken, Membership, Organization, User};
use crate::services::access::Role;
use crate::services::audit;

const USER_SCHEMA: &str = "urn:ietf:params:scim:schemas:core:2.0:User";
const LIST_SCHEMA: &str = "urn:ietf:params:scim:api:messages:2.0:ListResponse";
const ERROR_SCHEMA: &str = "urn:ietf:params:scim:api:messages:2.0:Error";

fn scim_json(status: StatusCode, body: Value) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/scim+json")],
        axum::Json(body),
    )
        .into_response()
}

fn scim_error(status: StatusCode, detail: impl Into<String>) -> Response {
    scim_json(
        status,
        json!({
            "schemas": [ERROR_SCHEMA],
            "detail": detail.into(),
            "status": status.as_u16().to_string(),
        }),
    )
}

fn configured_token() -> Option<String> {
    std::env::var("STRATUS_SCIM_TOKEN")
        .ok()
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty())
}

fn digest(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

/// `Ok(organization_id)` for the configured SCIM tenant.
async fn authorize(headers: &HeaderMap) -> Result<i64, Response> {
    let Some(expected) = configured_token() else {
        return Err(scim_error(StatusCode::SERVICE_UNAVAILABLE, "SCIM is not enabled"));
    };
    let Some(presented) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
    else {
        return Err(scim_error(StatusCode::UNAUTHORIZED, "a bearer token is required"));
    };
    if digest(presented) != digest(&expected) {
        return Err(scim_error(StatusCode::UNAUTHORIZED, "invalid SCIM token"));
    }

    let organization = match std::env::var("STRATUS_SCIM_ORGANIZATION")
        .ok()
        .map(|slug| slug.trim().to_string())
        .filter(|slug| !slug.is_empty())
    {
        Some(slug) => Organization::query()
            .filter(Organization::slug.eq(slug))
            .first()
            .await
            .map_err(|error| {
                scim_json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "detail": error.to_string() }),
                )
            })?,
        None => Organization::query()
            .order_by(Organization::id.asc())
            .first()
            .await
            .map_err(|error| {
                scim_json(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "detail": error.to_string() }),
                )
            })?,
    };

    organization.map(|organization| organization.id).ok_or_else(|| {
        scim_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "no organization is configured for SCIM",
        )
    })
}

fn default_role() -> Role {
    std::env::var("STRATUS_SCIM_DEFAULT_ROLE")
        .ok()
        .and_then(|role| Role::parse(role.trim()))
        .unwrap_or(Role::Member)
}

fn email_from(payload: &Value) -> Option<String> {
    payload
        .get("userName")
        .and_then(Value::as_str)
        .or_else(|| payload.pointer("/emails/0/value").and_then(Value::as_str))
        .map(|email| email.trim().to_lowercase())
        .filter(|email| email.contains('@') && !email.contains(char::is_whitespace))
}

fn name_from(payload: &Value) -> Option<String> {
    payload
        .pointer("/name/formatted")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            let given = payload
                .pointer("/name/givenName")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let family = payload
                .pointer("/name/familyName")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let name = format!("{given} {family}").trim().to_string();
            (!name.is_empty()).then_some(name)
        })
}

fn role_from_groups(payload: &Value) -> Option<Role> {
    payload.get("groups")?.as_array()?.iter().find_map(|group| {
        let name = group
            .get("display")
            .or_else(|| group.get("value"))
            .and_then(Value::as_str)?
            .trim()
            .to_lowercase();
        Role::parse(&name)
    })
}

fn role_group(role: &str) -> Value {
    json!({ "value": role, "display": role, "type": "direct" })
}

fn user_json(user: &User, role: &str, location: &str) -> Value {
    json!({
        "schemas": [USER_SCHEMA],
        "id": user.id.to_string(),
        "userName": user.email,
        "name": { "formatted": user.name },
        "emails": [{ "value": user.email, "primary": true }],
        "active": true,
        "groups": [role_group(role)],
        "meta": {
            "resourceType": "User",
            "created": user.created_at.to_string(),
            "lastModified": user.updated_at.to_string(),
            "location": location,
        },
    })
}

async fn membership(user_id: i64, organization_id: i64) -> laravel::Result<Option<Membership>> {
    Membership::query()
        .filter(Membership::organization_id.eq(organization_id))
        .filter(Membership::user_id.eq(user_id))
        .first()
        .await
}

async fn role_for(user_id: i64, organization_id: i64) -> String {
    membership(user_id, organization_id)
        .await
        .ok()
        .flatten()
        .map(|membership| membership.role)
        .unwrap_or_else(|| default_role().as_str().to_string())
}

/// Upsert the membership role for a SCIM user.
async fn set_role(user_id: i64, organization_id: i64, role: Role) -> laravel::Result<()> {
    match membership(user_id, organization_id).await? {
        Some(mut membership) if membership.role != role.as_str() => {
            update!(membership {
                role: role.as_str().to_string()
            })
            .await?;
        }
        Some(_) => {}
        None => {
            create!(Membership {
                organization_id,
                user_id,
                role: role.as_str().to_string(),
            })
            .await?;
        }
    }
    Ok(())
}

/// `filter=userName eq "..."` or `filter=emails.value eq "..."`.
fn filter_email(filter: &str) -> Option<String> {
    let lower = filter.to_lowercase();
    let start = lower.find("username eq").or_else(|| lower.find("emails.value eq"))?;
    let rest = &filter[start..];
    let open = rest.find('"')?;
    let value = &rest[open + 1..];
    let close = value.find('"')?;
    Some(value[..close].trim().to_lowercase())
}

#[laravel::query]
pub struct ListQuery {
    filter: Option<String>,
    #[serde(rename = "startIndex")]
    start_index: Option<usize>,
    count: Option<usize>,
}

/// `GET /scim/v2/Users`
pub async fn users(headers: HeaderMap, Query(query): Query<ListQuery>) -> Response {
    let organization_id = match authorize(&headers).await {
        Ok(id) => id,
        Err(response) => return response,
    };

    let users = match User::query().order_by(User::id.asc()).get().await {
        Ok(users) => users,
        Err(error) => return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
    };

    let filter = query
        .filter
        .as_deref()
        .map(str::trim)
        .filter(|filter| !filter.is_empty());
    let wanted = filter.and_then(filter_email);
    let start = query.start_index.unwrap_or(1).max(1);
    let count = query.count.unwrap_or(100).clamp(1, 500);

    let mut resources = Vec::new();
    let mut total = 0;
    for user in users {
        if let Some(wanted) = &wanted
            && user.email.to_lowercase() != *wanted
        {
            continue;
        }
        if membership(user.id, organization_id).await.ok().flatten().is_none() {
            continue;
        }
        total += 1;
        if total < start || resources.len() >= count {
            continue;
        }
        let role = role_for(user.id, organization_id).await;
        resources.push(user_json(&user, &role, &format!("/scim/v2/Users/{}", user.id)));
    }

    scim_json(
        StatusCode::OK,
        json!({
            "schemas": [LIST_SCHEMA],
            "totalResults": total,
            "startIndex": start,
            "itemsPerPage": resources.len(),
            "Resources": resources,
        }),
    )
}

/// `GET /scim/v2/Users/{id}`
pub async fn user(headers: HeaderMap, Params(id): Params<i64>) -> Response {
    let organization_id = match authorize(&headers).await {
        Ok(id) => id,
        Err(response) => return response,
    };

    let Some(user) = User::query().filter(User::id.eq(id)).first().await.ok().flatten() else {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    };
    if membership(user.id, organization_id).await.ok().flatten().is_none() {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    }

    let role = role_for(user.id, organization_id).await;
    scim_json(
        StatusCode::OK,
        user_json(&user, &role, &format!("/scim/v2/Users/{}", user.id)),
    )
}

/// `POST /scim/v2/Users`
pub async fn create_user(headers: HeaderMap, body: Bytes) -> Response {
    let organization_id = match authorize(&headers).await {
        Ok(id) => id,
        Err(response) => return response,
    };
    let payload: Value = match serde_json::from_slice(&body) {
        Ok(payload) => payload,
        Err(error) => return scim_error(StatusCode::BAD_REQUEST, error.to_string()),
    };

    let Some(email) = email_from(&payload) else {
        return scim_error(StatusCode::BAD_REQUEST, "userName or emails[0].value is required");
    };
    let role = role_from_groups(&payload).unwrap_or_else(default_role);
    let name =
        name_from(&payload).unwrap_or_else(|| email.split('@').next().unwrap_or(&email).replace(['.', '_', '-'], " "));

    let existing = User::query().filter(User::email.eq(email.clone())).first().await;
    let (user, created) = match existing {
        Ok(Some(mut user)) => {
            if user.name != name
                && let Err(error) = update!(user { name }).await
            {
                return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
            }
            (user, false)
        }
        Ok(None) => match create!(User {
            name,
            email: email.clone(),
            password_hash: None,
            two_factor_enabled: false,
            session_version: 0,
        })
        .await
        {
            Ok(user) => (user, true),
            Err(error) => return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
        },
        Err(error) => return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
    };

    if let Err(error) = set_role(user.id, organization_id, role).await {
        return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
    }

    audit::record(
        if created {
            "scim.user.created"
        } else {
            "scim.user.updated"
        },
        "user",
        &user.id.to_string(),
        json!({ "email": user.email, "role": role.as_str() }),
    )
    .await;

    scim_json(
        if created { StatusCode::CREATED } else { StatusCode::OK },
        user_json(&user, role.as_str(), &format!("/scim/v2/Users/{}", user.id)),
    )
}

/// `PATCH /scim/v2/Users/{id}` — supports `active`, `name.formatted`, and
/// `groups` (a role group).
pub async fn patch_user(
    headers: HeaderMap,
    Params(id): Params<i64>,
    axum::Json(payload): axum::Json<Value>,
) -> Response {
    let organization_id = match authorize(&headers).await {
        Ok(id) => id,
        Err(response) => return response,
    };

    let Some(mut user) = User::query().filter(User::id.eq(id)).first().await.ok().flatten() else {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    };

    // `active: false` removes the membership; a later `active: true` adds it
    // back with the default role.
    let active = payload
        .pointer("/active")
        .or_else(|| {
            payload
                .get("Operations")
                .and_then(Value::as_array)?
                .iter()
                .find(|operation| operation.get("path").and_then(Value::as_str) == Some("active"))
                .and_then(|operation| operation.get("value"))
        })
        .and_then(Value::as_bool);

    // A deactivated user has no membership; reactivation is the only patch
    // allowed for a user outside this SCIM tenant.
    if membership(user.id, organization_id).await.ok().flatten().is_none() && active != Some(true) {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    }

    if active == Some(false) {
        if let Ok(Some(membership)) = membership(user.id, organization_id).await
            && let Err(error) = membership.delete().await
        {
            return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
        }
        audit::record("scim.user.deactivated", "user", &user.id.to_string(), json!({})).await;
        return scim_json(
            StatusCode::OK,
            user_json(&user, "deactivated", &format!("/scim/v2/Users/{}", user.id)),
        );
    }

    if let Some(role) = role_from_groups(&payload)
        && let Err(error) = set_role(user.id, organization_id, role).await
    {
        return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
    }

    let name = name_from(&payload).or_else(|| {
        payload
            .get("Operations")
            .and_then(Value::as_array)?
            .iter()
            .find(|operation| {
                operation
                    .get("path")
                    .and_then(Value::as_str)
                    .is_some_and(|path| path == "name.formatted" || path == "name")
            })
            .and_then(|operation| operation.get("value"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(ToString::to_string)
    });
    if let Some(name) = name
        && let Err(error) = update!(user { name }).await
    {
        return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
    }

    if active == Some(true)
        && let Err(error) = set_role(user.id, organization_id, default_role()).await
    {
        return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
    }

    audit::record("scim.user.updated", "user", &user.id.to_string(), json!({})).await;
    let role = role_for(user.id, organization_id).await;
    scim_json(
        StatusCode::OK,
        user_json(&user, &role, &format!("/scim/v2/Users/{}", user.id)),
    )
}

/// `PUT /scim/v2/Users/{id}` — replace name, email, active state, and role.
pub async fn replace_user(
    headers: HeaderMap,
    Params(id): Params<i64>,
    axum::Json(payload): axum::Json<Value>,
) -> Response {
    let organization_id = match authorize(&headers).await {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(mut user) = User::query().filter(User::id.eq(id)).first().await.ok().flatten() else {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    };
    let active = payload.get("active").and_then(Value::as_bool);
    if membership(user.id, organization_id).await.ok().flatten().is_none() && active != Some(true) {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    }

    if active == Some(false) {
        if let Ok(Some(membership)) = membership(user.id, organization_id).await {
            let _ = membership.delete().await;
        }
        return scim_json(
            StatusCode::OK,
            user_json(&user, "deactivated", &format!("/scim/v2/Users/{}", user.id)),
        );
    }

    if let Some(email) = email_from(&payload)
        && email != user.email
    {
        if User::query()
            .filter(User::email.eq(email.clone()))
            .first()
            .await
            .ok()
            .flatten()
            .is_some()
        {
            return scim_error(StatusCode::CONFLICT, "another user already has that email");
        }
        if let Err(error) = update!(user { email }).await {
            return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
        }
    }
    if let Some(name) = name_from(&payload)
        && let Err(error) = update!(user { name }).await
    {
        return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
    }
    let role = role_from_groups(&payload).unwrap_or_else(default_role);
    if let Err(error) = set_role(user.id, organization_id, role).await {
        return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
    }

    audit::record("scim.user.replaced", "user", &user.id.to_string(), json!({})).await;
    scim_json(
        StatusCode::OK,
        user_json(&user, role.as_str(), &format!("/scim/v2/Users/{}", user.id)),
    )
}

/// `DELETE /scim/v2/Users/{id}` — removes the membership and deletes the user
/// when no other organization references it.
pub async fn delete_user(headers: HeaderMap, Params(id): Params<i64>) -> Response {
    let organization_id = match authorize(&headers).await {
        Ok(id) => id,
        Err(response) => return response,
    };

    let Some(user) = User::query().filter(User::id.eq(id)).first().await.ok().flatten() else {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    };
    let Some(membership) = membership(user.id, organization_id).await.ok().flatten() else {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    };

    if let Err(error) = membership.delete().await {
        return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
    }
    let remaining = Membership::query()
        .filter(Membership::user_id.eq(user.id))
        .count()
        .await
        .unwrap_or(0);
    let (user_id, email) = (user.id, user.email.clone());
    let mut revoked_tokens = 0;
    if remaining == 0 {
        revoked_tokens = ApiToken::query()
            .filter(ApiToken::user_id.eq(user.id))
            .count()
            .await
            .unwrap_or(0);
        let _ = ApiToken::query().filter(ApiToken::user_id.eq(user.id)).delete().await;
        let _ = user.delete().await;
    }

    audit::record(
        "scim.user.deleted",
        "user",
        &user_id.to_string(),
        json!({ "email": email, "revoked_tokens": revoked_tokens }),
    )
    .await;
    StatusCode::NO_CONTENT.into_response()
}

const GROUP_SCHEMA: &str = "urn:ietf:params:scim:schemas:core:2.0:Group";

/// Roles that an identity provider may assign through SCIM groups. Owner and
/// admin are deliberately excluded from provisioning.
fn assignable_role(value: &str) -> Option<Role> {
    match Role::parse(value.trim().to_lowercase().as_str())? {
        Role::Owner | Role::Admin => None,
        role => Some(role),
    }
}

fn assignable_roles() -> Vec<Role> {
    vec![
        Role::Viewer,
        Role::Finance,
        Role::Restricted,
        Role::Developer,
        Role::Member,
        Role::Manager,
    ]
}

async fn group_members(organization_id: i64, role: Role) -> laravel::Result<Vec<Value>> {
    let memberships = Membership::query()
        .filter(Membership::organization_id.eq(organization_id))
        .filter(Membership::role.eq(role.as_str()))
        .get()
        .await?;
    let mut members = Vec::new();
    for membership in memberships {
        if let Some(user) = User::query().filter(User::id.eq(membership.user_id)).first().await? {
            members.push(json!({
                "value": user.id.to_string(),
                "display": user.email,
                "type": "User",
            }));
        }
    }
    Ok(members)
}

fn group_json(role: Role, members: Vec<Value>) -> Value {
    json!({
        "schemas": [GROUP_SCHEMA],
        "id": role.as_str(),
        "displayName": role.as_str(),
        "members": members,
        "meta": {
            "resourceType": "Group",
            "location": format!("/scim/v2/Groups/{}", role.as_str()),
        },
    })
}

fn group_member_ids(payload: &Value) -> Vec<i64> {
    payload
        .get("members")
        .and_then(Value::as_array)
        .map(|members| {
            members
                .iter()
                .filter_map(|member| {
                    member
                        .get("value")
                        .and_then(Value::as_str)
                        .and_then(|value| value.parse::<i64>().ok())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `GET /scim/v2/Groups`
pub async fn groups(headers: HeaderMap) -> Response {
    let organization_id = match authorize(&headers).await {
        Ok(id) => id,
        Err(response) => return response,
    };

    let mut resources = Vec::new();
    for role in assignable_roles() {
        let members = match group_members(organization_id, role).await {
            Ok(members) => members,
            Err(error) => return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
        };
        resources.push(group_json(role, members));
    }

    scim_json(
        StatusCode::OK,
        json!({
            "schemas": [LIST_SCHEMA],
            "totalResults": resources.len(),
            "startIndex": 1,
            "itemsPerPage": resources.len(),
            "Resources": resources,
        }),
    )
}

/// `GET /scim/v2/Groups/{id}`
pub async fn group(headers: HeaderMap, Params(id): Params<String>) -> Response {
    let organization_id = match authorize(&headers).await {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(role) = assignable_role(&id) else {
        return scim_error(StatusCode::NOT_FOUND, "group not found");
    };

    match group_members(organization_id, role).await {
        Ok(members) => scim_json(StatusCode::OK, group_json(role, members)),
        Err(error) => scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
    }
}

/// `POST /scim/v2/Groups` — role groups are built in, so this adds the listed
/// members to the requested role.
pub async fn create_group(headers: HeaderMap, axum::Json(payload): axum::Json<Value>) -> Response {
    let organization_id = match authorize(&headers).await {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(name) = payload
        .get("displayName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
    else {
        return scim_error(StatusCode::BAD_REQUEST, "displayName is required");
    };
    let Some(role) = assignable_role(name) else {
        return scim_error(StatusCode::BAD_REQUEST, "unknown or non-assignable role group");
    };

    for user_id in group_member_ids(&payload) {
        if let Err(error) = set_role(user_id, organization_id, role).await {
            return scim_error(StatusCode::BAD_REQUEST, error.to_string());
        }
    }

    match group_members(organization_id, role).await {
        Ok(members) => scim_json(StatusCode::OK, group_json(role, members)),
        Err(error) => scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
    }
}

/// `PATCH /scim/v2/Groups/{id}` — add or remove members from a role group.
pub async fn patch_group(
    headers: HeaderMap,
    Params(id): Params<String>,
    axum::Json(payload): axum::Json<Value>,
) -> Response {
    let organization_id = match authorize(&headers).await {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(role) = assignable_role(&id) else {
        return scim_error(StatusCode::NOT_FOUND, "group not found");
    };

    let operations = payload.get("Operations").and_then(Value::as_array);
    if let Some(operations) = operations {
        for operation in operations {
            let kind = operation.get("op").and_then(Value::as_str).unwrap_or("replace");
            let path = operation.get("path").and_then(Value::as_str).unwrap_or("");
            if path != "members" {
                continue;
            }
            let value = operation.get("value").cloned().unwrap_or(Value::Null);
            let members = if value.is_array() {
                group_member_ids(&json!({ "members": value }))
            } else {
                Vec::new()
            };
            for user_id in members {
                match kind.to_lowercase().as_str() {
                    "add" => {
                        if let Err(error) = set_role(user_id, organization_id, role).await {
                            return scim_error(StatusCode::BAD_REQUEST, error.to_string());
                        }
                    }
                    "remove" => {
                        // A user removed from a role group falls back to the
                        // SCIM default role instead of losing membership.
                        if let Err(error) = set_role(user_id, organization_id, default_role()).await {
                            return scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string());
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    for user_id in group_member_ids(&payload) {
        if let Err(error) = set_role(user_id, organization_id, role).await {
            return scim_error(StatusCode::BAD_REQUEST, error.to_string());
        }
    }

    audit::record(
        "scim.group.updated",
        "group",
        role.as_str(),
        json!({ "organization_id": organization_id }),
    )
    .await;

    match group_members(organization_id, role).await {
        Ok(members) => scim_json(StatusCode::OK, group_json(role, members)),
        Err(error) => scim_error(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()),
    }
}

/// `GET /scim/v2/ResourceTypes`
pub async fn resource_types(headers: HeaderMap) -> Response {
    if let Err(response) = authorize(&headers).await {
        return response;
    }
    scim_json(
        StatusCode::OK,
        json!({
            "schemas": [LIST_SCHEMA],
            "totalResults": 2,
            "startIndex": 1,
            "itemsPerPage": 2,
            "Resources": [
                {
                    "schemas": ["urn:ietf:params:scim:schemas:core:2.0:ResourceType"],
                    "id": "User",
                    "name": "User",
                    "endpoint": "/scim/v2/Users",
                    "schema": USER_SCHEMA,
                    "meta": { "resourceType": "ResourceType", "location": "/scim/v2/ResourceTypes/User" }
                },
                {
                    "schemas": ["urn:ietf:params:scim:schemas:core:2.0:ResourceType"],
                    "id": "Group",
                    "name": "Group",
                    "endpoint": "/scim/v2/Groups",
                    "schema": GROUP_SCHEMA,
                    "meta": { "resourceType": "ResourceType", "location": "/scim/v2/ResourceTypes/Group" }
                }
            ]
        }),
    )
}

/// `GET /scim/v2/Schemas`
pub async fn schemas(headers: HeaderMap) -> Response {
    if let Err(response) = authorize(&headers).await {
        return response;
    }
    scim_json(
        StatusCode::OK,
        json!({
            "schemas": [LIST_SCHEMA],
            "totalResults": 2,
            "startIndex": 1,
            "itemsPerPage": 2,
            "Resources": [
                {
                    "schemas": ["urn:ietf:params:scim:schemas:core:2.0:Schema"],
                    "id": USER_SCHEMA,
                    "name": "User",
                    "attributes": [
                        { "name": "userName", "type": "string", "required": true, "uniqueness": "server" },
                        { "name": "name", "type": "complex", "subAttributes": [
                            { "name": "formatted", "type": "string" },
                            { "name": "givenName", "type": "string" },
                            { "name": "familyName", "type": "string" }
                        ] },
                        { "name": "emails", "type": "complex", "multiValued": true, "subAttributes": [
                            { "name": "value", "type": "string" },
                            { "name": "primary", "type": "boolean" }
                        ] },
                        { "name": "active", "type": "boolean" },
                        { "name": "groups", "type": "complex", "multiValued": true, "mutability": "readOnly" }
                    ],
                    "meta": { "resourceType": "Schema", "location": "/scim/v2/Schemas/User" }
                },
                {
                    "schemas": ["urn:ietf:params:scim:schemas:core:2.0:Schema"],
                    "id": GROUP_SCHEMA,
                    "name": "Group",
                    "attributes": [
                        { "name": "displayName", "type": "string", "required": true, "uniqueness": "server" },
                        { "name": "members", "type": "complex", "multiValued": true, "subAttributes": [
                            { "name": "value", "type": "string" },
                            { "name": "display", "type": "string", "mutability": "readOnly" }
                        ] }
                    ],
                    "meta": { "resourceType": "Schema", "location": "/scim/v2/Schemas/Group" }
                }
            ]
        }),
    )
}

/// `GET /scim/v2/ServiceProviderConfig`
pub async fn config(headers: HeaderMap) -> Response {
    if let Err(response) = authorize(&headers).await {
        return response;
    }
    scim_json(
        StatusCode::OK,
        json!({
            "schemas": ["urn:ietf:params:scim:schemas:core:2.0:ServiceProviderConfig"],
            "patch": { "supported": true },
            "bulk": { "supported": false, "maxOperations": 0, "maxPayloadSize": 0 },
            "filter": { "supported": true, "maxResults": 500 },
            "changePassword": { "supported": false },
            "sort": { "supported": false },
            "etag": { "supported": false },
            "authenticationSchemes": [{
                "type": "oauthbearertoken",
                "name": "Bearer",
                "description": "STRATUS_SCIM_TOKEN",
                "primary": true,
            }],
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::{assignable_role, assignable_roles, email_from, filter_email, name_from, role_from_groups};
    use crate::services::access::Role;
    use serde_json::json;

    #[test]
    fn reads_scim_identity_fields() {
        let payload = json!({
            "userName": "Alice@Example.test",
            "name": { "givenName": "Alice", "familyName": "Example" },
            "groups": [{ "display": "manager" }],
        });
        assert_eq!(email_from(&payload).as_deref(), Some("alice@example.test"));
        assert_eq!(name_from(&payload).as_deref(), Some("Alice Example"));
        assert_eq!(role_from_groups(&payload), Some(Role::Manager));
    }

    #[test]
    fn groups_only_assign_non_admin_roles() {
        assert_eq!(assignable_role("manager"), Some(Role::Manager));
        assert_eq!(assignable_role("Viewer"), Some(Role::Viewer));
        assert_eq!(assignable_role("finance"), Some(Role::Finance));
        assert_eq!(assignable_role("admin"), None);
        assert_eq!(assignable_role("owner"), None);
        assert_eq!(assignable_role("superuser"), None);
        assert_eq!(assignable_roles().len(), 6);
    }

    #[test]
    fn parses_common_scim_filters() {
        assert_eq!(
            filter_email("userName eq \"Alice@Example.test\"").as_deref(),
            Some("alice@example.test")
        );
        assert_eq!(
            filter_email("emails.value eq \"bob@example.test\"").as_deref(),
            Some("bob@example.test")
        );
        assert_eq!(filter_email("active eq true"), None);
    }
}
