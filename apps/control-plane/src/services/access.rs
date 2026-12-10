//! Current user and organization role checks.
//!
//! Tokens created before user accounts existed have no `user_id`; they keep
//! full access so the bootstrap flow and existing deployments keep working.

use std::fmt::{Display, Formatter};
use std::future::Future;

use axum::http::StatusCode;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::models::{
    Application, ApplicationMember, Deployment, Environment, EnvironmentMember, Membership, OrganizationRole, Preview,
    ResourceGrant, User,
};
use crate::services::resources::ResourceTarget;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Admin,
    Manager,
    Developer,
    /// Legacy name kept for existing memberships; behaves like `Developer`.
    Member,
    /// Read-only organization member with usage/cost visibility.
    Finance,
    /// No application access except explicit application/environment grants.
    Restricted,
    Viewer,
}

impl Role {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "owner" => Some(Self::Owner),
            "admin" => Some(Self::Admin),
            "manager" => Some(Self::Manager),
            "developer" => Some(Self::Developer),
            "member" => Some(Self::Member),
            "finance" => Some(Self::Finance),
            "restricted" => Some(Self::Restricted),
            "viewer" => Some(Self::Viewer),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Admin => "admin",
            Self::Manager => "manager",
            Self::Developer => "developer",
            Self::Member => "member",
            Self::Finance => "finance",
            Self::Restricted => "restricted",
            Self::Viewer => "viewer",
        }
    }

    pub fn rank(&self) -> u8 {
        match self {
            Self::Owner => 5,
            Self::Admin => 4,
            Self::Manager => 3,
            Self::Developer | Self::Member => 2,
            Self::Finance | Self::Restricted | Self::Viewer => 1,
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

tokio::task_local! {
    /// Organization, application, and environment ids a bearer token is
    /// restricted to.
    static TOKEN_SCOPE: (Option<i64>, Option<i64>, Option<i64>);
}

/// Run a request with the bearer token's scope restriction.
pub async fn with_token_scope<F: Future>(
    organization: Option<i64>,
    application: Option<i64>,
    environment: Option<i64>,
    future: F,
) -> F::Output {
    if organization.is_none() && application.is_none() && environment.is_none() {
        future.await
    } else {
        TOKEN_SCOPE
            .scope((organization, application, environment), future)
            .await
    }
}

fn token_scope() -> (Option<i64>, Option<i64>, Option<i64>) {
    TOKEN_SCOPE.try_with(|scope| *scope).unwrap_or((None, None, None))
}

fn scope_allows_organization(organization_id: i64) -> bool {
    token_scope().0.is_none_or(|scoped| scoped == organization_id)
}

fn scope_allows(application_id: i64) -> bool {
    token_scope().1.is_none_or(|scoped| scoped == application_id)
}

fn scope_allows_environment(environment_id: i64, application_id: i64) -> bool {
    let (_, application, environment) = token_scope();
    if let Some(environment) = environment {
        return environment == environment_id;
    }

    application.is_none_or(|scoped| scoped == application_id)
}

/// Run the request with the authenticated user available to handlers.
pub async fn with_user<F: Future>(user: Option<User>, future: F) -> F::Output {
    CURRENT_USER.scope(user, future).await
}

pub fn current_user() -> Option<User> {
    CURRENT_USER.try_with(Clone::clone).ok().flatten()
}

pub async fn role_in(organization_id: i64) -> laravel::Result<Option<Role>> {
    if !scope_allows_organization(organization_id) {
        return Ok(None);
    }
    let Some(user) = current_user() else {
        return Ok(None);
    };

    let membership = Membership::query()
        .filter(Membership::organization_id.eq(organization_id))
        .filter(Membership::user_id.eq(user.id))
        .first()
        .await?;
    let Some(membership) = membership else {
        return Ok(None);
    };

    if let Some(role) = Role::parse(&membership.role) {
        return Ok(Some(role));
    }
    let Some(slug) = membership.role.strip_prefix("custom:") else {
        return Ok(None);
    };
    let custom = OrganizationRole::query()
        .filter(OrganizationRole::organization_id.eq(organization_id))
        .filter(OrganizationRole::slug.eq(slug.to_string()))
        .first()
        .await?;

    Ok(custom.and_then(|role| Role::parse(&role.base_role)))
}

/// Resolve a role value submitted for a membership or invitation. Built-in
/// roles map to themselves; `custom:<slug>` (or a bare custom slug) must exist
/// in the organization and maps back to its canonical `custom:<slug>` form.
pub async fn role_value(organization_id: i64, value: &str) -> laravel::Result<Option<String>> {
    let value = value.trim().to_ascii_lowercase();
    if let Some(role) = Role::parse(&value) {
        return Ok(Some(role.as_str().to_string()));
    }

    let slug = value.strip_prefix("custom:").unwrap_or(&value);
    let custom = OrganizationRole::query()
        .filter(OrganizationRole::organization_id.eq(organization_id))
        .filter(OrganizationRole::slug.eq(slug.to_string()))
        .first()
        .await?;

    Ok(custom.map(|role| format!("custom:{}", role.slug)))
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
            .filter(|organization_id| scope_allows_organization(*organization_id))
            .collect(),
    ))
}

