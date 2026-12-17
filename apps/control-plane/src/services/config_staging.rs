//! Staged configuration: changes are recorded until the next deployment.
//!
//! The deployed environment is the commit point (`docs/00` §6.5): a variable
//! edit marks the environment as changed and the deploy applies it together
//! with the new image. The pending patch lives in `environments.settings`
//! under `pending`, shaped like a JSON merge patch over the CR spec, so the
//! same helper can carry other settings later.

use std::collections::{BTreeMap, BTreeSet};

use laravel::model::update;
use serde_json::{Map, Value, json};

use crate::models::Environment;

const PENDING: &str = "pending";

/// Spec keys that a release captures and a rollback restores.
pub const CONFIG_KEYS: &[&str] = &[
    "env",
    "resources",
    "scheduler",
    "schedulerCommand",
    "deployCommand",
    "postDeployCommand",
    "awakeStartUtc",
    "awakeEndUtc",
    "healthPath",
    "healthInitialDelaySeconds",
    "healthPeriodSeconds",
    "cpuRequest",
    "cpuLimit",
    "memoryRequest",
    "memoryLimit",
];

/// The configuration subset of an applied spec, for a deployment snapshot.
pub fn config_from_spec(spec: &Value) -> Value {
    let mut config = Map::new();
    for key in CONFIG_KEYS {
        if let Some(value) = spec.get(*key) {
            config.insert((*key).to_string(), value.clone());
        }
    }

    Value::Object(config)
}

