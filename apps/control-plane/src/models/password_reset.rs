use laravel::model::model;
use laravel::time::Timestamp;

/// A one-time dashboard password reset token. Only the hash is stored.
#[model]
pub struct PasswordReset {
    pub id: i64,
    pub email: String,
    pub token_hash: String,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
