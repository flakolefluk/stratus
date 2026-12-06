use laravel::model::model;
use laravel::time::Timestamp;

/// One point-in-time backlog reading for a queue worker.
#[model]
pub struct QueueDepthSample {
    pub id: i64,
    pub queue: String,
    pub depth: i64,
    pub sampled_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
