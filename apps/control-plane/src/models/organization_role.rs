use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::Organization;

/// An organization-defined role name backed by a built-in role.
///
/// Memberships store `custom:<slug>`; authorization resolves it to
/// `base_role`, so a custom role cannot grant more than one built-in role.
#[model(route_key = "slug")]
pub struct OrganizationRole {
    pub id: i64,
    pub organization_id: i64,
    pub name: String,
    pub slug: String,
    pub base_role: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}
