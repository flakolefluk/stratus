use laravel::axum::http::HeaderMap;
use laravel::model::create;
use serde_json::{Value, json};

use crate::models::ResourceIdempotencyKey;

/// Matches the longest key accepted by the other idempotent endpoints.
const MAX_KEY_LEN: usize = 255;

/// Read a trimmed `Idempotency-Key` header, ignoring empty or oversized values.
pub fn key(headers: &HeaderMap) -> Option<String> {
    headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|key| !key.is_empty() && key.len() <= MAX_KEY_LEN)
        .map(ToString::to_string)
}

pub enum Lookup {
    Miss,
    /// The key was used for the same resource kind; replay this response.
    Hit(Value),
    /// The key was used for a different resource kind.
    Conflict(String),
}

/// Look up a key for an application. A hit returns the stored body with
/// `idempotent_replay: true` added.
pub async fn lookup(application_id: i64, key: &str, kind: &str) -> Result<Lookup, String> {
    let Some(row) = ResourceIdempotencyKey::query()
        .filter(ResourceIdempotencyKey::application_id.eq(application_id))
        .filter(ResourceIdempotencyKey::key.eq(key.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(Lookup::Miss);
    };

    if row.resource_kind != kind {
        return Ok(Lookup::Conflict(format!(
            "idempotency key was already used to create a {}",
            row.resource_kind
        )));
    }

    Ok(Lookup::Hit(decorate(&row.response, &row.resource_name)))
}

/// Persist a successful creation so retries replay it. When a concurrent
/// request stored the same key first, return that response instead.
pub async fn remember(
    application_id: i64,
    key: &str,
    kind: &str,
    name: &str,
    response: &Value,
) -> Result<Option<Value>, String> {
    match create!(ResourceIdempotencyKey {
        application_id,
        key: key.to_string(),
        resource_kind: kind.to_string(),
        resource_name: name.to_string(),
        response: response.to_string(),
    })
    .await
    {
        Ok(_) => Ok(None),
        Err(error) if laravel::db::is_unique_violation(&error) => match lookup(application_id, key, kind).await? {
            Lookup::Hit(body) => Ok(Some(body)),
            Lookup::Conflict(message) => Err(message),
            Lookup::Miss => Ok(None),
        },
        Err(error) => Err(error.to_string()),
    }
}

fn decorate(response: &str, name: &str) -> Value {
    let mut body = serde_json::from_str::<Value>(response).unwrap_or_else(|_| json!({}));
    if let Value::Object(map) = &mut body {
        map.insert("idempotent_replay".to_string(), json!(true));
        map.entry("name").or_insert_with(|| json!(name));
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(key: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(key) = key {
            headers.insert("idempotency-key", key.parse().unwrap());
        }
        headers
    }

    #[test]
    fn reads_trimmed_keys() {
        assert_eq!(key(&headers(Some("  retry-1 "))).as_deref(), Some("retry-1"));
        assert!(key(&headers(Some("   "))).is_none());
        assert!(key(&headers(None)).is_none());
        assert!(key(&headers(Some(&"a".repeat(256)))).is_none());
        assert_eq!(key(&headers(Some(&"a".repeat(255)))).unwrap().len(), 255);
    }

    #[test]
    fn decorates_replayed_bodies() {
        let body = decorate(r#"{"name":"db1","spec":{}}"#, "db1");
        assert_eq!(body["idempotent_replay"], true);
        assert_eq!(body["name"], "db1");

        let body = decorate(r#"{"spec":{}}"#, "cache1");
        assert_eq!(body["name"], "cache1");
    }

    #[test]
    fn survives_unparseable_bodies() {
        let body = decorate("not json", "db1");
        assert_eq!(body["idempotent_replay"], true);
        assert_eq!(body["name"], "db1");
    }
}
