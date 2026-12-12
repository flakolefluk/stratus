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

/// ECR settings stored next to an environment's pull secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EcrSettings {
    pub environment: String,
    pub server: String,
    pub region: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: Option<String>,
    /// Unix seconds at which the current token stops working.
    pub expires_at: i64,
}

impl EcrSettings {
    /// Refresh when the token has less than this many seconds left.
    pub fn needs_refresh(&self, now: i64) -> bool {
        self.expires_at - now < 2 * 3600
    }
}

fn settings_from(environment: &str, secret: &Secret) -> Option<EcrSettings> {
    let data = secret.data.as_ref()?;
    let value = |key: &str| {
        data.get(key)
            .map(|value| String::from_utf8_lossy(&value.0).to_string())
            .filter(|value| !value.is_empty())
    };

    Some(EcrSettings {
        environment: environment.to_string(),
        server: value("server")?,
        region: value("region")?,
        access_key_id: value("access_key_id")?,
        secret_access_key: value("secret_access_key")?,
        session_token: value("session_token"),
        expires_at: secret
            .metadata
            .annotations
            .as_ref()
            .and_then(|annotations| annotations.get("stratus.dev/expires-at"))
            .and_then(|value| value.parse().ok())
            .unwrap_or(0),
    })
}

/// Copy an organization's shared secret into another cluster.
///
/// The environment CR references `org-<slug>-secrets` in its own namespace;
/// routed environments therefore need a copy beside the CR.
pub async fn copy_org_secret(
    organization: &str,
    scope: &crate::services::clusters::ResourceScope,
) -> Result<(), String> {
    let local = EnvironmentSecrets::connect(crate::services::clusters::local_namespace())
        .await
        .map_err(|error| error.to_string())?;
    let name = org_secret_name(organization);
    let values = local.values_named(&name).await?;

    scope.secrets().replace_named(&name, &values).await
}

