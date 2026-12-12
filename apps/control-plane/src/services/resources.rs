//! Control-plane access to managed resource CRs (`Database`, `Cache`).
//!
//! Resource CRs are the source of truth; there is no duplicate database table.

use kube::api::{Api, ApiResource, DeleteParams, DynamicObject, ListParams, Patch, PatchParams};
use serde_json::{Value, json};

use crate::services::audit;

pub struct ResourceTarget {
    client: kube::Client,
    namespace: String,
}

impl ResourceTarget {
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

    fn api(&self, kind: &str, plural: &str) -> Api<DynamicObject> {
        let resource = ApiResource {
            group: "stratus.dev".to_string(),
            version: "v1alpha1".to_string(),
            api_version: "stratus.dev/v1alpha1".to_string(),
            kind: kind.to_string(),
            plural: plural.to_string(),
        };

        Api::namespaced_with(self.client.clone(), &self.namespace, &resource)
    }

    pub async fn list(&self, kind: &str, plural: &str, application: &str) -> Result<Vec<Value>, String> {
        Ok(self
            .list_all(kind, plural)
            .await?
            .into_iter()
            .filter(|object| {
                object
                    .pointer("/spec/application")
                    .and_then(Value::as_str)
                    .is_some_and(|owner| owner == application)
            })
            .collect())
    }

    /// Every CR of a kind in the namespace, regardless of owning application.
    pub async fn list_all(&self, kind: &str, plural: &str) -> Result<Vec<Value>, String> {
        let list = self
            .api(kind, plural)
            .list(&ListParams::default())
            .await
            .map_err(|error| error.to_string())?;

        Ok(list
            .items
            .into_iter()
            .filter_map(|object| {
                Some(json!({
                    "name": object.metadata.name?,
                    "spec": object.data.get("spec").cloned().unwrap_or(Value::Null),
                    "status": object.data.get("status").cloned().unwrap_or(Value::Null),
                }))
            })
            .collect())
    }

    pub async fn apply(&self, kind: &str, plural: &str, name: &str, spec: Value) -> Result<(), String> {
        let api = self.api(kind, plural);
        let existed = api.get_opt(name).await.map_err(|error| error.to_string())?.is_some();
        let body = json!({
            "apiVersion": "stratus.dev/v1alpha1",
            "kind": kind,
            "metadata": {
                "name": name,
                "namespace": self.namespace,
            },
            "spec": spec.clone(),
        });

        api.patch(
            name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(body),
        )
        .await
        .map_err(|error| error.to_string())?;

        audit::record(&apply_action(kind, existed), kind, name, spec).await;

        Ok(())
    }

    pub async fn get(&self, kind: &str, plural: &str, name: &str) -> Result<Option<Value>, String> {
        let Some(object) = self
            .api(kind, plural)
            .get_opt(name)
            .await
            .map_err(|error| error.to_string())?
        else {
            return Ok(None);
        };

        let name = object.metadata.name.unwrap_or_default();

        Ok(Some(json!({
            "name": name,
            "spec": object.data.get("spec").cloned().unwrap_or(Value::Null),
            "status": object.data.get("status").cloned().unwrap_or(Value::Null),
        })))
    }

    /// Merge fields into an existing resource's spec.
    pub async fn update(&self, kind: &str, plural: &str, name: &str, spec: Value) -> Result<Option<Value>, String> {
        let api = self.api(kind, plural);

        if api.get_opt(name).await.map_err(|error| error.to_string())?.is_none() {
            return Ok(None);
        }

        api.patch(
            name,
            &PatchParams::default(),
            &Patch::Merge(json!({ "spec": spec.clone() })),
        )
        .await
        .map_err(|error| error.to_string())?;

        audit::record(&format!("{}.updated", kind.to_lowercase()), kind, name, spec).await;

        self.get(kind, plural, name).await
    }

    pub async fn delete(&self, kind: &str, plural: &str, name: &str) -> Result<(), String> {
        let api = self.api(kind, plural);

        if api.get_opt(name).await.map_err(|error| error.to_string())?.is_none() {
            return Ok(());
        }

        api.delete(name, &DeleteParams::default())
            .await
            .map_err(|error| error.to_string())?;

        audit::record(&format!("{}.deleted", kind.to_lowercase()), kind, name, json!({})).await;

        Ok(())
    }
}

/// Audit action for an apply: creation when the CR was absent, update when it
/// already existed. Idempotent re-applies are updates, not events.
fn apply_action(kind: &str, existed: bool) -> String {
    let suffix = if existed { "updated" } else { "created" };
    format!("{}.{suffix}", kind.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::apply_action;

    #[test]
    fn apply_actions_distinguish_create_from_update() {
        assert_eq!(apply_action("Database", false), "database.created");
        assert_eq!(apply_action("Database", true), "database.updated");
        assert_eq!(apply_action("Cache", false), "cache.created");
        assert_eq!(apply_action("Queue", true), "queue.updated");
    }
}
