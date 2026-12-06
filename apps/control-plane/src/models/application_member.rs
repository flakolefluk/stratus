use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{Application, User};

/// Explicit access to one application. Applications without any rows remain
/// visible to every member of their organization.
#[model]
pub struct ApplicationMember {
    pub id: i64,
    pub application_id: i64,
    pub user_id: i64,
    pub role: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub application: BelongsTo<Application>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}
