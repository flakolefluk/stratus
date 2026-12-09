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

    /// Store docker-registry credentials for pulling a private environment image.
    pub async fn apply_registry(
        &self,
        environment: &str,
        server: &str,
        username: &str,
        password: &str,
    ) -> Result<(), String> {
        use base64::Engine as _;

        let auth = base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
        let config = json!({
            "auths": {
                server: {
                    "username": username,
                    "password": password,
                    "auth": auth,
                }
            }
        });

        let name = format!("{environment}-registry");
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        let data = BTreeMap::from([(".dockerconfigjson".to_string(), config.to_string())]);
        let metadata = ObjectMeta {
            name: Some(name.clone()),
            namespace: Some(self.namespace.clone()),
            annotations: Some(BTreeMap::from([(
                "stratus.dev/registry-server".to_string(),
                server.to_string(),
            )])),
            ..Default::default()
        };

        if secrets
            .get_opt(&name)
            .await
            .map_err(|error| error.to_string())?
            .is_some()
        {
            secrets
                .patch(
                    &name,
                    &PatchParams::default(),
                    &Patch::Merge(json!({
                        "metadata": { "annotations": { "stratus.dev/registry-server": server } },
                        "type": "kubernetes.io/dockerconfigjson",
                        "stringData": data,
                    })),
                )
                .await
                .map_err(|error| error.to_string())?;
        } else {
            let secret = Secret {
                metadata,
                string_data: Some(data),
                type_: Some("kubernetes.io/dockerconfigjson".to_string()),
                ..Default::default()
            };

            secrets
                .create(&Default::default(), &secret)
                .await
                .map_err(|error| error.to_string())?;
        }

        Ok(())
    }

    pub async fn delete_registry(&self, environment: &str) -> Result<(), String> {
        self.delete_named(&format!("{environment}-registry")).await
    }

    /// Registry server recorded on the environment's pull secret, if any.
    pub async fn registry_server(&self, environment: &str) -> Option<String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        let secret = secrets.get_opt(&format!("{environment}-registry")).await.ok()??;

        secret
            .metadata
            .annotations
            .and_then(|annotations| annotations.get("stratus.dev/registry-server").cloned())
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
            .get_opt(name)
            .await
            .map_err(|error| error.to_string())?
            .is_none()
        {
            return Ok(());
        }

        let mut data = serde_json::Map::new();
        data.insert(key.to_string(), serde_json::Value::Null);

        secrets
            .patch(name, &PatchParams::default(), &Patch::Merge(json!({ "data": data })))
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
