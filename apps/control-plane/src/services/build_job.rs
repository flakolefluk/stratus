//! Git-source builds as Kubernetes Jobs.
//!
//! A deployment that belongs to a repository clones the repository at the
//! configured branch in an init container, mounts the generated Dockerfile from
//! a ConfigMap, and builds with an ephemeral rootless BuildKit daemon. The
//! control plane only schedules the Job and reads its logs, so it never needs
//! the source tree on its own filesystem.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use k8s_openapi::api::batch::v1::{Job, JobSpec};
use k8s_openapi::api::core::v1::{
    ConfigMap, Container, EmptyDirVolumeSource, EnvVar, EnvVarSource, Pod, PodSecurityContext, PodSpec,
    PodTemplateSpec, Secret, SecretKeySelector, SecretVolumeSource, SecurityContext, Volume, VolumeMount,
};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use kube::api::{Api, DeleteParams, LogParams, Patch, PatchParams, PropagationPolicy};

use super::build::{BuildBackend, BuildError, BuildOutput, BuildPlan};

const DEFAULT_BUILDER_IMAGE: &str = "moby/buildkit:rootless";

/// Push credentials for the configured application registry.
#[derive(Clone, Debug, PartialEq)]
pub struct RegistryAuth {
    pub username: String,
    pub password: String,
}

impl RegistryAuth {
    pub fn from_env() -> Option<Self> {
        let username = std::env::var("STRATUS_REGISTRY_USERNAME").ok()?;
        let password = std::env::var("STRATUS_REGISTRY_PASSWORD").ok()?;
        if username.trim().is_empty() {
            return None;
        }
        Some(Self { username, password })
    }
}

/// Whether a deployment should build from git.
///
/// `true` requires a repository (the caller rejects the deploy without one),
/// `false` never uses a Job, and `auto` uses one only when the repository is a
/// clone source (`owner/name` or a URL) rather than a local-source placeholder.
pub fn wants_in_cluster(mode: &str, repository: Option<&str>) -> bool {
    match mode {
        "false" => false,
        "true" => true,
        _ => repository.is_some_and(|repository| repository.contains('/')),
    }
}

/// Build a plan from a git repository in a Kubernetes Job.
#[derive(Debug, Clone)]
pub struct InClusterBuildBackend {
    pub namespace: String,
    pub repository: String,
    pub branch: String,
    /// Optional commit to check out instead of the branch head.
    pub commit: Option<String>,
    pub builder_image: String,
    pub git_token: Option<String>,
    /// PVC shared by build Jobs for the BuildKit cache; `None` disables it.
    pub cache_pvc: Option<String>,
    pub insecure_registry: bool,
    pub timeout: Duration,
    /// Declared BuildKit secret id -> value (for example `composer_auth` ->
    /// `COMPOSER_AUTH`). Written to a short-lived Kubernetes Secret and passed
    /// to `buildctl --secret`, never into the Dockerfile or build env.
    pub build_secrets: BTreeMap<String, String>,
}

impl InClusterBuildBackend {
    pub fn new(namespace: impl Into<String>, repository: impl Into<String>, branch: impl Into<String>) -> Self {
        Self {
            namespace: namespace.into(),
            repository: repository.into(),
            branch: branch.into(),
            commit: None,
            builder_image: std::env::var("STRATUS_BUILD_IMAGE").unwrap_or_else(|_| DEFAULT_BUILDER_IMAGE.to_string()),
            git_token: std::env::var("STRATUS_GIT_TOKEN")
                .ok()
                .filter(|token| !token.is_empty()),
            cache_pvc: std::env::var("STRATUS_BUILD_CACHE_PVC")
                .ok()
                .map(|name| name.trim().to_string())
                .filter(|name| !name.is_empty()),
            insecure_registry: std::env::var("STRATUS_REGISTRY_INSECURE")
                .map(|value| value != "false")
                .unwrap_or(true),
            timeout: std::env::var("STRATUS_BUILD_TIMEOUT_SECS")
                .ok()
                .and_then(|value| value.parse().ok())
                .map(Duration::from_secs)
                .unwrap_or(Duration::from_secs(1800)),
            build_secrets: BTreeMap::new(),
        }
    }

    pub fn with_commit(mut self, commit: Option<String>) -> Self {
        self.commit = commit;
        self
    }

    pub fn with_build_secrets(mut self, secrets: BTreeMap<String, String>) -> Self {
        self.build_secrets = secrets;
        self
    }

    /// A clone URL for a repository name or an explicit git URL.
    pub fn clone_url(repository: &str) -> String {
        if repository.starts_with("http://")
            || repository.starts_with("https://")
            || repository.starts_with("ssh://")
            || repository.starts_with("git://")
            || repository.starts_with("git@")
        {
            repository.to_string()
        } else {
            format!("https://github.com/{repository}.git")
        }
    }
}

