use laravel::model::model;
use laravel::time::Timestamp;

/// A successful managed-resource creation, kept so a retried request with the
/// same `Idempotency-Key` replays the original response instead of applying
/// the Kubernetes resource (or attaching a bucket) twice.
#[model]
pub struct ResourceIdempotencyKey {
    pub id: i64,
    pub application_id: i64,
    pub key: String,
    pub resource_kind: String,
    pub resource_name: String,
    /// Serialized response body returned to the original request.
    pub response: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
