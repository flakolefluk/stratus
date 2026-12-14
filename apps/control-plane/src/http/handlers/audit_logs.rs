use laravel::prelude::*;

use crate::models::AuditLog;
use crate::services::access::{self, Permission};

#[laravel::input]
#[validate(anyone)]
pub struct PruneAudit {
    #[validate(required, min_value(0), max_value(3650))]
    older_than_days: u32,
    dry_run: Option<bool>,
}

pub async fn prune(Valid(form): Valid<PruneAudit>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    let cutoff = laravel::now().minus(i64::from(form.older_than_days).days());
    let dry_run = form.dry_run.unwrap_or(true);

    if dry_run {
        let count = match AuditLog::query().filter(AuditLog::created_at.lt(cutoff)).count().await {
            Ok(count) => count,
            Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        };

        return Json(serde_json::json!({
            "dry_run": true,
            "older_than_days": form.older_than_days,
            "deleted": 0,
            "matched": count,
        }))
        .into_response();
    }

    match AuditLog::query().filter(AuditLog::created_at.lt(cutoff)).delete().await {
        Ok(deleted) => {
            let _ = crate::services::audit_integrity::forget_pruned().await;
            Json(serde_json::json!({
                "dry_run": false,
                "older_than_days": form.older_than_days,
                "deleted": deleted,
            }))
            .into_response()
        }
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

#[laravel::query]
pub struct AuditQuery {
    #[default = 100]
    #[validate(min_value(1), max_value(5000))]
    limit: u32,
    #[validate(max_length(255))]
    action: Option<String>,
    #[validate(max_length(255))]
    subject_type: Option<String>,
    #[validate(max_length(255))]
    subject_id: Option<String>,
    #[validate(max_length(255))]
    actor: Option<String>,
    /// Filter by client address (exact or trailing `*` prefix).
    #[validate(max_length(255))]
    ip: Option<String>,
    /// Filter by user agent (exact or trailing `*` prefix).
    #[validate(max_length(512))]
    user_agent: Option<String>,
    /// Filter by self-reported client (exact or trailing `*` prefix).
    #[validate(max_length(100))]
    client: Option<String>,
    before_id: Option<i64>,
    /// Only events from the last N days.
    #[validate(min_value(1), max_value(3650))]
    days: Option<u32>,
}

pub async fn index(Query(query): Query<AuditQuery>) -> laravel::Result<Json<Vec<AuditLog>>> {
    if let Err(response) = access::require_permission_anywhere(Permission::AuditRead).await {
        return Err(laravel::abort_with(
            response.status(),
            "requires the audit:read permission",
        ));
    }
    Ok(Json(filtered(&query).await?))
}

/// Download the same filtered events as CSV.
pub async fn export(Query(query): Query<AuditQuery>) -> Response {
    if access::require_permission_anywhere(Permission::AuditRead)
        .await
        .is_err()
    {
        return (StatusCode::FORBIDDEN, "requires the audit:read permission").into_response();
    }
    let events = match filtered(&query).await {
        Ok(events) => events,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut csv = String::from("id,created_at,actor,ip,user_agent,client,action,subject_type,subject_id,metadata\n");
    for event in events {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}\n",
            event.id,
            csv_field(&event.created_at.to_string()),
            csv_field(&event.actor),
            csv_field(event.ip.as_deref().unwrap_or_default()),
            csv_field(event.user_agent.as_deref().unwrap_or_default()),
            csv_field(event.client.as_deref().unwrap_or_default()),
            csv_field(&event.action),
            csv_field(&event.subject_type),
            csv_field(&event.subject_id),
            csv_field(event.metadata.as_deref().unwrap_or_default()),
        ));
    }

    let mut response = csv.into_response();
    let headers = response.headers_mut();
    headers.insert("content-type", "text/csv; charset=utf-8".parse().expect("valid header"));
    headers.insert(
        "content-disposition",
        "attachment; filename=\"audit-log.csv\"".parse().expect("valid header"),
    );

    response
}

async fn filtered(query: &AuditQuery) -> laravel::Result<Vec<AuditLog>> {
    let mut audit = AuditLog::query()
        .order_by(AuditLog::id.desc())
        .limit(query.limit as u64);

    if let Some(action) = &query.action {
        audit = match action.strip_suffix('*') {
            Some(prefix) => audit.filter(AuditLog::action.like(format!("{prefix}%"))),
            None => audit.filter(AuditLog::action.eq(action.clone())),
        };
    }
    if let Some(subject_type) = &query.subject_type {
        audit = match subject_type.strip_suffix('*') {
            Some(prefix) => audit.filter(AuditLog::subject_type.like(format!("{prefix}%"))),
            None => audit.filter(AuditLog::subject_type.eq(subject_type.clone())),
        };
    }
    if let Some(subject_id) = &query.subject_id {
        audit = match subject_id.strip_suffix('*') {
            Some(prefix) => audit.filter(AuditLog::subject_id.like(format!("{prefix}%"))),
            None => audit.filter(AuditLog::subject_id.eq(subject_id.clone())),
        };
    }
    if let Some(actor) = &query.actor {
        audit = match actor.strip_suffix('*') {
            Some(prefix) => audit.filter(AuditLog::actor.like(format!("{prefix}%"))),
            None => audit.filter(AuditLog::actor.eq(actor.clone())),
        };
    }
    if let Some(ip) = &query.ip {
        audit = match ip.strip_suffix('*') {
            Some(prefix) => audit.filter(AuditLog::ip.like(format!("{prefix}%"))),
            None => audit.filter(AuditLog::ip.eq(ip.clone())),
        };
    }
    if let Some(agent) = &query.user_agent {
        audit = match agent.strip_suffix('*') {
            Some(prefix) => audit.filter(AuditLog::user_agent.like(format!("{prefix}%"))),
            None => audit.filter(AuditLog::user_agent.eq(agent.clone())),
        };
    }
    if let Some(client) = &query.client {
        audit = match client.strip_suffix('*') {
            Some(prefix) => audit.filter(AuditLog::client.like(format!("{prefix}%"))),
            None => audit.filter(AuditLog::client.eq(client.clone())),
        };
    }
    if let Some(before_id) = query.before_id {
        audit = audit.filter(AuditLog::id.lt(before_id));
    }
    if let Some(days) = query.days {
        let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
        audit = audit.filter(AuditLog::created_at.ge(cutoff));
    }

    audit.get().await
}

/// Quote a field when it contains a comma, quote, or newline.
fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::csv_field;

    #[test]
    fn quotes_only_when_needed() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("line\nbreak"), "\"line\nbreak\"");
    }
}

/// Hash and store the audit rows since the newest checkpoint (admin).
pub async fn checkpoint() -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    match crate::services::audit_integrity::checkpoint().await {
        Ok(report) => Json(report).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Recompute the newest checkpoint and report whether the range still matches.
pub async fn verify() -> Response {
    if access::require_permission_anywhere(Permission::AuditRead)
        .await
        .is_err()
    {
        return (StatusCode::FORBIDDEN, "requires the audit:read permission").into_response();
    }

    match crate::services::audit_integrity::verify().await {
        Ok(report) => Json(report).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}
