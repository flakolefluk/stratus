//! Append-only audit trail for state-changing actions.

use laravel::model::create;
use serde_json::Value;
use tracing::warn;

use crate::models::AuditLog;

tokio::task_local! {
    static ACTOR: String;
}

/// Run a future with the authenticated principal recorded on audit events.
pub async fn with_actor<F: std::future::Future>(actor: String, future: F) -> F::Output {
    ACTOR.scope(actor, future).await
}

fn current_actor() -> String {
    ACTOR
        .try_with(|actor| actor.clone())
        .unwrap_or_else(|_| "api".to_string())
}

pub async fn record(action: &str, subject_type: &str, subject_id: &str, metadata: Value) {
    let result = create!(AuditLog {
        actor: current_actor(),
        action: action.to_string(),
        subject_type: subject_type.to_string(),
        subject_id: subject_id.to_string(),
        metadata: Some(metadata.to_string()),
    })
    .await;

    if let Err(error) = result {
        warn!(%action, %subject_type, %subject_id, %error, "failed to write audit log");
    }
}
