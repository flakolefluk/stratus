//! Real implementations of the deploy job's ports.
//!
//! `DatabaseDeploymentStore` persists status transitions; `OperatorDeployTarget`
//! updates the `Environment` CR and waits for the operator's Deployment.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use k8s_openapi::api::apps::v1::{Deployment as K8sDeployment, DeploymentStatus};
use k8s_openapi::api::batch::v1::{Job, JobSpec};
use k8s_openapi::api::core::v1::{
    Container, EnvFromSource, EnvVar, LocalObjectReference, Pod, PodSpec, PodTemplateSpec, SecretEnvSource,
};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use k8s_openapi::chrono::{DateTime, Utc};
use kube::api::{Api, ApiResource, DeleteParams, DynamicObject, LogParams, Patch, PatchParams};
use laravel::model::update;
use serde_json::json;

use crate::jobs::deploy::{DeployTarget, DeploymentStore};
use crate::models::{Application, Deployment, Environment};
use crate::services::build::{BuildOutput, BuildPlan};
use stratus_domain::DeploymentState;

/// Summarize deployment durations: count, average, p95, and max seconds.
pub fn duration_summary(durations: &[i64]) -> serde_json::Value {
    if durations.is_empty() {
        return json!({
            "count": 0,
            "average_seconds": null,
            "p50_seconds": null,
            "p95_seconds": null,
            "max_seconds": null,
        });
    }

    let mut sorted = durations.to_vec();
    sorted.sort_unstable();
    let count = sorted.len();
    let total: i64 = sorted.iter().sum();
    let p95_index = ((count as f64 * 0.95).ceil() as usize).saturating_sub(1).min(count - 1);
    let p50 = if count.is_multiple_of(2) {
        (sorted[count / 2 - 1] + sorted[count / 2]) / 2
    } else {
        sorted[count / 2]
    };

    let buckets = ["under_5s", "under_30s", "under_2m", "under_10m", "over_10m"].map(|name| {
        (
            name,
            sorted.iter().filter(|value| duration_bucket(**value) == name).count(),
        )
    });

    json!({
        "count": count,
        "average_seconds": total / count as i64,
        "p50_seconds": p50,
        "p95_seconds": sorted[p95_index],
        "max_seconds": sorted[count - 1],
        "buckets": buckets
            .into_iter()
            .map(|(name, count)| (name.to_string(), serde_json::json!(count)))
            .collect::<serde_json::Map<String, serde_json::Value>>(),
    })
}

/// Histogram label for a deployment duration, matching the duration summary.
pub fn duration_bucket(seconds: i64) -> &'static str {
    if seconds < 5 {
        "under_5s"
    } else if seconds < 30 {
        "under_30s"
    } else if seconds < 120 {
        "under_2m"
    } else if seconds < 600 {
        "under_10m"
    } else {
        "over_10m"
    }
}

/// Whether a Deployment's Progressing condition reports a failure for the
/// rollout that started at or after `since`. A stale `ProgressDeadlineExceeded`
/// condition left by an earlier failed rollout must not fail a fresh deploy.
fn rollout_failed(status: &DeploymentStatus, since: DateTime<Utc>) -> bool {
    status.conditions.as_ref().is_some_and(|conditions| {
        conditions.iter().any(|condition| {
            condition.type_ == "Progressing"
                && (condition.status == "False" || condition.reason.as_deref() == Some("ProgressDeadlineExceeded"))
                && condition
                    .last_update_time
                    .as_ref()
                    .is_some_and(|updated| updated.0 >= since)
        })
    })
}

/// Seconds from the deployment start to its finish (or last status update).
pub fn duration_seconds(deployment: &Deployment) -> Option<i64> {
    let started = deployment.started_at?;
    let finished = deployment.finished_at.unwrap_or(deployment.updated_at);

    Some((finished.as_second() - started.as_second()).max(0))
}

/// Serialize a deployment with its computed duration.
pub fn with_duration(deployment: &Deployment) -> serde_json::Value {
    let mut value = serde_json::to_value(deployment).unwrap_or_else(|_| json!({}));
    if let Some(duration) = duration_seconds(deployment) {
        value["duration_seconds"] = json!(duration);
    }

    value
}

/// Best-effort cleanup of a deployment's in-cluster build Job and supporting
/// objects (cancel, failed build, or abandoned after a control-plane restart).
pub async fn cleanup_build_artifacts(deployment: &Deployment) {
    let Ok(environment) = Environment::find_or_fail(deployment.environment_id).await else {
        return;
    };
    let Ok(application) = Application::find_or_fail(environment.application_id).await else {
        return;
    };
    let Ok(cluster) = crate::services::clusters::for_environment(&environment).await else {
        return;
    };
    let registry = std::env::var("STRATUS_REGISTRY").unwrap_or_else(|_| "stratus-registry:5000".to_string());
    let image = deployment
        .image
        .clone()
        .unwrap_or_else(|| format!("{}/{}:manual-{}", registry, application.slug, deployment.id));

    crate::services::build_job::cleanup_orphan(&cluster.client, &cluster.namespace, &image).await;
}

#[derive(Debug, Default)]
pub struct DatabaseDeploymentStore;

impl DeploymentStore for DatabaseDeploymentStore {
    async fn set_status(&self, deployment_id: i64, state: DeploymentState) -> Result<(), String> {
        let mut deployment = Deployment::find_or_fail(deployment_id)
            .await
            .map_err(|error| error.to_string())?;

        let finished_at: Option<laravel::time::Timestamp> =
            if matches!(state, stratus_domain::DeploymentState::Succeeded) {
                Some(laravel::now().into())
            } else {
                deployment.finished_at
            };

        update!(deployment {
            status: state.as_str().to_string(),
            finished_at
        })
        .await
        .map_err(|error| error.to_string())?;

        Ok(())
    }

