//! Organization audit log webhook subscriptions.

use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use crate::models::{AuditLog, AuditSubscription, Organization};
use crate::services::access;
use crate::services::audit_subscriptions;

fn delivery_event(action: &str) -> &'static str {
    match action {
        "audit.subscription_delivered" => "delivered",
        "audit.subscription_redelivered" => "redelivered",
        "audit.subscription_redelivery_failed" => "redelivery_failed",
        _ => "failed",
    }
}

fn present(subscription: &AuditSubscription) -> Value {
    json!({
        "id": subscription.id,
        "organization_id": subscription.organization_id,
        "url": subscription.url,
        "actions": subscription.actions,
        "actors": subscription.actors,
        "clients": subscription.clients,
        "active": subscription.active,
        "has_secret": subscription
            .secret
            .as_deref()
            .is_some_and(|secret| !secret.is_empty()),
        "last_audit_id": subscription.last_audit_id,
        "last_delivered_at": subscription.last_delivered_at,
        "created_at": subscription.created_at,
    })
}

async fn find(organization: &Organization, id: i64) -> Option<AuditSubscription> {
    AuditSubscription::query()
        .filter(AuditSubscription::id.eq(id))
        .filter(AuditSubscription::organization_id.eq(organization.id))
        .first()
        .await
        .ok()
        .flatten()
}

