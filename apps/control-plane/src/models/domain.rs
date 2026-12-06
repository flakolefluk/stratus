use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::Environment;

#[model(route_key = "hostname")]
pub struct Domain {
    pub id: i64,
    pub environment_id: i64,
    pub hostname: String,
    pub kind: String,
    pub status: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub environment: BelongsTo<Environment>,
}
