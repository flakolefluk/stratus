//! Seal sensitive environment values before they leave the database for the
//! `Environment` CR. The operator opens them with the same key.

use std::collections::BTreeMap;

use serde_json::Value;

fn sensitive(key: &str) -> bool {
    crate::services::application_export::sensitive_key(key)
}

/// Seal values whose keys look sensitive; already-sealed values pass through.
pub fn seal_env(env: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    env.iter()
        .map(|(key, value)| (key.clone(), seal_value(key, value)))
        .collect()
}

/// Seal the string values in a staged env patch; `null` deletions pass through.
pub fn seal_pending_env(value: &Value) -> Value {
    let Some(env) = value.as_object() else {
        return value.clone();
    };

    Value::Object(
        env.iter()
            .map(|(key, value)| {
                let value = match value.as_str() {
                    Some(text) => Value::String(seal_value(key, text)),
                    None => value.clone(),
                };
                (key.clone(), value)
            })
            .collect(),
    )
}

/// Open the string values in a staged `env` object. Plaintext passes through.
pub fn open_env(value: &Value) -> Value {
    let Some(env) = value.as_object() else {
        return value.clone();
    };

    Value::Object(
        env.iter()
            .map(|(key, value)| {
                let value = match value.as_str() {
                    Some(text) => Value::String(open_value(text)),
                    None => value.clone(),
                };
                (key.clone(), value)
            })
            .collect(),
    )
}

/// Open the `env` section of a pending settings patch, leaving other sections
/// untouched.
pub fn open_pending(pending: &Value) -> Value {
    let Some(object) = pending.as_object() else {
        return pending.clone();
    };

    let mut opened = object.clone();
    if let Some(env) = object.get("env") {
        opened.insert("env".to_string(), open_env(env));
    }

    Value::Object(opened)
}

/// Open one value, leaving plaintext (or an unopenable sealed value) alone.
pub fn open_value(value: &str) -> String {
    stratus_secrets::open(value).unwrap_or_else(|| value.to_string())
}

fn seal_value(key: &str, value: &str) -> String {
    if !sensitive(key) || value.starts_with(stratus_secrets::PREFIX) {
        return value.to_string();
    }
    stratus_secrets::seal(value)
}

#[cfg(test)]
mod tests {
    use super::{open_env, open_pending, seal_pending_env};
    use serde_json::json;

    /// A fixed 32-byte key, set once for the process. Leaving it in place is
    /// harmless: every other test either passes plaintext (which passes
    /// through) or seals with an explicit key.
    fn configure_key() {
        unsafe {
            std::env::set_var(
                "STRATUS_SECRET_KEY",
                "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            );
        }
    }

    #[test]
    fn pending_env_seals_sensitive_values_only() {
        configure_key();
        let env = json!({ "API_TOKEN": "hunter2", "APP_NAME": "siren", "REMOVED": null });

        let sealed = seal_pending_env(&env);

        assert!(
            sealed["API_TOKEN"]
                .as_str()
                .is_some_and(|value| value.starts_with(stratus_secrets::PREFIX))
        );
        assert_eq!(sealed["APP_NAME"], "siren");
        assert!(sealed["REMOVED"].is_null());

        assert_eq!(open_env(&sealed), env);
    }

    #[test]
    fn opening_pending_leaves_other_sections_alone() {
        configure_key();
        let env = seal_pending_env(&json!({ "DB_PASSWORD": "hunter2" }));
        let pending = json!({ "env": env, "hosts": ["app.local"], "healthPeriodSeconds": 7 });

        assert_eq!(
            open_pending(&pending),
            json!({
                "env": { "DB_PASSWORD": "hunter2" },
                "hosts": ["app.local"],
                "healthPeriodSeconds": 7,
            })
        );
    }
}