impl BuildBackend for InClusterBuildBackend {
    async fn build(&self, plan: &BuildPlan, _context: &Path) -> Result<BuildOutput, BuildError> {
        let client = kube::Client::try_default()
            .await
            .map_err(|error| BuildError::BuildJob(error.to_string()))?;
        let jobs: Api<Job> = Api::namespaced(client.clone(), &self.namespace);
        let config_maps: Api<ConfigMap> = Api::namespaced(client.clone(), &self.namespace);
        let secrets: Api<Secret> = Api::namespaced(client.clone(), &self.namespace);
        let pods: Api<Pod> = Api::namespaced(client.clone(), &self.namespace);

        let name = job_name(&plan.image);
        let dockerfile_name = format!("{name}-dockerfile");
        let buildkitd_name = format!("{name}-buildkitd");
        let git_name = format!("{name}-git");
        let build_secrets_name = child_name(&name, "secrets");
        let build_secrets: BTreeMap<String, String> = plan
            .build_secrets
            .iter()
            .filter_map(|id| {
                let value = self.build_secrets.get(id)?.trim();
                (!value.is_empty()).then(|| (id.clone(), value.to_string()))
            })
            .collect();
        let build_secret_ids: Vec<String> = build_secrets.keys().cloned().collect();

        // Best effort: the build must not fail because its egress policy could
        // not be applied (for example on a cluster without NetworkPolicy).
        let _ = crate::services::egress::ensure("build").await;

        let registry = registry_host(&plan.image);
        let registry_auth = registry
            .as_deref()
            .and_then(|host| RegistryAuth::from_env().map(|auth| (host.to_string(), auth)));
        let registry_ca = std::env::var("STRATUS_REGISTRY_CA_CERT")
            .ok()
            .map(|pem| pem.trim().to_string())
            .filter(|pem| !pem.is_empty());
        let registry_auth_name = child_name(&name, "registry-auth");
        let registry_ca_name = child_name(&name, "registry-ca");
        let mut registry_hosts: Vec<String> = registry.iter().cloned().collect();
        if let Some(base_host) = registry_host(&plan.base_image)
            && !registry_hosts.contains(&base_host)
        {
            registry_hosts.push(base_host);
        }
        let cache_max_mb = self.cache_pvc.is_some().then(crate::services::build_cache::max_mb);
        let buildkitd_toml = buildkitd_config(
            &registry_hosts,
            self.insecure_registry,
            registry_ca.is_some(),
            cache_max_mb,
        );

        apply_config_map(
            &config_maps,
            &dockerfile_name,
            &self.namespace,
            "Dockerfile",
            &plan.dockerfile,
            &name,
        )
        .await?;
        apply_config_map(
            &config_maps,
            &buildkitd_name,
            &self.namespace,
            "buildkitd.toml",
            &buildkitd_toml,
            &name,
        )
        .await?;
        if let Some(pem) = &registry_ca {
            apply_config_map(&config_maps, &registry_ca_name, &self.namespace, "ca.crt", pem, &name).await?;
        }
        apply_secret(&secrets, &git_name, &self.namespace, self.git_token.as_deref(), &name).await?;
        apply_build_secrets(&secrets, &build_secrets_name, &self.namespace, &build_secrets, &name).await?;
        if let Some((host, auth)) = &registry_auth {
            let config = BTreeMap::from([(
                "config.json".to_string(),
                crate::services::registry::docker_config_json(host, &auth.username, &auth.password),
            )]);
            apply_build_secrets(&secrets, &registry_auth_name, &self.namespace, &config, &name).await?;
        }

        let job = job_manifest(
            &name,
            &self.namespace,
            &self.repository,
            &self.branch,
            self.commit.as_deref(),
            &git_name,
            &build_secrets_name,
            &build_secret_ids,
            &dockerfile_name,
            &buildkitd_name,
            &self.builder_image,
            plan,
            self.cache_pvc.as_deref(),
            registry_auth.as_ref().map(|_| registry_auth_name.as_str()),
            registry_ca.as_ref().map(|_| registry_ca_name.as_str()),
            self.insecure_registry,
            self.timeout,
        );
        if let Err(error) = jobs
            .patch(
                &name,
                &PatchParams::apply("stratus-control-plane").force(),
                &Patch::Apply(&job),
            )
            .await
        {
            cleanup(
                &jobs,
                &config_maps,
                &secrets,
                &name,
                &[&dockerfile_name, &buildkitd_name],
                &git_name,
                &build_secrets_name,
                registry_auth.as_ref().map(|_| registry_auth_name.as_str()),
                registry_ca.as_ref().map(|_| registry_ca_name.as_str()),
            )
            .await;
            return Err(BuildError::BuildJob(error.to_string()));
        }

        let outcome = self.wait_for(&jobs, &name).await;
        let raw_logs = container_logs(&pods, &name, &["build", "clone"]).await;
        cleanup(
            &jobs,
            &config_maps,
            &secrets,
            &name,
            &[&dockerfile_name, &buildkitd_name],
            &git_name,
            &build_secrets_name,
            registry_auth.as_ref().map(|_| registry_auth_name.as_str()),
            registry_ca.as_ref().map(|_| registry_ca_name.as_str()),
        )
        .await;
        let logs = redact_build_secrets(&raw_logs, &build_secrets);

        outcome.map_err(|error| BuildError::BuildJob(format!("{error}\n{logs}")))?;

        let digest = digest_from_logs(&logs).unwrap_or_else(|| "unknown".to_string());

        Ok(BuildOutput {
            image: plan.image.clone(),
            digest,
            logs: logs.clone(),
            commit: commit_from_logs(&logs),
        })
    }
}

