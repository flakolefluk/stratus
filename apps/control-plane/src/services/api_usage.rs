//! API request attribution per token and client.
//!
//! Every admitted bearer-token request increments an hourly bucket keyed by
//! token, client, and actor. Reports roll the buckets up so agent fleets can
//! be compared and charged without reading the audit log.

use std::collections::BTreeMap;

use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{ApiToken, ApiUsageRecord, Application, AuditLog, Environment};

/// Hour bucket a request belongs to.
pub fn period_start(now: laravel::time::Timestamp) -> laravel::time::Timestamp {
    laravel::time::Timestamp::from_second(now.as_second() - now.as_second().rem_euclid(3_600)).unwrap_or(now)
}

/// Client label used when the caller sends no `X-Stratus-Client` header.
pub const UNKNOWN_CLIENT: &str = "unknown";

pub fn client_label(client: Option<&str>) -> String {
    client
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(UNKNOWN_CLIENT)
        .to_string()
}

/// Price in micro-USD for 1,000 requests; 0 by default (unpriced install).
pub fn price_micros_per_1k_requests() -> i64 {
    std::env::var("STRATUS_API_COST_MICROS_PER_1K_REQUESTS")
        .ok()
        .and_then(|value| value.trim().parse::<i64>().ok())
        .unwrap_or(0)
        .max(0)
}

pub fn cost_micros(requests: i64, price_micros_per_1k: i64) -> i64 {
    requests.max(0) * price_micros_per_1k.max(0) / 1_000
}

pub fn share(part: i64, total: i64) -> f64 {
    if total <= 0 { 0.0 } else { part as f64 / total as f64 }
}

fn metering_enabled() -> bool {
    std::env::var("STRATUS_API_USAGE_METERING")
        .ok()
        .is_none_or(|value| !matches!(value.trim(), "0" | "false" | "off"))
}

/// Organization to attribute a request to. Org-scoped tokens name it
/// directly; application- and environment-scoped tokens inherit it so fleet
/// reports and alerts still find them.
async fn organization_for(token: &ApiToken) -> Option<i64> {
    if let Some(organization_id) = token.organization_id {
        return Some(organization_id);
    }

    let application_id = if let Some(application_id) = token.application_id {
        Some(application_id)
    } else if let Some(environment_id) = token.environment_id {
        Environment::query()
            .filter(Environment::id.eq(environment_id))
            .first()
            .await
            .ok()
            .flatten()
            .map(|environment| environment.application_id)
    } else {
        None
    }?;

    Application::query()
        .filter(Application::id.eq(application_id))
        .first()
        .await
        .ok()
        .flatten()
        .map(|application| application.organization_id)
}

/// Count one admitted request. Failures are ignored: metering must never fail
/// the request it measures.
pub async fn record(token: &ApiToken, client: Option<&str>) {
    if !metering_enabled() {
        return;
    }

    let client = client_label(client);
    let organization_id = organization_for(token).await;
    let bucket = period_start(laravel::now().into());

    let existing = ApiUsageRecord::query()
        .filter(ApiUsageRecord::token_id.eq(token.id))
        .filter(ApiUsageRecord::client.eq(client.clone()))
        .filter(ApiUsageRecord::period_start.eq(bucket))
        .first()
        .await;

    match existing {
        Ok(Some(mut record)) => {
            let _ = update!(record {
                requests: record.requests + 1
            })
            .await;
        }
        Ok(None) => {
            let _ = create!(ApiUsageRecord {
                organization_id,
                environment_id: token.environment_id,
                token_id: token.id,
                client,
                actor: token.actor.clone(),
                requests: 1,
                period_start: bucket,
            })
            .await;
        }
        Err(error) => {
            tracing::warn!(%error, token = token.id, "api usage bucket lookup failed");
        }
    }
}

/// Token ids bound to an application, for application-scoped reports.
pub async fn token_ids_for_application(application_id: i64) -> Result<Vec<i64>, String> {
    Ok(ApiToken::query()
        .filter(ApiToken::application_id.eq(application_id))
        .get()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|token| token.id)
        .collect())
}

