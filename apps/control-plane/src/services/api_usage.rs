//! API request attribution per token and client.
//!
//! Every admitted bearer-token request increments an hourly bucket keyed by
//! token, client, and actor. Reports roll the buckets up so agent fleets can
//! be compared and charged without reading the audit log.

use std::collections::BTreeMap;

use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{ApiToken, ApiUsageRecord};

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

/// Count one admitted request. Failures are ignored: metering must never fail
/// the request it measures.
pub async fn record(token: &ApiToken, client: Option<&str>) {
    if !metering_enabled() {
        return;
    }

    let client = client_label(client);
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
                organization_id: token.organization_id,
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
) -> Result<ApiUsageReport, String> {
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
    fn clients_fall_back_to_unknown() {
        assert_eq!(client_label(None), UNKNOWN_CLIENT);
        assert_eq!(client_label(Some("   ")), UNKNOWN_CLIENT);
        assert_eq!(client_label(Some("stratus-cli/1.0.0")), "stratus-cli/1.0.0");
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
