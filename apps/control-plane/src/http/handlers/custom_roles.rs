//! Organization-defined role names backed by a built-in role.

use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Invitation, Membership, Organization, OrganizationRole};
use crate::services::access::{self, Permission, Role};
use crate::services::audit;

const MAX_NAME: usize = 64;

#[laravel::input]
#[validate(anyone)]
pub struct CreateRole {
    #[validate(required, max_length(64))]
    name: String,
    /// Built-in role whose permissions the custom role uses.
    #[validate(required, max_length(32))]
    base_role: String,
    /// `domain:action` permissions; omitted copies the base role's defaults.
    permissions: Option<Vec<String>>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateRole {
    permissions: Vec<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct CreateRoleWeb {
    #[validate(required, max_length(64))]
    name: String,
    #[validate(required, max_length(32))]
    base_role: String,
    /// Comma-separated `domain:action` permissions.
    permissions: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateRoleWeb {
    /// Comma-separated `domain:action` permissions; blank removes all.
    permissions: String,
}

fn split_permissions(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|permission| !permission.is_empty())
        .map(ToString::to_string)
        .collect()
}

/// Validate a submitted set, falling back to the base role's defaults.
fn permission_set(base: Role, submitted: Option<&Vec<String>>) -> Result<Vec<Permission>, String> {
    let Some(submitted) = submitted else {
        return Ok(access::default_permissions(base));
    };
    submitted
        .iter()
        .map(|value| {
            Permission::parse(value)
                .ok_or_else(|| format!("unknown permission `{value}`; use a catalog name such as `deployments:deploy`"))
        })
        .collect()
}

fn permission_names(permissions: &[Permission]) -> Vec<&'static str> {
    permissions.iter().map(Permission::as_str).collect()
}

fn role_json(role: &OrganizationRole) -> serde_json::Value {
    let permissions: Vec<&str> = match &role.permissions {
        Some(json) => access::parse_permissions(json),
        None => Role::parse(&role.base_role)
            .map(access::default_permissions)
            .unwrap_or_default(),
    }
    .iter()
    .map(Permission::as_str)
    .collect();
    json!({
        "id": role.id,
        "name": role.name,
        "slug": role.slug,
        "role": format!("custom:{}", role.slug),
        "base_role": role.base_role,
        "permissions": permissions,
    })
}

fn assignable(value: &str) -> Option<Role> {
    match Role::parse(value.trim().to_ascii_lowercase().as_str())? {
        Role::Owner | Role::Admin => None,
        role => Some(role),
    }
}

/// Lowercase, hyphenated slug from a display name.
fn slugify(name: &str) -> Option<String> {
    let mut slug = String::new();
    let mut dash = false;
    for character in name.trim().chars().flat_map(char::to_lowercase) {
        if character.is_ascii_alphanumeric() {
            if dash && !slug.is_empty() {
                slug.push('-');
            }
            dash = false;
            slug.push(character);
        } else {
            dash = true;
        }
    }
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() || slug.len() > MAX_NAME || Role::parse(&slug).is_some() {
        None
    } else {
        Some(slug)
    }
}

pub async fn index_json(organization: Organization) -> Response {
    if let Err(response) = access::require_membership(organization.id).await {
        return response;
    }

    match list(organization.id).await {
        Ok(roles) => Json(roles).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

async fn list(organization_id: i64) -> laravel::Result<Vec<serde_json::Value>> {
    let roles = OrganizationRole::query()
        .filter(OrganizationRole::organization_id.eq(organization_id))
        .order_by(OrganizationRole::name.asc())
        .get()
        .await?;

    Ok(roles.into_iter().map(|role| role_json(&role)).collect())
}

pub async fn store(organization: Organization, Valid(form): Valid<CreateRole>) -> Response {
    create_role(organization, form.name, form.base_role, form.permissions).await
}

async fn create_role(
    organization: Organization,
    name: String,
    base_role: String,
    submitted: Option<Vec<String>>,
) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, Permission::RolesManage).await {
        return response;
    }
    let Some(base) = assignable(&base_role) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "base_role must be an assignable built-in role",
        )
            .into_response();
    };
    let Some(slug) = slugify(&name) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "name must produce a free, non-reserved slug",
        )
            .into_response();
    };
    let permissions = match permission_set(base, submitted.as_ref()) {
        Ok(permissions) => permissions,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    };
    let permissions = match serde_json::to_string(&permission_names(&permissions)) {
        Ok(json) => json,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let exists = OrganizationRole::query()
        .filter(OrganizationRole::organization_id.eq(organization.id))
        .filter(OrganizationRole::slug.eq(slug.clone()))
        .first()
        .await;
    match exists {
        Ok(Some(_)) => return (StatusCode::CONFLICT, "a role with that slug already exists").into_response(),
        Ok(None) => {}
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }

    let name = name.trim().to_string();
    let role = match create!(OrganizationRole {
        organization_id: organization.id,
        name: name.clone(),
        slug: slug.clone(),
        base_role: base.as_str().to_string(),
        permissions: Some(permissions.clone()),
    })
    .await
    {
        Ok(role) => role,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    audit::record(
        "organization.role_created",
        "organization_role",
        &role.slug,
        json!({
            "organization": organization.slug,
            "name": name,
            "base_role": base.as_str(),
            "permissions": role_json(&role)["permissions"],
        }),
    )
    .await;

    Json(role_json(&role)).into_response()
}

/// `PATCH /organizations/{organization}/roles/{role}` — replace permissions.
pub async fn update_permissions(params: Params<(String, String)>, Valid(form): Valid<UpdateRole>) -> Response {
    replace_permissions(params, form.permissions).await
}

async fn replace_permissions(params: Params<(String, String)>, submitted: Vec<String>) -> Response {
    let (organization, role) = params.0;
    let Some(organization) = Organization::query()
        .filter(Organization::slug.eq(organization))
        .first()
        .await
        .ok()
        .flatten()
    else {
        return (StatusCode::NOT_FOUND, "organization not found").into_response();
    };
    if let Err(response) = access::authorize_permission(organization.id, Permission::RolesManage).await {
        return response;
    }

    let Some(mut role) = OrganizationRole::query()
        .filter(OrganizationRole::organization_id.eq(organization.id))
        .filter(OrganizationRole::slug.eq(role))
        .first()
        .await
        .ok()
        .flatten()
    else {
        return (StatusCode::NOT_FOUND, "role not found").into_response();
    };

    let permissions = match permission_set(Role::Viewer, Some(&submitted)) {
        Ok(permissions) => permissions,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    };
    let permissions_json = match serde_json::to_string(&permission_names(&permissions)) {
        Ok(json) => json,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    if let Err(error) = update!(role {
        permissions: Some(permissions_json)
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "organization.role_updated",
        "organization_role",
        &role.slug,
        json!({ "organization": organization.slug, "permissions": submitted }),
    )
    .await;

    Json(role_json(&role)).into_response()
}

pub async fn update_web(params: Params<(String, String)>, Valid(form): Valid<UpdateRoleWeb>) -> Response {
    let organization = params.0.0.clone();
    let response = replace_permissions(params, split_permissions(&form.permissions)).await;
    if response.status().is_success() {
        Redirect::to(format!("/organizations/{organization}")).into_response()
    } else {
        response
    }
}

pub async fn store_web(organization: Organization, Valid(form): Valid<CreateRoleWeb>) -> Response {
    let submitted = form.permissions.as_deref().map(split_permissions);
    let response = create_role(organization.clone(), form.name, form.base_role, submitted).await;
    if response.status().is_success() {
        Redirect::to(format!("/organizations/{}", organization.slug)).into_response()
    } else {
        response
    }
}

pub async fn destroy(Params((organization, role)): Params<(String, String)>) -> Response {
    let Some(organization) = Organization::query()
        .filter(Organization::slug.eq(organization))
        .first()
        .await
        .ok()
        .flatten()
    else {
        return (StatusCode::NOT_FOUND, "organization not found").into_response();
    };
    if let Err(response) = access::authorize_permission(organization.id, Permission::RolesManage).await {
        return response;
    }

    let Some(role) = OrganizationRole::query()
        .filter(OrganizationRole::organization_id.eq(organization.id))
        .filter(OrganizationRole::slug.eq(role))
        .first()
        .await
        .ok()
        .flatten()
    else {
        return (StatusCode::NOT_FOUND, "role not found").into_response();
    };

    let assigned = format!("custom:{}", role.slug);
    let members = Membership::query()
        .filter(Membership::organization_id.eq(organization.id))
        .filter(Membership::role.eq(assigned.clone()))
        .count()
        .await
        .unwrap_or(0);
    let invitations = Invitation::query()
        .filter(Invitation::organization_id.eq(organization.id))
        .filter(Invitation::role.eq(assigned.clone()))
        .count()
        .await
        .unwrap_or(0);
    if members + invitations > 0 {
        return (
            StatusCode::CONFLICT,
            format!("{members} member(s) and {invitations} invitation(s) still use this role"),
        )
            .into_response();
    }

    if let Err(error) = role.clone().delete().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }
    audit::record(
        "organization.role_deleted",
        "organization_role",
        &role.slug,
        json!({ "organization": organization.slug }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

pub async fn destroy_web(Params((organization, role)): Params<(String, String)>) -> Response {
    let response = destroy(Params((organization.clone(), role))).await;
    if response.status().is_success() {
        Redirect::to(format!("/organizations/{organization}")).into_response()
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    use super::slugify;

    #[test]
    fn slugifies_names_and_reserves_builtin_roles() {
        assert_eq!(slugify("Release Manager"), Some("release-manager".to_string()));
        assert_eq!(slugify("Ops / On-Call"), Some("ops-on-call".to_string()));
        assert_eq!(slugify("viewer"), None);
        assert_eq!(slugify("  "), None);
    }
}
