use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::Organization;

/// An organization-defined role with an explicit permission set.
///
/// Memberships store `custom:<slug>`; the base role sets the application and
/// environment scope, while `permissions` (a JSON array) replaces the base
/// role's default organization permissions.
#[model(route_key = "slug")]
pub struct OrganizationRole {
    pub id: i64,
    pub organization_id: i64,
    pub name: String,
    pub slug: String,
    pub base_role: String,
    /// JSON array of `domain:action` permission names. `None` keeps the base
    /// role's default set (roles created before permissions existed).
    pub permissions: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}
