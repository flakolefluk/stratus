//! Application import: spec hardening for exported environments.
//!
//! Resources are not recreated here; imported environments are created paused
//! and without resource links so they cannot attach to the source resources
//! or roll out workloads until an operator reviews them.

use serde_json::{Value, json};

/// Rewrite an exported environment spec for import.
///
/// Returns the spec and the redacted environment keys removed.
pub fn env_spec(mut spec: Value, host: &str) -> (Value, Vec<String>) {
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

    (spec, redacted)
}

/// Rewrite resource links and URL hosts in an environment spec after resources
/// are imported under a prefix.
pub fn rewrite_env_links(spec: &mut Value, renames: &std::collections::BTreeMap<String, String>) {
    if let Some(resources) = spec.get_mut("resources").and_then(Value::as_array_mut) {
        for resource in resources {
            if let Some(name) = resource.as_str()
                && let Some(renamed) = renames.get(name)
            {
                *resource = json!(renamed);
            }
        }
    }

    if let Some(env) = spec.get_mut("env").and_then(Value::as_object_mut) {
        for value in env.values_mut() {
            let Some(text) = value.as_str() else {
                continue;
            };
            let mut updated = text.to_string();
            for (old, new) in renames {
                updated = updated.replace(&format!("//{old}:"), &format!("//{new}:"));
                updated = updated.replace(&format!("@{old}:"), &format!("@{new}:"));
            }
            if updated != text {
                *value = json!(updated);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReverbPlan {
    pub environment: String,
    pub hosts: Vec<String>,
    pub replicas: u32,
}

/// Managed Reverb entries from an export manifest.
pub fn reverb_plans(manifest: &serde_json::Value) -> Vec<ReverbPlan> {
    manifest
        .get("reverbs")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|reverb| {
            let environment = reverb
                .get("environment")
                .and_then(serde_json::Value::as_str)?
                .to_string();
            let hosts = reverb
                .get("hosts")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_str)
                .map(ToString::to_string)
                .collect();

            Some(ReverbPlan {
                environment,
                hosts,
                replicas: reverb.get("replicas").and_then(serde_json::Value::as_u64).unwrap_or(1) as u32,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{env_spec, reverb_plans};
    use serde_json::json;

    #[test]
    fn pauses_clears_resources_and_drops_redacted_values() {
        let (spec, redacted) = env_spec(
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
        assert_eq!(spec["resources"], json!(["old-db", "old-cache"]));
        assert_eq!(redacted, vec!["APP_KEY".to_string()]);
        assert!(spec["env"].get("APP_KEY").is_none());
        assert_eq!(spec["env"]["APP_NAME"], json!("Siren"));
        assert_eq!(
            spec["env"]["DATABASE_URL"],
            json!("postgres://postgres:postgres@old-db:5432/app")
        );
    }

    #[test]
    fn rewrites_resource_links_and_url_hosts() {
        let mut spec = json!({
            "resources": ["old-db", "external-cache"],
            "env": {
                "DATABASE_URL": "postgres://u:p@old-db:5432/app",
                "REDIS_URL": "redis://old-cache:6379",
                "PLAIN": "keep"
            }
        });
        let renames = std::collections::BTreeMap::from([
            ("old-db".to_string(), "copy-old-db".to_string()),
            ("old-cache".to_string(), "copy-old-cache".to_string()),
        ]);

        super::rewrite_env_links(&mut spec, &renames);

        assert_eq!(spec["resources"], json!(["copy-old-db", "external-cache"]));
        assert_eq!(
            spec["env"]["DATABASE_URL"],
            json!("postgres://u:p@copy-old-db:5432/app")
        );
        assert_eq!(spec["env"]["REDIS_URL"], json!("redis://copy-old-cache:6379"));
        assert_eq!(spec["env"]["PLAIN"], json!("keep"));
    }

    #[test]
    fn handles_a_missing_spec() {
        let (spec, redacted) = env_spec(serde_json::Value::Null, "host.test");
        assert_eq!(spec["hosts"], json!(["host.test"]));
        assert!(redacted.is_empty());
    }

    #[test]
    fn reads_managed_reverb_entries_from_a_manifest() {
        let manifest = json!({
            "reverbs": [
                { "environment": "staging", "hosts": ["ws.siren.local"], "replicas": 2 },
                { "environment": "production", "hosts": [] }
            ]
        });
        let plans = reverb_plans(&manifest);

        assert_eq!(plans.len(), 2);
        assert_eq!(plans[0].environment, "staging");
        assert_eq!(plans[0].hosts, vec!["ws.siren.local".to_string()]);
        assert_eq!(plans[0].replicas, 2);
        assert_eq!(plans[1].replicas, 1);
    }
}
