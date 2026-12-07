use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct RouteTrafficSample {
    pub id: i64,
    pub host: String,
    pub requests: i64,
    pub wake_ms: Option<i64>,
    pub sampled_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
