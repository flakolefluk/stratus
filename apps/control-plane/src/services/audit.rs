//! Append-only audit trail for state-changing actions.

use laravel::model::create;
use serde_json::{Value, json};
use tracing::warn;

use crate::models::AuditLog;

tokio::task_local! {
    static ACTOR: String;
    static REQUEST: (Option<String>, Option<String>, Option<String>);
}

/// Run a future with the authenticated principal recorded on audit events.
pub async fn with_actor<F: std::future::Future>(actor: String, future: F) -> F::Output {
    ACTOR.scope(actor, future).await
}

/// Run a future with the client address, user agent, and client name for
/// audit events.
pub async fn with_request_context<F: std::future::Future>(
    ip: Option<String>,
    user_agent: Option<String>,
    client: Option<String>,
    future: F,
) -> F::Output {
    REQUEST.scope((ip, user_agent, client), future).await
}

/// The actor behind the current request, for records that name their requester.
pub fn actor() -> String {
    current_actor()
}

fn current_actor() -> String {
    ACTOR
        .try_with(|actor| actor.clone())
        .unwrap_or_else(|_| "api".to_string())
}

fn current_request() -> (Option<String>, Option<String>, Option<String>) {
    REQUEST
        .try_with(|request| request.clone())
        .unwrap_or((None, None, None))
}

pub async fn record(action: &str, subject_type: &str, subject_id: &str, metadata: Value) {
    let (ip, user_agent, client) = current_request();
    // Name the calling client on every event it can be inferred for.
    let metadata = match (client.clone(), metadata) {
        (Some(client), Value::Object(mut map)) => {
            map.insert("client".to_string(), Value::String(client));
            Value::Object(map)
        }
        (Some(client), other) => serde_json::json!({ "client": client, "metadata": other }),
        (None, metadata) => metadata,
    };
    let result = create!(AuditLog {
        actor: current_actor(),
        action: action.to_string(),
        subject_type: subject_type.to_string(),
        subject_id: subject_id.to_string(),
        metadata: Some(metadata.to_string()),
        ip,
        user_agent,
        client,
    })
    .await;

    if let Err(error) = result {
        warn!(%action, %subject_type, %subject_id, %error, "failed to write audit log");
    }
}

/// Recent audit entries for one subject across actions, newest first. Subject
/// types are compared case-insensitively because some call sites pass the CR
/// kind ("Database") while others pass the lowercase noun.
pub async fn subject_history(subject_type: &str, subject_id: &str, limit: u64) -> Vec<Value> {
    let logs = AuditLog::query()
        .filter(AuditLog::subject_id.eq(subject_id.to_string()))
        .order_by(AuditLog::id.desc())
        .limit(limit.saturating_mul(2))
        .get()
        .await
        .unwrap_or_default();

    logs.into_iter()
        .filter(|log| log.subject_type.eq_ignore_ascii_case(subject_type))
        .take(limit as usize)
        .map(|log| {
            json!({
                "action": log.action,
                "actor": log.actor,
                "ip": log.ip,
                "user_agent": log.user_agent,
                "metadata": log
                    .metadata
                    .as_deref()
                    .and_then(|metadata| serde_json::from_str::<Value>(metadata).ok())
                    .unwrap_or(Value::Null),
                "created_at": log.created_at,
            })
        })
        .collect()
}

/// Recent audit entries by one actor, newest first.
pub async fn actor_history(actor: &str, limit: u64) -> Vec<Value> {
    let logs = AuditLog::query()
        .filter(AuditLog::actor.eq(actor.to_string()))
        .order_by(AuditLog::id.desc())
        .limit(limit)
        .get()
        .await
        .unwrap_or_default();

    logs.into_iter()
        .map(|log| {
            json!({
                "action": log.action,
                "actor": log.actor,
                "ip": log.ip,
                "user_agent": log.user_agent,
                "subject_type": log.subject_type,
                "subject_id": log.subject_id,
                "metadata": log
                    .metadata
                    .as_deref()
                    .and_then(|metadata| serde_json::from_str::<Value>(metadata).ok())
                    .unwrap_or(Value::Null),
                "created_at": log.created_at,
            })
        })
        .collect()
}

/// CSV of recent audit entries by one actor, newest first.
pub async fn actor_csv(actor: &str, limit: u64) -> String {
    let entries = actor_history(actor, limit).await;
    let mut csv = String::from("created_at,action,subject_type,subject_id,metadata\n");
    for entry in entries {
        csv.push_str(&format!(
            "{},{},{},{},{}\n",
            crate::services::exports::csv_field(entry["created_at"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(entry["action"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(entry["subject_type"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(entry["subject_id"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(&entry["metadata"].to_string()),
        ));
    }

    csv
}

/// CSV of recent audit entries for one subject, newest first.
pub async fn subject_csv(subject_type: &str, subject_id: &str, limit: u64) -> String {
    let entries = subject_history(subject_type, subject_id, limit).await;
    let mut csv = String::from("created_at,actor,action,metadata\n");
    for entry in entries {
        csv.push_str(&format!(
            "{},{},{},{}\n",
            crate::services::exports::csv_field(entry["created_at"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(entry["actor"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(entry["action"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(&entry["metadata"].to_string()),
        ));
    }

    csv
}

/// Recent audit entries for one action and subject, newest first.
pub async fn history(action: &str, subject_id: &str, limit: u64) -> Vec<Value> {
    let logs = AuditLog::query()
        .filter(AuditLog::action.eq(action.to_string()))
        .filter(AuditLog::subject_id.eq(subject_id.to_string()))
        .order_by(AuditLog::id.desc())
        .limit(limit)
        .get()
        .await
        .unwrap_or_default();

    logs.into_iter()
        .map(|log| {
            json!({
                "actor": log.actor,
                "metadata": log
                    .metadata
                    .as_deref()
                    .and_then(|metadata| serde_json::from_str::<Value>(metadata).ok())
                    .unwrap_or(Value::Null),
                "created_at": log.created_at,
            })
        })
        .collect()
}

/// Recent audit entries for any of the given actions, newest first.
pub async fn recent_actions(actions: &[&str], limit: u64) -> Vec<Value> {
    let actions = actions.iter().map(|action| action.to_string()).collect::<Vec<_>>();
    let logs = AuditLog::query()
        .filter(AuditLog::action.is_in(actions))
        .order_by(AuditLog::id.desc())
        .limit(limit)
        .get()
        .await
        .unwrap_or_default();

    logs.into_iter()
        .map(|log| {
            json!({
                "action": log.action,
                "subject_type": log.subject_type,
                "subject_id": log.subject_id,
                "actor": log.actor,
                "metadata": log
                    .metadata
                    .as_deref()
                    .and_then(|metadata| serde_json::from_str::<Value>(metadata).ok())
                    .unwrap_or(Value::Null),
                "created_at": log.created_at,
            })
        })
        .collect()
}
