use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::User;

/// A grant for one managed CR (`Database`, `Cache`, or `Queue`).
#[model]
pub struct ResourceGrant {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub user_id: i64,
    pub role: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}
