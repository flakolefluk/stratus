//! Public deploy hooks.
//!
//! A hook is a token that lets an external CI system start a deployment
//! without an API token. It deploys the environment's configured branch and
//! runs the same guards as the authenticated deploy endpoint.

use laravel::model::{create, update};
use rand::Rng;
use serde_json::{Value, json};

use crate::models::{DeployHook, Environment};

/// Requests a hook may trigger per minute unless configured otherwise.
pub const DEFAULT_RATE_LIMIT_PER_MINUTE: i64 = 10;
const WINDOW_SECONDS: i64 = 60;

fn new_token() -> String {
    let random: String = rand::rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .take(40)
        .map(char::from)
        .collect();

    format!("deploy_{random}")
}

fn base_url() -> String {
    std::env::var("STRATUS_CONTROL_PLANE_URL")
        .or_else(|_| std::env::var("APP_URL"))
        .unwrap_or_else(|_| "http://127.0.0.1:8000".to_string())
        .trim_end_matches('/')
        .to_string()
}

pub fn hook_url(token: &str) -> String {
    format!("{}/api/webhooks/deploy/{token}", base_url())
}

fn response(hook: Option<&DeployHook>) -> Value {
    match hook {
        Some(hook) => json!({
            "enabled": true,
            "url": hook_url(&hook.token),
            "created_at": hook.created_at,
            "rate_limit_per_minute": rate_limit_per_minute(),
        }),
        None => json!({ "enabled": false, "url": null }),
    }
}

/// Requests per minute allowed for one hook; `STRATUS_DEPLOY_HOOK_RATE_LIMIT`.
pub fn rate_limit_per_minute() -> i64 {
    std::env::var("STRATUS_DEPLOY_HOOK_RATE_LIMIT")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|limit| *limit > 0)
        .unwrap_or(DEFAULT_RATE_LIMIT_PER_MINUTE)
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// Advance the fixed window and return `(start, count, retry_after)`.
///
/// `retry_after` is set only when this request is refused, so the caller can
/// answer 429 with `Retry-After` without a second clock read.
fn take_slot(now: i64, started_at: Option<i64>, count: i32, limit: i64) -> (i64, i32, Option<i64>) {
    let (start, used) = match started_at {
        Some(start) if now.saturating_sub(start) < WINDOW_SECONDS => (start, count.max(0)),
        _ => (now, 0),
    };

    if i64::from(used) >= limit {
        let retry_after = (WINDOW_SECONDS - now.saturating_sub(start)).clamp(1, WINDOW_SECONDS);
        return (start, used, Some(retry_after));
    }

    (start, used + 1, None)
}

/// What a hook token's request may do.
pub enum HookConsumption {
    Allowed {
        environment: Box<Environment>,
        limit: i64,
        remaining: i64,
    },
    RateLimited {
        retry_after: i64,
    },
    Unknown,
}

