//! Organization audit log subscriptions.
//!
//! Each subscription is a webhook that receives audit events belonging to one
//! organization, filtered by action patterns. Events are attributed to an
//! organization by resolving the audit subject (application, environment,
//! managed resource, deployment, host, or organization) to its owner.

use std::collections::HashMap;

use hmac::{Hmac, KeyInit, Mac};
use laravel::model::update;
use laravel::prelude::*;
use serde_json::{Value, json};
use sha2::Sha256;
use tracing::warn;

use crate::models::{Application, AuditLog, AuditSubscription, Bucket, Deployment, Domain, Environment, Organization};
use crate::services::audit;
use crate::services::resources::ResourceTarget;

/// Most events scanned for one subscription in a single pass.
const MAX_BATCH: u64 = 500;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

/// Audit subjects resolved to their owning organization and application.
#[derive(Default)]
pub(crate) struct Resolver {
    org_id_by_slug: HashMap<String, i64>,
    org_slug_by_id: HashMap<i64, String>,
    app_org: HashMap<String, i64>,
    app_slug_by_id: HashMap<i64, String>,
    env_app: HashMap<String, String>,
    env_slug_by_id: HashMap<i64, String>,
    resource_app: HashMap<(String, String), String>,
    bucket_app: HashMap<String, i64>,
    domain_app: HashMap<String, String>,
    dep_env: HashMap<i64, i64>,
    host_app: HashMap<String, String>,
}

impl Resolver {
    pub(crate) async fn load() -> Result<Self, String> {
        let mut resolver = Self::default();

        for organization in Organization::query().get().await.map_err(|error| error.to_string())? {
            resolver
                .org_id_by_slug
                .insert(organization.slug.clone(), organization.id);
            resolver.org_slug_by_id.insert(organization.id, organization.slug);
        }

        let applications = Application::query().get().await.map_err(|error| error.to_string())?;
        for application in &applications {
            resolver
                .app_org
                .insert(application.slug.clone(), application.organization_id);
            resolver.app_slug_by_id.insert(application.id, application.slug.clone());
        }

        for environment in Environment::query().get().await.map_err(|error| error.to_string())? {
            if let Some(application) = resolver.app_slug_by_id.get(&environment.application_id) {
                resolver.env_app.insert(environment.slug.clone(), application.clone());
                resolver.env_slug_by_id.insert(environment.id, environment.slug.clone());
            }
        }

        for bucket in Bucket::query().get().await.map_err(|error| error.to_string())? {
            resolver.bucket_app.insert(bucket.name.clone(), bucket.application_id);
        }

        for deployment in Deployment::query().get().await.map_err(|error| error.to_string())? {
            resolver.dep_env.insert(deployment.id, deployment.environment_id);
        }

        for domain in Domain::query().get().await.map_err(|error| error.to_string())? {
            if let Some(environment) = resolver.env_slug_by_id.get(&domain.environment_id)
                && let Some(application) = resolver.env_app.get(environment)
            {
                resolver.domain_app.insert(domain.hostname, application.clone());
            }
        }

        // Managed resources are CRs; environment hosts also live on the CR.
        if let Ok(target) = ResourceTarget::connect(namespace()).await {
            for (kind, plural) in [("database", "databases"), ("cache", "caches"), ("queue", "queues")] {
                let Ok(objects) = target.list_all(&capitalize(kind), plural).await else {
                    continue;
                };
                for object in objects {
                    let (Some(name), Some(application)) = (
                        object.get("name").and_then(Value::as_str),
                        object.pointer("/spec/application").and_then(Value::as_str),
                    ) else {
                        continue;
                    };
                    resolver
                        .resource_app
                        .insert((kind.to_string(), name.to_string()), application.to_string());
                }
            }

            if let Ok(environments) = target.list_all("Environment", "environments").await {
                for environment in environments {
                    let Some(application) = environment.pointer("/spec/application").and_then(Value::as_str) else {
                        continue;
                    };
                    if let Some(hosts) = environment.pointer("/spec/hosts").and_then(Value::as_array) {
                        for host in hosts.iter().filter_map(Value::as_str) {
                            resolver.host_app.insert(host.to_string(), application.to_string());
                        }
                    }
                }
            }
        }

        Ok(resolver)
    }