/// Reject members who do not belong to an organization.
/// Dashboard users need at least one organization admin/owner role. API tokens
/// (no current user) keep their operator-wide access.
pub async fn require_platform_admin() -> Result<(), Response> {
    let Some(organizations) = member_organization_ids()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?
    else {
        return Ok(());
    };

    for organization in organizations {
        if matches!(role_in(organization).await, Ok(Some(role)) if role.at_least(Role::Admin)) {
            return Ok(());
        }
    }

    Err((StatusCode::FORBIDDEN, "administrator access required").into_response())
}

pub async fn require_membership(organization_id: i64) -> Result<(), Response> {
    if !scope_allows_organization(organization_id) {
        return Err((StatusCode::FORBIDDEN, "token is scoped to another organization").into_response());
    }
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
    if !scope_allows_organization(organization_id) {
        return Err((StatusCode::FORBIDDEN, "token is scoped to another organization").into_response());
    }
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

/// An application-level access level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    View,
    Write,
    Manage,
}

impl Access {
    fn rank(self) -> u8 {
        match self {
            Self::View => 1,
            Self::Write => 2,
            Self::Manage => 3,
        }
    }
}

/// A role granted on one application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApplicationRole {
    Viewer,
    Developer,
    Admin,
}

impl ApplicationRole {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "viewer" => Some(Self::Viewer),
            "developer" => Some(Self::Developer),
            "admin" => Some(Self::Admin),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Developer => "developer",
            Self::Admin => "admin",
        }
    }

    pub fn rank(&self) -> u8 {
        match self {
            Self::Viewer => 1,
            Self::Developer => 2,
            Self::Admin => 3,
        }
    }
}