    async fn set_build(
        &self,
        deployment_id: i64,
        image: &str,
        digest: &str,
        logs: &str,
        commit: Option<&str>,
    ) -> Result<(), String> {
        let mut deployment = Deployment::find_or_fail(deployment_id)
            .await
            .map_err(|error| error.to_string())?;
        let commit_sha = commit
            .map(ToString::to_string)
            .unwrap_or_else(|| deployment.commit_sha.clone());

        update!(deployment {
            image: Some(image.to_string()),
            digest: Some(digest.to_string()),
            logs: Some(logs.to_string()),
            started_at: Some(laravel::now()),
            commit_sha,
        })
        .await
        .map_err(|error| error.to_string())?;

        Ok(())
    }

    async fn set_config(&self, deployment_id: i64, config: &str) -> Result<(), String> {
        let mut deployment = Deployment::find_or_fail(deployment_id)
            .await
            .map_err(|error| error.to_string())?;

        update!(deployment {
            config: Some(crate::services::snapshots::seal(config))
        })
        .await
        .map_err(|error| error.to_string())?;

        Ok(())
    }

    async fn status(&self, deployment_id: i64) -> Result<Option<String>, String> {
        match Deployment::find(deployment_id).await {
            Ok(Some(deployment)) => Ok(Some(deployment.status)),
            Ok(None) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    async fn set_failure(&self, deployment_id: i64, reason: &str) -> Result<(), String> {
        let mut deployment = Deployment::find_or_fail(deployment_id)
            .await
            .map_err(|error| error.to_string())?;

        update!(deployment {
            failure_reason: Some(reason.to_string()),
            finished_at: Some(laravel::now()),
        })
        .await
        .map_err(|error| error.to_string())?;

        Ok(())
    }
}

pub struct OperatorDeployTarget {
    client: kube::Client,
    namespace: String,
    environment: String,
    /// Application runtime, used to merge runtime-specific env defaults.
    runtime: String,
    /// Staged configuration applied together with the image (see
    /// `services::config_staging`).
    pending: serde_json::Value,
}

impl OperatorDeployTarget {
    pub async fn connect(
        namespace: impl Into<String>,
        environment: impl Into<String>,
        runtime: impl Into<String>,
        pending: serde_json::Value,
    ) -> Result<Self, kube::Error> {
        Ok(Self {
            client: kube::Client::try_default().await?,
            namespace: namespace.into(),
            environment: environment.into(),
            runtime: runtime.into(),
            pending,
        })
    }

    /// Use an already-resolved client and namespace (multi-cluster routing).
    pub fn with_client(
        client: kube::Client,
        namespace: impl Into<String>,
        environment: impl Into<String>,
        runtime: impl Into<String>,
        pending: serde_json::Value,
    ) -> Self {
        Self {
            client,
            namespace: namespace.into(),
            environment: environment.into(),
            runtime: runtime.into(),
            pending,
        }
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
}

impl OperatorDeployTarget {
    async fn command_logs(&self, job: &str) -> Result<String, String> {
        self.container_logs(job, "deploy").await
    }

    async fn container_logs(&self, job: &str, container: &str) -> Result<String, String> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let list = pods
            .list(&kube::api::ListParams::default().labels(&format!("job-name={job}")))
            .await
            .map_err(|error| error.to_string())?;
        let Some(pod) = list.items.first() else {
            return Ok(String::new());
        };
        let Some(name) = pod.metadata.name.clone() else {
            return Ok(String::new());
        };

        pods.logs(
            &name,
            &LogParams {
                container: Some(container.to_string()),
                ..Default::default()
            },
        )
        .await
        .map_err(|error| error.to_string())
    }
}

/// A staged command wins over the applied spec; a staged null clears it.
fn staged_or_applied<'a>(pending: &'a serde_json::Value, key: &str, applied: Option<&'a str>) -> Option<&'a str> {
    match pending.get(key) {
        Some(serde_json::Value::String(command)) => Some(command.as_str()),
        Some(serde_json::Value::Null) => None,
        _ => applied,
    }
}

/// The command to run before rollout. An explicit environment command wins;
/// platform-built images fall back to the build plan's default, while prebuilt
/// images must opt in because their binary layout is unknown.
fn deploy_command(explicit: Option<&str>, plan: &BuildPlan, prebuilt: bool) -> Option<String> {
    match explicit.map(str::trim).filter(|command| !command.is_empty()) {
        Some(command) => Some(command.to_string()),
        None if !prebuilt => Some(plan.deploy_command.clone()),
        None => None,
    }
}

/// Add missing runtime defaults to a command Job's env list. Explicit values
/// (including staged overrides) win; a staged removal falls back to the
/// platform default so Go never inherits PHP's `DB_CONNECTION=pgsql` from a
/// resource secret.
fn apply_runtime_env_defaults_to_vars(env: &mut Vec<EnvVar>, runtime: &str, host: &str) {
    if host.is_empty() {
        return;
    }
    for (key, value) in crate::services::environments::runtime_env_defaults(runtime, host) {
        if !env.iter().any(|variable| variable.name == key) {
            env.push(EnvVar {
                name: key,
                value: Some(value),
                ..Default::default()
            });
        }
    }
}

/// Restore runtime defaults that a staged env patch removes (or that an older
/// environment never received) into the rollout's env patch.
fn merge_runtime_env_defaults_into_patch(
    applied: &serde_json::Map<String, serde_json::Value>,
    pending: &mut serde_json::Map<String, serde_json::Value>,
    runtime: &str,
    host: &str,
) {
    if host.is_empty() {
        return;
    }
    let mut effective: BTreeSet<String> = applied.keys().cloned().collect();
    for (key, value) in pending.iter() {
        if value.is_null() {
            effective.remove(key);
        } else {
            effective.insert(key.clone());
        }
    }
    for (key, value) in crate::services::environments::runtime_env_defaults(runtime, host) {
        if !effective.contains(&key) {
            pending.insert(key.clone(), json!(value));
            effective.insert(key);
        }
    }
}

/// Registry pull secret names configured on an environment spec.
fn pull_secrets_from(spec: &serde_json::Value) -> Option<Vec<String>> {
    let names = crate::services::environments::image_pull_secrets_from_spec(spec);
    (!names.is_empty()).then_some(names)
}

/// Convert pull secret names for a pod spec, where Kubernetes expects objects.
fn local_pull_secrets(names: Option<Vec<String>>) -> Option<Vec<LocalObjectReference>> {
    names.map(|names| names.into_iter().map(|name| LocalObjectReference { name }).collect())
}

/// Configured pull secrets plus the generated registry pull secret when the
/// image comes from the credentialed application registry.
async fn pull_secrets_for_image(
    client: &kube::Client,
    namespace: &str,
    spec: &serde_json::Value,
    image: &str,
) -> Result<Option<Vec<String>>, String> {
    let mut secrets = pull_secrets_from(spec).unwrap_or_default();
    let generated = crate::services::registry::ensure_pull_secret(client, namespace, image).await?;
    if let Some(name) = generated
        && !secrets.iter().any(|existing| existing == &name)
    {
        secrets.push(name);
    }
    Ok((!secrets.is_empty()).then_some(secrets))
}

impl DeployTarget for OperatorDeployTarget {
    async fn run_commands(&self, plan: &BuildPlan, build: &BuildOutput) -> Result<(), String> {
        let Some(environment) = self
            .environments()
            .get_opt(&self.environment)
            .await
            .map_err(|error| error.to_string())?
        else {
            return Ok(());
        };

        let pull_secrets = local_pull_secrets(
            pull_secrets_for_image(&self.client, &self.namespace, &environment.data, &build.image).await?,
        );

        // A staged command applies to the deployment that stages it, exactly
        // like staged variables: the command runs before the rollout patch.
        let explicit = staged_or_applied(
            &self.pending,
            "deployCommand",
            environment
                .data
                .pointer("/spec/deployCommand")
                .and_then(serde_json::Value::as_str),
        );
        let Some(command) = deploy_command(explicit, plan, build.digest == "prebuilt") else {
            return Ok(());
        };

        let mut env = environment
            .data
            .pointer("/spec/env")
            .and_then(serde_json::Value::as_object)
            .map(|env| {
                env.iter()
                    .filter_map(|(key, value)| {
                        value.as_str().map(|value| EnvVar {
                            name: key.clone(),
                            value: Some(crate::services::secrets_at_rest::open_value(value)),
                            ..Default::default()
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        // Deploy commands run before the rollout, so staged variables and
        // resources reach them here instead of through the spec.
        if let Some(patch) = self.pending.get("env").and_then(serde_json::Value::as_object) {
            for (key, value) in patch {
                match value.as_str() {
                    Some(value) => {
                        let value = crate::services::secrets_at_rest::open_value(value);
                        match env.iter_mut().find(|variable| variable.name == *key) {
                            Some(variable) => variable.value = Some(value),
                            None => env.push(EnvVar {
                                name: key.clone(),
                                value: Some(value),
                                ..Default::default()
                            }),
                        }
                    }
                    None => env.retain(|variable| variable.name != *key),
                }
            }
        }

        let primary_host = self
            .pending
            .get("hosts")
            .and_then(serde_json::Value::as_array)
            .or_else(|| {
                environment
                    .data
                    .pointer("/spec/hosts")
                    .and_then(serde_json::Value::as_array)
            })
            .and_then(|hosts| hosts.first())
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        apply_runtime_env_defaults_to_vars(&mut env, &self.runtime, primary_host);

        let mut env_from = Vec::new();
        if let Some(organization) = environment
            .data
            .pointer("/spec/organization")
            .and_then(serde_json::Value::as_str)
            .filter(|organization| !organization.is_empty())
        {
            env_from.push(EnvFromSource {
                secret_ref: Some(SecretEnvSource {
                    name: format!("org-{organization}-secrets"),
                    optional: Some(true),
                }),
                ..Default::default()
            });
        }
        let mut resources: Vec<String> = Vec::new();
        for list in [
            environment
                .data
                .pointer("/spec/resources")
                .and_then(serde_json::Value::as_array),
            self.pending.get("resources").and_then(serde_json::Value::as_array),
        ]
        .into_iter()
        .flatten()
        {
            for resource in list.iter().filter_map(serde_json::Value::as_str) {
                if !resources.iter().any(|existing| existing == resource) {
                    resources.push(resource.to_string());
                }
            }
        }
        for resource in resources {
            env_from.push(EnvFromSource {
                secret_ref: Some(SecretEnvSource {
                    name: format!("{resource}-env"),
                    optional: Some(true),
                }),
                ..Default::default()
            });
        }
        env_from.push(EnvFromSource {
            secret_ref: Some(SecretEnvSource {
                name: format!("{}-secrets", self.environment),
                optional: Some(true),
            }),
            ..Default::default()
        });

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let name = format!("{}-deploy-{stamp}", self.environment);
        let job = Job {
            metadata: ObjectMeta {
                name: Some(name.clone()),
                namespace: Some(self.namespace.clone()),
                labels: Some(BTreeMap::from([(
                    "stratus.dev/deploy-command".to_string(),
                    self.environment.clone(),
                )])),
                ..Default::default()
            },
            spec: Some(JobSpec {
                backoff_limit: Some(0),
                template: PodTemplateSpec {
                    metadata: Some(ObjectMeta {
                        labels: Some(BTreeMap::from([
                            ("stratus.dev/component".to_string(), "deploy-command".to_string()),
                            ("stratus.dev/deploy-command".to_string(), self.environment.clone()),
                        ])),
                        ..Default::default()
                    }),
                    spec: Some(PodSpec {
                        restart_policy: Some("Never".to_string()),
                        containers: vec![Container {
                            name: "deploy".to_string(),
                            image: Some(build.image.clone()),
                            command: Some(vec!["sh".to_string(), "-c".to_string(), command.to_string()]),
                            env: Some(env),
                            env_from: Some(env_from),
                            ..Default::default()
                        }],
                        image_pull_secrets: pull_secrets.clone(),
                        ..Default::default()
                    }),
                },
                ..Default::default()
            }),
            ..Default::default()
        };

        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        jobs.patch(
            &name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(job),
        )
        .await
        .map_err(|error| error.to_string())?;

        let mut finished = false;
        for _ in 0..150 {
            if let Ok(Some(job)) = jobs.get_opt(&name).await {
                let status = job.status.unwrap_or_default();
                if status.succeeded.unwrap_or(0) > 0 {
                    finished = true;
                    break;
                }
                if status.failed.unwrap_or(0) > 0 {
                    let logs = self.command_logs(&name).await.unwrap_or_default();
                    let _ = jobs.delete(&name, &DeleteParams::background()).await;
                    return Err(format!("deploy command failed: {logs}"));
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }

        let logs = self.command_logs(&name).await.unwrap_or_default();
        let _ = jobs.delete(&name, &DeleteParams::background()).await;

        if !finished {
            return Err("deploy command timed out".to_string());
        }

        crate::services::audit::record(
            "deployment.commands",
            "environment",
            &self.environment,
            json!({ "command": command, "output": logs.chars().take(1000).collect::<String>() }),
        )
        .await;

        Ok(())
    }

    /// Apply the image and the staged configuration in one patch, so the
    /// operator rolls out once and the release captures code and config
    /// together.
    async fn roll_out(&self, _plan: &BuildPlan, build: &BuildOutput) -> Result<serde_json::Value, String> {
        // Only configuration keys belong in the spec patch; staged secret
        // names are markers for the Secret, not spec fields.
        let mut spec = serde_json::Map::new();
        for key in crate::services::config_staging::CONFIG_KEYS {
            if let Some(value) = self.pending.get(*key) {
                let value = if *key == "env" {
                    crate::services::secrets_at_rest::seal_pending_env(value)
                } else {
                    value.clone()
                };
                spec.insert((*key).to_string(), value);
            }
        }
        if let Some(hosts) = self.pending.get("hosts") {
            spec.insert("hosts".to_string(), hosts.clone());
        }
        if let Some(secrets) = self.pending.get("secrets").and_then(serde_json::Value::as_object) {
            let mut env = spec
                .get("env")
                .and_then(serde_json::Value::as_object)
                .cloned()
                .unwrap_or_default();
            for key in secrets.keys() {
                // Drop the CR copy so the Secret value (already written) wins.
                env.insert(key.clone(), serde_json::Value::Null);
            }
            spec.insert("env".to_string(), serde_json::Value::Object(env));
        }
        let applied_spec = self
            .environments()
            .get_opt(&self.environment)
            .await
            .map_err(|error| error.to_string())?
            .and_then(|environment| environment.data.get("spec").cloned())
            .unwrap_or_else(|| json!({}));
        // Existing environments created before platform defaults were injected
        // pick them up on the next deploy; explicit env (applied or staged,
        // including staged removals) always wins.
        let primary_host = self
            .pending
            .get("hosts")
            .and_then(serde_json::Value::as_array)
            .or_else(|| applied_spec.get("hosts").and_then(serde_json::Value::as_array))
            .and_then(|hosts| hosts.first())
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        if !primary_host.is_empty() {
            let applied_env = applied_spec
                .get("env")
                .and_then(serde_json::Value::as_object)
                .cloned()
                .unwrap_or_default();
            let mut env = spec
                .get("env")
                .and_then(serde_json::Value::as_object)
                .cloned()
                .unwrap_or_default();
            merge_runtime_env_defaults_into_patch(&applied_env, &mut env, &self.runtime, primary_host);
            if !env.is_empty() {
                spec.insert("env".to_string(), serde_json::Value::Object(env));
            }
        }
        spec.insert("image".to_string(), json!(build.image));
        if let Some(pull_secrets) =
            pull_secrets_for_image(&self.client, &self.namespace, &applied_spec, &build.image).await?
        {
            spec.insert("imagePullSecrets".to_string(), json!(pull_secrets));
        }

        let environment = self
            .environments()
            .patch(
                &self.environment,
                &PatchParams::default(),
                &Patch::Merge(json!({ "spec": spec })),
            )
            .await
            .map_err(|error| error.to_string())?;

        let mut applied_pending = self.pending.clone();
        if let Some(pending) = applied_pending.as_object_mut() {
            pending.remove("hosts");
        }
        if self.pending.get("hosts").is_some() {
            crate::services::config_staging::clear_hosts(&self.environment).await?;
        }
        crate::services::config_staging::clear_if_applied(&self.environment, &applied_pending).await?;

        let applied = environment.data.get("spec").cloned().unwrap_or_else(|| json!({}));
        Ok(crate::services::config_staging::config_from_spec(&applied))
    }

    async fn wait_ready(&self, image: &str) -> Result<(), String> {
        let deployments: Api<K8sDeployment> = Api::namespaced(self.client.clone(), &self.namespace);
        let since = Utc::now();

        for _ in 0..90 {
            if let Ok(Some(deployment)) = deployments.get_opt(&self.environment).await {
                let current_image = deployment
                    .spec
                    .as_ref()
                    .and_then(|spec| spec.template.spec.as_ref())
                    .and_then(|spec| spec.containers.first())
                    .and_then(|container| container.image.as_deref());
                if current_image != Some(image) {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }

                let generation = deployment.metadata.generation.unwrap_or(0);
                let desired = deployment.spec.as_ref().and_then(|spec| spec.replicas).unwrap_or(1);
                let status = deployment.status.unwrap_or_default();
                let observed = status.observed_generation.unwrap_or(0);
                let updated = status.updated_replicas.unwrap_or(0);
                let available = status.available_replicas.unwrap_or(0);
                let unavailable = status.unavailable_replicas.unwrap_or(0);
                if rollout_failed(&status, since) {
                    return Err("rollout deadline exceeded".to_string());
                }

                // The old ReplicaSet can still be ready while the new one is
                // rolling out, so require the expected image, observed
                // generation, updated replicas, and no unavailable pods.
                if observed >= generation && updated >= desired && available >= desired && unavailable == 0 {
                    return Ok(());
                }
            }

            tokio::time::sleep(Duration::from_secs(2)).await;
        }

        Err("deployment did not finish rolling out within 180 seconds".to_string())
    }

    async fn rollback(&self, image: &str, config: Option<&serde_json::Value>) -> Result<(), String> {
        let mut spec = config
            .and_then(serde_json::Value::as_object)
            .cloned()
            .unwrap_or_default();
        spec.insert("image".to_string(), json!(image));
        let base = serde_json::Value::Object(spec.clone());
        if let Some(pull_secrets) = pull_secrets_for_image(&self.client, &self.namespace, &base, image).await? {
            spec.insert("imagePullSecrets".to_string(), json!(pull_secrets));
        }

        self.environments()
            .patch(
                &self.environment,
                &PatchParams::default(),
                &Patch::Merge(json!({ "spec": spec })),
            )
            .await
            .map_err(|error| error.to_string())?;

        self.wait_ready(image).await
    }

    async fn post_deploy(&self) -> Result<(), String> {
        let Some(environment) = self
            .environments()
            .get_opt(&self.environment)
            .await
            .map_err(|error| error.to_string())?
        else {
            return Ok(());
        };

        let command = staged_or_applied(
            &self.pending,
            "postDeployCommand",
            environment
                .data
                .pointer("/spec/postDeployCommand")
                .and_then(serde_json::Value::as_str),
        )
        .map(str::trim)
        .filter(|command| !command.is_empty());
        let Some(command) = command else {
            return Ok(());
        };

        let image = environment
            .data
            .pointer("/spec/image")
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string)
            .unwrap_or_else(|| {
                format!(
                    "stratus/{}:{}",
                    environment
                        .data
                        .pointer("/spec/application")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or(&self.environment),
                    environment
                        .data
                        .pointer("/spec/branch")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("main")
                )
            });
        let pull_secrets =
            local_pull_secrets(pull_secrets_for_image(&self.client, &self.namespace, &environment.data, &image).await?);

        let env = environment
            .data
            .pointer("/spec/env")
            .and_then(serde_json::Value::as_object)
            .map(|env| {
                env.iter()
                    .filter_map(|(key, value)| {
                        value.as_str().map(|value| EnvVar {
                            name: key.clone(),
                            value: Some(crate::services::secrets_at_rest::open_value(value)),
                            ..Default::default()
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let mut env_from = vec![EnvFromSource {
            secret_ref: Some(SecretEnvSource {
                name: format!("{}-secrets", self.environment),
                optional: Some(true),
            }),
            ..Default::default()
        }];
        for resource in environment
            .data
            .pointer("/spec/resources")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
        {
            env_from.push(EnvFromSource {
                secret_ref: Some(SecretEnvSource {
                    name: format!("{resource}-env"),
                    optional: Some(true),
                }),
                ..Default::default()
            });
        }

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let name = format!("{}-post-{stamp}", self.environment);
        let job = Job {
            metadata: ObjectMeta {
                name: Some(name.clone()),
                namespace: Some(self.namespace.clone()),
                labels: Some(BTreeMap::from([(
                    "stratus.dev/post-deploy".to_string(),
                    self.environment.clone(),
                )])),
                annotations: Some(BTreeMap::from([(
                    "stratus.dev/command".to_string(),
                    command.to_string(),
                )])),
                ..Default::default()
            },
            spec: Some(JobSpec {
                backoff_limit: Some(0),
                ttl_seconds_after_finished: Some(3600),
                template: PodTemplateSpec {
                    metadata: Some(ObjectMeta {
                        labels: Some(BTreeMap::from([
                            ("stratus.dev/component".to_string(), "post-deploy".to_string()),
                            ("stratus.dev/post-deploy".to_string(), self.environment.clone()),
                        ])),
                        ..Default::default()
                    }),
                    spec: Some(PodSpec {
                        restart_policy: Some("Never".to_string()),
                        containers: vec![Container {
                            name: "post-deploy".to_string(),
                            image: Some(image),
                            command: Some(vec!["sh".to_string(), "-c".to_string(), command.to_string()]),
                            env: Some(env),
                            env_from: Some(env_from),
                            ..Default::default()
                        }],
                        image_pull_secrets: pull_secrets.clone(),
                        ..Default::default()
                    }),
                },
                ..Default::default()
            }),
            ..Default::default()
        };

        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        jobs.patch(
            &name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(job),
        )
        .await
        .map_err(|error| error.to_string())?;

        for _ in 0..300 {
            let Some(job) = jobs.get_opt(&name).await.map_err(|error| error.to_string())? else {
                break;
            };
            let status = job.status.unwrap_or_default();
            if status.succeeded.unwrap_or(0) > 0 {
                return Ok(());
            }
            if status.failed.unwrap_or(0) > 0 {
                let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
                let logs = match pods
                    .list(&kube::api::ListParams::default().labels(&format!("job-name={name}")))
                    .await
                {
                    Ok(list) => match list.items.first().and_then(|pod| pod.metadata.name.clone()) {
                        Some(pod) => pods
                            .logs(
                                &pod,
                                &LogParams {
                                    container: Some("post-deploy".to_string()),
                                    ..Default::default()
                                },
                            )
                            .await
                            .unwrap_or_default(),
                        None => String::new(),
                    },
                    Err(_) => String::new(),
                };
                let tail = logs
                    .chars()
                    .rev()
                    .take(500)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect::<String>();
                return Err(format!("post-deploy command failed: {tail}"));
            }

            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }

        Err("post-deploy command did not finish within 5 minutes".to_string())
    }

    async fn restart_workers(&self, image: &str) -> Result<(), String> {
        let Some(command) = crate::services::runtime_commands::queue_restart_command(&self.runtime, "") else {
            return Ok(());
        };
        let Some(environment) = self
            .environments()
            .get_opt(&self.environment)
            .await
            .map_err(|error| error.to_string())?
        else {
            return Ok(());
        };
        let pull_secrets =
            local_pull_secrets(pull_secrets_for_image(&self.client, &self.namespace, &environment.data, image).await?);
        let env = environment
            .data
            .pointer("/spec/env")
            .and_then(serde_json::Value::as_object)
            .map(|env| {
                env.iter()
                    .filter_map(|(key, value)| {
                        value.as_str().map(|value| EnvVar {
                            name: key.clone(),
                            value: Some(crate::services::secrets_at_rest::open_value(value)),
                            ..Default::default()
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut env_from = vec![EnvFromSource {
            secret_ref: Some(SecretEnvSource {
                name: format!("{}-secrets", self.environment),
                optional: Some(true),
            }),
            ..Default::default()
        }];
        for resource in environment
            .data
            .pointer("/spec/resources")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
        {
            env_from.push(EnvFromSource {
                secret_ref: Some(SecretEnvSource {
                    name: format!("{resource}-env"),
                    optional: Some(true),
                }),
                ..Default::default()
            });
        }

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let name = format!("{}-queue-restart-{stamp}", self.environment);
        let job = Job {
            metadata: ObjectMeta {
                name: Some(name.clone()),
                namespace: Some(self.namespace.clone()),
                labels: Some(BTreeMap::from([(
                    "stratus.dev/queue-restart".to_string(),
                    self.environment.clone(),
                )])),
                annotations: Some(BTreeMap::from([("stratus.dev/command".to_string(), command.join(" "))])),
                ..Default::default()
            },
            spec: Some(JobSpec {
                backoff_limit: Some(0),
                ttl_seconds_after_finished: Some(600),
                template: PodTemplateSpec {
                    metadata: Some(ObjectMeta {
                        labels: Some(BTreeMap::from([
                            ("stratus.dev/component".to_string(), "queue-restart".to_string()),
                            ("stratus.dev/queue-restart".to_string(), self.environment.clone()),
                        ])),
                        ..Default::default()
                    }),
                    spec: Some(PodSpec {
                        restart_policy: Some("Never".to_string()),
                        containers: vec![Container {
                            name: "queue-restart".to_string(),
                            image: Some(image.to_string()),
                            command: Some(command),
                            env: Some(env),
                            env_from: Some(env_from),
                            ..Default::default()
                        }],
                        image_pull_secrets: pull_secrets,
                        ..Default::default()
                    }),
                },
                ..Default::default()
            }),
            ..Default::default()
        };

        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        jobs.patch(
            &name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(job),
        )
        .await
        .map_err(|error| error.to_string())?;

        let mut succeeded = false;
        for _ in 0..30 {
            if let Ok(Some(job)) = jobs.get_opt(&name).await {
                let status = job.status.unwrap_or_default();
                if status.succeeded.unwrap_or(0) > 0 {
                    succeeded = true;
                    break;
                }
                if status.failed.unwrap_or(0) > 0 {
                    let logs = self.container_logs(&name, "queue-restart").await.unwrap_or_default();
                    let _ = jobs.delete(&name, &DeleteParams::background()).await;
                    return Err(format!("queue:restart failed: {logs}"));
                }
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let _ = jobs.delete(&name, &DeleteParams::background()).await;

        if !succeeded {
            return Err("queue:restart timed out".to_string());
        }
        Ok(())
    }

    async fn capture_schedule(&self, image: &str) -> Result<Option<Vec<String>>, String> {
        let Some(command) = crate::services::runtime_commands::schedule_capture_command(&self.runtime) else {
            return Ok(None);
        };
        let Some(environment) = self
            .environments()
            .get_opt(&self.environment)
            .await
            .map_err(|error| error.to_string())?
        else {
            return Ok(None);
        };
        let pull_secrets =
            local_pull_secrets(pull_secrets_for_image(&self.client, &self.namespace, &environment.data, image).await?);
        let env = environment
            .data
            .pointer("/spec/env")
            .and_then(serde_json::Value::as_object)
            .map(|env| {
                env.iter()
                    .filter_map(|(key, value)| {
                        value.as_str().map(|value| EnvVar {
                            name: key.clone(),
                            value: Some(crate::services::secrets_at_rest::open_value(value)),
                            ..Default::default()
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut env_from = vec![EnvFromSource {
            secret_ref: Some(SecretEnvSource {
                name: format!("{}-secrets", self.environment),
                optional: Some(true),
            }),
            ..Default::default()
        }];
        for resource in environment
            .data
            .pointer("/spec/resources")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
        {
            env_from.push(EnvFromSource {
                secret_ref: Some(SecretEnvSource {
                    name: format!("{resource}-env"),
                    optional: Some(true),
                }),
                ..Default::default()
            });
        }

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let name = format!("{}-schedule-{stamp}", self.environment);
        let job = Job {
            metadata: ObjectMeta {
                name: Some(name.clone()),
                namespace: Some(self.namespace.clone()),
                labels: Some(BTreeMap::from([(
                    "stratus.dev/schedule-capture".to_string(),
                    self.environment.clone(),
                )])),
                annotations: Some(BTreeMap::from([("stratus.dev/command".to_string(), command.join(" "))])),
                ..Default::default()
            },
            spec: Some(JobSpec {
                backoff_limit: Some(0),
                ttl_seconds_after_finished: Some(600),
                template: PodTemplateSpec {
                    metadata: Some(ObjectMeta {
                        labels: Some(BTreeMap::from([
                            ("stratus.dev/component".to_string(), "schedule-capture".to_string()),
                            ("stratus.dev/schedule-capture".to_string(), self.environment.clone()),
                        ])),
                        ..Default::default()
                    }),
                    spec: Some(PodSpec {
                        restart_policy: Some("Never".to_string()),
                        containers: vec![Container {
                            name: "schedule".to_string(),
                            image: Some(image.to_string()),
                            command: Some(command),
                            env: Some(env),
                            env_from: Some(env_from),
                            ..Default::default()
                        }],
                        image_pull_secrets: pull_secrets,
                        ..Default::default()
                    }),
                },
                ..Default::default()
            }),
            ..Default::default()
        };

        let jobs: Api<Job> = Api::namespaced(self.client.clone(), &self.namespace);
        jobs.patch(
            &name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(job),
        )
        .await
        .map_err(|error| error.to_string())?;

        let mut succeeded = false;
        for _ in 0..45 {
            if let Ok(Some(job)) = jobs.get_opt(&name).await {
                let status = job.status.unwrap_or_default();
                if status.succeeded.unwrap_or(0) > 0 {
                    succeeded = true;
                    break;
                }
                if status.failed.unwrap_or(0) > 0 {
                    let logs = self.container_logs(&name, "schedule").await.unwrap_or_default();
                    let _ = jobs.delete(&name, &DeleteParams::background()).await;
                    return Err(format!("schedule:list failed: {logs}"));
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }

        let logs = if succeeded {
            self.container_logs(&name, "schedule").await.unwrap_or_default()
        } else {
            String::new()
        };
        let _ = jobs.delete(&name, &DeleteParams::background()).await;

        if !succeeded {
            return Err("schedule:list timed out".to_string());
        }

        let expressions = stratus_domain::parse_schedule_list(&logs);
        self.environments()
            .patch(
                &self.environment,
                &PatchParams::default(),
                &Patch::Merge(json!({ "spec": { "scheduleWakeTimes": expressions } })),
            )
            .await
            .map_err(|error| error.to_string())?;

        Ok(Some(expressions))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        apply_runtime_env_defaults_to_vars, deploy_command, duration_bucket, duration_summary, local_pull_secrets,
        merge_runtime_env_defaults_into_patch, pull_secrets_from, rollout_failed, staged_or_applied,
    };
    use crate::services::build::plan_for;
    use k8s_openapi::api::apps::v1::{DeploymentCondition, DeploymentStatus};
    use k8s_openapi::apimachinery::pkg::apis::meta::v1::Time;
    use k8s_openapi::chrono::{DateTime, Utc};

    #[test]
    fn labels_duration_buckets_at_boundaries() {
        assert_eq!(duration_bucket(0), "under_5s");
        assert_eq!(duration_bucket(4), "under_5s");
        assert_eq!(duration_bucket(5), "under_30s");
        assert_eq!(duration_bucket(29), "under_30s");
        assert_eq!(duration_bucket(30), "under_2m");
        assert_eq!(duration_bucket(119), "under_2m");
        assert_eq!(duration_bucket(120), "under_10m");
        assert_eq!(duration_bucket(599), "under_10m");
        assert_eq!(duration_bucket(600), "over_10m");
    }

    #[test]
    fn summarizes_empty_and_populated_durations() {
        let empty = duration_summary(&[]);
        assert_eq!(empty["count"], 0);
        assert!(empty["average_seconds"].is_null());

        let summary = duration_summary(&[10, 30, 20, 40, 100]);
        assert_eq!(summary["count"], 5);
        assert_eq!(summary["average_seconds"], 40);
        assert_eq!(summary["p50_seconds"], 30);
        assert_eq!(summary["p95_seconds"], 100);
        assert_eq!(summary["max_seconds"], 100);
        assert_eq!(summary["buckets"]["under_5s"], 0);
        assert_eq!(summary["buckets"]["under_30s"], 2);
        assert_eq!(summary["buckets"]["under_2m"], 3);
        assert_eq!(summary["buckets"]["over_10m"], 0);

        let summary = duration_summary(&[5, 7]);
        assert_eq!(summary["average_seconds"], 6);
        assert_eq!(summary["p50_seconds"], 6);
        assert_eq!(summary["p95_seconds"], 7);
    }

    #[test]
    fn maps_spec_pull_secrets_for_command_jobs() {
        let spec = serde_json::json!({ "imagePullSecrets": ["production-registry"] });
        let secrets = pull_secrets_from(&spec).expect("pull secrets");
        assert_eq!(secrets, vec!["production-registry"]);
        let cr_spec = serde_json::json!({ "imagePullSecrets": secrets });
        assert_eq!(cr_spec["imagePullSecrets"][0], "production-registry");

        let local = local_pull_secrets(pull_secrets_from(&spec)).expect("local pull secrets");
        assert_eq!(local[0].name, "production-registry");

        assert!(pull_secrets_from(&serde_json::json!({})).is_none());
    }

    #[test]
    fn staged_commands_win_over_the_applied_spec() {
        let pending = serde_json::json!({ "deployCommand": "true" });
        assert_eq!(
            staged_or_applied(&pending, "deployCommand", Some("migrate")),
            Some("true")
        );

        let cleared = serde_json::json!({ "deployCommand": null });
        assert_eq!(staged_or_applied(&cleared, "deployCommand", Some("migrate")), None);

        let absent = serde_json::json!({});
        assert_eq!(
            staged_or_applied(&absent, "deployCommand", Some("migrate")),
            Some("migrate")
        );
    }

    #[test]
    fn deploy_command_prefers_the_environment() {
        let plan = plan_for("siren", "dev", "siren", "registry.local");

        assert_eq!(
            deploy_command(Some(" ./app migrate "), &plan, false),
            Some("./app migrate".to_string())
        );
    }

    #[test]
    fn built_images_use_the_plan_default() {
        let plan = plan_for("siren", "dev", "siren", "registry.local");

        assert_eq!(
            deploy_command(None, &plan, false),
            Some("/usr/local/bin/siren migrate --force".to_string())
        );
        assert_eq!(
            deploy_command(Some("   "), &plan, false),
            Some("/usr/local/bin/siren migrate --force".to_string())
        );
    }

    #[test]
    fn prebuilt_images_need_an_explicit_command() {
        let plan = plan_for("siren", "dev", "siren", "registry.local");

        assert_eq!(deploy_command(None, &plan, true), None);
    }

    #[test]
    fn stale_progress_deadline_condition_does_not_fail_a_fresh_rollout() {
        let since: DateTime<Utc> = DateTime::parse_from_rfc3339("2026-12-17T16:33:15Z")
            .unwrap()
            .with_timezone(&Utc);
        let condition = |updated: &str, reason: &str, status: &str| DeploymentCondition {
            type_: "Progressing".to_string(),
            status: status.to_string(),
            reason: Some(reason.to_string()),
            last_update_time: Some(Time(DateTime::parse_from_rfc3339(updated).unwrap().with_timezone(&Utc))),
            ..Default::default()
        };

        let stale = DeploymentStatus {
            conditions: Some(vec![condition(
                "2026-12-17T14:50:00Z",
                "ProgressDeadlineExceeded",
                "False",
            )]),
            ..Default::default()
        };
        assert!(!rollout_failed(&stale, since));

        let fresh = DeploymentStatus {
            conditions: Some(vec![condition(
                "2026-12-17T16:34:00Z",
                "ProgressDeadlineExceeded",
                "False",
            )]),
            ..Default::default()
        };
        assert!(rollout_failed(&fresh, since));

        let healthy = DeploymentStatus {
            conditions: Some(vec![condition(
                "2026-12-17T16:34:00Z",
                "NewReplicaSetAvailable",
                "True",
            )]),
            ..Default::default()
        };
        assert!(!rollout_failed(&healthy, since));
    }

    #[test]
    fn runtime_defaults_restore_staged_go_db_connection_removal() {
        let applied = serde_json::json!({
            "APP_ENV": "production",
            "APP_BASE_PATH": "/workspace",
            "DB_CONNECTION": "",
            "SERVER_HOST": "0.0.0.0",
            "SERVER_PORT": "8080"
        })
        .as_object()
        .cloned()
        .unwrap();
        let mut pending = serde_json::json!({
            "DB_CONNECTION": null,
            "APP_BASE_PATH": null,
            "FIXTURE_RELEASE": "v2"
        })
        .as_object()
        .cloned()
        .unwrap();

        merge_runtime_env_defaults_into_patch(&applied, &mut pending, "laravel-go", "go.example.test");

        assert_eq!(pending.get("DB_CONNECTION"), Some(&serde_json::json!("")));
        assert_eq!(pending.get("APP_BASE_PATH"), Some(&serde_json::json!("/workspace")));
        assert_eq!(pending.get("FIXTURE_RELEASE"), Some(&serde_json::json!("v2")));
        assert!(!pending.contains_key("APP_ENV"));
    }

    #[test]
    fn runtime_defaults_do_not_override_go_or_php_explicit_values() {
        let applied = serde_json::json!({ "DB_CONNECTION": "" }).as_object().cloned().unwrap();
        let mut pending = serde_json::json!({ "DB_CONNECTION": "reporting" })
            .as_object()
            .cloned()
            .unwrap();
        merge_runtime_env_defaults_into_patch(&applied, &mut pending, "laravel-go", "go.example.test");
        assert_eq!(pending.get("DB_CONNECTION"), Some(&serde_json::json!("reporting")));

        let applied = serde_json::json!({ "APP_ENV": "production" })
            .as_object()
            .cloned()
            .unwrap();
        let mut pending = serde_json::json!({ "DB_CONNECTION": "pgsql" })
            .as_object()
            .cloned()
            .unwrap();
        merge_runtime_env_defaults_into_patch(&applied, &mut pending, "php-laravel", "php.example.test");
        assert_eq!(pending.get("DB_CONNECTION"), Some(&serde_json::json!("pgsql")));
        assert!(!pending.contains_key("APP_BASE_PATH"));
    }

    #[test]
    fn command_env_restores_missing_runtime_defaults() {
        use k8s_openapi::api::core::v1::EnvVar;

        let mut env = vec![EnvVar {
            name: "FIXTURE_RELEASE".to_string(),
            value: Some("v2".to_string()),
            ..Default::default()
        }];
        apply_runtime_env_defaults_to_vars(&mut env, "laravel-go", "go.example.test");

        let value = |key: &str| {
            env.iter()
                .find(|variable| variable.name == key)
                .and_then(|variable| variable.value.clone())
        };
        assert_eq!(value("DB_CONNECTION").as_deref(), Some(""));
        assert_eq!(value("SERVER_HOST").as_deref(), Some("0.0.0.0"));
        assert_eq!(value("FIXTURE_RELEASE").as_deref(), Some("v2"));
    }
}
