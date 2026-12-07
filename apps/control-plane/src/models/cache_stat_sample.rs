use laravel::model::model;
use laravel::time::Timestamp;

/// One memory/key/clients reading for a managed cache.
#[model]
pub struct CacheStatSample {
    pub id: i64,
    pub cache: String,
    pub memory_bytes: i64,
    pub keys: i64,
    pub connected_clients: i64,
    pub sampled_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
