//! Creates and removes `Environment` resources in the cluster.
//!
//! The control plane owns the request-shaped object; the operator turns it into
//! a Deployment and Service.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

use k8s_openapi::api::apps::v1::Deployment as K8sDeployment;
use kube::api::{Api, ApiResource, DeleteParams, DynamicObject, ListParams, Patch, PatchParams};
use serde_json::json;

use crate::services::audit;

/// A URL that can be purged: absolute path, optional query, no whitespace or
/// control characters (annotation values and log fields both carry it).
pub fn valid_cache_path(path: &str) -> bool {
    path.starts_with('/') && path.len() <= 512 && !path.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Cache tags travel through an annotation value and a log field, so keep them
/// to characters that are safe in both.
pub fn valid_cache_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 64
        && tag
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

pub struct EnvironmentTarget {
    client: kube::Client,
    namespace: String,
}

pub struct EnvironmentInput<'a> {
    pub name: &'a str,
    pub application: &'a str,
    /// Organization slug whose shared secret is injected.
    pub organization: Option<&'a str>,
    pub branch: &'a str,
    pub host: &'a str,
    pub image: Option<&'a str>,
    pub env: Option<&'a BTreeMap<String, String>>,
    pub resources: Option<&'a [String]>,
    pub scheduler: Option<bool>,
    pub scheduler_command: Option<&'a [String]>,
    pub deploy_command: Option<&'a str>,
    pub post_deploy_command: Option<&'a str>,
    pub awake_start_utc: Option<&'a str>,
    pub awake_end_utc: Option<&'a str>,
    pub health_path: Option<&'a str>,
    pub health_initial_delay_seconds: Option<u32>,
    pub health_period_seconds: Option<u32>,
    pub cpu_request: Option<&'a str>,
    pub cpu_limit: Option<&'a str>,
    pub memory_request: Option<&'a str>,
    pub memory_limit: Option<&'a str>,
}

impl EnvironmentTarget {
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

    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    pub fn client(&self) -> kube::Client {
        self.client.clone()
    }

    fn environments(&self) -> Api<DynamicObject> {
        let resource = ApiResource {
            group: "stratus.dev".to_string(),
            version: "v1alpha1".to_string(),
            api_version: "stratus.dev/v1alpha1".to_string(),
            kind: "Environment".to_string(),
            plural: "environments".to_string(),
        };

        Api::namespaced_with(self.client.clone(), &self.namespace, &resource)
    }

    pub async fn apply(&self, input: EnvironmentInput<'_>) -> Result<(), String> {
        let mut spec = json!({
            "application": input.application,
            "branch": input.branch,
            "replicas": 1,
            "hosts": [input.host],
            "scaleToZero": false,
        });

        if let Some(organization) = input.organization {
            spec["organization"] = json!(organization);
        }
        if let Some(image) = input.image {
            spec["image"] = json!(image);
        }
        if let Some(env) = input.env {
            spec["env"] = json!(crate::services::secrets_at_rest::seal_env(env));
        }
        if let Some(resources) = input.resources {
            spec["resources"] = json!(resources);
        }
        if let Some(scheduler) = input.scheduler {
            spec["scheduler"] = json!(scheduler);
        }
        if let Some(scheduler_command) = input.scheduler_command {
            spec["schedulerCommand"] = json!(scheduler_command);
        }
        if let Some(deploy_command) = input.deploy_command {
            spec["deployCommand"] = json!(deploy_command);
        }
        if let Some(post_deploy_command) = input.post_deploy_command {
            spec["postDeployCommand"] = json!(post_deploy_command);
        }
        if let Some(start) = input.awake_start_utc {
            spec["awakeStartUtc"] = json!(start);
        }
        if let Some(end) = input.awake_end_utc {
            spec["awakeEndUtc"] = json!(end);
        }
        if let Some(health_path) = input.health_path {
            spec["healthPath"] = json!(health_path);
        }
        if let Some(health_initial_delay_seconds) = input.health_initial_delay_seconds {
            spec["healthInitialDelaySeconds"] = json!(health_initial_delay_seconds);
        }
        if let Some(health_period_seconds) = input.health_period_seconds {
            spec["healthPeriodSeconds"] = json!(health_period_seconds);
        }
        for (value, key) in [
            (input.cpu_request, "cpuRequest"),
            (input.cpu_limit, "cpuLimit"),
            (input.memory_request, "memoryRequest"),
            (input.memory_limit, "memoryLimit"),
        ] {
            if let Some(value) = value {
                spec[key] = json!(value);
            }
        }

        let body = json!({
            "apiVersion": "stratus.dev/v1alpha1",
            "kind": "Environment",
            "metadata": {
                "name": input.name,
                "namespace": self.namespace,
            },
            "spec": spec,
        });

        self.environments()
            .patch(
                input.name,
                &PatchParams::apply("stratus-control-plane").force(),
                &Patch::Apply(body),
            )
            .await
            .map_err(|error| error.to_string())?;

        audit::record(
            "environment.upserted",
            "environment",
            input.name,
            json!({
                "application": input.application,
                "branch": input.branch,
                "host": input.host,
            }),
        )
        .await;

        Ok(())
    }

