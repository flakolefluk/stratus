use laravel::model::model;
use laravel::time::Timestamp;

/// One failed dashboard password attempt, used for per-IP throttling.
#[model]
pub struct DashboardLoginAttempt {
    pub id: i64,
    pub ip: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
