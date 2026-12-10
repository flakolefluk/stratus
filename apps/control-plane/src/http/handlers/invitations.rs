use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::auth;
use crate::models::{Invitation, Membership, Organization, User};
use crate::services::access::{self, Role};
use crate::services::audit;
use crate::services::tokens;

#[laravel::input]
#[validate(anyone)]
pub struct CreateInvitation {
    #[validate(required, max_length(255))]
    email: String,
    #[validate(max_length(80))]
    role: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct AcceptInvitation {
    #[validate(max_length(255))]
    name: Option<String>,
    #[validate(required, min_length(8), max_length(72))]
    password: String,
}

#[laravel::query]
pub struct InviteQuery {
    #[validate(max_length(128))]
    pub invite: Option<String>,
}

pub fn invite_url(token: &str) -> String {
    let base = std::env::var("APP_URL").unwrap_or_else(|_| "http://127.0.0.1:8000".to_string());
    format!("{}/invitations/{token}", base.trim_end_matches('/'))
}

async fn find_valid(token: &str) -> laravel::Result<Option<Invitation>> {
    let invitation = Invitation::query()
        .filter(Invitation::token_hash.eq(tokens::hash(token)))
        .filter(Invitation::expires_at.gt(laravel::now()))
        .first()
        .await?;

    Ok(invitation.filter(|invitation| invitation.accepted_at.is_none()))
}

/// Download pending invitations for an organization as CSV.
pub async fn export(organization: Organization) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::MembersManage).await {
        return response;
    }
    let invitations = match Invitation::query()
        .filter(Invitation::organization_id.eq(organization.id))
        .order_by(Invitation::id.desc())
        .get()
        .await
    {
        Ok(invitations) => invitations,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut csv = String::from("email,role,expires_at,accepted_at,created_at\n");
    for invitation in invitations {
        if invitation.accepted_at.is_some() {
            continue;
        }
        csv.push_str(&format!(
            "{},{},{},{},{}\n",
            crate::services::exports::csv_field(&invitation.email),
            crate::services::exports::csv_field(&invitation.role),
            crate::services::exports::csv_field(&invitation.expires_at.to_string()),
            invitation
                .accepted_at
                .as_ref()
                .map(|accepted| crate::services::exports::csv_field(&accepted.to_string()))
                .unwrap_or_default(),
            crate::services::exports::csv_field(&invitation.created_at.to_string()),
        ));
    }

    crate::services::exports::csv_download(csv, &format!("{}-invitations.csv", organization.slug))
}

