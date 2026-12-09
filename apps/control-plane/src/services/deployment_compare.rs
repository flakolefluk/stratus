//! Deployment summaries and equality flags shared by the API and dashboard.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::models::Deployment;

pub fn summary(deployment: &Deployment) -> Value {
    json!({
        "id": deployment.id,
        "status": deployment.status,
        "commit_sha": deployment.commit_sha,
        "image": deployment.image,
        "digest": deployment.digest,
        "triggered_by": deployment.triggered_by,
        "started_at": deployment.started_at,
        "finished_at": deployment.finished_at,
        "created_at": deployment.created_at,
    })
}

pub fn comparison(from: &Deployment, to: &Deployment) -> Value {
    json!({
        "from": summary(from),
        "to": summary(to),
        "same_image": from.image == to.image,
        "same_digest": from.digest == to.digest,
        "same_commit": from.commit_sha == to.commit_sha,
        "same_environment": from.environment_id == to.environment_id,
        "config": config_changes(from.config.as_deref(), to.config.as_deref()),
    })
}

/// Flatten a config snapshot so env keys compare one by one.
fn flatten(config: Option<&str>) -> Option<BTreeMap<String, Value>> {
    let config = crate::services::snapshots::open(config?)?;
    let config: Value = serde_json::from_str(&config).ok()?;
    let mut flat = BTreeMap::new();

    for (key, value) in config.as_object()?.iter() {
        if key == "env" {
            for (env_key, env_value) in value.as_object().into_iter().flatten() {
                flat.insert(format!("env.{env_key}"), env_value.clone());
            }
        } else {
            flat.insert(key.clone(), value.clone());
        }
    }

    Some(flat)
}

/// A snapshot safe for a viewer: sensitive env values are masked.
pub fn masked_config(config: Option<&str>) -> Value {
    let Some(config) = config.and_then(crate::services::snapshots::open_json) else {
        return Value::Null;
    };

    let mut config = config;
    if let Some(env) = config.get_mut("env").and_then(Value::as_object_mut) {
        for (key, value) in env.iter_mut() {
            if crate::services::application_export::sensitive_key(key) {
                *value = json!("••••••••");
            }
        }
    }

    config
}

/// Configuration differences between two release snapshots.
///
/// Deployments from before snapshots existed have no recording; those report
/// `available: false` instead of a misleading "no changes".
pub fn config_changes(from: Option<&str>, to: Option<&str>) -> Value {
    let (Some(from), Some(to)) = (flatten(from), flatten(to)) else {
        return json!({ "available": false, "same": false, "changes": [] });
    };

    let keys = from.keys().chain(to.keys()).cloned().collect::<BTreeSet<_>>();
    let mut changes = Vec::new();

    for key in keys {
        let before = from.get(&key).cloned().unwrap_or(Value::Null);
        let after = to.get(&key).cloned().unwrap_or(Value::Null);
        if before != after {
            let secret = key
                .strip_prefix("env.")
                .is_some_and(crate::services::application_export::sensitive_key);
            let (before, after) = if secret {
                (json!("••••••••"), json!("••••••••"))
            } else {
                (before, after)
            };
            changes.push(json!({ "key": key, "from": before, "to": after }));
        }
    }

    json!({ "available": true, "same": changes.is_empty(), "changes": changes })
}

#[cfg(test)]
mod tests {
    use super::config_changes;
    use serde_json::{Value, json};

    #[test]
    fn reports_env_and_size_changes() {
        let from = json!({ "env": { "APP_ENV": "staging", "DROP": "1" }, "healthPeriodSeconds": 3 }).to_string();
        let to = json!({ "env": { "APP_ENV": "production", "NEW": "x" }, "healthPeriodSeconds": 7 }).to_string();

        let diff = config_changes(Some(&from), Some(&to));
        assert_eq!(diff["available"], true);
        assert_eq!(diff["same"], false);
        assert_eq!(
            diff["changes"],
            json!([
                { "key": "env.APP_ENV", "from": "staging", "to": "production" },
                { "key": "env.DROP", "from": "1", "to": null },
                { "key": "env.NEW", "from": null, "to": "x" },
                { "key": "healthPeriodSeconds", "from": 3, "to": 7 },
            ])
        );
    }

    #[test]
    fn identical_snapshots_are_same() {
        let config = json!({ "env": { "A": "1" }, "healthPath": "/up" }).to_string();
        let diff = config_changes(Some(&config), Some(&config));

        assert_eq!(diff["same"], true);
        assert_eq!(diff["changes"], json!([]));
    }

    #[test]
    fn masks_sensitive_env_values_in_a_snapshot() {
        let snapshot = serde_json::json!({
            "env": { "APP_KEY": "base64:x", "APP_ENV": "production" },
            "healthPath": "/up",
        })
        .to_string();

        let masked = super::masked_config(Some(&snapshot));
        assert_eq!(masked["env"]["APP_KEY"], "••••••••");
        assert_eq!(masked["env"]["APP_ENV"], "production");
        assert_eq!(masked["healthPath"], "/up");
        assert_eq!(super::masked_config(None), Value::Null);
    }

    #[test]
    fn masks_sensitive_values_in_a_diff() {
        let from = serde_json::json!({ "env": { "APP_KEY": "old" } }).to_string();
        let to = serde_json::json!({ "env": { "APP_KEY": "new" } }).to_string();

        let diff = config_changes(Some(&from), Some(&to));
        assert_eq!(diff["changes"][0]["from"], "••••••••");
        assert_eq!(diff["changes"][0]["to"], "••••••••");
    }

    #[test]
    fn missing_snapshots_are_not_reported_as_equal() {
        let diff = config_changes(None, Some("{}"));
        assert_eq!(diff, json!({ "available": false, "same": false, "changes": [] }));
    }
}
