//! One-off environment commands as Kubernetes Jobs.
//!
//! The Job uses the environment's image, non-secret variables, environment
//! secrets, and linked-resource secrets, so `./app migrate --force` and friends
//! run with the same configuration as the web process.

use std::collections::BTreeMap;

use k8s_openapi::api::batch::v1::{Job, JobSpec};
use k8s_openapi::api::core::v1::{
    Container, EnvFromSource, EnvVar, LocalObjectReference, PodSecurityContext, PodSpec, PodTemplateSpec,
    SecretEnvSource, SecurityContext,
};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use kube::api::{Api, DeleteParams, ListParams, LogParams, Patch, PatchParams, PropagationPolicy};
use serde_json::{Value, json};

use crate::services::audit;

pub struct CommandTarget {
    client: kube::Client,
    namespace: String,
}

impl CommandTarget {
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

    fn jobs(&self) -> Api<Job> {
        Api::namespaced(self.client.clone(), &self.namespace)
    }

    /// Enqueue a command and return the Job name.
    pub async fn run(&self, environment: &str, spec: &Value, command: &str) -> Result<String, String> {
        let image = spec
            .get("image")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .unwrap_or_else(|| {
                format!(
                    "stratus/{}:{}",
                    spec.get("application").and_then(Value::as_str).unwrap_or(environment),
                    spec.get("branch").and_then(Value::as_str).unwrap_or("main"),
                )
            });

        let pull_secrets = {
            let names = crate::services::environments::image_pull_secrets_from_spec(spec);
            if names.is_empty() {
                None
            } else {
                Some(
                    names
                        .into_iter()
                        .map(|name| LocalObjectReference { name })
                        .collect::<Vec<_>>(),
                )
            }
        };

        let env = spec
            .get("env")
            .and_then(Value::as_object)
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
                name: format!("{environment}-secrets"),
                optional: Some(true),
            }),
            ..Default::default()
        }];
        for resource in spec
            .get("resources")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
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
        let name = format!("{environment}-command-{stamp}");

        // Best effort: a missing egress policy must not block the command.
        let _ = crate::services::egress::ensure("command").await;

        let job = command_job(
            &self.namespace,
            &name,
            environment,
            &image,
            command,
            env,
            env_from,
            pull_secrets,
        );

        self.jobs()
            .patch(
                &name,
                &PatchParams::apply("stratus-control-plane").force(),
                &Patch::Apply(job),
            )
            .await
            .map_err(|error| error.to_string())?;

        audit::record(
            "command.queued",
            "environment",
            environment,
            json!({ "command": command, "job": name }),
        )
        .await;

        Ok(name)
    }

    pub async fn list(&self, environment: &str) -> Result<Vec<Value>, String> {
        let jobs = self
            .jobs()
            .list(&ListParams::default().labels(&format!("stratus.dev/command={environment}")))
            .await
            .map_err(|error| error.to_string())?;

        Ok(jobs
            .items
            .into_iter()
            .map(|job| {
                let name = job.metadata.name.unwrap_or_default();
                let command = job
                    .metadata
                    .annotations
                    .as_ref()
                    .and_then(|annotations| annotations.get("stratus.dev/command-line"))
                    .cloned();
                let status = job.status.unwrap_or_default();
                let state = if status.succeeded.unwrap_or(0) > 0 {
                    "succeeded"
                } else if status.failed.unwrap_or(0) > 0 {
                    "failed"
                } else if status.active.unwrap_or(0) > 0 {
                    "running"
                } else {
                    "queued"
                };

                json!({
                    "name": name,
                    "command": command,
                    "status": state,
                    "started_at": status.start_time.map(|time| time.0.to_string()),
                    "finished_at": status.completion_time.map(|time| time.0.to_string()),
                })
            })
            .collect())
    }

    pub async fn logs(&self, environment: &str, name: &str) -> Result<String, String> {
        let job = self
            .jobs()
            .get_opt(name)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("command {name} not found"))?;

        let belongs = job
            .metadata
            .labels
            .as_ref()
            .and_then(|labels| labels.get("stratus.dev/command"))
            .is_some_and(|owner| owner == environment);

        if !belongs {
            return Err(format!("command {name} not found"));
        }

        let pods: Api<k8s_openapi::api::core::v1::Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let list = pods
            .list(&ListParams::default().labels(&format!("job-name={name}")))
            .await
            .map_err(|error| error.to_string())?;

        let Some(pod) = list.items.first() else {
            return Ok(String::new());
        };
        let Some(pod_name) = pod.metadata.name.as_deref() else {
            return Ok(String::new());
        };

        pods.logs(
            pod_name,
            &LogParams {
                container: Some("command".to_string()),
                ..Default::default()
            },
        )
        .await
        .map_err(|error| error.to_string())
    }

    /// Delete every command Job for an environment, e.g. when it is removed.
    pub async fn delete_for(&self, environment: &str) -> Result<(), String> {
        let jobs = self
            .jobs()
            .list(&ListParams::default().labels(&format!("stratus.dev/command={environment}")))
            .await
            .map_err(|error| error.to_string())?;

        // Foreground deletion waits for the Job's pods, so a completed command
        // pod cannot outlive the environment that ran it.
        let params = DeleteParams {
            propagation_policy: Some(PropagationPolicy::Foreground),
            ..Default::default()
        };

        for job in jobs.items {
            if let Some(name) = job.metadata.name {
                let _ = self.jobs().delete(&name, &params).await;
            }
        }

        Ok(())
    }

    pub async fn delete(&self, environment: &str, name: &str) -> Result<(), String> {
        let job = self.jobs().get_opt(name).await.map_err(|error| error.to_string())?;

        let belongs = job
            .as_ref()
            .and_then(|job| job.metadata.labels.as_ref())
            .and_then(|labels| labels.get("stratus.dev/command"))
            .is_some_and(|owner| owner == environment);

        if belongs {
            self.jobs()
                .delete(
                    name,
                    &DeleteParams {
                        propagation_policy: Some(PropagationPolicy::Foreground),
                        ..Default::default()
                    },
                )
                .await
                .map_err(|error| error.to_string())?;
        }

        Ok(())
    }
}

