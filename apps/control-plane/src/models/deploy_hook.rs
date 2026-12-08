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
    /// Unix second the current rate-limit window opened; null until first use.
    pub window_started_at: Option<i64>,
    /// Requests already counted in the current window.
    pub window_count: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