fn settings(environment: &Environment) -> Map<String, Value> {
    environment
        .settings
        .as_deref()
        .and_then(|settings| serde_json::from_str::<Value>(settings).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

/// The pending merge patch; `{}` when everything is applied.
pub fn pending(environment: &Environment) -> Value {
    settings(environment).get(PENDING).cloned().unwrap_or_else(|| json!({}))
}

/// Variable changes as `key -> Some(value)` (set) or `key -> None` (remove).
pub fn pending_env(environment: &Environment) -> BTreeMap<String, Option<String>> {
    let pending = pending(environment);
    let Some(env) = pending.get("env").and_then(Value::as_object) else {
        return BTreeMap::new();
    };

    env.iter()
        .map(|(key, value)| {
            let value = value.as_str().map(crate::services::secrets_at_rest::open_value);
            (key.clone(), value)
        })
        .collect()
}

/// Stage variable changes. A change equal to the applied value is dropped from
/// the patch so "edit then revert" leaves no pending work.
pub fn stage(pending: Value, applied: &BTreeMap<String, String>, changes: &BTreeMap<String, Option<String>>) -> Value {
    let mut patch = pending.as_object().cloned().unwrap_or_default();
    let mut env = patch.get("env").and_then(Value::as_object).cloned().unwrap_or_default();

    for (key, change) in changes {
        let unchanged = match change {
            Some(value) => applied.get(key) == Some(value),
            None => !applied.contains_key(key),
        };
        if unchanged {
            env.remove(key);
        } else {
            env.insert(key.clone(), change.as_deref().map_or(Value::Null, |value| json!(value)));
        }
    }

    if env.is_empty() {
        patch.remove("env");
    } else {
        patch.insert("env".to_string(), Value::Object(env));
    }

    Value::Object(patch)
}

/// Split changes into sensitive and plain keys.
pub fn split_changes(
    changes: &BTreeMap<String, Option<String>>,
) -> (BTreeMap<String, Option<String>>, BTreeMap<String, Option<String>>) {
    let mut secrets = BTreeMap::new();
    let mut plain = BTreeMap::new();

    for (key, change) in changes {
        if crate::services::application_export::sensitive_key(key) {
            secrets.insert(key.clone(), change.clone());
        } else {
            plain.insert(key.clone(), change.clone());
        }
    }

    (secrets, plain)
}

/// Changes that move every sensitive spec value into the Secret.
pub fn promote_changes(variables: &BTreeMap<String, String>) -> BTreeMap<String, Option<String>> {
    variables
        .keys()
        .filter(|key| crate::services::application_export::sensitive_key(key))
        .map(|key| (key.clone(), None))
        .collect()
}

/// Names of secret keys whose new values are already in the Secret and will be
/// picked up by the next rollout (values never enter the database).
pub fn pending_secrets(pending: &Value) -> BTreeSet<String> {
    pending
        .get("secrets")
        .and_then(Value::as_object)
        .map(|secrets| secrets.keys().cloned().collect())
        .unwrap_or_default()
}

/// Mark secret keys as staged; only names are stored.
pub fn stage_secrets(pending: Value, keys: &BTreeMap<String, bool>) -> Value {
    let mut object = pending.as_object().cloned().unwrap_or_default();
    let mut secrets = object
        .get("secrets")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    for (key, staged) in keys {
        if *staged {
            secrets.insert(key.clone(), json!(true));
        } else {
            secrets.remove(key);
        }
    }

    if secrets.is_empty() {
        object.remove("secrets");
    } else {
        object.insert("secrets".to_string(), Value::Object(secrets));
    }

    Value::Object(object)
}

pub async fn stage_secret_keys(environment: &Environment, keys: &BTreeMap<String, bool>) -> Result<Value, String> {
    let environment = reload(environment).await?;
    let pending = stage_secrets(pending(&environment), keys);
    save(&environment, pending.clone()).await?;

    Ok(pending)
}

/// Applied variables with pending edits applied, for display.
pub fn effective_env(applied: &BTreeMap<String, String>, pending: &Value) -> BTreeMap<String, String> {
    let mut variables = applied.clone();
    let pending = crate::services::secrets_at_rest::open_pending(pending);
    if let Some(env) = pending.get("env").and_then(Value::as_object) {
        for (key, value) in env {
            match value.as_str() {
                Some(value) => {
                    variables.insert(key.clone(), value.to_string());
                }
                None => {
                    variables.remove(key);
                }
            };
        }
    }

    variables
}

/// Hosts after staged domain edits are applied.
pub fn effective_hosts(applied: &[String], pending: &Value) -> Vec<String> {
    pending
        .get("hosts")
        .and_then(Value::as_array)
        .map(|hosts| {
            hosts
                .iter()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_else(|| applied.to_vec())
}

pub fn is_empty(pending: &Value) -> bool {
    pending.as_object().is_none_or(|object| object.is_empty())
}

/// Counts for a "N pending changes" badge.
pub fn summary(pending: &Value) -> Value {
    let mut total = 0;
    let mut changes = Vec::new();
    for (section, patch) in pending.as_object().into_iter().flatten() {
        let count = match patch {
            Value::Object(map) => map.len(),
            _ => 1,
        };
        total += count;
        changes.push(json!({ "section": section, "changes": count }));
    }

    json!({ "total": total, "changed": total > 0, "sections": changes })
}

/// Stage the environment's complete host list for the next deployment.
pub async fn stage_hosts(environment: &Environment, hosts: Vec<String>) -> Result<Value, String> {
    let environment = reload(environment).await?;
    let mut patch = pending(&environment).as_object().cloned().unwrap_or_default();
    patch.insert("hosts".to_string(), json!(hosts));
    let pending = Value::Object(patch);
    save(&environment, pending.clone()).await?;

    Ok(pending)
}

/// Drop a staged host list after a deployment applied it.
pub async fn clear_hosts(slug: &str) -> Result<(), String> {
    let Some(environment) = Environment::query()
        .filter(Environment::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(());
    };

    let mut patch = pending(&environment).as_object().cloned().unwrap_or_default();
    if patch.remove("hosts").is_some() {
        save(&environment, Value::Object(patch)).await?;
    }

    Ok(())
}

/// A fresh row: callers may hold a model whose `settings` predates another
/// staging write in the same request.
async fn reload(environment: &Environment) -> Result<Environment, String> {
    Environment::find_or_fail(environment.id)
        .await
        .map_err(|error| error.to_string())
}

async fn save(environment: &Environment, pending: Value) -> Result<(), String> {
    let mut settings = settings(environment);
    if is_empty(&pending) {
        settings.remove(PENDING);
    } else {
        // Sensitive values are sealed before they reach Postgres; callers keep
        // the plaintext patch for the response they are building.
        let mut stored = pending;
        if let Some(object) = stored.as_object_mut()
            && let Some(env) = object.get("env").cloned()
        {
            object.insert(
                "env".to_string(),
                crate::services::secrets_at_rest::seal_pending_env(&env),
            );
        }
        settings.insert(PENDING.to_string(), stored);
    }

    let mut environment = environment.clone();
    update!(environment {
        settings: Some(Value::Object(settings).to_string())
    })
    .await
    .map_err(|error| error.to_string())?;

    Ok(())
}

pub async fn stage_env(
    environment: &Environment,
    applied: &BTreeMap<String, String>,
    changes: &BTreeMap<String, Option<String>>,
) -> Result<Value, String> {
    let environment = reload(environment).await?;
    let pending = stage(pending(&environment), applied, changes);
    save(&environment, pending.clone()).await?;

    Ok(pending)
}

/// Merge a spec-level patch into pending, dropping values that already match
/// the applied spec so "change then revert" leaves nothing behind.
pub fn merge_spec(pending: Value, applied_spec: &Value, patch: &Map<String, Value>) -> Value {
    let mut object = pending.as_object().cloned().unwrap_or_default();

    for (key, value) in patch {
        let unchanged = if value.is_null() {
            applied_spec.get(key).is_none()
        } else {
            applied_spec.get(key) == Some(value)
        };

        if unchanged {
            object.remove(key);
        } else {
            object.insert(key.clone(), value.clone());
        }
    }

    Value::Object(object)
}

/// Stage a spec-level merge patch (resources, commands, probes, sizing).
pub async fn stage_spec(
    environment: &Environment,
    applied_spec: &Value,
    patch: &Map<String, Value>,
) -> Result<Value, String> {
    let environment = reload(environment).await?;
    let pending = merge_spec(pending(&environment), applied_spec, patch);
    save(&environment, pending.clone()).await?;

    Ok(pending)
}

/// Replace the pending patch wholesale, used by a rollback to restore a
/// release's snapshot.
pub async fn replace(environment: &Environment, pending: Value) -> Result<(), String> {
    let environment = reload(environment).await?;
    save(&environment, pending).await
}

pub async fn clear(environment: &Environment) -> Result<(), String> {
    let environment = reload(environment).await?;
    save(&environment, json!({})).await
}

/// Clear the patch only if it still matches what a deployment applied, so an
/// edit made during the rollout is not lost.
pub async fn clear_if_applied(slug: &str, applied: &Value) -> Result<(), String> {
    let Some(environment) = Environment::query()
        .filter(Environment::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(());
    };

    if pending(&environment) == *applied {
        clear(&environment).await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{effective_env, effective_hosts, merge_spec, split_changes, stage, stage_secrets, summary};
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    fn applied() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("OLD".to_string(), "1".to_string()),
        ])
    }

    #[test]
    fn effective_env_applies_staged_sets_and_removals() {
        let env = effective_env(
            &applied(),
            &json!({ "env": { "COMPOSER_AUTH": "{\"bearer\":{}}", "OLD": null } }),
        );
        assert_eq!(env.get("COMPOSER_AUTH").map(String::as_str), Some("{\"bearer\":{}}"));
        assert_eq!(env.get("APP_ENV").map(String::as_str), Some("production"));
        assert!(!env.contains_key("OLD"));
    }

    #[test]
    fn staged_hosts_override_the_applied_list() {
        let applied = vec!["app.local".to_string()];
        assert_eq!(effective_hosts(&applied, &json!({})), applied);
        assert_eq!(
            effective_hosts(&applied, &json!({ "hosts": ["app.local", "new.local"] })),
            vec!["app.local".to_string(), "new.local".to_string()]
        );
    }

    #[test]
    fn stages_a_new_value() {
        let patch = stage(
            json!({}),
            &applied(),
            &BTreeMap::from([("APP_ENV".to_string(), Some("staging".to_string()))]),
        );
        assert_eq!(patch, json!({ "env": { "APP_ENV": "staging" } }));
    }

    #[test]
    fn dropping_a_change_leaves_nothing_pending() {
        let patch = stage(
            json!({ "env": { "APP_ENV": "staging" } }),
            &applied(),
            &BTreeMap::from([("APP_ENV".to_string(), Some("production".to_string()))]),
        );
        assert_eq!(patch, json!({}));
    }

    #[test]
    fn stages_a_removal_even_after_adding_it() {
        let added = stage(
            json!({}),
            &applied(),
            &BTreeMap::from([("NEW".to_string(), Some("x".to_string()))]),
        );
        assert_eq!(added, json!({ "env": { "NEW": "x" } }));

        let removed = stage(added, &applied(), &BTreeMap::from([("NEW".to_string(), None)]));
        assert_eq!(removed, json!({}));

        let removed_applied = stage(json!({}), &applied(), &BTreeMap::from([("OLD".to_string(), None)]));
        assert_eq!(removed_applied, json!({ "env": { "OLD": null } }));
    }

    #[test]
    fn removes_a_no_op_removal() {
        let patch = stage(json!({}), &applied(), &BTreeMap::from([("MISSING".to_string(), None)]));
        assert_eq!(patch, json!({}));
    }

    #[test]
    fn promotes_only_sensitive_values() {
        let variables = BTreeMap::from([
            ("APP_KEY".to_string(), "base64:x".to_string()),
            ("APP_ENV".to_string(), "production".to_string()),
        ]);
        let changes = super::promote_changes(&variables);

        assert_eq!(changes.keys().cloned().collect::<Vec<_>>(), vec!["APP_KEY"]);
        assert_eq!(changes.get("APP_KEY"), Some(&None));
    }

    #[test]
    fn splits_sensitive_changes() {
        let changes = BTreeMap::from([
            ("APP_KEY".to_string(), Some("base64:x".to_string())),
            ("APP_ENV".to_string(), Some("staging".to_string())),
            ("DB_PASSWORD".to_string(), None),
        ]);
        let (secrets, plain) = split_changes(&changes);

        assert_eq!(
            secrets.keys().cloned().collect::<Vec<_>>(),
            vec!["APP_KEY", "DB_PASSWORD"]
        );
        assert_eq!(plain.keys().cloned().collect::<Vec<_>>(), vec!["APP_ENV"]);
    }

    #[test]
    fn stages_secret_names_without_values() {
        let pending = stage_secrets(
            json!({ "env": { "APP_ENV": "staging" } }),
            &BTreeMap::from([("APP_KEY".to_string(), true)]),
        );
        assert_eq!(
            pending,
            json!({ "env": { "APP_ENV": "staging" }, "secrets": { "APP_KEY": true } })
        );

        let cleared = stage_secrets(pending, &BTreeMap::from([("APP_KEY".to_string(), false)]));
        assert_eq!(cleared, json!({ "env": { "APP_ENV": "staging" } }));
    }

    #[test]
    fn merges_pending_values_for_display() {
        let variables = effective_env(
            &applied(),
            &json!({ "env": { "APP_ENV": "staging", "OLD": null, "NEW": "x" } }),
        );
        assert_eq!(variables.get("APP_ENV").map(String::as_str), Some("staging"));
        assert!(!variables.contains_key("OLD"));
        assert_eq!(variables.get("NEW").map(String::as_str), Some("x"));
    }

    #[test]
    fn stages_spec_keys_and_drops_no_ops() {
        let applied = json!({ "healthPath": "/up", "cpuLimit": "1" });
        let patch = serde_json::Map::from_iter([
            ("healthPath".to_string(), json!("/health")),
            ("cpuLimit".to_string(), json!("1")),
            ("memoryLimit".to_string(), json!("512Mi")),
            ("deployCommand".to_string(), Value::Null),
        ]);

        assert_eq!(
            merge_spec(json!({}), &applied, &patch),
            json!({ "healthPath": "/health", "memoryLimit": "512Mi" })
        );
    }

    #[test]
    fn reverting_a_spec_value_clears_it() {
        let applied = json!({ "healthPath": "/up" });
        let patch = serde_json::Map::from_iter([("healthPath".to_string(), json!("/up"))]);

        assert_eq!(
            merge_spec(json!({ "healthPath": "/health" }), &applied, &patch),
            json!({})
        );
    }

    #[test]
    fn summarizes_pending_sections() {
        assert_eq!(
            summary(&json!({})),
            json!({ "total": 0, "changed": false, "sections": [] })
        );
        assert_eq!(
            summary(&json!({ "env": { "A": "1", "B": null }, "healthPeriodSeconds": 5 })),
            json!({
                "total": 3,
                "changed": true,
                "sections": [
                    { "section": "env", "changes": 2 },
                    { "section": "healthPeriodSeconds", "changes": 1 },
                ],
            })
        );
    }
}