    /// Owning organization for an audit subject, when it belongs to one.
    pub(crate) fn organization_for(&self, subject_type: &str, subject_id: &str) -> Option<i64> {
        let subject_type = subject_type.to_ascii_lowercase();
        let application_org = |application: &String| self.app_org.get(application).copied();
        let environment_org = |environment: &String| self.env_app.get(environment).and_then(application_org);

        match subject_type.as_str() {
            "organization" => self.org_id_by_slug.get(subject_id).copied(),
            "application" => application_org(&subject_id.to_string()),
            "environment" | "preview" => environment_org(&subject_id.to_string()),
            "database" | "cache" | "queue" => self
                .resource_app
                .get(&(subject_type.to_string(), subject_id.to_string()))
                .and_then(application_org),
            "bucket" => self
                .bucket_app
                .get(subject_id)
                .and_then(|application_id| self.app_slug_by_id.get(application_id))
                .and_then(application_org),
            "deployment" => subject_id
                .parse::<i64>()
                .ok()
                .and_then(|id| self.dep_env.get(&id))
                .and_then(|environment_id| self.env_slug_by_id.get(environment_id))
                .and_then(environment_org),
            "domain" => self.domain_app.get(subject_id).and_then(application_org),
            "host" => self.host_app.get(subject_id).and_then(application_org),
            _ => None,
        }
    }

    /// Organization for an audit event, falling back to metadata when the
    /// subject row is gone (for example a deleted custom domain).
    pub(crate) fn organization_for_event(&self, event: &AuditLog) -> Option<i64> {
        if let Some(organization) = self.organization_for(&event.subject_type, &event.subject_id) {
            return Some(organization);
        }

        let metadata = event
            .metadata
            .as_deref()
            .and_then(|metadata| serde_json::from_str::<Value>(metadata).ok())?;
        let environment = metadata.get("environment")?.as_str()?;

        self.env_app
            .get(environment)
            .and_then(|application| self.app_org.get(application).copied())
    }

    fn organization_slug(&self, organization_id: i64) -> String {
        self.org_slug_by_id
            .get(&organization_id)
            .cloned()
            .unwrap_or_else(|| organization_id.to_string())
    }
}

fn capitalize(value: &str) -> String {
    let mut characters = value.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}

/// Normalize a comma/space-separated action filter to a canonical list.
pub fn normalize_actions(input: Option<&str>) -> Result<String, String> {
    let raw = input.unwrap_or("*");
    let mut patterns: Vec<String> = Vec::new();

    for part in raw.split([',', ' ', '\n', '\t']) {
        let pattern = part.trim();
        if pattern.is_empty() {
            continue;
        }

        let wildcard_ok = pattern == "*" || (!pattern.contains('*') || pattern.ends_with('*'));
        let characters_ok = pattern.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || "._-*".contains(character)
        });
        if !wildcard_ok || !characters_ok {
            return Err(format!(
                "invalid action pattern `{pattern}`; use lowercase actions like deployment.* or token.rotated"
            ));
        }

        if !patterns.iter().any(|existing| existing == pattern) {
            patterns.push(pattern.to_string());
        }
    }

    if patterns.is_empty() {
        return Err("set at least one action pattern".to_string());
    }

    Ok(patterns.join(","))
}

/// Normalize a comma/space-separated actor filter to a canonical list.
/// Normalize client patterns (`*`, exact names, or prefixes ending in `*`).
pub fn normalize_clients(input: Option<&str>) -> Result<String, String> {
    let raw = input.unwrap_or("*");
    let mut patterns: Vec<String> = Vec::new();

    for part in raw.split([',', ' ', '\n', '\t']) {
        let pattern = part.trim();
        if pattern.is_empty() {
            continue;
        }
        let wildcard_ok = pattern == "*" || (!pattern.contains('*') || pattern.ends_with('*'));
        let characters_ok = pattern
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "@._:-/*".contains(character));
        if !wildcard_ok || !characters_ok {
            return Err(format!(
                "invalid client pattern `{pattern}`; use names like stratus-mcp/* or acme-bot/1.0"
            ));
        }
        if !patterns.iter().any(|existing| existing == pattern) {
            patterns.push(pattern.to_string());
        }
    }

    Ok(if patterns.is_empty() {
        "*".to_string()
    } else {
        patterns.join(",")
    })
}

