use laravel::model::model;
use laravel::time::Timestamp;

/// One readiness reading for an environment.
#[model]
pub struct EnvironmentHealthSample {
    pub id: i64,
    pub environment: String,
    pub ready: bool,
    pub sampled_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
