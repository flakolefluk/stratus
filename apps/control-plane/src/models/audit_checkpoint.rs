use laravel::model::model;
use laravel::time::Timestamp;

/// A signed digest of the audit rows in `(from_id, up_to_id]`.
#[model]
pub struct AuditCheckpoint {
    pub id: i64,
    pub from_id: i64,
    pub up_to_id: i64,
    pub row_count: i64,
    pub digest: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
