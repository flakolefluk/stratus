//! Application import: spec hardening for exported environments.
//!
//! Resources are not recreated here; imported environments are created paused
//! and without resource links so they cannot attach to the source resources
//! or roll out workloads until an operator reviews them.

use serde_json::{Value, json};

/// Rewrite an exported environment spec for import.
///
/// Returns the spec, redacted environment keys removed, and the number of
/// resource links cleared.
pub fn env_spec(mut spec: Value, host: &str) -> (Value, Vec<String>, usize) {
    if !spec.is_object() {
        spec = json!({});
    }

    spec["hosts"] = json!([host]);
    spec["paused"] = json!(true);
    spec["replicas"] = json!(0);
    spec["scaleToZero"] = json!(false);
    if let Some(object) = spec.as_object_mut() {
        for key in ["canaryImage", "maxReplicas", "minReplicas", "basicAuthSecret"] {
            object.remove(key);
        }
    }

    let mut redacted = Vec::new();
    if let Some(env) = spec.get_mut("env").and_then(Value::as_object_mut) {
        for (key, value) in env.clone() {
            if value.as_str() == Some("[redacted]") {
                env.remove(&key);
                redacted.push(key);
            }
        }
    }

    let cleared = spec.get("resources").and_then(Value::as_array).map_or(0, Vec::len);
    spec["resources"] = json!([]);

    (spec, redacted, cleared)
}

#[cfg(test)]
mod tests {
    use super::env_spec;
    use serde_json::json;

    #[test]
    fn pauses_clears_resources_and_drops_redacted_values() {
        let (spec, redacted, cleared) = env_spec(
            json!({
                "application": "old",
                "hosts": ["old.example.test"],
                "resources": ["old-db", "old-cache"],
                "env": {
                    "APP_KEY": "[redacted]",
                    "DATABASE_URL": "postgres://postgres:postgres@old-db:5432/app",
                    "APP_NAME": "Siren"
                }
            }),
            "copy-production.example.test",
        );

        assert_eq!(spec["hosts"], json!(["copy-production.example.test"]));
        assert_eq!(spec["paused"], json!(true));
        assert_eq!(spec["replicas"], json!(0));
        assert_eq!(spec["resources"], json!([]));
        assert_eq!(redacted, vec!["APP_KEY".to_string()]);
        assert_eq!(cleared, 2);
        assert!(spec["env"].get("APP_KEY").is_none());
        assert_eq!(spec["env"]["APP_NAME"], json!("Siren"));
        assert_eq!(
            spec["env"]["DATABASE_URL"],
            json!("postgres://postgres:postgres@old-db:5432/app")
        );
    }

    #[test]
    fn handles_a_missing_spec() {
        let (spec, redacted, cleared) = env_spec(serde_json::Value::Null, "host.test");
        assert_eq!(spec["hosts"], json!(["host.test"]));
        assert!(redacted.is_empty());
        assert_eq!(cleared, 0);
    }
}
