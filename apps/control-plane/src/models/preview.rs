use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{Application, Environment};

#[model]
pub struct Preview {
    pub id: i64,
    pub application_id: i64,
    pub environment_id: i64,
    pub pull_request: i64,
    pub branch: String,
    pub host: String,
    pub status: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub application: BelongsTo<Application>,
    #[belongs_to]
    pub environment: BelongsTo<Environment>,
}
