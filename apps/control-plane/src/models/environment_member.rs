use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{Environment, User};

/// A grant for one environment. Environment members can access that
/// environment even when the application access list would deny them.
#[model]
pub struct EnvironmentMember {
    pub id: i64,
    pub environment_id: i64,
    pub user_id: i64,
    pub role: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub environment: BelongsTo<Environment>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}