    /// Names of every environment CR in the namespace, including Reverb
    /// environments and previews that have no database row.
    pub async fn names(&self) -> Result<Vec<String>, String> {
        let list = self
            .environments()
            .list(&ListParams::default())
            .await
            .map_err(|error| error.to_string())?;

        Ok(list.items.into_iter().filter_map(|item| item.metadata.name).collect())
    }

    pub async fn spec(&self, name: &str) -> Result<serde_json::Value, String> {
        let environment = self
            .environments()
            .get_opt(name)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("environment {name} not found"))?;

        Ok(environment.data.get("spec").cloned().unwrap_or_else(|| json!({})))
    }

    /// Hosts currently routed by the environment CR.
    pub async fn hosts(&self, name: &str) -> Result<Vec<String>, String> {
        let spec = self.spec(name).await?;

        Ok(spec
            .get("hosts")
            .and_then(serde_json::Value::as_array)
            .map(|hosts| {
                hosts
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn cr_status(&self, name: &str) -> Result<serde_json::Value, String> {
        let environment = self
            .environments()
            .get_opt(name)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("environment {name} not found"))?;

        Ok(environment.data.get("status").cloned().unwrap_or_else(|| json!({})))
    }

    pub async fn apply_spec(&self, name: &str, spec: serde_json::Value) -> Result<(), String> {
        let body = json!({
            "apiVersion": "stratus.dev/v1alpha1",
            "kind": "Environment",
            "metadata": {
                "name": name,
                "namespace": self.namespace,
            },
            "spec": spec,
        });

        self.environments()
            .patch(
                name,
                &PatchParams::apply("stratus-control-plane").force(),
                &Patch::Apply(body),
            )
            .await
            .map_err(|error| error.to_string())?;

        Ok(())
    }

    /// Non-secret environment variables stored on the environment's spec.
    pub async fn variables(&self, name: &str) -> Result<BTreeMap<String, String>, String> {
        Ok(variables_from_spec(&self.spec(name).await?))
    }

    /// Merge variables into the environment's env map.
    pub async fn set_variables(&self, name: &str, variables: &BTreeMap<String, String>) -> Result<(), String> {
        self.update(
            name,
            json!({ "env": crate::services::secrets_at_rest::seal_env(variables) }),
        )
        .await
    }

    /// Remove one variable. A JSON merge patch deletes keys set to `null`.
    pub async fn remove_variable(&self, name: &str, key: &str) -> Result<(), String> {
        let mut env = serde_json::Map::new();
        env.insert(key.to_string(), serde_json::Value::Null);

        self.update(name, json!({ "env": env })).await
    }

    /// Merge fields into an existing environment's spec.
    pub async fn update(&self, name: &str, spec: serde_json::Value) -> Result<(), String> {
        let metadata = spec.clone();
        self.environments()
            .patch(name, &PatchParams::default(), &Patch::Merge(json!({ "spec": spec })))
            .await
            .map_err(|error| error.to_string())?;

        audit::record("environment.updated", "environment", name, metadata).await;

        Ok(())
    }

    /// Signal the gateway to drop cached responses for the environment's hosts.
    ///
    /// The gateway watches the annotation and purges each host on change; the
    /// random suffix guarantees a change even for two purges in the same tick.
    /// Purge the host's cache, one tag, or one URL.
    pub async fn purge_cache(&self, name: &str, tag: Option<&str>, path: Option<&str>) -> Result<(), String> {
        let stamp = format!("{}-{}", laravel::now(), rand::random::<u64>());
        let (annotations, details) = match (tag, path) {
            (Some(tag), _) => (
                json!({ "stratus.dev/cache-purge-tag": format!("{tag}@{stamp}") }),
                json!({ "tag": tag }),
            ),
            (None, Some(path)) => (
                json!({
                    "stratus.dev/cache-purge-path": path,
                    "stratus.dev/cache-purge-path-at": stamp,
                }),
                json!({ "path": path }),
            ),
            (None, None) => (json!({ "stratus.dev/cache-purged-at": stamp }), json!({})),
        };

        self.environments()
            .patch(
                name,
                &PatchParams::default(),
                &Patch::Merge(json!({ "metadata": { "annotations": annotations } })),
            )
            .await
            .map_err(|error| error.to_string())?;

        audit::record("environment.cache_purged", "environment", name, details).await;

        Ok(())
    }

    /// Rollout state of the environment's Deployment.
    pub async fn deployment_status(&self, name: &str) -> Result<serde_json::Value, String> {
        let deployments: Api<K8sDeployment> = Api::namespaced(self.client.clone(), &self.namespace);

        let Some(deployment) = deployments.get_opt(name).await.map_err(|error| error.to_string())? else {
            return Ok(json!({ "found": false, "ready": false }));
        };

        let desired = deployment.spec.as_ref().and_then(|spec| spec.replicas).unwrap_or(1);
        let generation = deployment.metadata.generation.unwrap_or(0);
        let status = deployment.status.unwrap_or_default();
        let ready_replicas = status.ready_replicas.unwrap_or(0);
        let available = status.available_replicas.unwrap_or(0);
        let updated = status.updated_replicas.unwrap_or(0);
        let unavailable = status.unavailable_replicas.unwrap_or(0);
        let observed = status.observed_generation.unwrap_or(0);
        let failed = status.conditions.unwrap_or_default().iter().any(|condition| {
            condition.type_ == "Progressing"
                && (condition.status == "False" || condition.reason.as_deref() == Some("ProgressDeadlineExceeded"))
        });
        let rollout = if observed < generation {
            "progressing"
        } else if failed {
            "failed"
        } else if updated >= desired && available >= desired && unavailable == 0 {
            "complete"
        } else {
            "progressing"
        };

        Ok(json!({
            "found": true,
            "desired": desired,
            "generation": generation,
            "observed_generation": observed,
            "ready_replicas": ready_replicas,
            "available_replicas": available,
            "updated_replicas": updated,
            "unavailable_replicas": unavailable,
            "rollout": rollout,
            "ready": ready_replicas >= desired && unavailable == 0,
        }))
    }

    /// Restart the environment's Deployment with a template annotation.
    pub async fn restart(&self, name: &str) -> Result<(), String> {
        let deployments: Api<K8sDeployment> = Api::namespaced(self.client.clone(), &self.namespace);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .to_string();

        deployments
            .patch(
                name,
                &PatchParams::default(),
                &Patch::Merge(json!({
                    "spec": {
                        "template": {
                            "metadata": {
                                "annotations": {
                                    "kubectl.kubernetes.io/restartedAt": stamp,
                                }
                            }
                        }
                    }
                })),
            )
            .await
            .map_err(|error| error.to_string())?;

        Ok(())
    }

    pub async fn add_host(&self, name: &str, host: &str) -> Result<(), String> {
        self.update_hosts(name, |hosts| {
            if !hosts.iter().any(|existing| existing == host) {
                hosts.push(host.to_string());
            }
        })
        .await
    }

    pub async fn remove_host(&self, name: &str, host: &str) -> Result<(), String> {
        self.update_hosts(name, |hosts| {
            hosts.retain(|existing| existing != host);
        })
        .await
    }

    async fn update_hosts(&self, name: &str, update: impl FnOnce(&mut Vec<String>)) -> Result<(), String> {
        let environments = self.environments();
        let environment = environments
            .get_opt(name)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("environment {name} not found"))?;

        let mut hosts = environment
            .data
            .pointer("/spec/hosts")
            .and_then(serde_json::Value::as_array)
            .map(|hosts| {
                hosts
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        update(&mut hosts);

        environments
            .patch(
                name,
                &PatchParams::default(),
                &Patch::Merge(json!({ "spec": { "hosts": hosts } })),
            )
            .await
            .map_err(|error| error.to_string())?;

        Ok(())
    }

    pub async fn delete(&self, name: &str) -> Result<(), String> {
        let environments = self.environments();

        if environments
            .get_opt(name)
            .await
            .map_err(|error| error.to_string())?
            .is_none()
        {
            return Ok(());
        }

        let hosts = self.hosts(name).await.unwrap_or_default();

        environments
            .delete(name, &DeleteParams::default())
            .await
            .map_err(|error| error.to_string())?;

        audit::record("environment.deleted", "environment", name, json!({})).await;

        let mut seen = BTreeSet::new();
        for host in hosts {
            let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
            if host.is_empty() || !seen.insert(host.clone()) {
                continue;
            }
            if let Err(error) = crate::services::certificates::remove(&host).await {
                tracing::warn!(%error, %host, "certificate removal failed");
            }
        }

        Ok(())
    }
}

/// Docker-registry Secret names configured on an environment spec.
pub fn image_pull_secrets_from_spec(spec: &serde_json::Value) -> Vec<String> {
    spec.get("imagePullSecrets")
        .and_then(serde_json::Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn variables_from_spec(spec: &serde_json::Value) -> BTreeMap<String, String> {
    spec.get("env")
        .and_then(serde_json::Value::as_object)
        .map(|env| {
            env.iter()
                .filter_map(|(key, value)| {
                    value
                        .as_str()
                        .map(|value| (key.clone(), crate::services::secrets_at_rest::open_value(value)))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Names of `envFrom` Secrets mounted into an environment's pods, in increasing
/// precedence order: organization secrets, attached `<resource>-env` secrets,
/// then `<environment>-secrets`.
pub fn env_from_secret_names(environment: &str, spec: &serde_json::Value) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(organization) = spec
        .get("organization")
        .and_then(serde_json::Value::as_str)
        .filter(|organization| !organization.is_empty())
    {
        names.push(crate::services::secrets::org_secret_name(organization));
    }
    if let Some(resources) = spec.get("resources").and_then(serde_json::Value::as_array) {
        names.extend(
            resources
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(|resource| format!("{resource}-env")),
        );
    }
    names.push(format!("{environment}-secrets"));
    names
}

/// Environment variables injected through `envFrom` secrets, in the same
/// order the operator mounts them into environment pods: organization secrets,
/// attached `<resource>-env` secrets, then `<environment>-secrets`. Later
/// sources override earlier ones.
pub async fn env_from_sources(
    scope: &crate::services::clusters::ResourceScope,
    environment: &str,
    spec: &serde_json::Value,
) -> Vec<BTreeMap<String, String>> {
    let secrets = scope.secrets();
    let mut sources = Vec::new();
    for name in env_from_secret_names(environment, spec) {
        if let Ok(values) = secrets.values_named(&name).await {
            sources.push(values);
        }
    }
    sources
}

/// Every key injected through an environment's `envFrom` Secrets.
pub async fn env_from_secret_keys(
    secrets: &crate::services::secrets::EnvironmentSecrets,
    environment: &str,
    spec: &serde_json::Value,
) -> Vec<String> {
    let mut keys = Vec::new();
    for name in env_from_secret_names(environment, spec) {
        if let Ok(found) = secrets.keys_named(&name).await {
            keys.extend(found);
        }
    }
    keys
}

/// Public base URL for an environment's primary host. The scheme and optional
/// port default to HTTPS/443; local dev overrides them for its HTTP gateway.
pub fn app_url(host: &str) -> String {
    let scheme = std::env::var("STRATUS_APP_URL_SCHEME")
        .ok()
        .map(|scheme| scheme.trim().to_ascii_lowercase())
        .filter(|scheme| !scheme.is_empty())
        .unwrap_or_else(|| "https".to_string());
    let host = host.trim().trim_end_matches('.');

    match std::env::var("STRATUS_APP_URL_PORT")
        .ok()
        .map(|port| port.trim().to_string())
        .filter(|port| !port.is_empty())
    {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    }
}

/// Platform-injected production defaults. Explicit user variables override
/// these; the deploy rollout fills any missing key for older environments.
pub fn platform_env_defaults(host: &str) -> BTreeMap<String, String> {
    BTreeMap::from([
        ("APP_ENV".to_string(), "production".to_string()),
        ("APP_DEBUG".to_string(), "false".to_string()),
        ("APP_URL".to_string(), app_url(host)),
    ])
}

/// Runtime defaults merged on top of the platform defaults.
///
/// Laravel Go reads its server/base path from env (`APP_BASE_PATH`,
/// `SERVER_HOST`, `SERVER_PORT`). It also treats `DB_CONNECTION` as a named
/// connection lookup, while Stratus resource secrets emit the Laravel PHP
/// `pgsql`/`mysql` value; an explicit empty default keeps Go on the embedded
/// `DATABASE_URL` and can still be overridden by the application.
pub fn runtime_env_defaults(runtime: &str, host: &str) -> BTreeMap<String, String> {
    let mut env = platform_env_defaults(host);
    if stratus_domain::RuntimeKind::parse(runtime) == Some(stratus_domain::RuntimeKind::LaravelGo) {
        for (key, value) in [
            ("APP_BASE_PATH", "/workspace"),
            ("SERVER_HOST", "0.0.0.0"),
            ("SERVER_PORT", "8080"),
            ("DB_CONNECTION", ""),
        ] {
            env.insert(key.to_string(), value.to_string());
        }
    }
    env
}

/// Merge defaults into an env map without overwriting explicit values.
pub fn merge_platform_env_defaults(env: &mut BTreeMap<String, String>, host: &str) {
    for (key, value) in platform_env_defaults(host) {
        env.entry(key).or_insert(value);
    }
}

/// Generate a per-environment Laravel `APP_KEY` (`base64:<32 random bytes>`).
pub fn generate_app_key() -> String {
    use base64::Engine as _;
    use rand::RngCore;

    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    format!("base64:{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Whether an environment already has an `APP_KEY` in env or its Secret.
pub fn has_app_key(variables: &BTreeMap<String, String>, secret_keys: &[String]) -> bool {
    variables.get("APP_KEY").is_some_and(|value| !value.trim().is_empty())
        || secret_keys.iter().any(|key| key == "APP_KEY")
}

/// Generate and store an `APP_KEY` in `<environment>-secrets` when absent.
/// Returns true when a new key was written.
pub async fn ensure_app_key(
    secrets: &crate::services::secrets::EnvironmentSecrets,
    environment: &str,
    variables: &BTreeMap<String, String>,
    secret_keys: &[String],
) -> Result<bool, String> {
    if has_app_key(variables, secret_keys) {
        return Ok(false);
    }

    let values = BTreeMap::from([("APP_KEY".to_string(), generate_app_key())]);
    secrets.apply(environment, &values).await?;
    Ok(true)
}

/// Resolve one environment variable: explicit `spec.env` wins over injected
/// `envFrom` secrets, and later secret sources override earlier ones. Blank
/// values are ignored.
pub fn resolve_variable(spec: &serde_json::Value, key: &str, env_from: &[BTreeMap<String, String>]) -> Option<String> {
    let non_empty = |value: &str| {
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    };
    if let Some(value) = variables_from_spec(spec).get(key).and_then(|value| non_empty(value)) {
        return Some(value);
    }

    let mut resolved = None;
    for values in env_from {
        if let Some(value) = values.get(key).and_then(|value| non_empty(value)) {
            resolved = Some(value);
        }
    }
    resolved
}

/// Resolve one variable for an environment with the same precedence as its
/// pods (explicit `spec.env`, then `envFrom` secrets).
pub async fn environment_variable(
    scope: &crate::services::clusters::ResourceScope,
    environment: &str,
    spec: &serde_json::Value,
    key: &str,
) -> Option<String> {
    let env_from = env_from_sources(scope, environment, spec).await;
    resolve_variable(spec, key, &env_from)
}

/// Laravel's default Redis key prefix: `REDIS_PREFIX` when set, otherwise
/// `<slug(APP_NAME)>-database-` (see Laravel's `config/database.php`).
pub fn laravel_redis_prefix(spec: &serde_json::Value, env_from: &[BTreeMap<String, String>]) -> String {
    if let Some(prefix) = resolve_variable(spec, "REDIS_PREFIX", env_from) {
        return prefix;
    }
    let name = resolve_variable(spec, "APP_NAME", env_from).unwrap_or_else(|| "laravel".to_string());
    format!("{}-database-", slug(&name))
}

pub async fn laravel_redis_prefix_for(
    scope: &crate::services::clusters::ResourceScope,
    environment: &str,
    spec: &serde_json::Value,
) -> String {
    let env_from = env_from_sources(scope, environment, spec).await;
    laravel_redis_prefix(spec, &env_from)
}

/// Candidate Redis list keys for a queue across Laravel PHP's prefixed
/// standalone/cluster keys and Laravel Rust's unprefixed cluster-style key.
pub fn queue_key_candidates(
    spec: &serde_json::Value,
    env_from: &[BTreeMap<String, String>],
    queue: &str,
) -> Vec<String> {
    let mut prefixes = vec![String::new()];
    let prefix = laravel_redis_prefix(spec, env_from);
    if !prefix.is_empty() {
        prefixes.push(prefix);
    }
    let mut keys = Vec::new();
    for prefix in prefixes {
        keys.push(format!("{prefix}queues:{{{queue}}}"));
        keys.push(format!("{prefix}queues:{queue}"));
    }
    keys
}

fn slug(value: &str) -> String {
    let mut slug = String::new();
    let mut separator = false;
    for character in value.chars() {
        if character.is_ascii_alphanumeric() {
            if separator && !slug.is_empty() {
                slug.push('-');
            }
            separator = false;
            slug.push(character.to_ascii_lowercase());
        } else {
            separator = true;
        }
    }
    slug
}

/// UTC cron expressions captured from `schedule:list` at deploy time.
pub fn schedule_wake_times_from_spec(spec: &serde_json::Value) -> Vec<String> {
    spec.get("scheduleWakeTimes")
        .and_then(serde_json::Value::as_array)
        .map(|times| {
            times
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Earliest next UTC wake across captured `scheduleWakeTimes` after `now_epoch`.
pub fn schedule_next_wake_at_from_spec(spec: &serde_json::Value, now_epoch: i64) -> Option<String> {
    schedule_wake_times_from_spec(spec)
        .iter()
        .filter_map(|expression| stratus_domain::next_cron_occurrence(expression, now_epoch))
        .min()
        .map(stratus_domain::format_utc)
}

/// Environment variable names must be non-empty, bounded, and shell-safe.
pub fn invalid_variable_key(key: &str) -> Option<&'static str> {
    if key.is_empty() {
        return Some("variable name must not be empty");
    }
    if key.len() > 255 {
        return Some("variable name must be at most 255 characters");
    }
    if !key
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return Some("variable name may contain only letters, numbers, and underscores");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn go_runtime_defaults_include_server_base_path_and_safe_db_connection() {
        let defaults = runtime_env_defaults("laravel-go", "goapp.siren.local");
        assert_eq!(defaults.get("APP_ENV").map(String::as_str), Some("production"));
        assert_eq!(defaults.get("APP_DEBUG").map(String::as_str), Some("false"));
        assert_eq!(defaults.get("APP_BASE_PATH").map(String::as_str), Some("/workspace"));
        assert_eq!(defaults.get("SERVER_HOST").map(String::as_str), Some("0.0.0.0"));
        assert_eq!(defaults.get("SERVER_PORT").map(String::as_str), Some("8080"));
        assert_eq!(defaults.get("DB_CONNECTION").map(String::as_str), Some(""));

        let rust = runtime_env_defaults("laravel-rust", "siren.siren.local");
        assert!(!rust.contains_key("APP_BASE_PATH"));
        assert!(!rust.contains_key("SERVER_HOST"));
        assert!(!rust.contains_key("DB_CONNECTION"));
    }

    #[test]
    fn env_from_secret_names_follow_operator_priority() {
        let spec = json!({
            "organization": "acme",
            "resources": ["siren-db", "siren-cache"],
        });
        assert_eq!(
            env_from_secret_names("production", &spec),
            vec![
                "org-acme-secrets".to_string(),
                "siren-db-env".to_string(),
                "siren-cache-env".to_string(),
                "production-secrets".to_string(),
            ]
        );
        assert_eq!(
            env_from_secret_names("production", &json!({})),
            vec!["production-secrets".to_string()]
        );
    }

    #[test]
    fn reads_variables_from_the_spec() {
        let spec = json!({ "env": { "APP_ENV": "production", "COUNT": 2 } });
        let variables = variables_from_spec(&spec);

        assert_eq!(variables.get("APP_ENV").map(String::as_str), Some("production"));
        assert!(!variables.contains_key("COUNT"));
    }

    #[test]
    fn resolves_variables_with_pod_env_precedence() {
        let spec = json!({ "env": { "DATABASE_URL": "postgres://explicit/db" } });
        let resource = BTreeMap::from([(
            "DATABASE_URL".to_string(),
            "postgres://postgres:secret@stratus-postgres:5432/resource".to_string(),
        )]);
        let environment = BTreeMap::from([
            (
                "DATABASE_URL".to_string(),
                "postgres://postgres:secret@stratus-postgres:5432/override".to_string(),
            ),
            ("REDIS_URL".to_string(), "redis://stratus-valkey:6379/6".to_string()),
        ]);
        let blank = BTreeMap::from([("DATABASE_URL".to_string(), "   ".to_string())]);

        assert_eq!(
            resolve_variable(&spec, "DATABASE_URL", &[resource.clone()]).as_deref(),
            Some("postgres://explicit/db")
        );
        assert_eq!(
            resolve_variable(&json!({}), "DATABASE_URL", &[blank, resource.clone()]).as_deref(),
            Some("postgres://postgres:secret@stratus-postgres:5432/resource")
        );
        assert_eq!(
            resolve_variable(&json!({}), "DATABASE_URL", &[resource, environment.clone()]).as_deref(),
            Some("postgres://postgres:secret@stratus-postgres:5432/override")
        );
        assert_eq!(
            resolve_variable(&json!({}), "REDIS_URL", &[environment]).as_deref(),
            Some("redis://stratus-valkey:6379/6")
        );
        assert_eq!(
            resolve_variable(&json!({ "env": { "DATABASE_URL": " " } }), "DATABASE_URL", &[]),
            None
        );
    }

    #[test]
    fn resolves_laravel_redis_prefix_and_queue_keys() {
        let spec = json!({ "env": { "APP_NAME": "Horizon Fixture" } });
        assert_eq!(laravel_redis_prefix(&spec, &[]), "horizon-fixture-database-");
        let keys = queue_key_candidates(&spec, &[], "default");
        assert!(keys.contains(&"queues:{default}".to_string()));
        assert!(keys.contains(&"horizon-fixture-database-queues:default".to_string()));

        let explicit = json!({ "env": { "REDIS_PREFIX": "custom:" } });
        assert_eq!(laravel_redis_prefix(&explicit, &[]), "custom:");
        let default = json!({});
        assert_eq!(laravel_redis_prefix(&default, &[]), "laravel-database-");
    }

    #[test]
    fn reads_pull_secrets_from_the_spec() {
        let spec = json!({ "imagePullSecrets": ["production-registry", "backup"] });
        assert_eq!(
            image_pull_secrets_from_spec(&spec),
            vec!["production-registry".to_string(), "backup".to_string()]
        );
        assert!(image_pull_secrets_from_spec(&json!({})).is_empty());
    }

    #[test]
    fn reads_schedule_wake_times_from_the_spec() {
        let spec = json!({ "scheduleWakeTimes": ["0 3 * * *", "*/15 * * * *"] });
        assert_eq!(
            schedule_wake_times_from_spec(&spec),
            vec!["0 3 * * *".to_string(), "*/15 * * * *".to_string()]
        );
        assert!(schedule_wake_times_from_spec(&json!({})).is_empty());
        assert!(schedule_wake_times_from_spec(&json!({ "scheduleWakeTimes": null })).is_empty());
    }

    #[test]
    fn computes_the_earliest_next_scheduled_wake() {
        let spec = json!({ "scheduleWakeTimes": ["0 3 * * *", "*/15 * * * *"] });
        // 2026-12-17 02:00:00 UTC.
        let now = 1_797_472_800;
        assert_eq!(
            schedule_next_wake_at_from_spec(&spec, now),
            Some("2026-12-17T02:15:00Z".to_string())
        );
        assert_eq!(
            schedule_next_wake_at_from_spec(&json!({ "scheduleWakeTimes": ["0 3 * * *"] }), now),
            Some("2026-12-17T03:00:00Z".to_string())
        );
        assert_eq!(schedule_next_wake_at_from_spec(&json!({}), now), None);
        assert_eq!(
            schedule_next_wake_at_from_spec(&json!({ "scheduleWakeTimes": ["bad"] }), now),
            None
        );
    }

    #[test]
    fn validates_cache_paths() {
        assert!(valid_cache_path("/sitemap"));
        assert!(valid_cache_path("/blog/post-1?x=2"));
        assert!(!valid_cache_path("sitemap"));
        assert!(!valid_cache_path(""));
        assert!(!valid_cache_path("/has space"));
        assert!(!valid_cache_path("/line\nbreak"));
        assert!(!valid_cache_path(&format!("/{}", "x".repeat(512))));
    }

    #[test]
    fn validates_cache_tags() {
        assert!(valid_cache_tag("sitemap"));
        assert!(valid_cache_tag("blog:2024-12.v1_a"));
        assert!(!valid_cache_tag(""));
        assert!(!valid_cache_tag("has space"));
        assert!(!valid_cache_tag("evil@tag"));
        assert!(!valid_cache_tag(&"x".repeat(65)));
    }

    #[test]
    fn rejects_unsafe_variable_names() {
        assert!(invalid_variable_key("APP_ENV").is_none());
        assert!(invalid_variable_key("").is_some());
        assert!(invalid_variable_key("APP-ENV").is_some());
        assert!(invalid_variable_key("APP ENV").is_some());
        assert!(invalid_variable_key(&"A".repeat(256)).is_some());
    }
}
