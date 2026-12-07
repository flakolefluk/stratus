use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct NotificationDelivery {
    pub id: i64,
    pub application: String,
    pub event: String,
    pub url: String,
    pub status: String,
    pub attempts: i32,
    pub response_code: Option<i32>,
    pub error: Option<String>,
    /// Serialized request body, kept so the delivery can be retried.
    pub payload: Option<String>,
    /// HMAC secret used for the original attempt, kept for retries.
    #[serde(skip)]
    pub secret: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
