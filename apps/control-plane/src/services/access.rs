//! Current user and organization role checks.
//!
//! Tokens created before user accounts existed have no `user_id`; they keep
//! full access so the bootstrap flow and existing deployments keep working.

use std::fmt::{Display, Formatter};
use std::future::Future;

use axum::http::StatusCode;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::models::{Membership, User};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Admin,
    Member,
}

impl Role {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "owner" => Some(Self::Owner),
            "admin" => Some(Self::Admin),
            "member" => Some(Self::Member),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Admin => "admin",
            Self::Member => "member",
        }
    }

    pub fn rank(&self) -> u8 {
        match self {
            Self::Owner => 3,
            Self::Admin => 2,
            Self::Member => 1,
        }
    }

    pub fn at_least(&self, required: Self) -> bool {
        self.rank() >= required.rank()
    }
}

impl Display for Role {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

tokio::task_local! {
    static CURRENT_USER: Option<User>;
}

/// Run the request with the authenticated user available to handlers.
pub async fn with_user<F: Future>(user: Option<User>, future: F) -> F::Output {
    CURRENT_USER.scope(user, future).await
}

pub fn current_user() -> Option<User> {
    CURRENT_USER.try_with(Clone::clone).ok().flatten()
}

pub async fn role_in(organization_id: i64) -> laravel::Result<Option<Role>> {
    let Some(user) = current_user() else {
        return Ok(None);
    };

    let membership = Membership::query()
        .filter(Membership::organization_id.eq(organization_id))
        .filter(Membership::user_id.eq(user.id))
        .first()
        .await?;

    Ok(membership.and_then(|membership| Role::parse(&membership.role)))
}

/// Organization ids the current user belongs to, or `None` for legacy
/// (password-only) sessions that keep full access.
pub async fn member_organization_ids() -> laravel::Result<Option<Vec<i64>>> {
    let Some(user) = current_user() else {
        return Ok(None);
    };

    let memberships = Membership::query()
        .filter(Membership::user_id.eq(user.id))
        .get()
        .await?;

    Ok(Some(
        memberships
            .into_iter()
            .map(|membership| membership.organization_id)
            .collect(),
    ))
}

/// Reject members who do not belong to an organization.
pub async fn require_membership(organization_id: i64) -> Result<(), Response> {
    if current_user().is_none() {
        return Ok(());
    }

    match role_in(organization_id).await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err((StatusCode::FORBIDDEN, "you are not a member of this organization").into_response()),
        Err(error) => Err((StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()),
    }
}

/// `Ok` for legacy tokens and for members whose role meets `required`.
pub async fn authorize(organization_id: i64, required: Role) -> Result<(), Response> {
    if current_user().is_none() {
        return Ok(());
    }

    match role_in(organization_id).await {
        Ok(Some(role)) if role.at_least(required) => Ok(()),
        Ok(_) => Err((
            StatusCode::FORBIDDEN,
            format!("requires the {required} role in this organization"),
        )
            .into_response()),
        Err(error) => Err((StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()),
    }
}

#[cfg(test)]
mod tests {
    use super::Role;

    #[test]
    fn roles_rank_from_owner_down_to_member() {
        assert!(Role::Owner.at_least(Role::Admin));
        assert!(Role::Admin.at_least(Role::Member));
        assert!(!Role::Member.at_least(Role::Admin));
        assert_eq!(Role::parse("owner"), Some(Role::Owner));
        assert_eq!(Role::parse("nope"), None);
    }
}
