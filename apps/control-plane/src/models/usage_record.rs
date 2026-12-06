use laravel::model::model;
use laravel::time::Timestamp;

/// One hourly usage bucket for an environment or managed resource.
#[model]
pub struct UsageRecord {
    pub id: i64,
    pub organization_id: i64,
    pub application_id: Option<i64>,
    pub subject: String,
    pub kind: String,
    pub quantity: f64,
    pub unit: String,
    pub recorded_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