/// Resolve a token and spend one request from its window.
///
/// Every request with a valid token counts, including ones refused later by
/// quotas or the deploy lock: the point is to stop a runaway CI loop.
pub async fn consume(token: &str) -> Result<HookConsumption, String> {
    let hook = DeployHook::query()
        .filter(DeployHook::token.eq(token.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?;

    let Some(mut hook) = hook else {
        return Ok(HookConsumption::Unknown);
    };

    let environment_id = hook.environment_id;
    let limit = rate_limit_per_minute();
    let (start, count, refused) = take_slot(unix_now(), hook.window_started_at, hook.window_count, limit);

    update!(hook {
        window_started_at: Some(start),
        window_count: count
    })
    .await
    .map_err(|error| error.to_string())?;

    if let Some(retry_after) = refused {
        return Ok(HookConsumption::RateLimited { retry_after });
    }

    let environment = Environment::find_or_fail(environment_id)
        .await
        .map_err(|error| error.to_string())?;

    Ok(HookConsumption::Allowed {
        environment: Box::new(environment),
        limit,
        remaining: (limit - i64::from(count)).max(0),
    })
}

pub async fn status(environment: &Environment) -> Result<Value, String> {
    let hook = DeployHook::query()
        .filter(DeployHook::environment_id.eq(environment.id))
        .first()
        .await
        .map_err(|error| error.to_string())?;

    Ok(response(hook.as_ref()))
}

/// Create the hook, or replace the existing token.
pub async fn rotate(environment: &Environment) -> Result<Value, String> {
    DeployHook::query()
        .filter(DeployHook::environment_id.eq(environment.id))
        .delete()
        .await
        .map_err(|error| error.to_string())?;

    let hook = create!(DeployHook {
        environment_id: environment.id,
        token: new_token(),
        window_started_at: None,
        window_count: 0,
    })
    .await
    .map_err(|error| error.to_string())?;

    crate::services::audit::record(
        "deployment.hook_rotated",
        "environment",
        &environment.slug,
        rotation_audit_metadata(),
    )
    .await;

    Ok(response(Some(&hook)))
}

pub async fn revoke(environment: &Environment) -> Result<Value, String> {
    DeployHook::query()
        .filter(DeployHook::environment_id.eq(environment.id))
        .delete()
        .await
        .map_err(|error| error.to_string())?;

    crate::services::audit::record("deployment.hook_revoked", "environment", &environment.slug, json!({})).await;

    Ok(response(None))
}


/// Audit metadata for a hook rotation. The hook URL contains the bearer
/// credential, so it is returned to the caller but never written to the log.
fn rotation_audit_metadata() -> Value {
    json!({ "rate_limit_per_minute": rate_limit_per_minute() })
}

/// Resolve a hook token to its environment.
pub async fn environment_for_token(token: &str) -> Result<Option<Environment>, String> {
    let hook = DeployHook::query()
        .filter(DeployHook::token.eq(token.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?;

    let Some(hook) = hook else {
        return Ok(None);
    };

    match Environment::find_or_fail(hook.environment_id).await {
        Ok(environment) => Ok(Some(environment)),
        Err(error) => Err(error.to_string()),
    }
}

/// Delete every hook for an environment (used when the environment is deleted).
pub async fn delete_for(environment_id: i64) -> Result<(), String> {
    DeployHook::query()
        .filter(DeployHook::environment_id.eq(environment_id))
        .delete()
        .await
        .map_err(|error| error.to_string())?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{hook_url, new_token, rotation_audit_metadata, take_slot};

    #[test]
    fn rotation_audit_metadata_never_contains_the_hook_token() {
        let metadata = rotation_audit_metadata().to_string();

        assert!(!metadata.contains("deploy_"));
        assert!(!metadata.contains("/api/webhooks/deploy/"));
    }

    #[test]
    fn generates_a_prefixed_token() {
        let token = new_token();

        assert!(token.starts_with("deploy_"));
        assert_eq!(token.len(), "deploy_".len() + 40);
        assert_ne!(token, new_token());
    }

    #[test]
    fn builds_the_public_hook_url() {
        assert!(hook_url("deploy_abc").ends_with("/api/webhooks/deploy/deploy_abc"));
    }

    #[test]
    fn opens_a_window_on_the_first_request() {
        assert_eq!(take_slot(1_000, None, 0, 10), (1_000, 1, None));
    }

    #[test]
    fn counts_requests_inside_the_window() {
        assert_eq!(take_slot(1_030, Some(1_000), 3, 10), (1_000, 4, None));
        // The last allowed request fills the window.
        assert_eq!(take_slot(1_059, Some(1_000), 9, 10), (1_000, 10, None));
    }

    #[test]
    fn refuses_at_the_limit_with_a_retry_hint() {
        let (start, count, retry) = take_slot(1_020, Some(1_000), 10, 10);
        assert_eq!((start, count), (1_000, 10));
        assert_eq!(retry, Some(40));

        // Never zero, even at the very end of the window.
        assert_eq!(take_slot(1_059, Some(1_000), 10, 2).2, Some(1));
    }

    #[test]
    fn resets_after_the_window() {
        assert_eq!(take_slot(1_060, Some(1_000), 10, 10), (1_060, 1, None));
    }

    #[test]
    fn ignores_a_negative_count() {
        assert_eq!(take_slot(1_010, Some(1_000), -4, 10), (1_000, 1, None));
    }
}