pub fn normalize_actors(input: Option<&str>) -> Result<String, String> {
    let raw = input.unwrap_or("*");
    let mut patterns: Vec<String> = Vec::new();

    for part in raw.split([',', ' ', '\n', '\t']) {
        let pattern = part.trim();
        if pattern.is_empty() {
            continue;
        }

        let wildcard_ok = pattern == "*" || (!pattern.contains('*') || pattern.ends_with('*'));
        let characters_ok = pattern
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "@._:-*".contains(character));
        if !wildcard_ok || !characters_ok {
            return Err(format!(
                "invalid actor pattern `{pattern}`; use names like system:* or ops@example.com"
            ));
        }

        if !patterns.iter().any(|existing| existing == pattern) {
            patterns.push(pattern.to_string());
        }
    }

    if patterns.is_empty() {
        return Err("set at least one actor pattern".to_string());
    }

    Ok(patterns.join(","))
}

/// Whether `action` matches any comma-separated pattern (`*` and `prefix.*`).
pub fn action_matches(patterns: &str, action: &str) -> bool {
    patterns.split(',').map(str::trim).any(|pattern| {
        pattern == "*"
            || pattern == action
            || pattern
                .strip_suffix('*')
                .is_some_and(|prefix| action.starts_with(prefix))
    })
}

/// Whether `actor` matches any comma-separated pattern (`*` and `prefix*`).
pub fn actor_matches(patterns: &str, actor: &str) -> bool {
    action_matches(patterns, actor)
}

/// Whether an event's self-reported client passes the subscription filter.
/// Missing or empty patterns match everything; a filtered subscription does
/// not match events without a client.
pub fn client_matches(patterns: Option<&str>, client: Option<&str>) -> bool {
    let patterns = patterns.map(str::trim).unwrap_or("");
    if patterns.is_empty() || patterns == "*" {
        return true;
    }
    let Some(client) = client.map(str::trim).filter(|client| !client.is_empty()) else {
        return false;
    };

    action_matches(patterns, client)
}

