use laravel::model::model;
use laravel::time::Timestamp;

/// A public URL that triggers a deployment for one environment.
///
/// Stored so the dashboard, CLI, and API can show the URL; rotating replaces
/// the token, revoking deletes the row.
#[model]
pub struct DeployHook {
    pub id: i64,
    pub environment_id: i64,
    pub token: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
