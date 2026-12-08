//! Public deploy hooks.
//!
//! A hook is a token that lets an external CI system start a deployment
//! without an API token. It deploys the environment's configured branch and
//! runs the same guards as the authenticated deploy endpoint.

use laravel::model::create;
use rand::Rng;
use serde_json::{Value, json};

use crate::models::{DeployHook, Environment};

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
        }),
        None => json!({ "enabled": false, "url": null }),
    }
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
    })
    .await
    .map_err(|error| error.to_string())?;

    crate::services::audit::record(
        "deployment.hook_rotated",
        "environment",
        &environment.slug,
        json!({ "url": hook_url(&hook.token) }),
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
    use super::{hook_url, new_token};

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
}
