//! Kubernetes events for one environment.

use k8s_openapi::api::core::v1::Event;
use kube::api::{Api, ListParams};
use serde_json::{Value, json};

pub struct EnvironmentEvents {
    client: kube::Client,
    namespace: String,
}

impl EnvironmentEvents {
    pub async fn connect(namespace: impl Into<String>) -> Result<Self, kube::Error> {
        Ok(Self {
            client: kube::Client::try_default().await?,
            namespace: namespace.into(),
        })
    }

    /// Use an already-resolved client and namespace (multi-cluster routing).
    pub fn with_client(client: kube::Client, namespace: impl Into<String>) -> Self {
        Self {
            client,
            namespace: namespace.into(),
        }
    }

    pub async fn list(&self, environment: &str, limit: usize) -> Result<Vec<Value>, String> {
        let events: Api<Event> = Api::namespaced(self.client.clone(), &self.namespace);
        let list = events
            .list(&ListParams::default().limit(500))
            .await
            .map_err(|error| error.to_string())?;

        let mut rows = list
            .items
            .into_iter()
            .filter(|event| {
                let name = &event.involved_object.name;
                name.as_deref()
                    .is_some_and(|name| name == environment || name.starts_with(&format!("{environment}-")))
            })
            .map(|event| {
                let first_seen = event
                    .first_timestamp
                    .as_ref()
                    .map(|time| time.0.to_string())
                    .or_else(|| event.event_time.as_ref().map(|time| time.0.to_string()));
                let last_seen = event
                    .last_timestamp
                    .as_ref()
                    .map(|time| time.0.to_string())
                    .or_else(|| event.event_time.as_ref().map(|time| time.0.to_string()));

                json!({
                    "name": event.metadata.name,
                    "type": event.type_,
                    "reason": event.reason,
                    "message": event.message,
                    "count": event.count,
                    "involved_kind": event.involved_object.kind,
                    "involved_name": event.involved_object.name,
                    "first_seen": first_seen,
                    "last_seen": last_seen,
                })
            })
            .collect::<Vec<_>>();

        rows.sort_by(|left, right| {
            right["last_seen"]
                .as_str()
                .unwrap_or_default()
                .cmp(left["last_seen"].as_str().unwrap_or_default())
        });
        rows.truncate(limit.clamp(1, 500));

        Ok(rows)
    }
}
