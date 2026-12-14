use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct AuditLog {
    pub id: i64,
    pub actor: String,
    pub action: String,
    pub subject_type: String,
    pub subject_id: String,
    pub metadata: Option<String>,
    /// Client address from the proxy headers, when present.
    pub ip: Option<String>,
    /// Client user agent, when present.
    pub user_agent: Option<String>,
    /// Self-reported client from `X-Stratus-Client`, when present.
    pub client: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
