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