impl Display for ApplicationRole {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The current user's effective role on an application.
///
/// Organization owners/admins always manage every application in their
/// organization. An application with no explicit members keeps the legacy
/// behavior: every organization member can read and write. Once it has
/// members, only those members (plus organization owners/admins) can access
/// it.
pub async fn application_role(application: &Application) -> laravel::Result<Option<ApplicationRole>> {
    let Some(_user) = current_user() else {
        return Ok(None);
    };

    let Some(organization_role) = role_in(application.organization_id).await? else {
        return Ok(None);
    };
    let baseline = baseline_application_role(organization_role);
    if baseline == Some(ApplicationRole::Admin) {
        return Ok(Some(ApplicationRole::Admin));
    }

    let members = ApplicationMember::query()
        .filter(ApplicationMember::application_id.eq(application.id))
        .count()
        .await?;
    let member = ApplicationMember::query()
        .filter(ApplicationMember::application_id.eq(application.id))
        .filter(ApplicationMember::user_id.eq(current_user().map(|user| user.id).unwrap_or_default()))
        .first()
        .await?;

    if let Some(member) = member {
        return Ok(ApplicationRole::parse(&member.role));
    }

    if members == 0 {
        return Ok(baseline);
    }

    Ok(None)
}

/// Organization roles map to an application role when no app grant exists.
/// Owners/admins manage every app; viewer/finance stay read-only;
/// manager/developer (and legacy member) get write access; restricted members
/// only see applications they are explicitly granted.
fn baseline_application_role(role: Role) -> Option<ApplicationRole> {
    match role {
        Role::Owner | Role::Admin => Some(ApplicationRole::Admin),
        Role::Viewer | Role::Finance => Some(ApplicationRole::Viewer),
        Role::Manager | Role::Developer | Role::Member => Some(ApplicationRole::Developer),
        Role::Restricted => None,
    }
}

/// Whether the current dashboard user can see the application.
pub async fn can_view_application(application: &Application) -> laravel::Result<bool> {
    if !scope_allows(application.id) || !scope_allows_organization(application.organization_id) {
        return Ok(false);
    }
    if current_user().is_none() {
        return Ok(true);
    }

    Ok(application_role(application).await?.is_some())
}

/// `Ok` for legacy sessions and for roles that meet `access`.
pub async fn require_application(application: &Application, access: Access) -> Result<(), Response> {
    if !scope_allows_organization(application.organization_id) {
        return Err((StatusCode::FORBIDDEN, "token is scoped to another organization").into_response());
    }
    if !scope_allows(application.id) {
        return Err((StatusCode::FORBIDDEN, "token is scoped to another application").into_response());
    }
    if current_user().is_none() {
        return Ok(());
    }

    match application_role(application).await {
        Ok(Some(role)) if role.rank() >= access.rank() => Ok(()),
        Ok(Some(role)) => Err((
            StatusCode::FORBIDDEN,
            format!("requires the {access:?} access level; you have {role}"),
        )
            .into_response()),
        Ok(None) => Err((StatusCode::FORBIDDEN, "you do not have access to this application").into_response()),
        Err(error) => Err((StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response()),
    }
}

/// Explicit role granted on one environment.
pub async fn environment_role(environment: &Environment) -> laravel::Result<Option<ApplicationRole>> {
    let Some(user) = current_user() else {
        return Ok(None);
    };

    let member = EnvironmentMember::query()
        .filter(EnvironmentMember::environment_id.eq(environment.id))
        .filter(EnvironmentMember::user_id.eq(user.id))
        .first()
        .await?;

    Ok(member.and_then(|member| ApplicationRole::parse(&member.role)))
}

/// Access to an environment: the application role is the baseline, and an
/// explicit environment grant can elevate it (for example, a contractor who
/// can deploy to staging but not see the rest of the application).
pub async fn require_environment(environment: &Environment, access: Access) -> Result<(), Response> {
    if !scope_allows_environment(environment.id, environment.application_id) {
        return Err((StatusCode::FORBIDDEN, "token is scoped to another environment").into_response());
    }
    if current_user().is_none() {
        return Ok(());
    }

    let application = Application::find_or_fail(environment.application_id)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;
    if !scope_allows_organization(application.organization_id) {
        return Err((StatusCode::FORBIDDEN, "token is scoped to another organization").into_response());
    }

    let application_role = application_role(&application)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;
    if application_role.is_some_and(|role| role.rank() >= access.rank()) {
        return Ok(());
    }

    if let Some(role) = environment_role(environment)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?
        && role.rank() >= access.rank()
    {
        return Ok(());
    }

    match application_role {
        Some(role) => Err((
            StatusCode::FORBIDDEN,
            format!("requires the {access:?} access level; you have {role}"),
        )
            .into_response()),
        None => Err((StatusCode::FORBIDDEN, "you do not have access to this environment").into_response()),
    }
}

/// Only application admins or environment admins may change environment grants.
pub async fn require_environment_members(environment: &Environment) -> Result<(), Response> {
    if current_user().is_none() {
        return Ok(());
    }

    let application = Application::find_or_fail(environment.application_id)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;

    if application_role(&application)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?
        == Some(ApplicationRole::Admin)
    {
        return Ok(());
    }

    if environment_role(environment)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?
        == Some(ApplicationRole::Admin)
    {
        return Ok(());
    }

    Err((StatusCode::FORBIDDEN, "requires application or environment admin").into_response())
}

/// Explicit role granted on one managed CR.
pub async fn resource_grant_role(kind: &str, name: &str) -> laravel::Result<Option<ApplicationRole>> {
    let Some(user) = current_user() else {
        return Ok(None);
    };

    let grant = ResourceGrant::query()
        .filter(ResourceGrant::kind.eq(kind.to_string()))
        .filter(ResourceGrant::name.eq(name.to_string()))
        .filter(ResourceGrant::user_id.eq(user.id))
        .first()
        .await?;

    Ok(grant.and_then(|grant| ApplicationRole::parse(&grant.role)))
}

async fn resource_application(kind: &str, plural: &str, name: &str) -> Result<Option<Application>, Response> {
    let namespace = std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string());
    let target = ResourceTarget::connect(namespace)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response())?;

    let Some(resource) = target
        .get(kind, plural, name)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?
    else {
        return Ok(None);
    };
    let Some(slug) = resource
        .pointer("/spec/application")
        .and_then(serde_json::Value::as_str)
    else {
        return Ok(None);
    };

    Application::query()
        .filter(Application::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())
}