impl InClusterBuildBackend {
    async fn wait_for(&self, jobs: &Api<Job>, name: &str) -> Result<(), String> {
        let deadline = tokio::time::Instant::now() + self.timeout;
        loop {
            let job = jobs
                .get_opt(name)
                .await
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("build job {name} disappeared"))?;
            let status = job.status.clone().unwrap_or_default();
            if status.succeeded.unwrap_or(0) > 0 {
                return Ok(());
            }
            if status.failed.unwrap_or(0) > 0 {
                let message = status
                    .conditions
                    .as_ref()
                    .and_then(|conditions| {
                        conditions
                            .iter()
                            .find(|condition| condition.type_ == "Failed")
                            .and_then(|condition| condition.message.clone())
                    })
                    .unwrap_or_else(|| "job failed".to_string());
                return Err(message);
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(format!("build job {name} timed out after {:?}", self.timeout));
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// Render `buildkitd.toml` for a build Job. When the shared cache PVC is
/// mounted, cap BuildKit's garbage collection to the configured cache limit so
/// old layer snapshots are pruned while recently used cache mounts survive.
fn buildkitd_config(
    registry_hosts: &[String],
    insecure_registry: bool,
    registry_ca: bool,
    cache_max_mb: Option<u64>,
) -> String {
    let mut config = String::new();
    if let Some(max_mb) = cache_max_mb {
        config.push_str(&format!(
            "[worker.oci]\n  gc = true\n  reservedSpace = \"1GB\"\n  maxUsedSpace = \"{max_mb}MB\"\n  minFreeSpace = \"1GB\"\n\n"
        ));
    }
    for host in registry_hosts {
        let mut lines = Vec::new();
        if insecure_registry {
            lines.push("  http = true".to_string());
        }
        if registry_ca {
            lines.push("  ca = [\"/etc/stratus-registry-ca/ca.crt\"]".to_string());
        }
        if !lines.is_empty() {
            config.push_str(&format!("[registry.\"{host}\"]\n{}\n", lines.join("\n")));
        }
    }
    config
}

#[allow(clippy::too_many_arguments)]
fn job_manifest(
    name: &str,
    namespace: &str,
    repository: &str,
    branch: &str,
    commit: Option<&str>,
    git_secret: &str,
    build_secrets_secret: &str,
    build_secret_ids: &[String],
    dockerfile_config_map: &str,
    buildkitd_config_map: &str,
    builder_image: &str,
    plan: &BuildPlan,
    cache_pvc: Option<&str>,
    registry_auth_secret: Option<&str>,
    registry_ca_config_map: Option<&str>,
    insecure_registry: bool,
    timeout: Duration,
) -> Job {
    let output = if insecure_registry {
        format!("type=image,name={},push=true,registry.insecure=true", plan.image)
    } else {
        format!("type=image,name={},push=true", plan.image)
    };
    let secret_flags = build_secret_ids
        .iter()
        .map(|id| format!("  --secret id={id},src=/run/stratus-secrets/{id} \\\n"))
        .collect::<String>();
    let prune_script = cache_pvc
        .map(|_| {
            format!(
                "/usr/bin/buildctl-daemonless.sh prune --keep-storage {} >/dev/null 2>&1 || true\n",
                crate::services::build_cache::max_mb()
            )
        })
        .unwrap_or_default();
    let build_script = format!(
        "set -eu\ncommit=$(git -c safe.directory=/src -C /src rev-parse HEAD 2>/dev/null || true)\n\
if [ -n \"$commit\" ]; then echo \"stratus-commit: $commit\"; fi\n\
/usr/bin/buildctl-daemonless.sh build \\\n  --frontend dockerfile.v0 \\\n  --local context=/src \\\n  --local dockerfile=/dockerfile \\\n  --opt filename=Dockerfile \\\n{secret_flags}  --output '{output}' \\\n  --metadata-file /tmp/meta.json\ncat /tmp/meta.json\n{prune_script}"
    );
    let clone_script = "set -eu\n\
url=\"$REPOSITORY\"\n\
if [ -n \"${GIT_TOKEN:-}\" ]; then\n\
  case \"$url\" in\n\
    https://*) url=\"https://x-access-token:${GIT_TOKEN}@${url#https://}\" ;;\n\
  esac\n\
fi\n\
if [ -n \"${COMMIT:-}\" ]; then\n\
  git clone --branch \"$BRANCH\" \"$url\" /src\n\
  git -c safe.directory=/src -C /src checkout --detach \"$COMMIT\"\n\
elif [ -n \"$BRANCH\" ]; then\n\
  git clone --depth 1 --branch \"$BRANCH\" \"$url\" /src\n\
else\n\
  git clone --depth 1 \"$url\" /src\n\
fi\n";

    let buildkit_flags = match cache_pvc {
        Some(_) => "--config /etc/buildkit/buildkitd.toml --root /cache/buildkit",
        None => "--config /etc/buildkit/buildkitd.toml",
    };

    let user = SecurityContext {
        run_as_user: Some(1000),
        run_as_group: Some(1000),
        ..Default::default()
    };
    // Label values are limited to 63 characters of lowercase alphanumerics,
    // `-`, `_`, and `.`; slugs are already close, but do not trust them.
    let build_label: String = sanitize(&plan.binary).chars().take(63).collect();

    Job {
        metadata: ObjectMeta {
            name: Some(name.to_string()),
            namespace: Some(namespace.to_string()),
            labels: Some(BTreeMap::from([
                ("stratus.dev/component".to_string(), "build".to_string()),
                ("stratus.dev/build".to_string(), build_label),
            ])),
            ..Default::default()
        },
        spec: Some(JobSpec {
            backoff_limit: Some(0),
            active_deadline_seconds: Some(timeout.as_secs().min(i64::MAX as u64) as i64),
            // Clean up abandoned/failed Jobs and their pods even if the control
            // plane that created them restarted before its own cleanup ran.
            ttl_seconds_after_finished: Some(3600),
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(BTreeMap::from([(
                        "stratus.dev/component".to_string(),
                        "build".to_string(),
                    )])),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    runtime_class_name: crate::services::isolation::build_runtime_class(),
                    // A build never needs to talk to the Kubernetes API.
                    automount_service_account_token: Some(false),
                    restart_policy: Some("Never".to_string()),
                    security_context: Some(PodSecurityContext {
                        fs_group: Some(1000),
                        ..Default::default()
                    }),
                    init_containers: Some(vec![Container {
                        name: "clone".to_string(),
                        image: Some(builder_image.to_string()),
                        image_pull_policy: Some("IfNotPresent".to_string()),
                        command: Some(vec!["sh".to_string(), "-c".to_string(), clone_script.to_string()]),
                        resources: Some(crate::services::limits::build_resources()),
                        env: Some(vec![
                            EnvVar {
                                name: "REPOSITORY".to_string(),
                                value: Some(InClusterBuildBackend::clone_url(repository)),
                                ..Default::default()
                            },
                            EnvVar {
                                name: "BRANCH".to_string(),
                                value: Some(branch.to_string()),
                                ..Default::default()
                            },
                            EnvVar {
                                name: "COMMIT".to_string(),
                                value: Some(commit.unwrap_or_default().to_string()),
                                ..Default::default()
                            },
                            EnvVar {
                                name: "GIT_TOKEN".to_string(),
                                value_from: Some(EnvVarSource {
                                    secret_key_ref: Some(SecretKeySelector {
                                        name: git_secret.to_string(),
                                        key: "token".to_string(),
                                        optional: Some(true),
                                    }),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                        ]),
                        volume_mounts: Some(vec![VolumeMount {
                            name: "src".to_string(),
                            mount_path: "/src".to_string(),
                            ..Default::default()
                        }]),
                        security_context: Some(user.clone()),
                        ..Default::default()
                    }]),
                    containers: vec![Container {
                        name: "build".to_string(),
                        image: Some(builder_image.to_string()),
                        image_pull_policy: Some("IfNotPresent".to_string()),
                        command: Some(vec!["sh".to_string(), "-c".to_string(), build_script]),
                        env: Some(
                            vec![EnvVar {
                                name: "BUILDKITD_FLAGS".to_string(),
                                value: Some(buildkit_flags.to_string()),
                                ..Default::default()
                            }]
                            .into_iter()
                            .chain(registry_auth_secret.map(|_| EnvVar {
                                name: "DOCKER_CONFIG".to_string(),
                                value: Some("/run/stratus-registry".to_string()),
                                ..Default::default()
                            }))
                            .collect(),
                        ),
                        volume_mounts: Some(
                            vec![
                                VolumeMount {
                                    name: "src".to_string(),
                                    mount_path: "/src".to_string(),
                                    ..Default::default()
                                },
                                VolumeMount {
                                    name: "dockerfile".to_string(),
                                    mount_path: "/dockerfile".to_string(),
                                    ..Default::default()
                                },
                                VolumeMount {
                                    name: "buildkitd".to_string(),
                                    mount_path: "/etc/buildkit".to_string(),
                                    ..Default::default()
                                },
                            ]
                            .into_iter()
                            .chain(cache_pvc.map(|_| VolumeMount {
                                name: "cache".to_string(),
                                mount_path: "/cache".to_string(),
                                ..Default::default()
                            }))
                            .chain((!build_secret_ids.is_empty()).then(|| VolumeMount {
                                name: "build-secrets".to_string(),
                                mount_path: "/run/stratus-secrets".to_string(),
                                read_only: Some(true),
                                ..Default::default()
                            }))
                            .chain(registry_auth_secret.map(|_| VolumeMount {
                                name: "registry-auth".to_string(),
                                mount_path: "/run/stratus-registry".to_string(),
                                read_only: Some(true),
                                ..Default::default()
                            }))
                            .chain(registry_ca_config_map.map(|_| VolumeMount {
                                name: "registry-ca".to_string(),
                                mount_path: "/etc/stratus-registry-ca".to_string(),
                                read_only: Some(true),
                                ..Default::default()
                            }))
                            .collect(),
                        ),
                        security_context: Some(SecurityContext {
                            privileged: Some(true),
                            run_as_user: Some(1000),
                            run_as_group: Some(1000),
                            ..Default::default()
                        }),
                        resources: Some(crate::services::limits::build_resources()),
                        ..Default::default()
                    }],
                    volumes: Some(
                        vec![
                            Volume {
                                name: "src".to_string(),
                                empty_dir: Some(EmptyDirVolumeSource::default()),
                                ..Default::default()
                            },
                            Volume {
                                name: "dockerfile".to_string(),
                                config_map: Some(k8s_openapi::api::core::v1::ConfigMapVolumeSource {
                                    name: dockerfile_config_map.to_string(),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                            Volume {
                                name: "buildkitd".to_string(),
                                config_map: Some(k8s_openapi::api::core::v1::ConfigMapVolumeSource {
                                    name: buildkitd_config_map.to_string(),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                        ]
                        .into_iter()
                        .chain(cache_pvc.map(|claim| Volume {
                            name: "cache".to_string(),
                            persistent_volume_claim: Some(
                                k8s_openapi::api::core::v1::PersistentVolumeClaimVolumeSource {
                                    claim_name: claim.to_string(),
                                    ..Default::default()
                                },
                            ),
                            ..Default::default()
                        }))
                        .chain((!build_secret_ids.is_empty()).then(|| Volume {
                            name: "build-secrets".to_string(),
                            secret: Some(SecretVolumeSource {
                                secret_name: Some(build_secrets_secret.to_string()),
                                default_mode: Some(0o440),
                                ..Default::default()
                            }),
                            ..Default::default()
                        }))
                        .chain(registry_auth_secret.map(|name| Volume {
                            name: "registry-auth".to_string(),
                            secret: Some(SecretVolumeSource {
                                secret_name: Some(name.to_string()),
                                default_mode: Some(0o440),
                                ..Default::default()
                            }),
                            ..Default::default()
                        }))
                        .chain(registry_ca_config_map.map(|name| Volume {
                            name: "registry-ca".to_string(),
                            config_map: Some(k8s_openapi::api::core::v1::ConfigMapVolumeSource {
                                name: name.to_string(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        }))
                        .collect(),
                    ),
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

async fn apply_config_map(
    config_maps: &Api<ConfigMap>,
    name: &str,
    namespace: &str,
    key: &str,
    value: &str,
    job: &str,
) -> Result<(), BuildError> {
    let config_map = ConfigMap {
        metadata: ObjectMeta {
            name: Some(name.to_string()),
            namespace: Some(namespace.to_string()),
            labels: Some(BTreeMap::from([("stratus.dev/build".to_string(), job.to_string())])),
            ..Default::default()
        },
        data: Some(BTreeMap::from([(key.to_string(), value.to_string())])),
        ..Default::default()
    };
    config_maps
        .patch(
            name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(&config_map),
        )
        .await
        .map_err(|error| BuildError::BuildJob(error.to_string()))
        .map(|_| ())
}

async fn apply_secret(
    secrets: &Api<Secret>,
    name: &str,
    namespace: &str,
    token: Option<&str>,
    job: &str,
) -> Result<(), BuildError> {
    let secret = Secret {
        metadata: ObjectMeta {
            name: Some(name.to_string()),
            namespace: Some(namespace.to_string()),
            labels: Some(BTreeMap::from([("stratus.dev/build".to_string(), job.to_string())])),
            ..Default::default()
        },
        string_data: Some(BTreeMap::from([(
            "token".to_string(),
            token.unwrap_or_default().to_string(),
        )])),
        type_: Some("Opaque".to_string()),
        ..Default::default()
    };
    secrets
        .patch(
            name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(&secret),
        )
        .await
        .map_err(|error| BuildError::BuildJob(error.to_string()))
        .map(|_| ())
}

async fn apply_build_secrets(
    secrets: &Api<Secret>,
    name: &str,
    namespace: &str,
    values: &BTreeMap<String, String>,
    job: &str,
) -> Result<(), BuildError> {
    if values.is_empty() {
        return Ok(());
    }
    let secret = Secret {
        metadata: ObjectMeta {
            name: Some(name.to_string()),
            namespace: Some(namespace.to_string()),
            labels: Some(BTreeMap::from([("stratus.dev/build".to_string(), job.to_string())])),
            ..Default::default()
        },
        string_data: Some(values.clone()),
        type_: Some("Opaque".to_string()),
        ..Default::default()
    };
    secrets
        .patch(
            name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(&secret),
        )
        .await
        .map_err(|error| BuildError::BuildJob(error.to_string()))
        .map(|_| ())
}

/// Logs currently produced by a build Job, for the deployment log view while
/// the build is still running (the full log is stored when the build finishes).
pub async fn live_logs(client: &kube::Client, namespace: &str, image: &str) -> Option<String> {
    let jobs: Api<Job> = Api::namespaced(client.clone(), namespace);
    let name = job_name(image);
    jobs.get_opt(&name).await.ok().flatten()?;

    let pods: Api<Pod> = Api::namespaced(client.clone(), namespace);
    let list = pods
        .list(&kube::api::ListParams::default().labels(&format!("job-name={name}")))
        .await
        .ok()?;
    let pod_name = list.items.first()?.metadata.name.clone()?;
    let logs = pods
        .logs(
            &pod_name,
            &LogParams {
                container: Some("build".to_string()),
                ..Default::default()
            },
        )
        .await
        .ok()?;

    (!logs.trim().is_empty()).then_some(logs)
}

/// Best-effort cleanup of a build Job and its supporting ConfigMaps/Secrets
/// when the in-memory build task is gone (cancel or control-plane restart).
pub async fn cleanup_orphan(client: &kube::Client, namespace: &str, image: &str) {
    let jobs: Api<Job> = Api::namespaced(client.clone(), namespace);
    let config_maps: Api<ConfigMap> = Api::namespaced(client.clone(), namespace);
    let secrets: Api<Secret> = Api::namespaced(client.clone(), namespace);
    let name = job_name(image);
    let dockerfile_name = format!("{name}-dockerfile");
    let buildkitd_name = format!("{name}-buildkitd");
    let git_name = format!("{name}-git");
    let build_secrets_name = child_name(&name, "secrets");
    let registry_auth_name = child_name(&name, "registry-auth");
    let registry_ca_name = child_name(&name, "registry-ca");

    cleanup(
        &jobs,
        &config_maps,
        &secrets,
        &name,
        &[&dockerfile_name, &buildkitd_name],
        &git_name,
        &build_secrets_name,
        Some(&registry_auth_name),
        Some(&registry_ca_name),
    )
    .await;
}

async fn container_logs(pods: &Api<Pod>, job: &str, containers: &[&str]) -> String {
    let list = match pods
        .list(&kube::api::ListParams::default().labels(&format!("job-name={job}")))
        .await
    {
        Ok(list) => list,
        Err(error) => return format!("could not list build pods: {error}"),
    };
    let Some(pod) = list.items.first() else {
        return "build pod not found".to_string();
    };
    let Some(pod_name) = pod.metadata.name.clone() else {
        return "build pod has no name".to_string();
    };

    let mut logs = String::new();
    for container in containers {
        match pods
            .logs(
                &pod_name,
                &LogParams {
                    container: Some((*container).to_string()),
                    ..Default::default()
                },
            )
            .await
        {
            Ok(output) if !output.is_empty() => {
                logs.push_str(&format!("--- {container} ---\n{output}\n"));
            }
            Ok(_) => {}
            Err(error) => logs.push_str(&format!("--- {container} (logs unavailable: {error}) ---\n")),
        }
    }
    logs
}

#[allow(clippy::too_many_arguments)]
async fn cleanup(
    jobs: &Api<Job>,
    config_maps: &Api<ConfigMap>,
    secrets: &Api<Secret>,
    name: &str,
    config_map_names: &[&str],
    secret_name: &str,
    build_secrets_name: &str,
    registry_auth_name: Option<&str>,
    registry_ca_name: Option<&str>,
) {
    let _ = jobs
        .delete(
            name,
            &DeleteParams {
                propagation_policy: Some(PropagationPolicy::Foreground),
                ..Default::default()
            },
        )
        .await;
    for config_map in config_map_names {
        let _ = config_maps.delete(config_map, &DeleteParams::default()).await;
    }
    if let Some(registry_ca_name) = registry_ca_name {
        let _ = config_maps.delete(registry_ca_name, &DeleteParams::default()).await;
    }
    let _ = secrets.delete(secret_name, &DeleteParams::default()).await;
    let _ = secrets.delete(build_secrets_name, &DeleteParams::default()).await;
    if let Some(registry_auth_name) = registry_auth_name {
        let _ = secrets.delete(registry_auth_name, &DeleteParams::default()).await;
    }
}

/// A child Kubernetes object name kept within the 63-character limit.
fn child_name(job: &str, suffix: &str) -> String {
    let keep = 63usize.saturating_sub(suffix.len() + 1);
    format!("{}-{suffix}", &job[..job.len().min(keep)])
        .trim_end_matches('-')
        .to_string()
}

/// Remove build secret values from logs before storing or returning them.
/// Besides the raw secret, JSON credential blobs (Composer auth) contain
/// individual leaf strings (tokens/passwords) that must not leak either.
fn redact_build_secrets(logs: &str, secrets: &BTreeMap<String, String>) -> String {
    let mut redactions: Vec<String> = Vec::new();
    for value in secrets.values() {
        let trimmed = value.trim();
        if trimmed.len() >= 4 {
            redactions.push(trimmed.to_string());
        }
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(trimmed) {
            collect_json_strings(&json, &mut redactions);
        }
    }
    redactions.retain(|value| value.len() >= 4);
    redactions.sort_by_key(|value| std::cmp::Reverse(value.len()));
    redactions.dedup();
    let mut redacted = logs.to_string();
    for value in redactions {
        redacted = redacted.replace(&value, "***");
    }
    redacted
}

fn collect_json_strings(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) => out.push(text.clone()),
        serde_json::Value::Array(items) => {
            for item in items {
                collect_json_strings(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            for item in map.values() {
                collect_json_strings(item, out);
            }
        }
        _ => {}
    }
}

/// A DNS-safe Job name derived from the image name and tag.
pub fn job_name(image: &str) -> String {
    let (slug, tag) = image_parts(image);
    let slug = sanitize(&slug);
    let tag = sanitize(&tag);
    let base = format!("{slug}-build-{tag}");
    if base.len() <= 63 {
        base
    } else {
        let keep = 63usize.saturating_sub(tag.len() + 8);
        format!("{}-build-{tag}", &slug[..slug.len().min(keep)])
    }
}

fn image_parts(image: &str) -> (String, String) {
    let (without_tag, tag) = match image.rsplit_once(':') {
        Some((left, right)) if !right.contains('/') => (left, right.to_string()),
        _ => (image, "latest".to_string()),
    };
    let slug = without_tag
        .rsplit_once('/')
        .map(|(_, slug)| slug.to_string())
        .unwrap_or_else(|| without_tag.to_string());
    (slug, tag)
}

fn sanitize(value: &str) -> String {
    let value: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    value.trim_matches('-').to_string()
}

/// The clone's `git rev-parse HEAD`, echoed by the build step.
fn commit_from_logs(logs: &str) -> Option<String> {
    logs.lines()
        .find_map(|line| line.trim().strip_prefix("stratus-commit: "))
        .map(str::trim)
        .filter(|sha| (7..=40).contains(&sha.len()) && sha.chars().all(|c| c.is_ascii_hexdigit()))
        .map(ToString::to_string)
}

/// The pretty-printed metadata file is appended to the build logs; find the
/// digest field rather than parsing the whole stream as JSON.
fn digest_from_logs(logs: &str) -> Option<String> {
    let marker = "\"containerimage.digest\"";
    let start = logs.rfind(marker)? + marker.len();
    let rest = logs[start..].trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn registry_host(image: &str) -> Option<String> {
    let (registry, _) = image.split_once('/')?;
    if registry.contains('.') || registry.contains(':') || registry == "localhost" {
        Some(registry.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::build::{plan_for, plan_for_runtime};

    #[test]
    fn in_cluster_mode_only_picks_git_sources_in_auto() {
        assert!(wants_in_cluster("true", None));
        assert!(!wants_in_cluster("false", Some("flakolefluk/siren")));
        assert!(wants_in_cluster("auto", Some("flakolefluk/siren")));
        assert!(wants_in_cluster("auto", Some("https://gitlab.com/team/app.git")));
        assert!(!wants_in_cluster("auto", Some("siren")));
        assert!(!wants_in_cluster("auto", None));
    }

    #[test]
    fn repository_names_become_github_urls() {
        assert_eq!(
            InClusterBuildBackend::clone_url("flakolefluk/siren"),
            "https://github.com/flakolefluk/siren.git"
        );
        assert_eq!(
            InClusterBuildBackend::clone_url("https://gitlab.com/team/app.git"),
            "https://gitlab.com/team/app.git"
        );
        assert_eq!(
            InClusterBuildBackend::clone_url("git@github.com:team/app.git"),
            "git@github.com:team/app.git"
        );
    }

    #[test]
    fn job_names_are_dns_safe_and_short() {
        assert_eq!(
            job_name("host.docker.internal:5050/siren:manual-42"),
            "siren-build-manual-42"
        );
        assert_eq!(job_name("registry.local/My_App:latest"), "my-app-build-latest");
        let long = format!("registry.local/{}:manual-1", "a".repeat(80));
        assert!(job_name(&long).len() <= 63);
    }

    #[test]
    fn registry_host_is_derived_from_the_image() {
        assert_eq!(
            registry_host("host.docker.internal:5050/siren:manual-1").as_deref(),
            Some("host.docker.internal:5050")
        );
        assert_eq!(registry_host("siren:manual-1"), None);
    }

    #[test]
    fn commit_is_read_from_the_build_logs() {
        let logs = "stratus-commit: 1f8dad1616ab58f0f9345f149a8694cbedc48c27\nbuild output";
        assert_eq!(
            commit_from_logs(logs).as_deref(),
            Some("1f8dad1616ab58f0f9345f149a8694cbedc48c27")
        );
        assert_eq!(commit_from_logs("no commit"), None);
        assert_eq!(commit_from_logs("stratus-commit: not-a-sha"), None);
    }

    #[test]
    fn digest_is_read_from_pretty_printed_logs() {
        let logs = "build output\n{\n  \"containerimage.config.digest\": \"sha256:config\",\n  \"containerimage.digest\": \"sha256:manifest\"\n}\n--- clone ---\nCloning into '/src'...\n";
        assert_eq!(digest_from_logs(logs), Some("sha256:manifest".to_string()));
        assert_eq!(digest_from_logs("no metadata"), None);
    }

    #[test]
    fn manifest_wires_the_context_dockerfile_and_push() {
        let plan = plan_for("siren", "manual-7", "siren", "host.docker.internal:5050");
        let job = job_manifest(
            "siren-build-manual-7",
            "default",
            "flakolefluk/siren",
            "main",
            None,
            "siren-build-manual-7-git",
            "siren-build-manual-7-secrets",
            &[],
            "siren-build-manual-7-dockerfile",
            "siren-build-manual-7-buildkitd",
            "moby/buildkit:rootless",
            &plan,
            None,
            None,
            None,
            true,
            Duration::from_secs(600),
        );
        let spec = job.spec.expect("job spec");
        assert_eq!(spec.backoff_limit, Some(0));
        let pod = spec.template.spec.expect("pod spec");
        let init = pod.init_containers.expect("init containers");
        assert_eq!(init[0].name, "clone");
        assert!(
            init[0]
                .env
                .as_ref()
                .expect("clone env")
                .iter()
                .any(|env| env.name == "REPOSITORY")
        );
        let build = &pod.containers[0];
        let script = build.command.as_ref().expect("build command").join(" ");
        assert!(script.contains("context=/src"));
        assert!(script.contains("dockerfile=/dockerfile"));
        assert!(script.contains("registry.insecure=true"));
        assert_eq!(pod.volumes.as_ref().expect("volumes").len(), 3);
        assert_eq!(pod.automount_service_account_token, Some(false));

        for container in init.iter().chain(std::iter::once(build)) {
            let resources = container.resources.as_ref().expect("resource caps");
            let limits = resources.limits.as_ref().expect("limits");
            assert!(limits.contains_key("cpu"));
            assert!(limits.contains_key("memory"));
            assert!(limits.contains_key("ephemeral-storage"));
            let requests = resources.requests.as_ref().expect("requests");
            assert!(requests.contains_key("ephemeral-storage"));
        }
    }

    #[test]
    fn buildkitd_config_caps_cache_gc_and_keeps_registry_settings() {
        let config = super::buildkitd_config(&["registry.local:5000".to_string()], true, false, Some(6000));
        assert!(config.contains("[worker.oci]"));
        assert!(config.contains("gc = true"));
        assert!(config.contains("maxUsedSpace = \"6000MB\""));
        assert!(config.contains("[registry.\"registry.local:5000\"]"));
        assert!(config.contains("http = true"));

        let no_cache = super::buildkitd_config(&[], true, false, None);
        assert!(!no_cache.contains("[worker.oci]"));
    }

    #[test]
    fn cache_pvc_is_mounted_when_configured() {
        let plan = plan_for("siren", "manual-8", "siren", "host.docker.internal:5050");
        let job = job_manifest(
            "siren-build-manual-8",
            "default",
            "flakolefluk/siren",
            "main",
            None,
            "siren-build-manual-8-git",
            "siren-build-manual-8-secrets",
            &[],
            "siren-build-manual-8-dockerfile",
            "siren-build-manual-8-buildkitd",
            "moby/buildkit:rootless",
            &plan,
            Some("stratus-build-cache"),
            None,
            None,
            true,
            Duration::from_secs(600),
        );
        let pod = job.spec.expect("job spec").template.spec.expect("pod spec");
        let build = &pod.containers[0];

        assert!(
            build
                .volume_mounts
                .as_ref()
                .expect("mounts")
                .iter()
                .any(|mount| mount.name == "cache" && mount.mount_path == "/cache")
        );
        assert!(
            pod.volumes
                .as_ref()
                .expect("volumes")
                .iter()
                .any(|volume| volume.persistent_volume_claim.is_some())
        );
        let flags = build
            .env
            .as_ref()
            .expect("env")
            .iter()
            .find(|env| env.name == "BUILDKITD_FLAGS")
            .and_then(|env| env.value.clone())
            .expect("flags");
        let script = build.command.as_ref().expect("build command").join(" ");
        assert!(script.contains("buildctl-daemonless.sh prune --keep-storage"));
        assert!(flags.contains("--root /cache/buildkit"));
    }

    #[test]
    fn manifest_mounts_declared_build_secrets_for_buildkit() {
        let plan = plan_for_runtime(
            "php-laravel",
            "php-private",
            "manual-9",
            "php-private",
            "host.docker.internal:5050",
            None,
            None,
        );
        let ids = vec!["composer_auth".to_string(), "npm_token".to_string()];
        let job = job_manifest(
            "php-private-build-manual-9",
            "default",
            "https://github.com/acme/private.git",
            "main",
            None,
            "php-private-build-manual-9-git",
            "php-private-build-manual-9-secrets",
            &ids,
            "php-private-build-manual-9-dockerfile",
            "php-private-build-manual-9-buildkitd",
            "moby/buildkit:rootless",
            &plan,
            None,
            None,
            None,
            true,
            Duration::from_secs(600),
        );
        let pod = job.spec.expect("job spec").template.spec.expect("pod spec");
        let build = &pod.containers[0];
        let script = build.command.as_ref().expect("command").join(" ");
        assert!(script.contains("--secret id=composer_auth,src=/run/stratus-secrets/composer_auth"));
        assert!(script.contains("--secret id=npm_token,src=/run/stratus-secrets/npm_token"));
        assert!(
            build
                .volume_mounts
                .as_ref()
                .expect("mounts")
                .iter()
                .any(|mount| mount.name == "build-secrets"
                    && mount.mount_path == "/run/stratus-secrets"
                    && mount.read_only == Some(true))
        );
        let volume = pod
            .volumes
            .as_ref()
            .expect("volumes")
            .iter()
            .find(|volume| volume.name == "build-secrets")
            .expect("secret volume");
        let secret = volume.secret.as_ref().expect("secret source");
        assert_eq!(
            secret.secret_name.as_deref(),
            Some("php-private-build-manual-9-secrets")
        );
        assert_eq!(secret.default_mode, Some(0o440));
    }

    #[test]
    fn manifest_mounts_registry_push_credentials_and_ca() {
        let plan = plan_for("siren", "manual-10", "siren", "registry.example.com:5000");
        let job = job_manifest(
            "siren-build-manual-10",
            "default",
            "flakolefluk/siren",
            "main",
            None,
            "siren-build-manual-10-git",
            "siren-build-manual-10-secrets",
            &[],
            "siren-build-manual-10-dockerfile",
            "siren-build-manual-10-buildkitd",
            "moby/buildkit:rootless",
            &plan,
            None,
            Some("siren-build-manual-10-registry-auth"),
            Some("siren-build-manual-10-registry-ca"),
            false,
            Duration::from_secs(600),
        );
        let pod = job.spec.expect("job spec").template.spec.expect("pod spec");
        let build = &pod.containers[0];
        let script = build.command.as_ref().expect("command").join(" ");
        assert!(!script.contains("registry.insecure=true"));
        assert!(
            build
                .env
                .as_ref()
                .expect("env")
                .iter()
                .any(|env| env.name == "DOCKER_CONFIG" && env.value.as_deref() == Some("/run/stratus-registry"))
        );
        let mounts = build.volume_mounts.as_ref().expect("mounts");
        assert!(mounts.iter().any(|mount| mount.name == "registry-auth"
            && mount.mount_path == "/run/stratus-registry"
            && mount.read_only == Some(true)));
        assert!(mounts.iter().any(|mount| mount.name == "registry-ca"
            && mount.mount_path == "/etc/stratus-registry-ca"
            && mount.read_only == Some(true)));
        let volumes = pod.volumes.as_ref().expect("volumes");
        let auth = volumes
            .iter()
            .find(|volume| volume.name == "registry-auth")
            .and_then(|volume| volume.secret.as_ref())
            .expect("registry auth secret volume");
        assert_eq!(auth.secret_name.as_deref(), Some("siren-build-manual-10-registry-auth"));
        assert_eq!(auth.default_mode, Some(0o440));
        assert!(volumes.iter().any(|volume| {
            volume.name == "registry-ca"
                && volume
                    .config_map
                    .as_ref()
                    .is_some_and(|cm| cm.name == "siren-build-manual-10-registry-ca")
        }));
    }

    #[test]
    fn logs_redact_raw_and_json_build_secrets() {
        let token = "ghp_private_token_123456";
        let secrets = BTreeMap::from([
            (
                "composer_auth".to_string(),
                format!(r#"{{"bearer":{{"repo.example.test":"{token}"}}}}"#),
            ),
            ("npm_token".to_string(), "npm_secret_abcdef".to_string()),
        ]);
        let logs = format!("composer output\nauth: {token}\nnpm: npm_secret_abcdef\n");
        let redacted = redact_build_secrets(&logs, &secrets);

        assert!(!redacted.contains(token));
        assert!(!redacted.contains("npm_secret_abcdef"));
        assert!(redacted.contains("***"));
        assert!(redacted.contains("composer output"));
    }

    #[test]
    fn child_names_stay_within_the_kubernetes_limit() {
        let long = "a".repeat(63);
        let name = child_name(&long, "secrets");
        assert!(name.len() <= 63);
        assert!(name.ends_with("-secrets"));
        assert_eq!(child_name("short", "secrets"), "short-secrets");
    }
}