/// Replicate an organization's secret to every cluster its apps deploy to.
pub async fn replicate_org_secret(organization: &crate::models::Organization) -> Result<usize, String> {
    let applications = crate::models::Application::query()
        .filter(crate::models::Application::organization_id.eq(organization.id))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let mut clusters: Vec<String> = applications
        .iter()
        .filter_map(|application| {
            application
                .cluster
                .as_deref()
                .map(str::trim)
                .filter(|cluster| !cluster.is_empty())
                .map(ToString::to_string)
        })
        .collect();
    clusters.sort();
    clusters.dedup();

    for cluster in &clusters {
        let Ok(scope) = crate::services::clusters::ResourceScope::for_cluster(cluster).await else {
            continue;
        };
        copy_org_secret(&organization.slug, &scope).await?;
    }

    Ok(clusters.len())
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

    /// Use an already-resolved client and namespace (multi-cluster routing).
    pub fn with_client(client: kube::Client, namespace: impl Into<String>) -> Self {
        Self {
            client,
            namespace: namespace.into(),
        }
    }

    /// Target the environment's application cluster.
    pub async fn for_environment(environment: &crate::models::Environment) -> Result<Self, String> {
        let target = crate::services::clusters::for_environment(environment).await?;

        Ok(Self::with_client(target.client, target.namespace))
    }

    /// Target the application's cluster before its environments exist.
    pub async fn for_application(application: &crate::models::Application) -> Result<Self, String> {
        let target = crate::services::clusters::for_application(application).await?;

        Ok(Self::with_client(target.client, target.namespace))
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

    /// Replace a Secret's string data, deleting keys that are no longer set.
    pub async fn replace_named(&self, name: &str, values: &BTreeMap<String, String>) -> Result<(), String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);

        if values.is_empty() {
            return self.delete_named(name).await;
        }

        if secrets
            .get_opt(name)
            .await
            .map_err(|error| error.to_string())?
            .is_some()
        {
            secrets
                .delete(name, &Default::default())
                .await
                .map_err(|error| error.to_string())?;
        }

        self.apply_named(name, values).await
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

    /// Create or replace the ECR settings used by the token refresh.
    #[allow(clippy::too_many_arguments)]
    pub async fn apply_ecr(
        &self,
        environment: &str,
        server: &str,
        region: &str,
        access_key_id: &str,
        secret_access_key: &str,
        session_token: Option<&str>,
        expires_at: i64,
    ) -> Result<(), String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        let name = format!("{environment}-ecr");
        let mut values = BTreeMap::from([
            ("server".to_string(), server.to_string()),
            ("region".to_string(), region.to_string()),
            ("access_key_id".to_string(), access_key_id.to_string()),
            ("secret_access_key".to_string(), secret_access_key.to_string()),
        ]);
        if let Some(token) = session_token.map(str::trim).filter(|value| !value.is_empty()) {
            values.insert("session_token".to_string(), token.to_string());
        }

        let metadata = ObjectMeta {
            name: Some(name.clone()),
            namespace: Some(self.namespace.clone()),
            labels: Some(BTreeMap::from([
                ("stratus.dev/environment".to_string(), environment.to_string()),
                ("stratus.dev/registry".to_string(), "ecr".to_string()),
            ])),
            annotations: Some(BTreeMap::from([(
                "stratus.dev/expires-at".to_string(),
                expires_at.to_string(),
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
                        "metadata": { "labels": metadata.labels, "annotations": metadata.annotations },
                        "stringData": values,
                    })),
                )
                .await
                .map_err(|error| error.to_string())?;
        } else {
            let secret = Secret {
                metadata,
                string_data: Some(values),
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

    pub async fn delete_ecr(&self, environment: &str) -> Result<(), String> {
        self.delete_named(&format!("{environment}-ecr")).await
    }

    /// The environment's ECR settings, if it pulls from an ECR registry.
    pub async fn ecr(&self, environment: &str) -> Result<Option<EcrSettings>, String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        let name = format!("{environment}-ecr");
        let Some(secret) = secrets.get_opt(&name).await.map_err(|error| error.to_string())? else {
            return Ok(None);
        };

        Ok(settings_from(environment, &secret))
    }

    /// Every environment with ECR settings, for the scheduled refresh.
    pub async fn ecr_all(&self) -> Result<Vec<EcrSettings>, String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        let list = secrets
            .list(&kube::api::ListParams::default().labels("stratus.dev/registry=ecr"))
            .await
            .map_err(|error| error.to_string())?;

        Ok(list
            .items
            .iter()
            .filter_map(|secret| {
                let environment = secret
                    .metadata
                    .labels
                    .as_ref()
                    .and_then(|labels| labels.get("stratus.dev/environment"))
                    .cloned()?;
                settings_from(&environment, secret)
            })
            .collect())
    }

    /// Move the recorded expiry after a successful refresh.
    pub async fn set_ecr_expiry(&self, environment: &str, expires_at: i64) -> Result<(), String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        secrets
            .patch(
                &format!("{environment}-ecr"),
                &PatchParams::default(),
                &Patch::Merge(json!({
                    "metadata": { "annotations": { "stratus.dev/expires-at": expires_at.to_string() } }
                })),
            )
            .await
            .map_err(|error| error.to_string())?;

        Ok(())
    }

    /// Record a refresh failure without discarding the credentials.
    pub async fn set_ecr_error(&self, environment: &str, message: &str) -> Result<(), String> {
        let secrets: Api<Secret> = Api::namespaced(self.client.clone(), &self.namespace);
        let message: String = message.chars().take(400).collect();
        secrets
            .patch(
                &format!("{environment}-ecr"),
                &PatchParams::default(),
                &Patch::Merge(json!({
                    "metadata": { "annotations": { "stratus.dev/last-error": message } }
                })),
            )
            .await
            .map_err(|error| error.to_string())?;

        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use k8s_openapi::ByteString;

    fn secret(expires_at: &str) -> Secret {
        Secret {
            metadata: ObjectMeta {
                name: Some("staging-ecr".to_string()),
                annotations: Some(BTreeMap::from([(
                    "stratus.dev/expires-at".to_string(),
                    expires_at.to_string(),
                )])),
                ..Default::default()
            },
            data: Some(BTreeMap::from([
                (
                    "server".to_string(),
                    ByteString("123.dkr.ecr.us-east-1.amazonaws.com".into()),
                ),
                ("region".to_string(), ByteString("us-east-1".into())),
                ("access_key_id".to_string(), ByteString("AKIAEXAMPLE".into())),
                ("secret_access_key".to_string(), ByteString("shhh".into())),
            ])),
            ..Default::default()
        }
    }

    #[test]
    fn reads_ecr_settings_from_the_secret() {
        let settings = settings_from("staging", &secret("2000000000")).expect("settings");

        assert_eq!(settings.environment, "staging");
        assert_eq!(settings.server, "123.dkr.ecr.us-east-1.amazonaws.com");
        assert_eq!(settings.region, "us-east-1");
        assert_eq!(settings.access_key_id, "AKIAEXAMPLE");
        assert_eq!(settings.session_token, None);
        assert_eq!(settings.expires_at, 2_000_000_000);
    }

    #[test]
    fn refreshes_only_when_the_token_is_close_to_expiring() {
        let settings = settings_from("staging", &secret("2000000000")).expect("settings");

        assert!(!settings.needs_refresh(2_000_000_000 - 3 * 3600));
        assert!(settings.needs_refresh(2_000_000_000 - 3600));
        assert!(settings.needs_refresh(2_000_000_001));
    }

    #[test]
    fn ignores_secrets_without_credentials() {
        let mut incomplete = secret("2000000000");
        incomplete.data.as_mut().unwrap().remove("region");

        assert!(settings_from("staging", &incomplete).is_none());
    }
}