fn signature(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac accepts any key length");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

async fn post(subscription: &AuditSubscription, payload: &Value) -> Result<u16, String> {
    let body = payload.to_string();
    let mut request = laravel::http::client::post(&subscription.url);
    if let Some(secret) = subscription.secret.as_deref().filter(|secret| !secret.is_empty()) {
        request = request.header("X-Stratus-Signature", signature(secret, body.as_bytes()));
    }

    let response = request
        .header("X-Stratus-Event", "audit.events")
        .header("X-Stratus-Subscription", subscription.id.to_string())
        .body(body, "application/json")
        .timeout(10.seconds())
        .await
        .map_err(|error| error.to_string())?;

    Ok(response.status().as_u16())
}

fn event_value(event: &AuditLog) -> Value {
    json!({
        "id": event.id,
        "action": &event.action,
        "subject_type": &event.subject_type,
        "subject_id": &event.subject_id,
        "actor": &event.actor,
        "metadata": event
            .metadata
            .as_deref()
            .and_then(|metadata| serde_json::from_str::<Value>(metadata).ok())
            .unwrap_or(Value::Null),
        "created_at": event.created_at,
    })
}

/// Deliver new matching events for one subscription. Returns the count sent.
async fn dispatch_one(mut subscription: AuditSubscription, resolver: &Resolver) -> Result<usize, String> {
    if !subscription.active {
        return Ok(0);
    }

    let events = AuditLog::query()
        .filter(AuditLog::id.gt(subscription.last_audit_id))
        .order_by(AuditLog::id.asc())
        .limit(MAX_BATCH)
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let Some(scanned_through) = events.last().map(|event| event.id) else {
        return Ok(0);
    };

    let matching = events
        .iter()
        .filter(|event| {
            action_matches(&subscription.actions, &event.action)
                && actor_matches(&subscription.actors, &event.actor)
                && client_matches(subscription.clients.as_deref(), event.client.as_deref())
                && resolver.organization_for_event(event) == Some(subscription.organization_id)
        })
        .collect::<Vec<_>>();

    if matching.is_empty() {
        update!(subscription {
            last_audit_id: scanned_through
        })
        .await
        .map_err(|error| error.to_string())?;
        return Ok(0);
    }

    let organization = resolver.organization_slug(subscription.organization_id);
    let payload = json!({
        "event": "audit.events",
        "organization": organization,
        "subscription": subscription.id,
        "count": matching.len(),
        "events": matching.iter().map(|event| event_value(event)).collect::<Vec<_>>(),
    });

    match post(&subscription, &payload).await {
        Ok(status) if (200..300).contains(&status) => {
            update!(subscription {
                last_audit_id: scanned_through,
                last_delivered_at: Some(laravel::now())
            })
            .await
            .map_err(|error| error.to_string())?;

            audit::record(
                "audit.subscription_delivered",
                "audit_subscription",
                &subscription.id.to_string(),
                json!({ "organization": organization, "events": matching.len(), "status": status }),
            )
            .await;

            Ok(matching.len())
        }
        Ok(status) => {
            audit::record(
                "audit.subscription_failed",
                "audit_subscription",
                &subscription.id.to_string(),
                json!({ "organization": organization, "status": status, "events": matching.len() }),
            )
            .await;
            Err(format!("webhook returned HTTP {status}"))
        }
        Err(error) => {
            audit::record(
                "audit.subscription_failed",
                "audit_subscription",
                &subscription.id.to_string(),
                json!({ "organization": organization, "error": error, "events": matching.len() }),
            )
            .await;
            Err(error)
        }
    }
}

/// Deliver to every active subscription on the schedule.
pub async fn dispatch_all() -> Result<usize, String> {
    let subscriptions = AuditSubscription::query()
        .filter(AuditSubscription::active.eq(true))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    if subscriptions.is_empty() {
        return Ok(0);
    }

    let resolver = Resolver::load().await?;
    let mut delivered = 0;

    for subscription in subscriptions {
        let id = subscription.id;
        match dispatch_one(subscription, &resolver).await {
            Ok(count) => delivered += count,
            Err(error) => warn!(subscription = id, %error, "audit subscription delivery failed"),
        }
    }

    Ok(delivered)
}

/// Deliver a synthetic sample event without moving the subscription cursor.
pub async fn test(subscription: &AuditSubscription, organization: &Organization) -> Result<u16, String> {
    let payload = json!({
        "event": "audit.subscription_test",
        "organization": organization.slug,
        "subscription": subscription.id,
        "count": 1,
        "events": [{
            "id": 0,
            "action": "audit.subscription_test",
            "subject_type": "organization",
            "subject_id": organization.slug,
            "actor": "stratus",
            "metadata": { "message": "This is a Stratus audit subscription test." },
            "created_at": laravel::now(),
        }],
    });

    let status = post(subscription, &payload).await?;

    audit::record(
        "audit.subscription_tested",
        "audit_subscription",
        &subscription.id.to_string(),
        json!({ "organization": organization.slug, "status": status }),
    )
    .await;

    Ok(status)
}

/// Current newest audit id, used as the initial cursor for a new subscription.
pub async fn latest_audit_id() -> Result<i64, String> {
    Ok(AuditLog::query()
        .order_by(AuditLog::id.desc())
        .first()
        .await
        .map_err(|error| error.to_string())?
        .map(|event| event.id)
        .unwrap_or(0))
}

/// Re-send the newest matching event (or one specific event) without moving the
/// cursor. Returns `None` when no matching event exists.
pub async fn redeliver(
    subscription: &AuditSubscription,
    organization: &Organization,
    event_id: Option<i64>,
) -> Result<Option<(u16, AuditLog)>, String> {
    let resolver = Resolver::load().await?;
    let belongs = |event: &AuditLog| {
        action_matches(&subscription.actions, &event.action)
            && resolver.organization_for_event(event) == Some(subscription.organization_id)
    };

    let event = match event_id {
        Some(id) => AuditLog::query()
            .filter(AuditLog::id.eq(id))
            .first()
            .await
            .map_err(|error| error.to_string())?
            .filter(|event| belongs(event)),
        None => AuditLog::query()
            .order_by(AuditLog::id.desc())
            .limit(MAX_BATCH)
            .get()
            .await
            .map_err(|error| error.to_string())?
            .into_iter()
            .find(|event| belongs(event)),
    };
    let Some(event) = event else {
        return Ok(None);
    };

    let payload = json!({
        "event": "audit.events",
        "organization": organization.slug,
        "subscription": subscription.id,
        "count": 1,
        "redelivery": true,
        "events": [event_value(&event)],
    });

    let status = post(subscription, &payload).await?;
    let delivered = (200..300).contains(&status);
    audit::record(
        if delivered {
            "audit.subscription_redelivered"
        } else {
            "audit.subscription_redelivery_failed"
        },
        "audit_subscription",
        &subscription.id.to_string(),
        json!({
            "organization": organization.slug,
            "event_id": event.id,
            "action": event.action,
            "status": status,
            "events": 1,
        }),
    )
    .await;

    Ok(Some((status, event)))
}

/// Recent audit events belonging to one organization, newest first.
pub async fn organization_history(organization_id: i64, limit: u64) -> Result<Vec<Value>, String> {
    let resolver = Resolver::load().await?;
    let events = AuditLog::query()
        .order_by(AuditLog::id.desc())
        .limit(MAX_BATCH)
        .get()
        .await
        .map_err(|error| error.to_string())?;

    Ok(events
        .into_iter()
        .filter(|event| resolver.organization_for_event(event) == Some(organization_id))
        .take(limit as usize)
        .map(|event| event_value(&event))
        .collect())
}

/// CSV of recent audit events belonging to one organization.
pub async fn organization_csv(organization_id: i64, limit: u64) -> Result<String, String> {
    let events = organization_history(organization_id, limit).await?;
    let mut csv = String::from("created_at,action,actor,subject_type,subject_id,metadata\n");
    for event in events {
        csv.push_str(&format!(
            "{},{},{},{},{},{}\n",
            crate::services::exports::csv_field(event["created_at"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(event["action"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(event["actor"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(event["subject_type"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(event["subject_id"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(&event["metadata"].to_string()),
        ));
    }

    Ok(csv)
}

#[allow(clippy::too_many_arguments)]
fn build_change_metadata(
    organization_slug: &str,
    url: &str,
    actions: &str,
    actors: &str,
    clients: Option<&str>,
    secret: Option<&str>,
    active: bool,
    extra: Value,
) -> Value {
    let mut metadata = json!({
        "organization": organization_slug,
        "url": url,
        "actions": actions,
        "actors": actors,
        "clients": clients,
        "active": active,
        "has_secret": secret.is_some_and(|secret| !secret.is_empty()),
    });

    if let (Some(map), Value::Object(extra)) = (metadata.as_object_mut(), extra) {
        map.extend(extra);
    }

    metadata
}

fn change_metadata(subscription: &AuditSubscription, organization_slug: &str, extra: Value) -> Value {
    build_change_metadata(
        organization_slug,
        &subscription.url,
        &subscription.actions,
        &subscription.actors,
        subscription.clients.as_deref(),
        subscription.secret.as_deref(),
        subscription.active,
        extra,
    )
}

/// Record a subscription change in the audit trail.
pub async fn record_change(action: &str, subscription: &AuditSubscription, organization: &Organization) {
    record_change_with(action, subscription, organization, json!({})).await;
}

/// Record a subscription change with additional credential metadata (for
/// example `secret_changed`). Secret values are never included.
pub async fn record_change_with(
    action: &str,
    subscription: &AuditSubscription,
    organization: &Organization,
    extra: Value,
) {
    audit::record(
        action,
        "audit_subscription",
        &subscription.id.to_string(),
        change_metadata(subscription, &organization.slug, extra),
    )
    .await;
}

/// Resolve and deliver one subscription now, then return the count sent.
pub async fn dispatch_now(subscription: AuditSubscription) -> Result<usize, String> {
    let resolver = Resolver::load().await?;
    dispatch_one(subscription, &resolver).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_exact_and_prefix_patterns() {
        assert!(action_matches("*", "deployment.succeeded"));
        assert!(action_matches("deployment.*", "deployment.succeeded"));
        assert!(action_matches("deployment.*", "deployment.cancelled"));
        assert!(action_matches("deployment.*", "deployment."));
        assert!(!action_matches("deployment.*", "database.created"));
        assert!(action_matches("token.rotated", "token.rotated"));
        assert!(actor_matches("system:*", "system:cache_auto_upsize"));
        assert!(!actor_matches("system:*", "ops@example.com"));
        assert!(actor_matches("ops@example.com", "ops@example.com"));
        assert!(!action_matches("token.rotated", "token.revoked"));
        assert!(action_matches("deployment.*, token.rotated", "token.rotated"));
    }

    #[test]
    fn normalizes_action_filters() {
        assert_eq!(normalize_actions(None).unwrap(), "*");
        assert_eq!(
            normalize_actions(Some("deployment.*, token.rotated,deployment.*")).unwrap(),
            "deployment.*,token.rotated"
        );
        assert!(normalize_actions(Some(" ")).is_err());
        assert!(normalize_actions(Some("Deployment.*")).is_err());
        assert!(normalize_actions(Some("*deployment")).is_err());
        assert!(normalize_actions(Some("deployment.succeeded,")).is_ok());
    }

    #[test]
    fn change_metadata_reports_secret_presence_without_the_secret() {
        let metadata = build_change_metadata(
            "local",
            "https://hooks.example.test/audit",
            "*",
            "*",
            Some("stratus-*"),
            Some("super-secret-value"),
            true,
            json!({ "secret_changed": true }),
        );

        assert_eq!(metadata["has_secret"], true);
        assert_eq!(metadata["clients"], "stratus-*");
        assert_eq!(metadata["secret_changed"], true);
        assert!(!metadata.to_string().contains("super-secret-value"));
    }

    #[test]
    fn resolves_subjects_to_their_organization() {
        let mut resolver = Resolver::default();
        resolver.org_id_by_slug.insert("local".to_string(), 7);
        resolver.app_org.insert("siren".to_string(), 7);
        resolver.app_slug_by_id.insert(11, "siren".to_string());
        resolver.env_app.insert("staging".to_string(), "siren".to_string());
        resolver.env_slug_by_id.insert(21, "staging".to_string());
        resolver
            .resource_app
            .insert(("database".to_string(), "stats-lab".to_string()), "siren".to_string());
        resolver.bucket_app.insert("uploads".to_string(), 11);
        resolver.dep_env.insert(99, 21);
        resolver
            .host_app
            .insert("staging.siren.local".to_string(), "siren".to_string());
        resolver
            .domain_app
            .insert("example.test".to_string(), "siren".to_string());

        assert_eq!(resolver.organization_for("organization", "local"), Some(7));
        assert_eq!(resolver.organization_for("application", "siren"), Some(7));
        assert_eq!(resolver.organization_for("environment", "staging"), Some(7));
        assert_eq!(resolver.organization_for("preview", "staging"), Some(7));
        assert_eq!(resolver.organization_for("database", "stats-lab"), Some(7));
        assert_eq!(resolver.organization_for("bucket", "uploads"), Some(7));
        assert_eq!(resolver.organization_for("deployment", "99"), Some(7));
        assert_eq!(resolver.organization_for("host", "staging.siren.local"), Some(7));
        assert_eq!(resolver.organization_for("domain", "example.test"), Some(7));
        assert_eq!(resolver.organization_for("api_token", "1"), None);
        assert_eq!(resolver.organization_for("environment", "missing"), None);
    }
}
