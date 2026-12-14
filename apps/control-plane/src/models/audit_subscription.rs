use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct AuditSubscription {
    pub id: i64,
    pub organization_id: i64,
    pub url: String,
    /// Comma-separated action patterns: exact names or prefixes ending in `*`.
    pub actions: String,
    /// Comma-separated actor patterns: exact names or prefixes ending in `*`.
    pub actors: String,
    /// Comma-separated client patterns; empty or `*` matches every client.
    pub clients: Option<String>,
    pub secret: Option<String>,
    pub active: bool,
    /// Newest audit event already scanned for this subscription.
    pub last_audit_id: i64,
    pub last_delivered_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
