use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{Membership, Organization};
use crate::services::access::{self, Role};
use crate::services::audit;

use super::users::resolve_user;

#[laravel::input]
#[validate(anyone)]
pub struct AddMember {
    #[validate(required, max_length(255))]
    user: String,
    #[validate(max_length(80))]
    role: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateMember {
    #[validate(required, max_length(80))]
    role: String,
}

pub async fn index_json(organization: Organization) -> laravel::Result<Json<Vec<Value>>> {
    if let Err(response) = access::require_membership(organization.id).await {
        return Err(laravel::abort_with(
            response.status(),
            "you are not a member of this organization",
        ));
    }

    let memberships = Membership::query()
        .filter(Membership::organization_id.eq(organization.id))
        .get()
        .await?;

    let mut rows = Vec::new();
    for membership in memberships {
        let user = crate::models::User::query()
            .filter(crate::models::User::id.eq(membership.user_id))
            .first()
            .await?;

        rows.push(json!({
            "id": membership.id,
            "role": membership.role,
            "user_id": membership.user_id,
            "user": user,
        }));
    }

    Ok(Json(rows))
}

/// Download organization members as CSV.
pub async fn export_members(organization: Organization) -> laravel::Result<Response> {
    if let Err(response) = access::require_membership(organization.id).await {
        return Ok(response);
    }

    let memberships = Membership::query()
        .filter(Membership::organization_id.eq(organization.id))
        .get()
        .await?;
    let mut csv = String::from("user_id,name,email,role\n");
    for membership in memberships {
        let user = crate::models::User::query()
            .filter(crate::models::User::id.eq(membership.user_id))
            .first()
            .await?;
        csv.push_str(&format!(
            "{},{},{},{}\n",
            membership.user_id,
            crate::services::exports::csv_field(user.as_ref().map(|user| user.name.as_str()).unwrap_or_default()),
            crate::services::exports::csv_field(user.as_ref().map(|user| user.email.as_str()).unwrap_or_default()),
            crate::services::exports::csv_field(&membership.role),
        ));
    }

    Ok(crate::services::exports::csv_download(
        csv,
        &format!("{}-members.csv", organization.slug),
    ))
}

/// Add a member from the dashboard, then return to the organization.
pub async fn store_web(organization: Organization, Valid(form): Valid<AddMember>) -> laravel::Result<Response> {
    let slug = organization.slug.clone();
    let response = store(organization, Valid(form)).await?;

    if response.status().is_success() {
        Ok(Redirect::to(format!("/organizations/{slug}")).into_response())
    } else {
        Ok(response)
    }
}

pub async fn store(organization: Organization, Valid(form): Valid<AddMember>) -> laravel::Result<Response> {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::MembersManage).await {
        return Ok(response);
    }

    let role = match form.role.as_deref() {
        Some(value) => match access::role_value(organization.id, value).await? {
            Some(role) => role,
            None => {
                return Ok((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "role must be a built-in role or a custom:<slug> role in this organization",
                )
                    .into_response());
            }
        },
        None => Role::Member.as_str().to_string(),
    };

    let Some(user) = resolve_user(&form.user).await? else {
        return Ok((StatusCode::NOT_FOUND, "user not found").into_response());
    };

    if Membership::query()
        .filter(Membership::organization_id.eq(organization.id))
        .filter(Membership::user_id.eq(user.id))
        .first()
        .await?
        .is_some()
    {
        return Ok((StatusCode::CONFLICT, "user is already a member").into_response());
    }

    let membership = create!(Membership {
        organization_id: organization.id,
        user_id: user.id,
        role: role.clone(),
    })
    .await?;

    audit::record(
        "member.added",
        "organization",
        &organization.slug,
        json!({ "user": user.email, "role": role }),
    )
    .await;

    Ok(Json(json!({
        "id": membership.id,
        "role": membership.role,
        "user": user,
    }))
    .into_response())
}

/// Change a role from the dashboard.
pub async fn update_web(
    organization: Organization,
    Params(params): Params<(String, String)>,
    Valid(form): Valid<UpdateMember>,
) -> laravel::Result<Response> {
    let slug = organization.slug.clone();
    let response = update(organization, Params(params), Valid(form)).await?;

    if response.status().is_success() {
        Ok(Redirect::to(format!("/organizations/{slug}")).into_response())
    } else {
        Ok(response)
    }
}

pub async fn update(
    organization: Organization,
    Params((_, membership)): Params<(String, String)>,
    Valid(form): Valid<UpdateMember>,
) -> laravel::Result<Response> {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::MembersManage).await {
        return Ok(response);
    }

    let Some(role) = access::role_value(organization.id, &form.role).await? else {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            "role must be a built-in role or a custom:<slug> role in this organization",
        )
            .into_response());
    };

    let id: i64 = match membership.parse() {
        Ok(id) => id,
        Err(_) => return Ok((StatusCode::NOT_FOUND, "membership not found").into_response()),
    };

    let Some(mut membership) = Membership::query()
        .filter(Membership::id.eq(id))
        .filter(Membership::organization_id.eq(organization.id))
        .first()
        .await?
    else {
        return Ok((StatusCode::NOT_FOUND, "membership not found").into_response());
    };

    update!(membership { role: role.clone() }).await?;

    audit::record(
        "member.updated",
        "organization",
        &organization.slug,
        json!({ "membership": id, "role": role }),
    )
    .await;

    Ok(Json(json!({ "id": membership.id, "role": membership.role })).into_response())
}

/// Remove a member from the dashboard.
pub async fn destroy_web(
    organization: Organization,
    Params(params): Params<(String, String)>,
) -> laravel::Result<Response> {
    let slug = organization.slug.clone();
    let response = destroy(organization, Params(params)).await?;

    if response.status().is_success() {
        Ok(Redirect::to(format!("/organizations/{slug}")).into_response())
    } else {
        Ok(response)
    }
}

pub async fn destroy(
    organization: Organization,
    Params((_, membership)): Params<(String, String)>,
) -> laravel::Result<Response> {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::MembersManage).await {
        return Ok(response);
    }

    let id: i64 = match membership.parse() {
        Ok(id) => id,
        Err(_) => return Ok((StatusCode::NOT_FOUND, "membership not found").into_response()),
    };

    let deleted = Membership::query()
        .filter(Membership::id.eq(id))
        .filter(Membership::organization_id.eq(organization.id))
        .delete()
        .await?;

    if deleted == 0 {
        return Ok((StatusCode::NOT_FOUND, "membership not found").into_response());
    }

    audit::record(
        "member.removed",
        "organization",
        &organization.slug,
        json!({ "membership": id }),
    )
    .await;

    Ok(StatusCode::NO_CONTENT.into_response())
}
