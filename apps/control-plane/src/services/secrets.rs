//! Writes environment secrets to a Kubernetes Secret.
//!
//! Values are write-only through the API and never stored in the CR.

use std::collections::BTreeMap;

use k8s_openapi::api::core::v1::Secret;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use kube::api::{Api, Patch, PatchParams};
use serde_json::json;

/// Secret that holds an organization's shared variables.
pub fn org_secret_name(organization: &str) -> String {
    format!("org-{organization}-secrets")
}

pub struct EnvironmentSecrets {
    client: kube::Client,
    namespace: String,
}

impl EnvironmentSecrets {
    pub async fn connect(namespace: impl Into<String>) -> Result<Self, kube::Error> {
        Ok(Self {
            client: kube::Client::try_default().await?,
            namespace: namespace.into(),
        })
    }

    pub async fn apply(&self, environment: &str, values: &BTreeMap<String, String>) -> Result<(), String> {
        self.apply_named(&format!("{environment}-secrets"), values).await
    }

    /// Create or merge `values` into a named Secret in the namespace.
    pub async fn apply_named(&self, name: &str, values: &BTreeMap<String, String>) -> Result<(), String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);

        if secrets
            .get_opt(name)
            .await
            .map_err(|error| error.to_string())?
            .is_some()
        {
            secrets
                .patch(
                    name,
                    &PatchParams::default(),
                    &Patch::Merge(json!({ "stringData": values })),
                )
                .await
                .map_err(|error| error.to_string())?;
        } else {
            let secret = Secret {
                metadata: ObjectMeta {
                    name: Some(name.to_string()),
                    namespace: Some(self.namespace.clone()),
                    ..Default::default()
                },
                string_data: Some(values.clone()),
                type_: Some("Opaque".to_string()),
                ..Default::default()
            };

            secrets
                .create(&Default::default(), &secret)
                .await
                .map_err(|error| error.to_string())?;
        }

        Ok(())
    }

    pub async fn delete_named(&self, name: &str) -> Result<(), String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        match secrets.delete(name, &Default::default()).await {
            Ok(_) => Ok(()),
            Err(kube::Error::Api(error)) if error.code == 404 => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }

    /// Store Basic-auth credentials for an environment's protected hosts.
    pub async fn apply_basic_auth(&self, environment: &str, username: &str, password: &str) -> Result<(), String> {
        let values = BTreeMap::from([
            ("username".to_string(), username.to_string()),
            ("password".to_string(), password.to_string()),
        ]);

        self.apply_named(&format!("{environment}-basic-auth"), &values).await
    }

    pub async fn delete_basic_auth(&self, environment: &str) -> Result<(), String> {
        self.delete_named(&format!("{environment}-basic-auth")).await
    }

    /// Secret keys, never values.
    /// Secret values for copying a clone. Requires cluster read access.
    pub async fn values(&self, environment: &str) -> Result<BTreeMap<String, String>, String> {
        self.values_named(&format!("{environment}-secrets")).await
    }

    pub async fn values_named(&self, name: &str) -> Result<BTreeMap<String, String>, String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        let Some(secret) = secrets.get_opt(name).await.map_err(|error| error.to_string())? else {
            return Ok(BTreeMap::new());
        };

        Ok(secret
            .data
            .unwrap_or_default()
            .into_iter()
            .map(|(key, value)| (key, String::from_utf8_lossy(&value.0).to_string()))
            .collect())
    }

    pub async fn keys(&self, environment: &str) -> Result<Vec<String>, String> {
        self.keys_named(&format!("{environment}-secrets")).await
    }

    pub async fn keys_named(&self, name: &str) -> Result<Vec<String>, String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);

        let Some(secret) = secrets.get_opt(name).await.map_err(|error| error.to_string())? else {
            return Ok(Vec::new());
        };

        let mut keys = secret
            .data
            .map(|data| data.into_keys().collect::<Vec<_>>())
            .unwrap_or_default();
        keys.sort();

        Ok(keys)
    }

    /// Remove one key. A JSON merge patch deletes keys set to `null`.
    pub async fn remove(&self, environment: &str, key: &str) -> Result<(), String> {
        self.remove_named(&format!("{environment}-secrets"), key).await
    }

    pub async fn remove_named(&self, name: &str, key: &str) -> Result<(), String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);

        if secrets
            .get_opt(&name)
            .await
            .map_err(|error| error.to_string())?
            .is_none()
        {
            return Ok(());
        }

        let mut data = serde_json::Map::new();
        data.insert(key.to_string(), serde_json::Value::Null);

        secrets
            .patch(&name, &PatchParams::default(), &Patch::Merge(json!({ "data": data })))
            .await
            .map_err(|error| error.to_string())?;

        Ok(())
    }

    pub async fn delete(&self, environment: &str) -> Result<(), String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        let name = format!("{environment}-secrets");

        if secrets
            .get_opt(&name)
            .await
            .map_err(|error| error.to_string())?
            .is_some()
        {
            secrets
                .delete(&name, &Default::default())
                .await
                .map_err(|error| error.to_string())?;
        }

        Ok(())
    }
}