/// Resolve the application behind a managed CR (database, cache, queue) and
/// check access to it. A grant on the CR can elevate a user over the
/// application role. Unknown CRs are left for the handler to 404.
pub async fn require_resource(kind: &str, plural: &str, name: &str, access: Access) -> Result<(), Response> {
    if current_user().is_none() {
        return Ok(());
    }

    let Some(application) = resource_application(kind, plural, name).await? else {
        return Ok(());
    };
    if !scope_allows_organization(application.organization_id) {
        return Err((StatusCode::FORBIDDEN, "token is scoped to another organization").into_response());
    }
    if !scope_allows(application.id) {
        return Err((StatusCode::FORBIDDEN, "token is scoped to another application").into_response());
    }
    let application_role = application_role(&application)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;

    if application_role.is_some_and(|role| role.rank() >= access.rank()) {
        return Ok(());
    }

    if let Some(role) = resource_grant_role(kind, name)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?
        && role.rank() >= access.rank()
    {
        return Ok(());
    }

    match application_role {
        Some(role) => Err((
            StatusCode::FORBIDDEN,
            format!("requires the {access:?} access level; you have {role}"),
        )
            .into_response()),
        None => Err((StatusCode::FORBIDDEN, "you do not have access to this resource").into_response()),
    }
}

/// Only application admins or resource admins may change resource grants.
pub async fn require_resource_grants(kind: &str, plural: &str, name: &str) -> Result<(), Response> {
    if current_user().is_none() {
        return Ok(());
    }

    let Some(application) = resource_application(kind, plural, name).await? else {
        return Err((StatusCode::NOT_FOUND, "resource not found").into_response());
    };

    if application_role(&application)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?
        == Some(ApplicationRole::Admin)
    {
        return Ok(());
    }

    if resource_grant_role(kind, name)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?
        == Some(ApplicationRole::Admin)
    {
        return Ok(());
    }

    Err((StatusCode::FORBIDDEN, "requires application or resource admin").into_response())
}

/// Load the application behind a preview and check access to it.
pub async fn require_preview(preview: &Preview, access: Access) -> Result<(), Response> {
    let application = Application::find_or_fail(preview.application_id)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;

    require_application(&application, access).await
}

/// Load the environment behind a deployment and check access to it.
pub async fn require_deployment(deployment: &Deployment, access: Access) -> Result<(), Response> {
    let environment = Environment::find_or_fail(deployment.environment_id)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;

    require_environment(&environment, access).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_rank_from_owner_down_to_viewer() {
        assert!(Role::Owner.at_least(Role::Admin));
        assert!(Role::Admin.at_least(Role::Manager));
        assert!(Role::Manager.at_least(Role::Member));
        assert!(Role::Member.at_least(Role::Viewer));
        assert!(!Role::Member.at_least(Role::Admin));
        assert!(!Role::Viewer.at_least(Role::Member));
        assert!(!Role::Finance.at_least(Role::Member));
        assert!(!Role::Restricted.at_least(Role::Member));
        for (name, role) in [
            ("owner", Role::Owner),
            ("admin", Role::Admin),
            ("manager", Role::Manager),
            ("developer", Role::Developer),
            ("member", Role::Member),
            ("finance", Role::Finance),
            ("restricted", Role::Restricted),
            ("viewer", Role::Viewer),
        ] {
            assert_eq!(Role::parse(name), Some(role));
            assert_eq!(role.as_str(), name);
        }
        assert_eq!(Role::parse("nope"), None);
    }

    #[test]
    fn organization_roles_map_to_application_access() {
        assert_eq!(baseline_application_role(Role::Owner), Some(ApplicationRole::Admin));
        assert_eq!(baseline_application_role(Role::Admin), Some(ApplicationRole::Admin));
        assert_eq!(
            baseline_application_role(Role::Manager),
            Some(ApplicationRole::Developer)
        );
        assert_eq!(
            baseline_application_role(Role::Developer),
            Some(ApplicationRole::Developer)
        );
        assert_eq!(
            baseline_application_role(Role::Member),
            Some(ApplicationRole::Developer)
        );
        assert_eq!(baseline_application_role(Role::Viewer), Some(ApplicationRole::Viewer));
        assert_eq!(baseline_application_role(Role::Finance), Some(ApplicationRole::Viewer));
        assert_eq!(baseline_application_role(Role::Restricted), None);
    }

    #[test]
    fn application_roles_rank_from_admin_down_to_viewer() {
        assert!(ApplicationRole::Admin.rank() > ApplicationRole::Developer.rank());
        assert!(ApplicationRole::Developer.rank() > ApplicationRole::Viewer.rank());
        assert_eq!(ApplicationRole::parse("developer"), Some(ApplicationRole::Developer));
        assert_eq!(ApplicationRole::parse("nope"), None);
        assert!(Access::Manage.rank() > Access::Write.rank());
        assert!(Access::Write.rank() > Access::View.rank());
    }
}