/// Token ids bound to an environment, for environment-scoped reports.
pub async fn token_ids_for_environment(environment_id: i64) -> Result<Vec<i64>, String> {
    Ok(ApiToken::query()
        .filter(ApiToken::environment_id.eq(environment_id))
        .get()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|token| token.id)
        .collect())
}

fn in_application(token_ids: Option<&Vec<i64>>, token_id: i64) -> bool {
    token_ids.is_none_or(|ids| ids.contains(&token_id))
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiUsageClient {
    pub client: String,
    pub requests: i64,
    pub share: f64,
    /// Cost at the configured per-1k price, in micro-USD.
    pub cost_micros: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiUsageToken {
    pub token_id: i64,
    pub token_name: String,
    pub actor: String,
    pub organization_id: Option<i64>,
    pub requests: i64,
    pub share: f64,
    pub cost_micros: i64,
    pub clients: Vec<ApiUsageClient>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiUsageReport {
    pub days: u32,
    pub requests: i64,
    pub tokens_used: usize,
    pub price_micros_per_1k_requests: i64,
    pub cost_micros: i64,
    /// Tokens ordered by request count, each with its client breakdown.
    pub tokens: Vec<ApiUsageToken>,
    /// Client names rolled up across every token.
    pub clients: Vec<ApiUsageClient>,
}

struct TokenBucket {
    name: String,
    actor: String,
    organization_id: Option<i64>,
    requests: i64,
    clients: BTreeMap<String, i64>,
}

/// Roll stored buckets up per token and client.
pub async fn report(
    days: u32,
    organization_id: Option<i64>,
    allowed_organizations: Option<Vec<i64>>,
    application_id: Option<i64>,
    environment_id: Option<i64>,
    actor: Option<&str>,
) -> Result<ApiUsageReport, String> {
    let mut token_ids = match application_id {
        Some(application_id) => Some(token_ids_for_application(application_id).await?),
        None => None,
    };
    if let Some(environment_id) = environment_id {
        let environment_tokens = token_ids_for_environment(environment_id).await?;
        token_ids = Some(match token_ids {
            Some(existing) => existing
                .into_iter()
                .filter(|id| environment_tokens.contains(id))
                .collect(),
            None => environment_tokens,
        });
    }
    let since = laravel::now().minus(i64::from(days.max(1)).days());
    let records = ApiUsageRecord::query()
        .filter(ApiUsageRecord::period_start.ge(since))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let price = price_micros_per_1k_requests();
    let mut per_token: BTreeMap<i64, TokenBucket> = BTreeMap::new();
    let mut per_client: BTreeMap<String, i64> = BTreeMap::new();
    let mut total = 0;

    for record in records {
        if let Some(organization) = organization_id
            && record.organization_id != Some(organization)
        {
            continue;
        }
        if let Some(allowed) = &allowed_organizations
            && record.organization_id.is_some_and(|id| !allowed.contains(&id))
        {
            continue;
        }
        if record.organization_id.is_none() && allowed_organizations.is_some() {
            continue;
        }
        if !in_application(token_ids.as_ref(), record.token_id) {
            continue;
        }
        if actor.is_some_and(|actor| record.actor != actor) {
            continue;
        }

        total += record.requests;
        *per_client.entry(record.client.clone()).or_default() += record.requests;

        let entry = per_token.entry(record.token_id).or_insert_with(|| TokenBucket {
            name: format!("token-{}", record.token_id),
            actor: record.actor.clone(),
            organization_id: record.organization_id,
            requests: 0,
            clients: BTreeMap::new(),
        });
        entry.requests += record.requests;
        *entry.clients.entry(record.client).or_default() += record.requests;
    }

    // Resolve token names in one pass; deleted tokens keep their id label.
    for (token_id, entry) in &mut per_token {
        if let Ok(Some(token)) = ApiToken::query().filter(ApiToken::id.eq(*token_id)).first().await {
            entry.name = token.name;
        }
    }

    let mut tokens = per_token
        .into_iter()
        .map(|(token_id, bucket)| {
            let TokenBucket {
                name: token_name,
                actor,
                organization_id,
                requests,
                clients,
            } = bucket;
            let mut clients = clients
                .into_iter()
                .map(|(client, client_requests)| ApiUsageClient {
                    client,
                    requests: client_requests,
                    share: share(client_requests, requests),
                    cost_micros: cost_micros(client_requests, price),
                })
                .collect::<Vec<_>>();
            clients.sort_by(|left, right| {
                right
                    .requests
                    .cmp(&left.requests)
                    .then_with(|| left.client.cmp(&right.client))
            });

            ApiUsageToken {
                token_id,
                token_name,
                actor,
                organization_id,
                requests,
                share: share(requests, total),
                cost_micros: cost_micros(requests, price),
                clients,
            }
        })
        .collect::<Vec<_>>();
    tokens.sort_by(|left, right| {
        right
            .requests
            .cmp(&left.requests)
            .then_with(|| left.token_name.cmp(&right.token_name))
    });

    let mut clients = per_client
        .into_iter()
        .map(|(client, requests)| ApiUsageClient {
            client,
            requests,
            share: share(requests, total),
            cost_micros: cost_micros(requests, price),
        })
        .collect::<Vec<_>>();
    clients.sort_by(|left, right| {
        right
            .requests
            .cmp(&left.requests)
            .then_with(|| left.client.cmp(&right.client))
    });

    Ok(ApiUsageReport {
        days: days.max(1),
        requests: total,
        tokens_used: tokens.len(),
        price_micros_per_1k_requests: price,
        cost_micros: cost_micros(total, price),
        tokens,
        clients,
    })
}

/// Spike multiplier: recent 24h volume above this many times the prior
/// 7-day daily average is notable.
pub fn spike_factor() -> f64 {
    std::env::var("STRATUS_API_USAGE_SPIKE_FACTOR")
        .ok()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|factor| *factor > 0.0)
        .unwrap_or(3.0)
}

/// Small fleets should not alert on a handful of requests.
pub fn spike_min_requests() -> i64 {
    std::env::var("STRATUS_API_USAGE_SPIKE_MIN_REQUESTS")
        .ok()
        .and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|minimum| *minimum > 0)
        .unwrap_or(50)
}

/// A token spikes when the last 24h is at least `factor` times the prior
/// 7-day daily average, above a floor, and the token already has a baseline
/// (so a brand-new token does not alert on its first request).
pub fn is_spike(recent: i64, baseline_daily: f64, factor: f64, min_requests: i64) -> bool {
    baseline_daily >= 1.0 && recent >= min_requests && recent as f64 >= baseline_daily * factor
}

/// First second of the UTC day containing `timestamp`.
pub fn day_start(timestamp: &laravel::time::Timestamp) -> i64 {
    timestamp.as_second().div_euclid(86_400) * 86_400
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiUsagePoint {
    pub period_start: laravel::time::Timestamp,
    pub requests: i64,
}

/// Daily request buckets, zero-filled across the whole window. Optional token
/// and client filters keep the series small enough for charts and sparklines.
#[allow(clippy::too_many_arguments)]
pub async fn series(
    days: u32,
    organization_id: Option<i64>,
    allowed_organizations: Option<Vec<i64>>,
    token_id: Option<i64>,
    client: Option<&str>,
    application_id: Option<i64>,
    environment_id: Option<i64>,
    actor: Option<&str>,
) -> Result<Vec<ApiUsagePoint>, String> {
    let mut token_ids = match application_id {
        Some(application_id) => Some(token_ids_for_application(application_id).await?),
        None => None,
    };
    if let Some(environment_id) = environment_id {
        let environment_tokens = token_ids_for_environment(environment_id).await?;
        token_ids = Some(match token_ids {
            Some(existing) => existing
                .into_iter()
                .filter(|id| environment_tokens.contains(id))
                .collect(),
            None => environment_tokens,
        });
    }
    let days = days.clamp(1, 365);
    let today = day_start(&laravel::now().into());
    let first = today - i64::from(days - 1) * 86_400;
    let since: laravel::time::Timestamp =
        laravel::time::Timestamp::from_second(first).map_err(|error| error.to_string())?;
    let records = ApiUsageRecord::query()
        .filter(ApiUsageRecord::period_start.ge(since))
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let client = client.map(str::trim).filter(|client| !client.is_empty());
    let mut buckets: BTreeMap<i64, i64> = BTreeMap::new();

    for record in records {
        if let Some(organization) = organization_id
            && record.organization_id != Some(organization)
        {
            continue;
        }
        if let Some(allowed) = &allowed_organizations
            && record.organization_id.is_none_or(|id| !allowed.contains(&id))
        {
            continue;
        }
        if token_id.is_some_and(|token| record.token_id != token)
            || !in_application(token_ids.as_ref(), record.token_id)
            || actor.is_some_and(|actor| record.actor != actor)
        {
            continue;
        }
        if client.is_some_and(|client| record.client != client) {
            continue;
        }
        *buckets.entry(day_start(&record.period_start)).or_default() += record.requests;
    }

    let mut points = Vec::new();
    let mut day = first;
    while day <= today {
        points.push(ApiUsagePoint {
            period_start: laravel::time::Timestamp::from_second(day).map_err(|error| error.to_string())?,
            requests: buckets.get(&day).copied().unwrap_or(0),
        });
        day += 86_400;
    }

    Ok(points)
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiUsageSpike {
    pub token_id: i64,
    pub token_name: String,
    pub actor: String,
    pub organization_id: Option<i64>,
    pub requests_24h: i64,
    pub baseline_daily: f64,
    /// Multiple of the baseline represented by the last 24 hours.
    pub factor: f64,
}

/// Tokens whose last 24 hours dwarf their prior week.
pub async fn spikes() -> Result<Vec<ApiUsageSpike>, String> {
    let recent_since: laravel::time::Timestamp = laravel::now().minus(24.hours()).into();
    let baseline_since: laravel::time::Timestamp = laravel::now().minus(8.days()).into();
    let records = ApiUsageRecord::query()
        .filter(ApiUsageRecord::period_start.ge(baseline_since))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let factor = spike_factor();
    let minimum = spike_min_requests();
    let mut per_token: BTreeMap<i64, TokenBucket> = BTreeMap::new();
    let mut recent: BTreeMap<i64, i64> = BTreeMap::new();

    for record in records {
        let entry = per_token.entry(record.token_id).or_insert_with(|| TokenBucket {
            name: format!("token-{}", record.token_id),
            actor: record.actor.clone(),
            organization_id: record.organization_id,
            requests: 0,
            clients: BTreeMap::new(),
        });
        if record.period_start.as_second() >= recent_since.as_second() {
            *recent.entry(record.token_id).or_default() += record.requests;
        } else {
            entry.requests += record.requests;
        }
    }

    let mut spikes = Vec::new();
    for (token_id, bucket) in &mut per_token {
        let requests_24h = recent.get(token_id).copied().unwrap_or(0);
        let baseline_daily = bucket.requests as f64 / 7.0;
        if !is_spike(requests_24h, baseline_daily, factor, minimum) {
            continue;
        }
        if let Ok(Some(token)) = ApiToken::query().filter(ApiToken::id.eq(*token_id)).first().await {
            bucket.name = token.name;
        }
        spikes.push(ApiUsageSpike {
            token_id: *token_id,
            token_name: bucket.name.clone(),
            actor: bucket.actor.clone(),
            organization_id: bucket.organization_id,
            requests_24h,
            baseline_daily,
            factor: requests_24h as f64 / baseline_daily.max(1.0),
        });
    }
    spikes.sort_by_key(|spike| std::cmp::Reverse(spike.requests_24h));

    Ok(spikes)
}

/// Notify organizations whose tokens spiked, at most once per 24 hours.
pub async fn send_spike_alerts() -> Result<usize, String> {
    let spikes = spikes().await?;
    if spikes.is_empty() {
        return Ok(0);
    }

    let mut by_organization: BTreeMap<i64, Vec<ApiUsageSpike>> = BTreeMap::new();
    for spike in spikes {
        if let Some(organization) = spike.organization_id {
            by_organization.entry(organization).or_default().push(spike);
        }
    }

    let cutoff: laravel::time::Timestamp = laravel::now().minus(24.hours()).into();
    let mut sent = 0;

    for (organization_id, spikes) in by_organization {
        let Some(organization) = crate::models::Organization::query()
            .filter(crate::models::Organization::id.eq(organization_id))
            .first()
            .await
            .map_err(|error| error.to_string())?
        else {
            continue;
        };
        let Some(url) = organization
            .notification_url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
        else {
            continue;
        };
        let already = AuditLog::query()
            .filter(AuditLog::action.eq("api_usage.spike_sent".to_string()))
            .filter(AuditLog::subject_id.eq(organization.slug.clone()))
            .filter(AuditLog::created_at.gt(cutoff))
            .first()
            .await
            .map_err(|error| error.to_string())?
            .is_some();
        if already {
            continue;
        }

        let payload = serde_json::json!({
            "event": "api_usage.spike",
            "organization": { "id": organization.id, "slug": organization.slug },
            "window_hours": 24,
            "spikes": spikes.iter().take(10).collect::<Vec<_>>(),
        });
        let delivery = crate::services::notifications::application_event(
            url,
            crate::services::approvals::organization_webhook_secret(&organization).as_deref(),
            &organization.slug,
            "api_usage.spike",
            payload,
        )
        .await;

        match delivery {
            Some(delivery) if delivery.status == "delivered" => {
                crate::services::audit::record(
                    "api_usage.spike_sent",
                    "organization",
                    &organization.slug,
                    serde_json::json!({
                        "spikes": spikes.len(),
                        "attempts": delivery.attempts,
                        "delivery_id": delivery.id,
                    }),
                )
                .await;
                sent += 1;
            }
            Some(delivery) => {
                crate::services::audit::record(
                    "api_usage.spike_failed",
                    "organization",
                    &organization.slug,
                    serde_json::json!({
                        "attempts": delivery.attempts,
                        "delivery_id": delivery.id,
                        "error": delivery.error,
                    }),
                )
                .await;
            }
            None => {
                crate::services::audit::record(
                    "api_usage.spike_failed",
                    "organization",
                    &organization.slug,
                    serde_json::json!({ "error": "delivery was not recorded" }),
                )
                .await;
            }
        }
    }

    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use laravel::time::Timestamp;

    #[test]
    fn buckets_floor_to_the_hour() {
        let now = Timestamp::from_second(1_700_000_000).expect("valid timestamp");
        let bucket = period_start(now);

        assert_eq!(bucket.as_second(), 1_700_000_000 - 1_700_000_000 % 3_600);
        assert_eq!(bucket.as_second() % 3_600, 0);
        assert!(bucket.as_second() <= now.as_second());
    }

    #[test]
    fn days_start_at_utc_midnight() {
        let timestamp = Timestamp::from_second(1_700_003_456).expect("valid timestamp");

        assert_eq!(day_start(&timestamp), 1_700_000_000 - 1_700_000_000 % 86_400);
        assert_eq!(day_start(&timestamp) % 86_400, 0);
    }

    #[test]
    fn clients_fall_back_to_unknown() {
        assert_eq!(client_label(None), UNKNOWN_CLIENT);
        assert_eq!(client_label(Some("   ")), UNKNOWN_CLIENT);
        assert_eq!(client_label(Some("stratus-cli/1.0.0")), "stratus-cli/1.0.0");
    }

    #[test]
    fn spikes_need_volume_and_a_baseline() {
        assert!(is_spike(100, 10.0, 3.0, 50));
        assert!(!is_spike(100, 40.0, 3.0, 50));
        assert!(!is_spike(10, 1.0, 3.0, 50));
        assert!(!is_spike(100, 0.0, 3.0, 50));
        assert!(
            is_spike(100, 10.0, 3.0, 0),
            "zero floor only comes from a bad env value"
        );
    }

    #[test]
    fn cost_and_share_are_integer_safe() {
        assert_eq!(cost_micros(0, 500), 0);
        assert_eq!(cost_micros(1_000, 500), 500);
        assert_eq!(cost_micros(2_500, 500), 1_250);
        assert_eq!(cost_micros(-4, 500), 0);
        assert_eq!(share(0, 0), 0.0);
        assert_eq!(share(1, 4), 0.25);
    }
}