pub async fn index_json(organization: Organization) -> laravel::Result<Response> {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::MembersManage).await {
        return Ok(response);
    }

    let invitations = Invitation::query()
        .filter(Invitation::organization_id.eq(organization.id))
        .order_by(Invitation::id.desc())
        .get()
        .await?;

    let rows = invitations
        .into_iter()
        .filter(|invitation| invitation.accepted_at.is_none())
        .map(|invitation| {
            json!({
                "id": invitation.id,
                "email": invitation.email,
                "role": invitation.role,
                "expires_at": invitation.expires_at,
                "accepted_at": invitation.accepted_at,
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(rows).into_response())
}

pub async fn store(organization: Organization, Valid(form): Valid<CreateInvitation>) -> laravel::Result<Response> {
    match create_invitation(&organization, form).await {
        Ok((invitation, token)) => Ok(Json(json!({
            "id": invitation.id,
            "email": invitation.email,
            "role": invitation.role,
            "expires_at": invitation.expires_at,
            "url": invite_url(&token),
        }))
        .into_response()),
        Err((status, message)) => Ok((status, message).into_response()),
    }
}

pub async fn store_web(organization: Organization, Valid(form): Valid<CreateInvitation>) -> laravel::Result<Response> {
    let slug = organization.slug.clone();

    match create_invitation(&organization, form).await {
        Ok((_, token)) => Ok(Redirect::to(format!("/organizations/{slug}?invite={token}")).into_response()),
        Err((status, message)) => Ok((status, message).into_response()),
    }
}

async fn create_invitation(
    organization: &Organization,
    form: CreateInvitation,
) -> Result<(Invitation, String), (StatusCode, String)> {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::MembersManage).await {
        return Err((
            response.status(),
            "you need the admin role in this organization".to_string(),
        ));
    }

    let email = form.email.trim().to_ascii_lowercase();

    if !email.contains('@') || email.len() > 255 {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "email is invalid".to_string()));
    }

    let role = match form.role.as_deref() {
        Some(value) => access::role_value(organization.id, value)
            .await
            .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?
            .ok_or((
                StatusCode::UNPROCESSABLE_ENTITY,
                "role must be a built-in role or a custom:<slug> role in this organization".to_string(),
            ))?,
        None => Role::Member.as_str().to_string(),
    };

    if User::query()
        .filter(User::email.eq(email.clone()))
        .first()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?
        .is_some()
    {
        return Err((
            StatusCode::CONFLICT,
            "a user with that email already exists; add them as a member instead".to_string(),
        ));
    }

    let (token, hash) = tokens::generate();
    let expires_at = laravel::now().plus(7.days());

    let existing = Invitation::query()
        .filter(Invitation::organization_id.eq(organization.id))
        .filter(Invitation::email.eq(email.clone()))
        .first()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;

    let invitation = match existing {
        Some(mut invitation) => {
            update!(invitation {
                role: role.clone(),
                token_hash: hash,
                expires_at: expires_at,
                accepted_at: None,
            })
            .await
            .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;

            invitation
        }
        None => create!(Invitation {
            organization_id: organization.id,
            email: email.clone(),
            role: role.clone(),
            token_hash: hash,
            expires_at: expires_at,
            accepted_at: None,
        })
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?,
    };

    audit::record(
        "invitation.created",
        "organization",
        &organization.slug,
        json!({ "email": email, "role": role }),
    )
    .await;

    let url = invite_url(&token);
    if let Err(error) = laravel::mail::to(&email)
        .send(crate::mail::InvitationMail {
            email: email.clone(),
            organization: organization.name.clone(),
            role: role.clone(),
            url: url.clone(),
        })
        .await
    {
        tracing::warn!(%error, email, "invitation email failed");
    }

    Ok((invitation, token))
}

pub async fn destroy(
    organization: Organization,
    Params((_, invitation)): Params<(String, String)>,
) -> laravel::Result<Response> {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::MembersManage).await {
        return Ok(response);
    }

    let Some(invitation) = Invitation::query()
        .filter(Invitation::id.eq(invitation.parse::<i64>().unwrap_or(0)))
        .filter(Invitation::organization_id.eq(organization.id))
        .first()
        .await?
    else {
        return Ok((StatusCode::NOT_FOUND, "invitation not found").into_response());
    };

    let email = invitation.email.clone();
    invitation.delete().await?;

    audit::record(
        "invitation.revoked",
        "organization",
        &organization.slug,
        json!({ "email": email }),
    )
    .await;

    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn destroy_web(
    organization: Organization,
    Params((_, invitation)): Params<(String, String)>,
) -> laravel::Result<Response> {
    let slug = organization.slug.clone();
    let response = destroy(organization, Params((slug.clone(), invitation))).await?;

    if response.status().is_success() {
        Ok(Redirect::to(format!("/organizations/{slug}")).into_response())
    } else {
        Ok(response)
    }
}

pub async fn show_page(Params(token): Params<String>) -> laravel::Result<Page> {
    let Some(invitation) = find_valid(&token).await? else {
        return Ok(inertia::render("Invitations/Invalid", props! {}));
    };

    let organization = Organization::find_or_fail(invitation.organization_id).await?;

    Ok(inertia::render(
        "Invitations/Accept",
        props! { token => token, email => invitation.email, organization => organization },
    ))
}

