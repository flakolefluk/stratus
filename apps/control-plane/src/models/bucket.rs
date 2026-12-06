use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::Application;

/// An external S3-compatible bucket attached to an application. Credentials
/// live in the `<name>-env` Kubernetes Secret, never in this table.
#[model(route_key = "name")]
pub struct Bucket {
    pub id: i64,
    pub application_id: i64,
    pub name: String,
    pub endpoint: String,
    pub region: String,
    pub bucket_name: String,
    pub path_style: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub application: BelongsTo<Application>,
}
