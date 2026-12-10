use laravel::model::{HasMany, model};
use laravel::time::Timestamp;

use crate::models::Membership;

#[model]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    #[serde(skip)]
    pub password_hash: Option<String>,
    /// Require an emailed one-time code after the password.
    pub two_factor_enabled: bool,
    /// Bumped to revoke every existing dashboard session.
    pub session_version: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub memberships: HasMany<Membership>,
}