pub async fn accept(
    session: Session,
    Params(token): Params<String>,
    Valid(form): Valid<AcceptInvitation>,
) -> laravel::Result<Response> {
    let Some(invitation) = find_valid(&token).await? else {
        return Ok((
            StatusCode::GONE,
            "This invitation is invalid, expired, or already accepted.",
        )
            .into_response());
    };

    let email = invitation.email.clone();

    if User::query()
        .filter(User::email.eq(email.clone()))
        .first()
        .await?
        .is_some()
    {
        return Ok((
            StatusCode::CONFLICT,
            "A user with that email already exists. Sign in instead.",
        )
            .into_response());
    }

    let name = form
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| email.split('@').next().unwrap_or("member").to_string());
    let password_hash: String = laravel::hash::make(&form.password).await?.into();

    let user = create!(User {
        name: name,
        email: email.clone(),
        password_hash: Some(password_hash),
        two_factor_enabled: false,
        session_version: 0,
    })
    .await?;

    create!(Membership {
        organization_id: invitation.organization_id,
        user_id: user.id,
        role: invitation.role.clone(),
    })
    .await?;

    let mut invitation = invitation;
    update!(invitation {
        accepted_at: Some(laravel::now()),
    })
    .await?;

    audit::record(
        "invitation.accepted",
        "organization",
        &invitation.organization_id.to_string(),
        json!({ "email": email, "role": invitation.role }),
    )
    .await;

    session.regenerate()?;
    session.put(auth::SESSION_USER_KEY, user.id);
    session.put(auth::SESSION_VERSION_KEY, user.session_version);

    Ok(Redirect::to("/").into_response())
}

pub async fn resend(
    organization: Organization,
    Params((_, invitation)): Params<(String, String)>,
) -> laravel::Result<Response> {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::MembersManage).await {
        return Ok(response);
    }

    match regenerate(&organization, &invitation).await {
        Ok((invitation, token)) => Ok(Json(json!({
            "id": invitation.id,
            "email": invitation.email,
            "role": invitation.role,
            "expires_at": invitation.expires_at,
            "url": invite_url(&token),
        }))
        .into_response()),
        Err((status, message)) => Ok((status, message).into_response()),
    }
}

pub async fn resend_web(
    organization: Organization,
    Params((_, invitation)): Params<(String, String)>,
) -> laravel::Result<Response> {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::MembersManage).await {
        return Ok(response);
    }

    let slug = organization.slug.clone();
    match regenerate(&organization, &invitation).await {
        Ok((_, token)) => Ok(Redirect::to(format!("/organizations/{slug}?invite={token}")).into_response()),
        Err((status, message)) => Ok((status, message).into_response()),
    }
}

async fn regenerate(
    organization: &Organization,
    invitation: &str,
) -> Result<(Invitation, String), (StatusCode, String)> {
    let Some(mut invitation) = Invitation::query()
        .filter(Invitation::id.eq(invitation.parse::<i64>().unwrap_or(0)))
        .filter(Invitation::organization_id.eq(organization.id))
        .first()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?
    else {
        return Err((StatusCode::NOT_FOUND, "invitation not found".to_string()));
    };

    if invitation.accepted_at.is_some() {
        return Err((StatusCode::CONFLICT, "invitation was already accepted".to_string()));
    }

    let (token, hash) = tokens::generate();
    update!(invitation {
        token_hash: hash,
        expires_at: laravel::now().plus(7.days()),
    })
    .await
    .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;

    audit::record(
        "invitation.resent",
        "organization",
        &organization.slug,
        json!({ "email": invitation.email }),
    )
    .await;

    if let Err(error) = laravel::mail::to(&invitation.email)
        .send(crate::mail::InvitationMail {
            email: invitation.email.clone(),
            organization: organization.name.clone(),
            role: invitation.role.clone(),
            url: invite_url(&token),
        })
        .await
    {
        tracing::warn!(%error, email = %invitation.email, "invitation email failed");
    }

    Ok((invitation, token))
}
