use laravel::model::model;
use laravel::time::Timestamp;

/// A captured chunk of container logs retained after the pod is gone.
#[model]
pub struct LogArchive {
    pub id: i64,
    pub environment_id: i64,
    /// Pod name the chunk came from.
    pub source: String,
    pub container: String,
    pub captured_at: Timestamp,
    pub content: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
