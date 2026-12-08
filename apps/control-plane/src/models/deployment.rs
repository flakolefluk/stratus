use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::Environment;

#[model]
pub struct Deployment {
    pub id: i64,
    pub environment_id: i64,
    pub commit_sha: String,
    pub status: String,
    pub triggered_by: String,
    pub image: Option<String>,
    pub digest: Option<String>,
    /// Configuration the release applied (env, resources, commands, probes,
    /// sizing), so a rollback can restore it with the image. Never serialized
    /// raw: it can contain plaintext spec secrets.
    #[serde(skip)]
    pub config: Option<String>,
    pub failure_reason: Option<String>,
    #[serde(skip)]
    pub logs: Option<String>,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    /// Set when a required approval releases the deployment.
    pub approved_at: Option<Timestamp>,
    /// Client-supplied deploy idempotency key.
    #[serde(skip)]
    pub idempotency_key: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub environment: BelongsTo<Environment>,
}