#[laravel::input]
#[validate(anyone)]
pub struct StoreAuditSubscription {
    #[validate(required, url, max_length(2048))]
    url: String,
    #[validate(max_length(1024))]
    actions: Option<String>,
    #[validate(max_length(1024))]
    actors: Option<String>,
    #[validate(max_length(1024))]
    clients: Option<String>,
    #[validate(max_length(255))]
    secret: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateAuditSubscription {
    #[validate(url, max_length(2048))]
    url: Option<String>,
    #[validate(max_length(1024))]
    actions: Option<String>,
    #[validate(max_length(1024))]
    actors: Option<String>,
    #[validate(max_length(1024))]
    clients: Option<String>,
    #[validate(max_length(255))]
    secret: Sometimes<Option<String>>,
    active: Option<bool>,
}

#[laravel::query]
pub struct SubscriptionQuery {
    #[default = 100]
    #[validate(min_value(1), max_value(500))]
    limit: u32,
}

/// List an organization's audit subscriptions (secret never returned).
pub async fn index(organization: Organization, Query(query): Query<SubscriptionQuery>) -> Response {
    if let Err(response) = access::require_membership(organization.id).await {
        return response;
    }

    match AuditSubscription::query()
        .filter(AuditSubscription::organization_id.eq(organization.id))
        .order_by(AuditSubscription::id.asc())
        .limit(query.limit as u64)
        .get()
        .await
    {
        Ok(subscriptions) => Json(subscriptions.iter().map(present).collect::<Vec<_>>()).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

#[laravel::query]
pub struct DeliveryQuery {
    #[default = 20]
    #[validate(min_value(1), max_value(200))]
    limit: u32,
}

/// Download recent delivery attempts for the organization's webhooks as CSV.
pub async fn deliveries_export(organization: Organization) -> Response {
    if let Err(response) = access::require_membership(organization.id).await {
        return response;
    }
    let subscriptions = match AuditSubscription::query()
        .filter(AuditSubscription::organization_id.eq(organization.id))
        .get()
        .await
    {
        Ok(subscriptions) => subscriptions,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let ids = subscriptions
        .iter()
        .map(|subscription| subscription.id.to_string())
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return crate::services::exports::csv_download(
            "webhook,event,status,events,error,created_at\n".to_string(),
            &format!("{}-audit-deliveries.csv", organization.slug),
        );
    }

    let logs = match AuditLog::query()
        .filter(AuditLog::subject_type.eq("audit_subscription"))
        .filter(AuditLog::subject_id.is_in(ids.clone()))
        .filter(AuditLog::action.is_in(vec![
            "audit.subscription_delivered".to_string(),
            "audit.subscription_failed".to_string(),
            "audit.subscription_redelivered".to_string(),
            "audit.subscription_redelivery_failed".to_string(),
        ]))
        .order_by(AuditLog::id.desc())
        .limit(500)
        .get()
        .await
    {
        Ok(logs) => logs,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut csv = String::from("webhook,event,status,events,error,created_at\n");
    for log in logs {
        let metadata = log
            .metadata
            .as_deref()
            .and_then(|metadata| serde_json::from_str::<Value>(metadata).ok())
            .unwrap_or(Value::Null);
        let event = delivery_event(&log.action);
        let url = subscriptions
            .iter()
            .find(|subscription| subscription.id.to_string() == log.subject_id)
            .map(|subscription| subscription.url.as_str())
            .unwrap_or_default();
        csv.push_str(&format!(
            "{},{},{},{},{},{}\n",
            crate::services::exports::csv_field(url),
            event,
            metadata
                .get("status")
                .and_then(Value::as_u64)
                .map(|status| status.to_string())
                .unwrap_or_default(),
            metadata
                .get("events")
                .and_then(Value::as_u64)
                .map(|events| events.to_string())
                .unwrap_or_default(),
            crate::services::exports::csv_field(metadata.get("error").and_then(Value::as_str).unwrap_or_default()),
            crate::services::exports::csv_field(&log.created_at.to_string()),
        ));
    }

    crate::services::exports::csv_download(csv, &format!("{}-audit-deliveries.csv", organization.slug))
}

/// Recent delivery attempts for one subscription, newest first.
pub async fn deliveries(
    organization: Organization,
    Params((_, subscription)): Params<(String, String)>,
    Query(query): Query<DeliveryQuery>,
) -> Response {
    if let Err(response) = access::require_membership(organization.id).await {
        return response;
    }

    let id: i64 = match subscription.parse() {
        Ok(id) => id,
        Err(_) => return (StatusCode::NOT_FOUND, "subscription not found").into_response(),
    };
    if find(&organization, id).await.is_none() {
        return (StatusCode::NOT_FOUND, "subscription not found").into_response();
    }

    let actions = vec![
        "audit.subscription_delivered".to_string(),
        "audit.subscription_failed".to_string(),
        "audit.subscription_redelivered".to_string(),
        "audit.subscription_redelivery_failed".to_string(),
    ];
    let logs = match AuditLog::query()
        .filter(AuditLog::subject_type.eq("audit_subscription"))
        .filter(AuditLog::subject_id.eq(id.to_string()))
        .filter(AuditLog::action.is_in(actions))
        .order_by(AuditLog::id.desc())
        .limit(query.limit as u64)
        .get()
        .await
    {
        Ok(logs) => logs,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    Json(
        logs.into_iter()
            .map(|log| {
                let metadata = log
                    .metadata
                    .as_deref()
                    .and_then(|metadata| serde_json::from_str::<Value>(metadata).ok())
                    .unwrap_or(Value::Null);
                json!({
                    "id": log.id,
                    "event": delivery_event(&log.action),
                    "status": metadata.get("status").cloned().unwrap_or(Value::Null),
                    "events": metadata.get("events").cloned().unwrap_or(Value::Null),
                    "error": metadata.get("error").cloned().unwrap_or(Value::Null),
                    "created_at": log.created_at,
                })
            })
            .collect::<Vec<_>>(),
    )
    .into_response()
}

pub async fn store(organization: Organization, Valid(form): Valid<StoreAuditSubscription>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let actions = match audit_subscriptions::normalize_actions(form.actions.as_deref()) {
        Ok(actions) => actions,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    };
    let actors = match audit_subscriptions::normalize_actors(form.actors.as_deref()) {
        Ok(actors) => actors,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    };
    let clients = match audit_subscriptions::normalize_clients(form.clients.as_deref()) {
        Ok(clients) => clients,
        Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    };
    let secret = form
        .secret
        .map(|secret| secret.trim().to_string())
        .filter(|secret| !secret.is_empty());
    let last_audit_id = match audit_subscriptions::latest_audit_id().await {
        Ok(id) => id,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
    };

    let subscription = match create!(AuditSubscription {
        organization_id: organization.id,
        url: form.url.trim().to_string(),
        actions,
        actors,
        clients: Some(clients),
        secret,
        active: true,
        last_audit_id,
        last_delivered_at: None,
    })
    .await
    {
        Ok(subscription) => subscription,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    audit_subscriptions::record_change("audit.subscription_created", &subscription, &organization).await;

    Json(present(&subscription)).into_response()
}

pub async fn update(
    organization: Organization,
    Params((_, subscription)): Params<(String, String)>,
    Valid(form): Valid<UpdateAuditSubscription>,
) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let id: i64 = match subscription.parse() {
        Ok(id) => id,
        Err(_) => return (StatusCode::NOT_FOUND, "subscription not found").into_response(),
    };
    let Some(mut subscription) = find(&organization, id).await else {
        return (StatusCode::NOT_FOUND, "subscription not found").into_response();
    };

    if let Some(url) = form.url {
        let url = url.trim().to_string();
        if let Err(error) = update!(subscription { url: url }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Some(actions) = form.actions {
        let actions = match audit_subscriptions::normalize_actions(Some(&actions)) {
            Ok(actions) => actions,
            Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
        };
        if let Err(error) = update!(subscription { actions: actions }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Some(actors) = form.actors {
        let actors = match audit_subscriptions::normalize_actors(Some(&actors)) {
            Ok(actors) => actors,
            Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
        };
        if let Err(error) = update!(subscription { actors: actors }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Some(clients) = form.clients {
        let clients = match audit_subscriptions::normalize_clients(Some(&clients)) {
            Ok(clients) => clients,
            Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
        };
        if let Err(error) = update!(subscription { clients: Some(clients) }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    let mut secret_change = serde_json::Map::new();
    if let Sometimes::Present(secret) = form.secret {
        let secret = secret
            .map(|secret| secret.trim().to_string())
            .filter(|secret| !secret.is_empty());
        secret_change.insert("secret_changed".to_string(), json!(true));
        secret_change.insert("secret_set".to_string(), json!(secret.is_some()));
        if let Err(error) = update!(subscription { secret: secret }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Some(active) = form.active
        && let Err(error) = update!(subscription { active: active }).await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit_subscriptions::record_change_with(
        "audit.subscription_updated",
        &subscription,
        &organization,
        Value::Object(secret_change),
    )
    .await;

    Json(present(&subscription)).into_response()
}

pub async fn destroy(organization: Organization, Params((_, subscription)): Params<(String, String)>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let id: i64 = match subscription.parse() {
        Ok(id) => id,
        Err(_) => return (StatusCode::NOT_FOUND, "subscription not found").into_response(),
    };
    let Some(subscription) = find(&organization, id).await else {
        return (StatusCode::NOT_FOUND, "subscription not found").into_response();
    };

    match AuditSubscription::query()
        .filter(AuditSubscription::id.eq(id))
        .filter(AuditSubscription::organization_id.eq(organization.id))
        .delete()
        .await
    {
        Ok(0) => (StatusCode::NOT_FOUND, "subscription not found").into_response(),
        Ok(_) => {
            audit_subscriptions::record_change("audit.subscription_deleted", &subscription, &organization).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

pub async fn test(organization: Organization, Params((_, subscription)): Params<(String, String)>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let id: i64 = match subscription.parse() {
        Ok(id) => id,
        Err(_) => return (StatusCode::NOT_FOUND, "subscription not found").into_response(),
    };
    let Some(subscription) = find(&organization, id).await else {
        return (StatusCode::NOT_FOUND, "subscription not found").into_response();
    };

    match audit_subscriptions::test(&subscription, &organization).await {
        Ok(status) if (200..300).contains(&status) => {
            Json(json!({ "id": subscription.id, "status": status, "delivered": true })).into_response()
        }
        Ok(status) => (StatusCode::BAD_GATEWAY, format!("webhook returned HTTP {status}")).into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

pub async fn dispatch(organization: Organization, Params((_, subscription)): Params<(String, String)>) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let id: i64 = match subscription.parse() {
        Ok(id) => id,
        Err(_) => return (StatusCode::NOT_FOUND, "subscription not found").into_response(),
    };
    let Some(subscription) = find(&organization, id).await else {
        return (StatusCode::NOT_FOUND, "subscription not found").into_response();
    };

    match audit_subscriptions::dispatch_now(subscription).await {
        Ok(delivered) => Json(json!({ "id": id, "delivered": delivered })).into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct RedeliverAuditSubscription {
    /// Specific audit event to re-send; defaults to the newest match.
    event_id: Option<i64>,
}

pub async fn redeliver(
    organization: Organization,
    Params((_, subscription)): Params<(String, String)>,
    Valid(form): Valid<RedeliverAuditSubscription>,
) -> Response {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return response;
    }

    let id: i64 = match subscription.parse() {
        Ok(id) => id,
        Err(_) => return (StatusCode::NOT_FOUND, "subscription not found").into_response(),
    };
    let Some(subscription) = find(&organization, id).await else {
        return (StatusCode::NOT_FOUND, "subscription not found").into_response();
    };

    match audit_subscriptions::redeliver(&subscription, &organization, form.event_id).await {
        Ok(Some((status, event))) if (200..300).contains(&status) => Json(json!({
            "id": id,
            "event_id": event.id,
            "action": event.action,
            "status": status,
            "delivered": true,
            "redelivery": true,
        }))
        .into_response(),
        Ok(Some((status, _))) => (StatusCode::BAD_GATEWAY, format!("webhook returned HTTP {status}")).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "no matching audit event").into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

pub async fn redeliver_web(
    organization: Organization,
    Params(params): Params<(String, String)>,
) -> laravel::Result<Response> {
    let slug = organization.slug.clone();
    let response = redeliver(
        organization,
        Params(params),
        Valid(RedeliverAuditSubscription { event_id: None }),
    )
    .await;

    if response.status().is_success() {
        Ok(Redirect::to(format!("/organizations/{slug}")).into_response())
    } else {
        Ok(response)
    }
}

pub async fn update_web(
    organization: Organization,
    Params(params): Params<(String, String)>,
    Valid(form): Valid<UpdateAuditSubscription>,
) -> laravel::Result<Response> {
    let slug = organization.slug.clone();
    let response = update(organization, Params(params), Valid(form)).await;

    if response.status().is_success() {
        Ok(Redirect::to(format!("/organizations/{slug}")).into_response())
    } else {
        Ok(response)
    }
}

pub async fn toggle_web(
    organization: Organization,
    Params((_, subscription)): Params<(String, String)>,
) -> laravel::Result<Response> {
    if let Err(response) = access::authorize_permission(organization.id, access::Permission::IntegrationsManage).await {
        return Ok(response);
    }

    let id: i64 = match subscription.parse() {
        Ok(id) => id,
        Err(_) => return Ok((StatusCode::NOT_FOUND, "subscription not found").into_response()),
    };
    let Some(mut subscription) = find(&organization, id).await else {
        return Ok((StatusCode::NOT_FOUND, "subscription not found").into_response());
    };
    let active = !subscription.active;
    update!(subscription { active: active }).await?;
    audit_subscriptions::record_change(
        if active {
            "audit.subscription_resumed"
        } else {
            "audit.subscription_paused"
        },
        &subscription,
        &organization,
    )
    .await;

    Ok(Redirect::to(format!("/organizations/{}", organization.slug)).into_response())
}

pub async fn store_web(
    organization: Organization,
    Valid(form): Valid<StoreAuditSubscription>,
) -> laravel::Result<Response> {
    let slug = organization.slug.clone();
    let response = store(organization, Valid(form)).await;

    if response.status().is_success() {
        Ok(Redirect::to(format!("/organizations/{slug}")).into_response())
    } else {
        Ok(response)
    }
}

pub async fn destroy_web(
    organization: Organization,
    Params(params): Params<(String, String)>,
) -> laravel::Result<Response> {
    let slug = organization.slug.clone();
    let response = destroy(organization, Params(params)).await;

    if response.status().is_success() {
        Ok(Redirect::to(format!("/organizations/{slug}")).into_response())
    } else {
        Ok(response)
    }
}

pub async fn test_web(
    organization: Organization,
    Params(params): Params<(String, String)>,
) -> laravel::Result<Response> {
    let slug = organization.slug.clone();
    let response = test(organization, Params(params)).await;

    if response.status().is_success() {
        Ok(Redirect::to(format!("/organizations/{slug}")).into_response())
    } else {
        Ok(response)
    }
}

pub async fn dispatch_web(
    organization: Organization,
    Params(params): Params<(String, String)>,
) -> laravel::Result<Response> {
    let slug = organization.slug.clone();
    let response = dispatch(organization, Params(params)).await;

    if response.status().is_success() {
        Ok(Redirect::to(format!("/organizations/{slug}")).into_response())
    } else {
        Ok(response)
    }
}
