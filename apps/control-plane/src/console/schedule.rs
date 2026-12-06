//! Scheduled callbacks stay thin: dispatch a job or call an action.
//!
//! Example (M2):
//! ```ignore
//! #[schedule(cron = "*/5 * * * *")]
//! pub async fn reconcile_targets() -> laravel::Result<()> {
//!     // dispatch ReconcileTargets
//!     Ok(())
//! }
//! ```

pub fn every_minute() -> &'static str {
    "* * * * *"
}
