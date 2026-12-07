use laravel::model::model;
use laravel::time::Timestamp;

/// A one-time email code for dashboard two-step verification.
#[model]
pub struct LoginCode {
    pub id: i64,
    pub user_id: i64,
    pub code_hash: String,
    pub attempts: i32,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
