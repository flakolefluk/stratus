use laravel::model::model;
use laravel::time::Timestamp;

/// One hourly bucket of API requests, split by token and client.
#[model]
pub struct ApiUsageRecord {
    pub id: i64,
    pub organization_id: Option<i64>,
    /// Environment binding of the token, when it has one.
    pub environment_id: Option<i64>,
    pub token_id: i64,
    /// Self-reported client, or `unknown` when the caller sent no header.
    pub client: String,
    /// `human` or `agent`; copied from the token so reports survive deletion.
    pub actor: String,
    pub requests: i64,
    /// Hour the bucket covers.
    pub period_start: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