/// The command Job manifest. Kept free-standing so its hardening (no API
/// token, no privilege escalation, resource and disk caps) is unit-testable.
#[allow(clippy::too_many_arguments)]
fn command_job(
    namespace: &str,
    name: &str,
    environment: &str,
    image: &str,
    command: &str,
    env: Vec<EnvVar>,
    env_from: Vec<EnvFromSource>,
    pull_secrets: Option<Vec<LocalObjectReference>>,
) -> Job {
    Job {
        metadata: ObjectMeta {
            name: Some(name.to_string()),
            namespace: Some(namespace.to_string()),
            labels: Some(BTreeMap::from([
                ("stratus.dev/command".to_string(), environment.to_string()),
                ("stratus.dev/component".to_string(), "command".to_string()),
            ])),
            annotations: Some(BTreeMap::from([(
                "stratus.dev/command-line".to_string(),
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
                        ("stratus.dev/component".to_string(), "command".to_string()),
                        ("stratus.dev/environment".to_string(), environment.to_string()),
                    ])),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    runtime_class_name: crate::services::isolation::tenant_runtime_class(),
                    // Commands run tenant code; they never receive a
                    // service-account token, and they cannot exceed their
                    // resource or disk caps.
                    automount_service_account_token: Some(false),
                    restart_policy: Some("Never".to_string()),
                    security_context: Some(PodSecurityContext {
                        run_as_non_root: Some(true),
                        ..Default::default()
                    }),
                    containers: vec![Container {
                        name: "command".to_string(),
                        image: Some(image.to_string()),
                        command: Some(vec!["sh".to_string(), "-c".to_string(), command.to_string()]),
                        env: Some(env),
                        env_from: Some(env_from),
                        resources: Some(crate::services::limits::command_resources()),
                        security_context: Some(SecurityContext {
                            allow_privilege_escalation: Some(false),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }],
                    image_pull_secrets: pull_secrets,
                    ..Default::default()
                }),
                ..Default::default()
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_jobs_run_without_tokens_or_privilege_and_with_caps() {
        let job = command_job(
            "default",
            "env-command-1",
            "env",
            "example.test/app:1",
            "true",
            Vec::new(),
            Vec::new(),
            None,
        );

        let labels = job
            .spec
            .as_ref()
            .expect("job spec")
            .template
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.labels.as_ref())
            .expect("pod labels");
        assert_eq!(labels.get("stratus.dev/component").map(String::as_str), Some("command"));
        assert_eq!(labels.get("stratus.dev/environment").map(String::as_str), Some("env"));
        let pod = job.spec.expect("job spec").template.spec.expect("pod spec");
        assert_eq!(pod.automount_service_account_token, Some(false));
        assert_eq!(
            pod.security_context
                .as_ref()
                .and_then(|context| context.run_as_non_root),
            Some(true)
        );

        let container = pod.containers.first().expect("container");
        let resources = container.resources.as_ref().expect("resources");
        let limits = resources.limits.as_ref().expect("limits");
        assert!(limits.contains_key("cpu"));
        assert!(limits.contains_key("memory"));
        assert!(limits.contains_key("ephemeral-storage"));
        let requests = resources.requests.as_ref().expect("requests");
        assert!(requests.contains_key("ephemeral-storage"));
        assert_eq!(
            container
                .security_context
                .as_ref()
                .and_then(|context| context.allow_privilege_escalation),
            Some(false)
        );
    }
}
