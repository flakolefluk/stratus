//! Re-seal secrets at rest with the current key.
//!
//! Three surfaces hold sealed values: staged settings in Postgres, sensitive
//! `env` values in the `Environment` CR, and deployment config snapshots. This
//! pass seals plaintext values, moves values sealed with a previous key
//! forward, and leaves values already on the current key untouched, so it can
//! run repeatedly. Set the new key as `STRATUS_SECRET_KEY` and the retired one
//! in `STRATUS_SECRET_KEY_PREVIOUS`, run the pass, then drop the previous key.

use std::collections::BTreeMap;

use laravel::model::update;
use serde_json::{Map, Value, json};

use crate::models::{Deployment, Environment};
use crate::services::environments::EnvironmentTarget;
use crate::services::{application_export::sensitive_key, snapshots};

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

/// Values a pass would change, plus the ones no configured key opens.
#[derive(Default)]
struct Resealed {
    values: Map<String, Value>,
    changed: usize,
    unopenable: Vec<String>,
}

fn reseal_env(env: &Map<String, Value>) -> Resealed {
    let mut result = Resealed::default();

    for (key, value) in env {
        let Some(text) = value.as_str() else {
            result.values.insert(key.clone(), value.clone());
            continue;
        };
        // Non-sensitive plaintext is left readable; sealed values rotate even
        // under a non-sensitive key.
        if !sensitive_key(key) && !text.starts_with(stratus_secrets::PREFIX) {
            result.values.insert(key.clone(), value.clone());
            continue;
        }

        match stratus_secrets::reseal(text) {
            Some(sealed) => {
                if sealed != text {
                    result.changed += 1;
                }
                result.values.insert(key.clone(), Value::String(sealed));
            }
            None => {
                result.unopenable.push(key.clone());
                result.values.insert(key.clone(), value.clone());
            }
        }
    }

    result
}

fn reseal_pending(settings: &Map<String, Value>) -> (Option<Value>, usize, Vec<String>) {
    let Some(pending) = settings.get("pending").and_then(Value::as_object) else {
        return (None, 0, Vec::new());
    };
    let Some(env) = pending.get("env").and_then(Value::as_object) else {
        return (None, 0, Vec::new());
    };

    let resealed = reseal_env(env);
    if resealed.changed == 0 {
        return (None, 0, resealed.unopenable);
    }

    let mut pending = pending.clone();
    pending.insert("env".to_string(), Value::Object(resealed.values));

    (Some(Value::Object(pending)), resealed.changed, resealed.unopenable)
}

/// Seal plaintext sensitive values, move previous-key values to the current
/// key, and re-seal every surface. With `dry_run`, report what would change
/// without writing.
pub async fn reseal_all(dry_run: bool) -> Result<Value, String> {
    let mut environments = 0;
    let mut settings_values = 0;
    let mut cr_values = 0;
    let mut snapshot_values = 0;
    let mut unopenable: Vec<String> = Vec::new();

    for environment in Environment::query().get().await.map_err(|error| error.to_string())? {
        environments += 1;
        let Some(raw) = environment.settings.as_deref() else {
            continue;
        };
        let Ok(settings) = serde_json::from_str::<Map<String, Value>>(raw) else {
            continue;
        };

        let (pending, changed, bad) = reseal_pending(&settings);
        settings_values += changed;
        unopenable.extend(
            bad.into_iter()
                .map(|key| format!("{}/settings/{key}", environment.slug)),
        );

        if let Some(pending) = pending
            && !dry_run
        {
            let mut settings = settings.clone();
            settings.insert("pending".to_string(), pending);
            let mut environment = environment.clone();
            update!(environment {
                settings: Some(Value::Object(settings).to_string())
            })
            .await
            .map_err(|error| error.to_string())?;
        }
    }

    let target = EnvironmentTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    for name in target.names().await? {
        let spec = target.spec(&name).await.unwrap_or_else(|_| json!({}));
        let Some(env) = spec.get("env").and_then(Value::as_object) else {
            continue;
        };

        let resealed = reseal_env(env);
        cr_values += resealed.changed;
        unopenable.extend(resealed.unopenable.into_iter().map(|key| format!("{name}/cr/{key}")));

        if !dry_run && resealed.changed > 0 {
            let changed = resealed
                .values
                .iter()
                .filter(|(key, value)| env.get(*key) != Some(*value))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect::<BTreeMap<_, _>>();
            target
                .update(&name, json!({ "env": changed }))
                .await
                .map_err(|error| error.to_string())?;
        }
    }

    for deployment in Deployment::query().get().await.map_err(|error| error.to_string())? {
        let Some(config) = deployment.config.as_deref() else {
            continue;
        };
        match snapshots::reseal(config) {
            Some(resealed) => {
                if resealed == config {
                    continue;
                }
                snapshot_values += 1;
                if !dry_run {
                    let mut deployment = deployment.clone();
                    update!(deployment { config: Some(resealed) })
                        .await
                        .map_err(|error| error.to_string())?;
                }
            }
            None => unopenable.push(format!("deployment/{}/config", deployment.id)),
        }
    }

    let report = json!({
        "dry_run": dry_run,
        "environments": environments,
        "settings_values": settings_values,
        "cr_values": cr_values,
        "snapshot_values": snapshot_values,
        "unopenable": unopenable,
    });

    if !dry_run {
        crate::services::audit::record("secrets.resealed", "secrets", "all", report.clone()).await;
    }

    Ok(report)
}
