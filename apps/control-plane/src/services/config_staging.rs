//! Staged configuration: changes are recorded until the next deployment.
//!
//! The deployed environment is the commit point (`docs/00` §6.5): a variable
//! edit marks the environment as changed and the deploy applies it together
//! with the new image. The pending patch lives in `environments.settings`
//! under `pending`, shaped like a JSON merge patch over the CR spec, so the
//! same helper can carry other settings later.

use std::collections::BTreeMap;

use laravel::model::update;
use serde_json::{Map, Value, json};

use crate::models::Environment;

const PENDING: &str = "pending";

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
        .map(|(key, value)| (key.clone(), value.as_str().map(ToString::to_string)))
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

/// Applied variables with pending edits applied, for display.
pub fn effective_env(applied: &BTreeMap<String, String>, pending: &Value) -> BTreeMap<String, String> {
    let mut variables = applied.clone();
    if let Some(env) = pending.get("env").and_then(Value::as_object) {
        for (key, value) in env {
            match value.as_str() {
                Some(value) => variables.insert(key.clone(), value.to_string()),
                None => variables.remove(key),
            };
        }
    }

    variables
}

pub fn is_empty(pending: &Value) -> bool {
    pending.as_object().is_none_or(|object| object.is_empty())
}

/// Counts for a "N pending changes" badge.
pub fn summary(pending: &Value) -> Value {
    let mut total = 0;
    let mut changes = Vec::new();
    for (section, patch) in pending.as_object().into_iter().flatten() {
        let count = patch.as_object().map(serde_json::Map::len).unwrap_or(0);
        total += count;
        if count > 0 {
            changes.push(json!({ "section": section, "changes": count }));
        }
    }

    json!({ "total": total, "changed": total > 0, "sections": changes })
}

async fn save(environment: &Environment, pending: Value) -> Result<(), String> {
    let mut settings = settings(environment);
    if is_empty(&pending) {
        settings.remove(PENDING);
    } else {
        settings.insert(PENDING.to_string(), pending);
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
    let pending = stage(pending(environment), applied, changes);
    save(environment, pending.clone()).await?;

    Ok(pending)
}

pub async fn clear(environment: &Environment) -> Result<(), String> {
    save(environment, json!({})).await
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
    use super::{effective_env, stage, summary};
    use serde_json::json;
    use std::collections::BTreeMap;

    fn applied() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("OLD".to_string(), "1".to_string()),
        ])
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
    fn summarizes_pending_sections() {
        assert_eq!(
            summary(&json!({})),
            json!({ "total": 0, "changed": false, "sections": [] })
        );
        assert_eq!(
            summary(&json!({ "env": { "A": "1", "B": null } })),
            json!({ "total": 2, "changed": true, "sections": [{ "section": "env", "changes": 2 }] })
        );
    }
}
