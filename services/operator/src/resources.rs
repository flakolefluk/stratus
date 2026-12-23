//! Pure builders for the Kubernetes objects an environment owns.
//!
//! Keeping these separate from the reconciler makes the desired shape testable
//! without a cluster. M1 applies them with server-side apply.

use std::collections::BTreeMap;

use k8s_openapi::ByteString;
use k8s_openapi::api::apps::v1::{Deployment, DeploymentSpec, DeploymentStrategy, RollingUpdateDeployment};
use k8s_openapi::api::batch::v1::{CronJob, CronJobSpec, Job, JobSpec, JobTemplateSpec};
use k8s_openapi::api::core::v1::{
    Capabilities, Container, ContainerPort, EnvFromSource, EnvVar, EnvVarSource, ExecAction, HTTPGetAction,
    LocalObjectReference, PersistentVolumeClaim, PersistentVolumeClaimSpec, PersistentVolumeClaimVolumeSource,
    PodSecurityContext, PodSpec, PodTemplateSpec, Probe, ResourceRequirements, Secret, SecretEnvSource,
    SecretKeySelector, SecurityContext, Service, ServiceAccount, ServicePort, ServiceSpec, TCPSocketAction, Volume,
    VolumeMount, VolumeResourceRequirements,
};
use k8s_openapi::api::networking::v1::{
    IPBlock, NetworkPolicy, NetworkPolicyEgressRule, NetworkPolicyPeer, NetworkPolicyPort, NetworkPolicySpec,
};
use k8s_openapi::api::policy::v1::{PodDisruptionBudget, PodDisruptionBudgetSpec};
use k8s_openapi::api::rbac::v1::{PolicyRule, Role, RoleBinding, RoleRef, Subject};
use k8s_openapi::apimachinery::pkg::api::resource::Quantity;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{LabelSelector, ObjectMeta};
use k8s_openapi::apimachinery::pkg::util::intstr::IntOrString;
use kube::{Resource, ResourceExt};

/// Secret annotation listing keys copied from the base environment's secret.
pub const PREVIEW_INHERITED_SECRET_KEYS: &str = "stratus.dev/preview-inherited-keys";

/// Merge a preview's inherited base secrets with its own secret values.
///
/// Base keys fill gaps, previously inherited keys follow the base (including
/// rotation and removal), and preview-specific keys always win. The returned
/// list is the set of keys the preview inherited from the base.
pub fn merge_preview_secrets(
    base: &BTreeMap<String, ByteString>,
    current: &BTreeMap<String, ByteString>,
    previous_inherited: &[String],
) -> (BTreeMap<String, ByteString>, Vec<String>) {
    let mut merged = current.clone();
    let mut inherited = Vec::new();

    for key in previous_inherited {
        if let Some(value) = base.get(key) {
            merged.insert(key.clone(), value.clone());
            inherited.push(key.clone());
        } else {
            merged.remove(key);
        }
    }
    for (key, value) in base {
        if inherited.iter().any(|existing| existing == key) || merged.contains_key(key) {
            continue;
        }
        merged.insert(key.clone(), value.clone());
        inherited.push(key.clone());
    }

    inherited.sort();
    inherited.dedup();
    (merged, inherited)
}

/// Trim a RuntimeClass name from configuration; empty means the default runtime.
fn normalized_runtime_class(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

/// Kubernetes RuntimeClass for tenant application pods, when configured.
fn tenant_runtime_class() -> Option<String> {
    normalized_runtime_class(std::env::var("STRATUS_TENANT_RUNTIME_CLASS").ok().as_deref())
}

/// Whether tenant pods get the metadata-blocking egress policy.
pub fn block_metadata() -> bool {
    std::env::var("STRATUS_BLOCK_METADATA")
        .map(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

/// The egress policy for an environment's application pods.
///
/// NetworkPolicy egress rules are allow-lists, so "block the metadata service"
/// means "allow everything except link-local". DNS goes to kube-system
/// explicitly because a deny-by-default egress policy would otherwise break
/// name resolution. Enforcement needs a policy-capable CNI (Calico, Cilium);
/// kindnet ignores NetworkPolicy.
pub fn egress_network_policy_for(environment: &Environment) -> NetworkPolicy {
    let name = environment.name_any();
    let namespace = environment.namespace().unwrap_or_else(|| "default".to_string());
    let labels = labels(environment);

    NetworkPolicy {
        metadata: ObjectMeta {
            name: Some(name),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: environment.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(NetworkPolicySpec {
            pod_selector: LabelSelector {
                match_labels: Some(BTreeMap::from([
                    (
                        "stratus.dev/application".to_string(),
                        environment.spec.application.clone(),
                    ),
                    ("stratus.dev/environment".to_string(), environment.name_any()),
                ])),
                ..Default::default()
            },
            policy_types: Some(vec!["Egress".to_string()]),
            egress: Some(vec![
                dns_egress_rule("UDP"),
                dns_egress_rule("TCP"),
                NetworkPolicyEgressRule {
                    to: Some(vec![NetworkPolicyPeer {
                        ip_block: Some(IPBlock {
                            cidr: "0.0.0.0/0".to_string(),
                            except: Some(vec!["169.254.0.0/16".to_string()]),
                        }),
                        ..Default::default()
                    }]),
                    ..Default::default()
                },
            ]),
            ..Default::default()
        }),
    }
}

fn dns_egress_rule(protocol: &str) -> NetworkPolicyEgressRule {
    NetworkPolicyEgressRule {
        ports: Some(vec![NetworkPolicyPort {
            port: Some(IntOrString::Int(53)),
            protocol: Some(protocol.to_string()),
            ..Default::default()
        }]),
        to: Some(vec![NetworkPolicyPeer {
            namespace_selector: Some(LabelSelector {
                match_labels: Some(BTreeMap::from([(
                    "kubernetes.io/metadata.name".to_string(),
                    "kube-system".to_string(),
                )])),
                ..Default::default()
            }),
            ..Default::default()
        }]),
    }
}

/// Decrypt sealed environment values before they reach a pod.
fn env_vars(env: &std::collections::BTreeMap<String, String>) -> Vec<EnvVar> {
    env.iter()
        .map(|(key, value)| EnvVar {
            name: key.clone(),
            value: Some(stratus_secrets::open(value).unwrap_or_else(|| value.clone())),
            ..Default::default()
        })
        .collect()
}

use crate::crd::{Cache, Database, Environment, EnvironmentSpec, Preview, Queue, Reverb};

pub const APP_PORT: i32 = 8080;
pub const SERVICE_PORT: i32 = 80;

pub fn labels(environment: &Environment) -> BTreeMap<String, String> {
    let mut labels = BTreeMap::new();
    labels.insert("app.kubernetes.io/name".to_string(), environment.name_any());
    labels.insert("app.kubernetes.io/managed-by".to_string(), "stratus".to_string());
    labels.insert(
        "stratus.dev/application".to_string(),
        environment.spec.application.clone(),
    );
    labels.insert("stratus.dev/environment".to_string(), environment.name_any());
    labels
}

/// Derive the `Environment` a preview runs as.
///
/// The preview inherits the base environment's image, env, and sleep policy,
/// then overrides the branch, hosts, and any explicitly set fields. Previews
/// default to scale-to-zero so idle PRs cost nothing.
pub fn environment_for_preview(preview: &Preview, base: Option<&Environment>) -> Environment {
    let name = stratus_domain::preview::environment_name(&preview.spec.application, preview.spec.pull_request);
    let namespace = preview.namespace().unwrap_or_else(|| "default".to_string());
    let base_host = base.and_then(|base| base.spec.hosts.first().map(String::as_str));

    let mut spec = base.map(|base| base.spec.clone()).unwrap_or_else(|| EnvironmentSpec {
        application: preview.spec.application.clone(),
        organization: None,
        branch: preview.spec.branch.clone(),
        replicas: 1,
        image: None,
        command: Vec::new(),
        env: BTreeMap::new(),
        resources: Vec::new(),
        scheduler: false,
        scheduler_command: Vec::new(),
        schedule_wake_times: Vec::new(),
        deploy_command: None,
        post_deploy_command: None,
        canary_weight: None,
        canary_auto_promote: None,
        canary_start_requests: None,
        canary_start_5xx: None,
        paused: false,
        deploy_locked: false,
        require_approval: false,
        maintenance: false,
        maintenance_message: None,
        security_headers: true,
        allowed_cidrs: Vec::new(),
        rate_limit_per_second: None,
        rate_limit_burst: None,
        force_https: false,
        blocked_paths: Vec::new(),
        awake_start_utc: None,
        awake_end_utc: None,
        scheduled_replicas: None,
        schedule_start_utc: None,
        schedule_end_utc: None,
        scale_to_zero: true,
        basic_auth_secret: base.and_then(|base| base.spec.basic_auth_secret.clone()),
        image_pull_secrets: base
            .map(|base| base.spec.image_pull_secrets.clone())
            .unwrap_or_default(),
        min_replicas: None,
        max_replicas: None,
        target_cpu_percent: None,
        sleep_timeout_seconds: 60,
        hosts: Vec::new(),
        health_path: None,
        health_initial_delay_seconds: None,
        health_period_seconds: None,
        cpu_request: None,
        cpu_limit: None,
        memory_request: None,
        memory_limit: None,
        canary_image: None,
        canary_replicas: None,
    });

    spec.application = preview.spec.application.clone();
    spec.branch = preview.spec.branch.clone();
    spec.replicas = preview.spec.replicas.unwrap_or(spec.replicas.max(1));
    spec.scheduled_replicas = None;
    spec.schedule_start_utc = None;
    spec.schedule_end_utc = None;
    spec.scale_to_zero = preview.spec.scale_to_zero.unwrap_or(true);
    spec.sleep_timeout_seconds = preview.spec.sleep_timeout_seconds.unwrap_or(spec.sleep_timeout_seconds);
    spec.env.extend(preview.spec.env.clone());
    if let Some(resources) = &preview.spec.resources {
        spec.resources = resources.clone();
    }

    if let Some(image) = &preview.spec.image {
        spec.image = Some(image.clone());
    }

    spec.hosts = if preview.spec.hosts.is_empty() {
        vec![stratus_domain::preview::host(
            base_host,
            &preview.spec.application,
            preview.spec.pull_request,
        )]
    } else {
        preview.spec.hosts.clone()
    };

    let mut environment = Environment::new(&name, spec);
    environment.metadata.namespace = Some(namespace.clone());
    environment.metadata.owner_references = preview.controller_owner_ref(&()).map(|owner| vec![owner]);
    environment.metadata.labels = Some(BTreeMap::from([
        ("app.kubernetes.io/managed-by".to_string(), "stratus".to_string()),
        ("stratus.dev/application".to_string(), preview.spec.application.clone()),
        ("stratus.dev/preview".to_string(), preview.name_any()),
    ]));
    environment
}

fn quantity_map(pairs: [(&str, &Option<String>); 2]) -> Option<BTreeMap<String, Quantity>> {
    let values: BTreeMap<String, Quantity> = pairs
        .into_iter()
        .filter_map(|(key, value)| value.as_ref().map(|value| (key.to_string(), Quantity(value.clone()))))
        .collect();

    (!values.is_empty()).then_some(values)
}

/// Container requests/limits from the environment's instance sizing.
fn environment_resources(environment: &Environment) -> Option<ResourceRequirements> {
    let requests = quantity_map([
        ("cpu", &environment.spec.cpu_request),
        ("memory", &environment.spec.memory_request),
    ]);
    let limits = quantity_map([
        ("cpu", &environment.spec.cpu_limit),
        ("memory", &environment.spec.memory_limit),
    ]);

    (requests.is_some() || limits.is_some()).then_some(ResourceRequirements {
        requests,
        limits,
        ..Default::default()
    })
}

/// Registry pull secrets configured on the environment, if any.
pub fn image_pull_secrets_for(environment: &Environment) -> Option<Vec<LocalObjectReference>> {
    if environment.spec.image_pull_secrets.is_empty() {
        return None;
    }

    Some(
        environment
            .spec
            .image_pull_secrets
            .iter()
            .map(|name| LocalObjectReference { name: name.clone() })
            .collect(),
    )
}

pub fn deployment_for_with_replicas(environment: &Environment, replicas: Option<i32>) -> Deployment {
    let mut deployment = deployment_for(environment);
    if let Some(spec) = deployment.spec.as_mut() {
        spec.replicas = replicas;
    }
    deployment
}

fn parse_utc_minutes(value: &str) -> Option<u16> {
    let (hours, minutes) = value.trim().split_once(':')?;
    let hours = hours.parse::<u16>().ok()?;
    let minutes = minutes.parse::<u16>().ok()?;
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// Parse the awake window into UTC minute offsets.
pub fn awake_window(environment: &Environment) -> Option<(u16, u16)> {
    let start = environment
        .spec
        .awake_start_utc
        .as_deref()
        .and_then(parse_utc_minutes)?;
    let end = environment.spec.awake_end_utc.as_deref().and_then(parse_utc_minutes)?;
    Some((start, end))
}

/// Replicas from the daily schedule when `minutes` is inside its window.
pub fn scheduled_replicas(environment: &Environment, minutes: u16) -> Option<u32> {
    let start = environment
        .spec
        .schedule_start_utc
        .as_deref()
        .and_then(parse_utc_minutes)?;
    let end = environment
        .spec
        .schedule_end_utc
        .as_deref()
        .and_then(parse_utc_minutes)?;
    let replicas = environment.spec.scheduled_replicas?;

    within_awake_window(minutes, start, end).then_some(replicas)
}

/// Whether a sleeping scale-to-zero environment is due to wake for a captured
/// scheduled task at `epoch_seconds` (UTC).
pub fn schedule_wake_due(environment: &Environment, epoch_seconds: i64) -> bool {
    environment.spec.scheduler
        && environment.spec.scale_to_zero
        && !environment.spec.paused
        && environment.spec.replicas == 0
        && environment
            .spec
            .schedule_wake_times
            .iter()
            .any(|expression| stratus_domain::cron_matches(expression, epoch_seconds))
}

/// Whether `minutes` (UTC) is inside a window, handling windows that cross midnight.
pub fn within_awake_window(minutes: u16, start: u16, end: u16) -> bool {
    if start <= end {
        minutes >= start && minutes < end
    } else {
        minutes >= start || minutes < end
    }
}

/// A PDB that lets a multi-replica app lose one pod at a time.
pub fn pod_disruption_budget_for(environment: &Environment) -> PodDisruptionBudget {
    let namespace = environment.namespace().unwrap_or_else(|| "default".to_string());

    PodDisruptionBudget {
        metadata: ObjectMeta {
            name: Some(environment.name_any()),
            namespace: Some(namespace),
            labels: Some(labels(environment)),
            owner_references: environment.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(PodDisruptionBudgetSpec {
            max_unavailable: Some(IntOrString::Int(1)),
            selector: Some(LabelSelector {
                match_labels: Some(labels(environment)),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn deployment_for(environment: &Environment) -> Deployment {
    let name = environment.name_any();
    let namespace = environment.namespace().unwrap_or_else(|| "default".to_string());
    let labels = labels(environment);
    let image = environment
        .spec
        .image
        .clone()
        .unwrap_or_else(|| format!("stratus/{}:{}", environment.spec.application, environment.spec.branch));

    let env = env_vars(&environment.spec.env);

    let initial_delay = environment.spec.health_initial_delay_seconds.unwrap_or(2);
    let period = environment.spec.health_period_seconds.unwrap_or(10);

    let probe = if environment.spec.command.is_empty() {
        Probe {
            http_get: Some(HTTPGetAction {
                path: Some(
                    environment
                        .spec
                        .health_path
                        .clone()
                        .unwrap_or_else(|| "/up".to_string()),
                ),
                port: IntOrString::Int(APP_PORT),
                ..Default::default()
            }),
            initial_delay_seconds: Some(initial_delay as i32),
            period_seconds: Some(period as i32),
            ..Default::default()
        }
    } else {
        Probe {
            tcp_socket: Some(TCPSocketAction {
                port: IntOrString::Int(APP_PORT),
                ..Default::default()
            }),
            initial_delay_seconds: Some(initial_delay as i32),
            period_seconds: Some(period as i32),
            ..Default::default()
        }
    };

    let container = Container {
        name: "app".to_string(),
        image: Some(image),
        command: if environment.spec.command.is_empty() {
            None
        } else {
            Some(environment.spec.command.clone())
        },
        ports: Some(vec![ContainerPort {
            name: Some("http".to_string()),
            container_port: APP_PORT,
            protocol: Some("TCP".to_string()),
            ..Default::default()
        }]),
        env: Some(env),
        env_from: env_from_for(environment),
        readiness_probe: Some(probe.clone()),
        liveness_probe: Some(probe),
        resources: environment_resources(environment),
        security_context: Some(SecurityContext {
            allow_privilege_escalation: Some(false),
            ..Default::default()
        }),
        ..Default::default()
    };

    Deployment {
        metadata: ObjectMeta {
            name: Some(name),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: environment.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(DeploymentSpec {
            replicas: environment
                .spec
                .max_replicas
                .is_none()
                .then_some(environment.spec.replicas as i32),
            strategy: Some(DeploymentStrategy {
                type_: Some("RollingUpdate".to_string()),
                rolling_update: Some(RollingUpdateDeployment {
                    max_unavailable: Some(IntOrString::Int(0)),
                    max_surge: Some(IntOrString::Int(1)),
                }),
            }),
            min_ready_seconds: Some(5),
            progress_deadline_seconds: Some(300),
            revision_history_limit: Some(5),
            selector: LabelSelector {
                match_labels: Some(labels.clone()),
                ..Default::default()
            },
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(labels),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    runtime_class_name: tenant_runtime_class(),
                    // Tenant pods never get a Kubernetes API token.
                    automount_service_account_token: Some(false),
                    containers: vec![container],
                    image_pull_secrets: image_pull_secrets_for(environment),
                    security_context: Some(PodSecurityContext {
                        run_as_non_root: Some(true),
                        ..Default::default()
                    }),
                    termination_grace_period_seconds: Some(30),
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// The canary Deployment: the same environment shape with a candidate image,
/// labeled so it is isolated from the primary Service.
pub fn canary_deployment_for(environment: &Environment) -> Deployment {
    let name = format!("{}-canary", environment.name_any());
    let mut deployment =
        deployment_for_with_replicas(environment, Some(environment.spec.canary_replicas.unwrap_or(1) as i32));

    let labels = BTreeMap::from([
        ("app.kubernetes.io/name".to_string(), name.clone()),
        ("app.kubernetes.io/managed-by".to_string(), "stratus".to_string()),
        (
            "stratus.dev/application".to_string(),
            environment.spec.application.clone(),
        ),
        ("stratus.dev/environment".to_string(), environment.name_any()),
        ("stratus.dev/component".to_string(), "canary".to_string()),
    ]);

    deployment.metadata.name = Some(name);
    deployment.metadata.labels = Some(labels.clone());

    if let Some(spec) = deployment.spec.as_mut() {
        spec.selector.match_labels = Some(labels.clone());
        if let Some(template) = spec.template.metadata.as_mut() {
            template.labels = Some(labels);
        }
        if let Some(pod) = spec.template.spec.as_mut()
            && let Some(container) = pod.containers.first_mut()
        {
            container.image = environment.spec.canary_image.clone();
        }
    }

    deployment
}

pub fn canary_service_for(environment: &Environment) -> Service {
    let name = format!("{}-canary", environment.name_any());
    let namespace = environment.namespace().unwrap_or_else(|| "default".to_string());
    let selector = BTreeMap::from([
        ("stratus.dev/environment".to_string(), environment.name_any()),
        ("stratus.dev/component".to_string(), "canary".to_string()),
    ]);

    Service {
        metadata: ObjectMeta {
            name: Some(name),
            namespace: Some(namespace),
            labels: Some(selector.clone()),
            owner_references: environment.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            selector: Some(selector),
            ports: Some(vec![ServicePort {
                name: Some("http".to_string()),
                port: SERVICE_PORT,
                target_port: Some(IntOrString::Int(APP_PORT)),
                protocol: Some("TCP".to_string()),
                ..Default::default()
            }]),
            type_: Some("ClusterIP".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Whether the environment has a real deployed image. Before the first
/// successful build the operator must not create app/queue workloads with a
/// placeholder image that can only sit in ImagePullBackOff.
pub fn environment_has_image(environment: &Environment) -> bool {
    environment
        .spec
        .image
        .as_deref()
        .is_some_and(|image| !image.trim().is_empty())
}

/// Whether the scheduler CronJob should exist: only after the environment has
/// a deployed image. Creating it before the first deploy schedules Jobs with
/// the placeholder image; those Jobs never finish and `Forbid` blocks every
/// later run.
pub fn scheduler_active(environment: &Environment) -> bool {
    environment.spec.scheduler && environment_has_image(environment)
}

pub fn scheduler_cronjob_for(environment: &Environment) -> CronJob {
    let name = format!("{}-scheduler", environment.name_any());
    let namespace = environment.namespace().unwrap_or_else(|| "default".to_string());
    let labels = labels(environment);
    let image = environment
        .spec
        .image
        .clone()
        .unwrap_or_else(|| format!("stratus/{}:{}", environment.spec.application, environment.spec.branch));
    let command = if environment.spec.scheduler_command.is_empty() {
        vec!["./app".to_string(), "schedule:run".to_string()]
    } else {
        environment.spec.scheduler_command.clone()
    };

    let env = env_vars(&environment.spec.env);

    let env_from = env_from_for(environment);

    let container = Container {
        name: "scheduler".to_string(),
        image: Some(image),
        command: Some(command),
        env: Some(env),
        env_from,
        resources: environment_resources(environment),
        ..Default::default()
    };

    CronJob {
        metadata: ObjectMeta {
            name: Some(name),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: environment.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(CronJobSpec {
            schedule: "* * * * *".to_string(),
            concurrency_policy: Some("Forbid".to_string()),
            suspend: Some(environment.spec.paused),
            job_template: JobTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(labels.clone()),
                    ..Default::default()
                }),
                spec: Some(JobSpec {
                    backoff_limit: Some(1),
                    template: PodTemplateSpec {
                        metadata: Some(ObjectMeta {
                            labels: Some(labels),
                            ..Default::default()
                        }),
                        spec: Some(PodSpec {
                            runtime_class_name: tenant_runtime_class(),
                            automount_service_account_token: Some(false),
                            restart_policy: Some("Never".to_string()),
                            containers: vec![container],
                            image_pull_secrets: image_pull_secrets_for(environment),
                            ..Default::default()
                        }),
                    },
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn service_for(environment: &Environment) -> Service {
    let name = environment.name_any();
    let namespace = environment.namespace().unwrap_or_else(|| "default".to_string());
    let labels = labels(environment);

    Service {
        metadata: ObjectMeta {
            name: Some(name),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: environment.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            selector: Some(labels),
            ports: Some(vec![ServicePort {
                name: Some("http".to_string()),
                port: SERVICE_PORT,
                target_port: Some(IntOrString::Int(APP_PORT)),
                protocol: Some("TCP".to_string()),
                ..Default::default()
            }]),
            type_: Some("ClusterIP".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn reverb_deployment_for(reverb: &Reverb) -> Deployment {
    let name = reverb.name_any();
    let namespace = reverb.namespace().unwrap_or_else(|| "default".to_string());
    let labels = reverb_labels(reverb);

    let env = env_vars(&reverb.spec.env);

    let container = Container {
        name: "reverb".to_string(),
        image: Some(reverb.spec.image.clone()),
        command: Some(reverb.spec.command.clone()),
        ports: Some(vec![ContainerPort {
            name: Some("ws".to_string()),
            container_port: reverb.spec.port as i32,
            protocol: Some("TCP".to_string()),
            ..Default::default()
        }]),
        env: Some(env),
        security_context: Some(SecurityContext {
            allow_privilege_escalation: Some(false),
            ..Default::default()
        }),
        ..Default::default()
    };

    Deployment {
        metadata: ObjectMeta {
            name: Some(name),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: reverb.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(DeploymentSpec {
            replicas: Some(reverb.spec.replicas as i32),
            selector: LabelSelector {
                match_labels: Some(labels.clone()),
                ..Default::default()
            },
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(labels),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    runtime_class_name: tenant_runtime_class(),
                    automount_service_account_token: Some(false),
                    containers: vec![container],
                    security_context: Some(PodSecurityContext {
                        run_as_non_root: Some(true),
                        ..Default::default()
                    }),
                    termination_grace_period_seconds: Some(30),
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn reverb_service_for(reverb: &Reverb) -> Service {
    let name = reverb.name_any();
    let namespace = reverb.namespace().unwrap_or_else(|| "default".to_string());
    let labels = reverb_labels(reverb);

    Service {
        metadata: ObjectMeta {
            name: Some(name),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: reverb.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            selector: Some(labels),
            ports: Some(vec![ServicePort {
                name: Some("ws".to_string()),
                port: reverb.spec.port as i32,
                target_port: Some(IntOrString::Int(reverb.spec.port as i32)),
                protocol: Some("TCP".to_string()),
                ..Default::default()
            }]),
            type_: Some("ClusterIP".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Secret sources in increasing priority: organization (lowest), managed
/// resources, then the environment's own secret. Explicit `env` always wins.
fn env_from_for(environment: &Environment) -> Option<Vec<EnvFromSource>> {
    let mut refs = Vec::new();

    if let Some(organization) = environment.spec.organization.as_deref().filter(|slug| !slug.is_empty()) {
        refs.push(EnvFromSource {
            secret_ref: Some(SecretEnvSource {
                name: format!("org-{organization}-secrets"),
                optional: Some(true),
            }),
            ..Default::default()
        });
    }

    for resource in &environment.spec.resources {
        refs.push(EnvFromSource {
            secret_ref: Some(SecretEnvSource {
                name: format!("{resource}-env"),
                optional: Some(true),
            }),
            ..Default::default()
        });
    }

    refs.push(EnvFromSource {
        secret_ref: Some(SecretEnvSource {
            name: format!("{}-secrets", environment.name_any()),
            optional: Some(true),
        }),
        ..Default::default()
    });

    Some(refs)
}

fn reverb_labels(reverb: &Reverb) -> BTreeMap<String, String> {
    let mut labels = BTreeMap::new();
    labels.insert("app.kubernetes.io/name".to_string(), reverb.name_any());
    labels.insert("app.kubernetes.io/managed-by".to_string(), "stratus".to_string());
    labels.insert("stratus.dev/reverb".to_string(), reverb.name_any());
    labels
}

fn database_labels(database: &Database) -> BTreeMap<String, String> {
    let mut labels = BTreeMap::new();
    labels.insert("app.kubernetes.io/name".to_string(), database.name_any());
    labels.insert("app.kubernetes.io/managed-by".to_string(), "stratus".to_string());
    labels.insert("stratus.dev/database".to_string(), database.name_any());
    labels
}

fn cache_labels(cache: &Cache) -> BTreeMap<String, String> {
    let mut labels = BTreeMap::new();
    labels.insert("app.kubernetes.io/name".to_string(), cache.name_any());
    labels.insert("app.kubernetes.io/managed-by".to_string(), "stratus".to_string());
    labels.insert("stratus.dev/cache".to_string(), cache.name_any());
    labels
}

fn queue_labels(queue: &Queue) -> BTreeMap<String, String> {
    let mut labels = BTreeMap::new();
    labels.insert("app.kubernetes.io/name".to_string(), queue.name_any());
    labels.insert("app.kubernetes.io/managed-by".to_string(), "stratus".to_string());
    labels.insert("stratus.dev/queue".to_string(), queue.name_any());
    labels
}

pub fn queue_deployment_for(queue: &Queue, environment: &Environment) -> Deployment {
    let name = queue.name_any();
    let namespace = queue.namespace().unwrap_or_else(|| "default".to_string());
    let labels = queue_labels(queue);
    let max_workers = queue.spec.max_workers.max(1);
    let min_workers = queue.spec.min_workers.min(max_workers);
    let desired_workers = if queue.spec.paused {
        0
    } else {
        queue
            .spec
            .desired_workers
            .unwrap_or(max_workers)
            .clamp(min_workers, max_workers)
    };
    let image = environment
        .spec
        .image
        .clone()
        .unwrap_or_else(|| format!("stratus/{}:{}", environment.spec.application, environment.spec.branch));
    let command = if queue.spec.command.is_empty() {
        vec![
            format!("/usr/local/bin/{}", environment.spec.application),
            "queue:work".to_string(),
        ]
    } else {
        queue.spec.command.clone()
    };

    let mut env = env_vars(&environment.spec.env);
    if queue.spec.backend == "sqs" {
        // The worker consumes the external queue with the shared secret.
        if let Some(url) = &queue.spec.sqs_url {
            env.push(EnvVar {
                name: "SQS_QUEUE_URL".to_string(),
                value: Some(url.clone()),
                ..Default::default()
            });
        }
        if let Some(region) = &queue.spec.sqs_region {
            env.push(EnvVar {
                name: "SQS_REGION".to_string(),
                value: Some(region.clone()),
                ..Default::default()
            });
        }
        env.push(EnvVar {
            name: "QUEUE_BACKEND".to_string(),
            value: Some("sqs".to_string()),
            ..Default::default()
        });
        for (name, key) in [
            ("AWS_ACCESS_KEY_ID", "access_key_id"),
            ("AWS_SECRET_ACCESS_KEY", "secret_access_key"),
        ] {
            env.push(EnvVar {
                name: name.to_string(),
                value_from: Some(EnvVarSource {
                    secret_key_ref: Some(SecretKeySelector {
                        name: format!("{name}-sqs", name = queue.name_any()),
                        key: key.to_string(),
                        optional: Some(true),
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
    }

    let env_from = env_from_for(environment);

    let container = Container {
        name: "worker".to_string(),
        image: Some(image),
        command: Some(command),
        env: Some(env),
        env_from,
        resources: environment_resources(environment),
        security_context: Some(SecurityContext {
            allow_privilege_escalation: Some(false),
            ..Default::default()
        }),
        ..Default::default()
    };

    Deployment {
        metadata: ObjectMeta {
            name: Some(name),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: queue.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(DeploymentSpec {
            replicas: Some(desired_workers as i32),
            selector: LabelSelector {
                match_labels: Some(labels.clone()),
                ..Default::default()
            },
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(labels),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    runtime_class_name: tenant_runtime_class(),
                    automount_service_account_token: Some(false),
                    containers: vec![container],
                    image_pull_secrets: image_pull_secrets_for(environment),
                    security_context: Some(PodSecurityContext {
                        run_as_non_root: Some(true),
                        ..Default::default()
                    }),
                    // Give the worker time to finish the current job on SIGTERM.
                    termination_grace_period_seconds: Some(90),
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn database_backup_cronjob_for(database: &Database) -> Option<CronJob> {
    let schedule = database
        .spec
        .backup_schedule
        .as_ref()
        .map(|schedule| schedule.trim())
        .filter(|schedule| !schedule.is_empty())?;

    let name = database.name_any();
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());
    let cronjob_name = format!("{name}-backups");
    let labels = BTreeMap::from([
        ("app.kubernetes.io/name".to_string(), cronjob_name.clone()),
        ("app.kubernetes.io/managed-by".to_string(), "stratus".to_string()),
        ("stratus.dev/database".to_string(), name.clone()),
        ("stratus.dev/backup".to_string(), name.clone()),
    ]);
    let mysql = database_is_mysql(database);
    let command = if mysql {
        format!(
            "MYSQL_PWD=\"$MYSQL_PASSWORD\" exec mysqldump -h {name} -ustratus --single-transaction --no-tablespaces --routines --triggers stratus > /backups/{name}-$(date +%s).sql"
        )
    } else {
        format!("pg_dump -h {name} -U stratus -d stratus -f /backups/{name}-$(date +%s).sql")
    };
    let image = if mysql {
        std::env::var("STRATUS_MYSQL_IMAGE").unwrap_or_else(|_| "mysql:8.4".to_string())
    } else {
        "pgvector/pgvector:pg17".to_string()
    };
    let (env_name, env_key) = if mysql {
        ("MYSQL_PASSWORD", "password")
    } else {
        ("PGPASSWORD", "password")
    };
    let claim = if mysql {
        "stratus-backups".to_string()
    } else {
        format!("{name}-wal")
    };

    Some(CronJob {
        metadata: ObjectMeta {
            name: Some(cronjob_name),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(CronJobSpec {
            schedule: schedule.to_string(),
            concurrency_policy: Some("Forbid".to_string()),
            successful_jobs_history_limit: Some(3),
            failed_jobs_history_limit: Some(1),
            job_template: JobTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(labels.clone()),
                    ..Default::default()
                }),
                spec: Some(JobSpec {
                    backoff_limit: Some(1),
                    template: PodTemplateSpec {
                        metadata: Some(ObjectMeta {
                            labels: Some(labels),
                            ..Default::default()
                        }),
                        spec: Some(PodSpec {
                            restart_policy: Some("Never".to_string()),
                            containers: vec![Container {
                                name: "backup".to_string(),
                                image: Some(image),
                                command: Some(vec!["sh".to_string(), "-c".to_string(), command]),
                                env: Some(vec![EnvVar {
                                    name: env_name.to_string(),
                                    value_from: Some(EnvVarSource {
                                        secret_key_ref: Some(SecretKeySelector {
                                            key: env_key.to_string(),
                                            name: format!("{name}-credentials"),
                                            ..Default::default()
                                        }),
                                        ..Default::default()
                                    }),
                                    ..Default::default()
                                }]),
                                volume_mounts: Some(vec![VolumeMount {
                                    name: "backups".to_string(),
                                    mount_path: "/backups".to_string(),
                                    ..Default::default()
                                }]),
                                ..Default::default()
                            }],
                            volumes: Some(vec![Volume {
                                name: "backups".to_string(),
                                persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                                    claim_name: claim,
                                    ..Default::default()
                                }),
                                ..Default::default()
                            }]),
                            ..Default::default()
                        }),
                    },
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    })
}

pub fn backup_pvc() -> PersistentVolumeClaim {
    PersistentVolumeClaim {
        metadata: ObjectMeta {
            name: Some("stratus-backups".to_string()),
            ..Default::default()
        },
        spec: Some(PersistentVolumeClaimSpec {
            access_modes: Some(vec!["ReadWriteOnce".to_string()]),
            resources: Some(VolumeResourceRequirements {
                requests: Some(BTreeMap::from([("storage".to_string(), Quantity("5Gi".to_string()))])),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// pg_hba.conf that allows scram-authenticated replication from the cluster.
pub fn database_hba_configmap(database: &Database) -> k8s_openapi::api::core::v1::ConfigMap {
    use k8s_openapi::api::core::v1::ConfigMap;

    let name = database.name_any();
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());

    ConfigMap {
        metadata: ObjectMeta {
            name: Some(format!("{name}-pg-hba")),
            namespace: Some(namespace),
            labels: Some(database_labels(database)),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        data: Some(BTreeMap::from([(
            "pg_hba.conf".to_string(),
            "local   all             all                                     trust\n\
             host    all             all             127.0.0.1/32            trust\n\
             host    all             all             ::1/128                 trust\n\
             local   replication     all                                     trust\n\
             host    replication     all             127.0.0.1/32            trust\n\
             host    replication     all             ::1/128                 trust\n\
             host    all             all             all                     scram-sha-256\n\
             host    replication     all             all                     scram-sha-256\n"
                .to_string(),
        )])),
        ..Default::default()
    }
}

pub fn database_basebackup_cronjob_for(database: &Database) -> CronJob {
    let name = database.name_any();
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());
    let labels = database_labels(database);
    let image = database_deployment_for(database)
        .spec
        .and_then(|spec| spec.template.spec)
        .and_then(|spec| spec.containers.first().cloned())
        .and_then(|container| container.image)
        .unwrap_or_else(|| format!("pgvector/pgvector:pg{}", database.spec.version));

    let script = format!(
        "set -e\n\
         D=/archive/base/{name}/$(date +%s)\n\
         mkdir -p \"$D\"\n\
         pg_basebackup -h {name} -U stratus -D \"$D\" -Ft -z -X stream\n\
         chown -R 999:999 /archive/base/{name}\n\
         chmod -R u+rwX,go+rX /archive/base/{name}\n\
         ls -1dt /archive/base/{name}/* | tail -n +3 | xargs -r rm -rf\n\
         find /archive/wal/{name} -type f -mtime +7 -delete 2>/dev/null || true\n"
    );

    let container = Container {
        name: "basebackup".to_string(),
        image: Some(image),
        command: Some(vec!["sh".to_string(), "-c".to_string(), script]),
        env: Some(vec![EnvVar {
            name: "PGPASSWORD".to_string(),
            value_from: Some(EnvVarSource {
                secret_key_ref: Some(SecretKeySelector {
                    key: "password".to_string(),
                    name: format!("{name}-credentials"),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }]),
        volume_mounts: Some(vec![VolumeMount {
            name: "archive".to_string(),
            mount_path: "/archive".to_string(),
            ..Default::default()
        }]),
        ..Default::default()
    };

    CronJob {
        metadata: ObjectMeta {
            name: Some(format!("{name}-basebackup")),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(CronJobSpec {
            schedule: "0 1 * * *".to_string(),
            concurrency_policy: Some("Forbid".to_string()),
            job_template: JobTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(labels.clone()),
                    ..Default::default()
                }),
                spec: Some(JobSpec {
                    backoff_limit: Some(0),
                    template: PodTemplateSpec {
                        metadata: Some(ObjectMeta {
                            labels: Some(labels),
                            ..Default::default()
                        }),
                        spec: Some(PodSpec {
                            restart_policy: Some("Never".to_string()),
                            containers: vec![container],
                            volumes: Some(vec![Volume {
                                name: "archive".to_string(),
                                persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                                    claim_name: format!("{name}-wal"),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            }]),
                            ..Default::default()
                        }),
                    },
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn database_extensions_job(database: &Database) -> Option<Job> {
    if database_is_mysql(database) || database.spec.extensions.is_empty() {
        return None;
    }

    let name = database.name_any();
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());
    let labels = database_labels(database);
    let mut statements = Vec::new();

    for extension in &database.spec.extensions {
        let extension = extension.replace('"', "\"\"");
        statements.push(format!("CREATE EXTENSION IF NOT EXISTS \"{extension}\""));
    }

    let command = format!(
        "psql -h {name} -U stratus -d stratus -v ON_ERROR_STOP=1 -c '{}'",
        statements.join("; ").replace('\'', "'\\''")
    );

    Some(Job {
        metadata: ObjectMeta {
            name: Some(format!("{name}-extensions")),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            annotations: Some(BTreeMap::from([(
                "stratus.dev/extensions".to_string(),
                database.spec.extensions.join(","),
            )])),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(JobSpec {
            backoff_limit: Some(3),
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(labels),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    restart_policy: Some("Never".to_string()),
                    containers: vec![Container {
                        name: "extensions".to_string(),
                        image: Some("pgvector/pgvector:pg17".to_string()),
                        command: Some(vec!["sh".to_string(), "-c".to_string(), command]),
                        env: Some(vec![EnvVar {
                            name: "PGPASSWORD".to_string(),
                            value_from: Some(EnvVarSource {
                                secret_key_ref: Some(SecretKeySelector {
                                    key: "password".to_string(),
                                    name: format!("{name}-credentials"),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            }),
                            ..Default::default()
                        }]),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    })
}

pub fn database_secret_for(database: &Database, password: &str) -> Secret {
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());

    Secret {
        metadata: ObjectMeta {
            name: Some(format!("{}-credentials", database.name_any())),
            namespace: Some(namespace),
            labels: Some(database_labels(database)),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        string_data: Some(BTreeMap::from([("password".to_string(), password.to_string())])),
        type_: Some("Opaque".to_string()),
        ..Default::default()
    }
}

pub fn database_env_secret_for(database: &Database, password: &str) -> Secret {
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());
    let name = database.name_any();
    let url = if database_is_mysql(database) {
        format!("mysql://stratus:{password}@{name}.{namespace}.svc.cluster.local:3306/stratus")
    } else {
        format!("postgres://stratus:{password}@{name}.{namespace}.svc.cluster.local:5432/stratus")
    };
    let mut data = stratus_domain::database_env_aliases(&url);
    data.insert("DATABASE_URL".to_string(), url);
    if !database_is_mysql(database) {
        if database.spec.pool_size.is_some() {
            data.insert(
                "DATABASE_POOL_URL".to_string(),
                format!("postgres://stratus:{password}@{name}.{namespace}.svc.cluster.local:6432/stratus"),
            );
        }
        if database.spec.read_replicas.unwrap_or(0) > 0 {
            data.insert(
                "DATABASE_REPLICA_URL".to_string(),
                format!("postgres://stratus:{password}@{name}-replica.{namespace}.svc.cluster.local:5432/stratus"),
            );
        }
    }

    Secret {
        metadata: ObjectMeta {
            name: Some(format!("{name}-env")),
            namespace: Some(namespace),
            labels: Some(database_labels(database)),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        string_data: Some(data),
        type_: Some("Opaque".to_string()),
        ..Default::default()
    }
}

pub fn cache_env_secret_for(cache: &Cache) -> Secret {
    let namespace = cache.namespace().unwrap_or_else(|| "default".to_string());
    let name = cache.name_any();
    let url = format!("redis://{name}.{namespace}.svc.cluster.local:6379");

    let mut data = stratus_domain::redis_env_aliases(&url);
    data.insert("REDIS_URL".to_string(), url);

    Secret {
        metadata: ObjectMeta {
            name: Some(format!("{name}-env")),
            namespace: Some(namespace),
            labels: Some(cache_labels(cache)),
            owner_references: cache.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        string_data: Some(data),
        type_: Some("Opaque".to_string()),
        ..Default::default()
    }
}

pub fn database_pvc_for(database: &Database) -> PersistentVolumeClaim {
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());

    PersistentVolumeClaim {
        metadata: ObjectMeta {
            name: Some(format!("{}-data", database.name_any())),
            namespace: Some(namespace),
            labels: Some(database_labels(database)),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(PersistentVolumeClaimSpec {
            access_modes: Some(vec!["ReadWriteOnce".to_string()]),
            resources: Some(VolumeResourceRequirements {
                requests: Some(BTreeMap::from([(
                    "storage".to_string(),
                    Quantity(format!("{}Gi", database.spec.storage_gb.max(1))),
                )])),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Bundled MySQL shares the `Database` lifecycle with Postgres but uses a
/// different image, port, and environment contract.
pub fn database_is_mysql(database: &Database) -> bool {
    database.spec.engine.eq_ignore_ascii_case("mysql")
}

fn database_port(database: &Database) -> i32 {
    if database_is_mysql(database) { 3306 } else { 5432 }
}

fn database_port_name(database: &Database) -> &'static str {
    if database_is_mysql(database) {
        "mysql"
    } else {
        "postgres"
    }
}

/// MySQL image tag follows the requested version (`8.0` or `8.4`); the env
/// override wins for air-gapped installs.
fn mysql_image_for(database: &Database) -> String {
    if let Ok(image) = std::env::var("STRATUS_MYSQL_IMAGE") {
        return image;
    }

    match database.spec.version.trim() {
        "8" | "8.0" => "mysql:8.0".to_string(),
        _ => "mysql:8.4".to_string(),
    }
}

/// Credentials and first-boot SQL for the MySQL metrics exporter. The init
/// file is mounted into `/docker-entrypoint-initdb.d`, which MySQL only runs
/// when initializing an empty data directory.
pub fn mysql_exporter_secret_for(database: &Database, password: &str) -> Secret {
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());
    let sql = format!(
        "CREATE USER IF NOT EXISTS 'stratus_exporter'@'%' IDENTIFIED BY '{password}';\n\
         ALTER USER 'stratus_exporter'@'%' IDENTIFIED BY '{password}';\n\
         GRANT PROCESS, REPLICATION CLIENT, SELECT ON performance_schema.* TO 'stratus_exporter'@'%';\n"
    );

    Secret {
        metadata: ObjectMeta {
            name: Some(format!("{}-exporter", database.name_any())),
            namespace: Some(namespace),
            labels: Some(database_labels(database)),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        string_data: Some(BTreeMap::from([
            ("password".to_string(), password.to_string()),
            ("init.sql".to_string(), sql),
        ])),
        type_: Some("Opaque".to_string()),
        ..Default::default()
    }
}

/// MySQL's official image takes `MYSQL_*` variables and stores data in
/// `/var/lib/mysql`. It ignores the Postgres WAL, HBA, pooling, and replica
/// machinery, so those pieces are only rendered for Postgres.
fn mysql_deployment_for(database: &Database) -> Deployment {
    let name = database.name_any();
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());
    let labels = database_labels(database);
    let secret = format!("{name}-credentials");
    let image = mysql_image_for(database);

    let secret_env = |key: &str| EnvVarSource {
        secret_key_ref: Some(SecretKeySelector {
            key: key.to_string(),
            name: secret.clone(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let plain_env = |key: &str, value: &str| EnvVar {
        name: key.to_string(),
        value: Some(value.to_string()),
        ..Default::default()
    };

    let container = Container {
        name: "mysql".to_string(),
        image: Some(image),
        ports: Some(vec![ContainerPort {
            name: Some("mysql".to_string()),
            container_port: 3306,
            protocol: Some("TCP".to_string()),
            ..Default::default()
        }]),
        env: Some(vec![
            plain_env("MYSQL_DATABASE", "stratus"),
            plain_env("MYSQL_USER", "stratus"),
            EnvVar {
                name: "MYSQL_PASSWORD".to_string(),
                value_from: Some(secret_env("password")),
                ..Default::default()
            },
            EnvVar {
                name: "MYSQL_ROOT_PASSWORD".to_string(),
                value_from: Some(secret_env("password")),
                ..Default::default()
            },
        ]),
        volume_mounts: Some(vec![
            VolumeMount {
                name: "data".to_string(),
                mount_path: "/var/lib/mysql".to_string(),
                ..Default::default()
            },
            VolumeMount {
                name: "exporter-init".to_string(),
                mount_path: "/docker-entrypoint-initdb.d".to_string(),
                read_only: Some(true),
                ..Default::default()
            },
        ]),
        readiness_probe: Some(Probe {
            exec: Some(ExecAction {
                command: Some(vec![
                    "mysqladmin".to_string(),
                    "ping".to_string(),
                    "-h".to_string(),
                    "127.0.0.1".to_string(),
                    "--silent".to_string(),
                ]),
            }),
            initial_delay_seconds: Some(10),
            period_seconds: Some(10),
            timeout_seconds: Some(5),
            ..Default::default()
        }),
        ..Default::default()
    };

    let exporter = Container {
        name: "exporter".to_string(),
        image: Some(
            std::env::var("STRATUS_MYSQL_EXPORTER_IMAGE")
                .unwrap_or_else(|_| "prom/mysqld-exporter:v0.16.0".to_string()),
        ),
        args: Some(vec![
            "--mysqld.address=127.0.0.1:3306".to_string(),
            "--mysqld.username=stratus_exporter".to_string(),
        ]),
        env: Some(vec![EnvVar {
            name: "MYSQLD_EXPORTER_PASSWORD".to_string(),
            value_from: Some(EnvVarSource {
                secret_key_ref: Some(SecretKeySelector {
                    key: "password".to_string(),
                    name: format!("{name}-exporter"),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }]),
        ports: Some(vec![ContainerPort {
            name: Some("metrics".to_string()),
            container_port: 9104,
            protocol: Some("TCP".to_string()),
            ..Default::default()
        }]),
        readiness_probe: Some(Probe {
            tcp_socket: Some(TCPSocketAction {
                port: IntOrString::Int(9104),
                ..Default::default()
            }),
            initial_delay_seconds: Some(5),
            period_seconds: Some(10),
            ..Default::default()
        }),
        ..Default::default()
    };

    let mut pod_labels = labels.clone();
    pod_labels.insert("stratus.dev/component".to_string(), "database".to_string());

    Deployment {
        metadata: ObjectMeta {
            name: Some(name.clone()),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(DeploymentSpec {
            replicas: Some(if database.spec.paused { 0 } else { 1 }),
            strategy: Some(DeploymentStrategy {
                type_: Some("Recreate".to_string()),
                ..Default::default()
            }),
            selector: LabelSelector {
                match_labels: Some(labels),
                ..Default::default()
            },
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(pod_labels),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    containers: vec![container, exporter],
                    volumes: Some(vec![
                        Volume {
                            name: "data".to_string(),
                            persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                                claim_name: format!("{name}-data"),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                        Volume {
                            name: "exporter-init".to_string(),
                            secret: Some(k8s_openapi::api::core::v1::SecretVolumeSource {
                                secret_name: Some(format!("{name}-exporter")),
                                items: Some(vec![k8s_openapi::api::core::v1::KeyToPath {
                                    key: "init.sql".to_string(),
                                    path: "20-exporter.sql".to_string(),
                                    ..Default::default()
                                }]),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                    ]),
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn database_deployment_for(database: &Database) -> Deployment {
    if database_is_mysql(database) {
        return mysql_deployment_for(database);
    }

    let name = database.name_any();
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());
    let labels = database_labels(database);
    let secret = format!("{name}-credentials");
    let image = format!("pgvector/pgvector:pg{}", database.spec.version.trim_start_matches("pg"));

    let env = vec![
        EnvVar {
            name: "POSTGRES_DB".to_string(),
            value: Some("stratus".to_string()),
            ..Default::default()
        },
        EnvVar {
            name: "POSTGRES_USER".to_string(),
            value: Some("stratus".to_string()),
            ..Default::default()
        },
        EnvVar {
            name: "POSTGRES_PASSWORD".to_string(),
            value_from: Some(EnvVarSource {
                secret_key_ref: Some(SecretKeySelector {
                    key: "password".to_string(),
                    name: secret,
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        },
        EnvVar {
            name: "PGDATA".to_string(),
            value: Some("/var/lib/postgresql/data/pgdata".to_string()),
            ..Default::default()
        },
    ];

    let archive_command =
        format!("mkdir -p /archive/wal/{name} && test ! -f /archive/wal/{name}/%f && cp %p /archive/wal/{name}/%f");

    let container = Container {
        name: "postgres".to_string(),
        image: Some(image.clone()),
        args: Some(vec![
            "-c".to_string(),
            "wal_level=replica".to_string(),
            "-c".to_string(),
            "shared_preload_libraries=pg_stat_statements".to_string(),
            "-c".to_string(),
            "archive_mode=on".to_string(),
            "-c".to_string(),
            format!("archive_command={archive_command}"),
            "-c".to_string(),
            "archive_timeout=30".to_string(),
            "-c".to_string(),
            "hba_file=/etc/postgresql/pg_hba.conf".to_string(),
        ]),
        ports: Some(vec![ContainerPort {
            name: Some("postgres".to_string()),
            container_port: 5432,
            protocol: Some("TCP".to_string()),
            ..Default::default()
        }]),
        env: Some(env),
        volume_mounts: Some(vec![
            VolumeMount {
                name: "data".to_string(),
                mount_path: "/var/lib/postgresql/data".to_string(),
                ..Default::default()
            },
            VolumeMount {
                name: "archive".to_string(),
                mount_path: "/archive".to_string(),
                ..Default::default()
            },
            VolumeMount {
                name: "hba".to_string(),
                mount_path: "/etc/postgresql".to_string(),
                ..Default::default()
            },
        ]),
        readiness_probe: Some(Probe {
            exec: Some(ExecAction {
                command: Some(vec!["pg_isready".to_string(), "-U".to_string(), "stratus".to_string()]),
            }),
            initial_delay_seconds: Some(5),
            period_seconds: Some(10),
            ..Default::default()
        }),
        ..Default::default()
    };

    let mut containers = vec![container];
    if let Some(pool_size) = database.spec.pool_size {
        containers.push(Container {
            name: "pgbouncer".to_string(),
            image: Some("edoburu/pgbouncer:v1.23.1-p2".to_string()),
            ports: Some(vec![ContainerPort {
                name: Some("pgbouncer".to_string()),
                container_port: 6432,
                protocol: Some("TCP".to_string()),
                ..Default::default()
            }]),
            env: Some(vec![
                EnvVar {
                    name: "DB_HOST".to_string(),
                    value: Some("127.0.0.1".to_string()),
                    ..Default::default()
                },
                EnvVar {
                    name: "DB_USER".to_string(),
                    value: Some("stratus".to_string()),
                    ..Default::default()
                },
                EnvVar {
                    name: "DB_NAME".to_string(),
                    value: Some("stratus".to_string()),
                    ..Default::default()
                },
                EnvVar {
                    name: "DB_PASSWORD".to_string(),
                    value_from: Some(EnvVarSource {
                        secret_key_ref: Some(SecretKeySelector {
                            key: "password".to_string(),
                            name: format!("{name}-credentials"),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                EnvVar {
                    name: "AUTH_TYPE".to_string(),
                    value: Some("scram-sha-256".to_string()),
                    ..Default::default()
                },
                EnvVar {
                    name: "POOL_MODE".to_string(),
                    value: Some("transaction".to_string()),
                    ..Default::default()
                },
                EnvVar {
                    name: "DEFAULT_POOL_SIZE".to_string(),
                    value: Some(pool_size.max(1).to_string()),
                    ..Default::default()
                },
                EnvVar {
                    name: "MAX_CLIENT_CONN".to_string(),
                    value: Some((pool_size.max(1) * 20).to_string()),
                    ..Default::default()
                },
                EnvVar {
                    name: "LISTEN_PORT".to_string(),
                    value: Some("6432".to_string()),
                    ..Default::default()
                },
            ]),
            readiness_probe: Some(Probe {
                tcp_socket: Some(TCPSocketAction {
                    port: IntOrString::Int(6432),
                    ..Default::default()
                }),
                initial_delay_seconds: Some(2),
                period_seconds: Some(10),
                ..Default::default()
            }),
            ..Default::default()
        });
    }

    containers.push(Container {
        name: "exporter".to_string(),
        image: Some(
            std::env::var("STRATUS_PG_EXPORTER_IMAGE")
                .unwrap_or_else(|_| "prometheuscommunity/postgres-exporter:v0.15.0".to_string()),
        ),
        command: Some(vec![
            "sh".to_string(),
            "-c".to_string(),
            "DATA_SOURCE_NAME=\"postgresql://stratus:${PGPASSWORD}@127.0.0.1:5432/stratus?sslmode=disable\" \
             exec /bin/postgres_exporter --web.listen-address=:9187"
                .to_string(),
        ]),
        env: Some(vec![EnvVar {
            name: "PGPASSWORD".to_string(),
            value_from: Some(EnvVarSource {
                secret_key_ref: Some(SecretKeySelector {
                    key: "password".to_string(),
                    name: format!("{name}-credentials"),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }]),
        ports: Some(vec![ContainerPort {
            name: Some("metrics".to_string()),
            container_port: 9187,
            protocol: Some("TCP".to_string()),
            ..Default::default()
        }]),
        readiness_probe: Some(Probe {
            tcp_socket: Some(TCPSocketAction {
                port: IntOrString::Int(9187),
                ..Default::default()
            }),
            initial_delay_seconds: Some(5),
            period_seconds: Some(10),
            ..Default::default()
        }),
        ..Default::default()
    });

    let mut pod_labels = labels.clone();
    pod_labels.insert("stratus.dev/component".to_string(), "database".to_string());

    Deployment {
        metadata: ObjectMeta {
            name: Some(name.clone()),
            namespace: Some(namespace.clone()),
            labels: Some(labels.clone()),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(DeploymentSpec {
            replicas: Some(if database.spec.paused { 0 } else { 1 }),
            strategy: Some(DeploymentStrategy {
                type_: Some("Recreate".to_string()),
                ..Default::default()
            }),
            selector: LabelSelector {
                match_labels: Some(labels.clone()),
                ..Default::default()
            },
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(pod_labels),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    init_containers: Some(vec![Container {
                        name: "archive-perms".to_string(),
                        image: Some(image),
                        command: Some(vec![
                            "sh".to_string(),
                            "-c".to_string(),
                            format!("mkdir -p /archive/wal/{name} && chown -R 999:999 /archive"),
                        ]),
                        volume_mounts: Some(vec![VolumeMount {
                            name: "archive".to_string(),
                            mount_path: "/archive".to_string(),
                            ..Default::default()
                        }]),
                        ..Default::default()
                    }]),
                    containers,
                    volumes: Some(vec![
                        Volume {
                            name: "data".to_string(),
                            persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                                claim_name: format!("{name}-data"),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                        Volume {
                            name: "archive".to_string(),
                            persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                                claim_name: format!("{name}-wal"),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                        Volume {
                            name: "hba".to_string(),
                            config_map: Some(k8s_openapi::api::core::v1::ConfigMapVolumeSource {
                                name: format!("{name}-pg-hba"),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                    ]),
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn database_wal_pvc_for(database: &Database) -> PersistentVolumeClaim {
    let name = database.name_any();
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());

    PersistentVolumeClaim {
        metadata: ObjectMeta {
            name: Some(format!("{name}-wal")),
            namespace: Some(namespace),
            labels: Some(database_labels(database)),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(PersistentVolumeClaimSpec {
            access_modes: Some(vec!["ReadWriteOnce".to_string()]),
            resources: Some(VolumeResourceRequirements {
                requests: Some(BTreeMap::from([("storage".to_string(), Quantity("2Gi".to_string()))])),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn database_service_for(database: &Database) -> Service {
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());
    let labels = database_labels(database);
    let selector = if database_auto_sleep(database).is_some() {
        wake_proxy_labels(&database.name_any())
    } else {
        let mut selector = labels.clone();
        selector.insert("stratus.dev/component".to_string(), "database".to_string());
        selector
    };

    Service {
        metadata: ObjectMeta {
            name: Some(database.name_any()),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            selector: Some(selector),
            ports: Some({
                let port = database_port(database);
                let mut ports = vec![ServicePort {
                    name: Some(database_port_name(database).to_string()),
                    port,
                    target_port: Some(IntOrString::Int(port)),
                    protocol: Some("TCP".to_string()),
                    ..Default::default()
                }];
                let metrics_port = if database_is_mysql(database) {
                    Some(9104)
                } else {
                    Some(9187)
                };
                if let Some(metrics_port) = metrics_port {
                    ports.push(ServicePort {
                        name: Some("metrics".to_string()),
                        port: metrics_port,
                        target_port: Some(IntOrString::Int(metrics_port)),
                        protocol: Some("TCP".to_string()),
                        ..Default::default()
                    });
                }
                if !database_is_mysql(database) && database.spec.pool_size.is_some() {
                    ports.push(ServicePort {
                        name: Some("postgres-pooled".to_string()),
                        port: 6432,
                        target_port: Some(IntOrString::Int(6432)),
                        protocol: Some("TCP".to_string()),
                        ..Default::default()
                    });
                }
                ports
            }),
            type_: Some("ClusterIP".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn database_replica_labels(database: &Database, index: u32) -> BTreeMap<String, String> {
    let mut labels = database_labels(database);
    labels.insert(
        "app.kubernetes.io/name".to_string(),
        format!("{}-replica-{index}", database.name_any()),
    );
    labels.insert("stratus.dev/component".to_string(), "replica".to_string());
    labels.insert("stratus.dev/replica-index".to_string(), index.to_string());
    labels
}

pub fn database_replica_pvc_for(database: &Database, index: u32) -> PersistentVolumeClaim {
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());

    PersistentVolumeClaim {
        metadata: ObjectMeta {
            name: Some(format!("{}-replica-{index}-data", database.name_any())),
            namespace: Some(namespace),
            labels: Some(database_replica_labels(database, index)),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(PersistentVolumeClaimSpec {
            access_modes: Some(vec!["ReadWriteOnce".to_string()]),
            resources: Some(VolumeResourceRequirements {
                requests: Some(BTreeMap::from([(
                    "storage".to_string(),
                    Quantity(format!("{}Gi", database.spec.storage_gb.max(1))),
                )])),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// A streaming read replica cloned from the primary with `pg_basebackup -R`.
///
/// The init container is idempotent: once the volume holds a data directory it
/// only repairs ownership, so restarts resume streaming instead of re-cloning.
/// With `promote`, the standby signal is removed and the pod starts as a
/// primary, continuing the primary's WAL archive on `<name>-wal`.
/// Convenience wrapper for a replica Deployment without promotion.
#[allow(dead_code)]
pub fn database_replica_deployment_for(database: &Database, index: u32) -> Deployment {
    database_replica_deployment_for_with_promotion(database, index, false)
}

pub fn database_replica_deployment_for_with_promotion(database: &Database, index: u32, promote: bool) -> Deployment {
    let name = database.name_any();
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());
    let labels = database_replica_labels(database, index);
    let mut pod_labels = labels.clone();
    pod_labels.insert(
        "stratus.dev/promoted".to_string(),
        if promote { "true" } else { "false" }.to_string(),
    );
    let secret = format!("{name}-credentials");
    let image = format!("pgvector/pgvector:pg{}", database.spec.version.trim_start_matches("pg"));
    let replica_name = format!("{name}-replica-{index}");

    let password = EnvVar {
        name: "REPLICATION_PASSWORD".to_string(),
        value_from: Some(EnvVarSource {
            secret_key_ref: Some(SecretKeySelector {
                key: "password".to_string(),
                name: secret,
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };

    let clone = format!(
        "set -e\n\
         export PGPASSWORD=\"$REPLICATION_PASSWORD\"\n\
         if [ ! -f \"$PGDATA/PG_VERSION\" ]; then\n\
           until pg_isready -h {name} -p 5432 -U stratus; do echo waiting for primary; sleep 2; done\n\
           rm -rf \"$PGDATA\"\n\
           mkdir -p \"$PGDATA\"\n\
           pg_basebackup -h {name} -p 5432 -U stratus -D \"$PGDATA\" -Fp -Xs -P -R\n\
           printf \"primary_conninfo = 'host=%s port=5432 user=stratus password=%s'\\n\" {name} \"$REPLICATION_PASSWORD\" >> \"$PGDATA/postgresql.auto.conf\"\n\
         fi\n\
         if [ \"$PROMOTE\" = \"1\" ]; then\n\
           rm -f \"$PGDATA/standby.signal\"\n\
           mkdir -p /archive/wal/{name} && chown -R 999:999 /archive\n\
         fi\n\
         chown -R 999:999 /var/lib/postgresql/data\n"
    );

    let archive_command =
        format!("mkdir -p /archive/wal/{name} && test ! -f /archive/wal/{name}/%f && cp %p /archive/wal/{name}/%f");
    let args = if promote {
        vec![
            "-c".to_string(),
            "wal_level=replica".to_string(),
            "-c".to_string(),
            "archive_mode=on".to_string(),
            "-c".to_string(),
            format!("archive_command={archive_command}"),
            "-c".to_string(),
            "archive_timeout=30".to_string(),
            "-c".to_string(),
            "hba_file=/etc/postgresql/pg_hba.conf".to_string(),
        ]
    } else {
        vec!["-c".to_string(), "hot_standby=on".to_string()]
    };
    let readiness = if promote {
        "pg_isready -U stratus -d stratus && [ \"$(psql -U stratus -d stratus -tAc 'select pg_is_in_recovery()')\" = \"f\" ]"
    } else {
        "pg_isready -U stratus && psql -U stratus -d stratus -tAc 'select pg_is_in_recovery()' | grep -q t"
    };

    let mut init_mounts = vec![VolumeMount {
        name: "data".to_string(),
        mount_path: "/var/lib/postgresql/data".to_string(),
        ..Default::default()
    }];
    let mut mounts = init_mounts.clone();
    let mut volumes = vec![Volume {
        name: "data".to_string(),
        persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
            claim_name: format!("{name}-replica-{index}-data"),
            ..Default::default()
        }),
        ..Default::default()
    }];

    if promote {
        init_mounts.push(VolumeMount {
            name: "archive".to_string(),
            mount_path: "/archive".to_string(),
            ..Default::default()
        });
        mounts.push(VolumeMount {
            name: "archive".to_string(),
            mount_path: "/archive".to_string(),
            ..Default::default()
        });
        mounts.push(VolumeMount {
            name: "hba".to_string(),
            mount_path: "/etc/postgresql".to_string(),
            ..Default::default()
        });
        volumes.push(Volume {
            name: "archive".to_string(),
            persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                claim_name: format!("{name}-wal"),
                ..Default::default()
            }),
            ..Default::default()
        });
        volumes.push(Volume {
            name: "hba".to_string(),
            config_map: Some(k8s_openapi::api::core::v1::ConfigMapVolumeSource {
                name: format!("{name}-pg-hba"),
                ..Default::default()
            }),
            ..Default::default()
        });
    }

    Deployment {
        metadata: ObjectMeta {
            name: Some(replica_name.clone()),
            namespace: Some(namespace.clone()),
            labels: Some(labels.clone()),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(DeploymentSpec {
            replicas: Some(1),
            strategy: Some(DeploymentStrategy {
                type_: Some("Recreate".to_string()),
                ..Default::default()
            }),
            selector: LabelSelector {
                match_labels: Some(labels.clone()),
                ..Default::default()
            },
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(pod_labels),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    init_containers: Some(vec![Container {
                        name: "clone".to_string(),
                        image: Some(image.clone()),
                        command: Some(vec!["sh".to_string(), "-c".to_string(), clone]),
                        env: Some(vec![
                            password.clone(),
                            EnvVar {
                                name: "PROMOTE".to_string(),
                                value: Some(if promote { "1" } else { "0" }.to_string()),
                                ..Default::default()
                            },
                            EnvVar {
                                name: "PGDATA".to_string(),
                                value: Some("/var/lib/postgresql/data/pgdata".to_string()),
                                ..Default::default()
                            },
                        ]),
                        volume_mounts: Some(init_mounts),
                        ..Default::default()
                    }]),
                    containers: vec![Container {
                        name: "postgres".to_string(),
                        image: Some(image),
                        args: Some(args),
                        ports: Some(vec![ContainerPort {
                            name: Some("postgres".to_string()),
                            container_port: 5432,
                            protocol: Some("TCP".to_string()),
                            ..Default::default()
                        }]),
                        env: Some(vec![
                            password,
                            EnvVar {
                                name: "PGDATA".to_string(),
                                value: Some("/var/lib/postgresql/data/pgdata".to_string()),
                                ..Default::default()
                            },
                        ]),
                        volume_mounts: Some(mounts),
                        readiness_probe: Some(Probe {
                            exec: Some(ExecAction {
                                command: Some(vec!["sh".to_string(), "-c".to_string(), readiness.to_string()]),
                            }),
                            initial_delay_seconds: Some(5),
                            period_seconds: Some(10),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }],
                    volumes: Some(volumes),
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn database_replica_service_for(database: &Database) -> Service {
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());
    let labels = database_labels(database);
    let selector = BTreeMap::from([
        ("stratus.dev/database".to_string(), database.name_any()),
        ("stratus.dev/component".to_string(), "replica".to_string()),
        ("stratus.dev/promoted".to_string(), "false".to_string()),
    ]);

    Service {
        metadata: ObjectMeta {
            name: Some(format!("{}-replica", database.name_any())),
            namespace: Some(namespace),
            labels: Some(labels),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            selector: Some(selector),
            ports: Some(vec![ServicePort {
                name: Some("postgres".to_string()),
                port: 5432,
                target_port: Some(IntOrString::Int(5432)),
                protocol: Some("TCP".to_string()),
                ..Default::default()
            }]),
            type_: Some("ClusterIP".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn cache_pvc_for(cache: &Cache) -> PersistentVolumeClaim {
    let name = cache.name_any();
    let namespace = cache.namespace().unwrap_or_else(|| "default".to_string());
    let gigabytes = (cache.spec.size_mb.div_ceil(1024)).max(1);

    PersistentVolumeClaim {
        metadata: ObjectMeta {
            name: Some(format!("{name}-data")),
            namespace: Some(namespace),
            labels: Some(cache_labels(cache)),
            owner_references: cache.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(PersistentVolumeClaimSpec {
            access_modes: Some(vec!["ReadWriteOnce".to_string()]),
            resources: Some(VolumeResourceRequirements {
                requests: Some(BTreeMap::from([(
                    "storage".to_string(),
                    Quantity(format!("{gigabytes}Gi")),
                )])),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn cache_deployment_for(cache: &Cache) -> Deployment {
    let name = cache.name_any();
    let namespace = cache.namespace().unwrap_or_else(|| "default".to_string());
    let labels = cache_labels(cache);

    let container = Container {
        name: "valkey".to_string(),
        image: Some("valkey/valkey:8".to_string()),
        args: Some(vec![
            "--maxmemory".to_string(),
            format!("{}mb", cache.spec.size_mb),
            "--maxmemory-policy".to_string(),
            cache.spec.eviction_policy.clone(),
            "--appendonly".to_string(),
            "yes".to_string(),
            "--appendfsync".to_string(),
            "everysec".to_string(),
            "--dir".to_string(),
            "/data".to_string(),
        ]),
        ports: Some(vec![ContainerPort {
            name: Some("redis".to_string()),
            container_port: 6379,
            protocol: Some("TCP".to_string()),
            ..Default::default()
        }]),
        readiness_probe: Some(Probe {
            tcp_socket: Some(TCPSocketAction {
                port: IntOrString::Int(6379),
                ..Default::default()
            }),
            initial_delay_seconds: Some(1),
            period_seconds: Some(10),
            ..Default::default()
        }),
        volume_mounts: Some(vec![VolumeMount {
            name: "data".to_string(),
            mount_path: "/data".to_string(),
            ..Default::default()
        }]),
        ..Default::default()
    };

    Deployment {
        metadata: ObjectMeta {
            name: Some(name.clone()),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: cache.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(DeploymentSpec {
            replicas: Some(if cache.spec.paused { 0 } else { 1 }),
            strategy: Some(DeploymentStrategy {
                type_: Some("Recreate".to_string()),
                ..Default::default()
            }),
            selector: LabelSelector {
                match_labels: Some(labels.clone()),
                ..Default::default()
            },
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(labels),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    containers: vec![container],
                    volumes: Some(vec![Volume {
                        name: "data".to_string(),
                        persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                            claim_name: format!("{name}-data"),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }]),
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn cache_service_for(cache: &Cache) -> Service {
    let namespace = cache.namespace().unwrap_or_else(|| "default".to_string());
    let labels = cache_labels(cache);
    let selector = if cache_auto_sleep(cache).is_some() {
        wake_proxy_labels(&cache.name_any())
    } else {
        labels.clone()
    };

    Service {
        metadata: ObjectMeta {
            name: Some(cache.name_any()),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: cache.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            selector: Some(selector),
            ports: Some(vec![ServicePort {
                name: Some("redis".to_string()),
                port: 6379,
                target_port: Some(IntOrString::Int(6379)),
                protocol: Some("TCP".to_string()),
                ..Default::default()
            }]),
            type_: Some("ClusterIP".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Idle seconds after which a database may scale to zero, or `None` when
/// sleeping is disabled or the database is paused.
pub fn database_auto_sleep(database: &Database) -> Option<u64> {
    if database.spec.pool_size.is_some() {
        // The wake proxy listens on 5432 only; pooled databases stay awake.
        return None;
    }
    auto_sleep_seconds(database.spec.paused, database.spec.sleep_after_seconds)
}

/// Idle seconds after which a cache may scale to zero, or `None` when sleeping
/// is disabled or the cache is paused.
pub fn cache_auto_sleep(cache: &Cache) -> Option<u64> {
    auto_sleep_seconds(cache.spec.paused, cache.spec.sleep_after_seconds)
}

fn auto_sleep_seconds(paused: bool, seconds: Option<u64>) -> Option<u64> {
    if paused {
        None
    } else {
        seconds.filter(|seconds| *seconds > 0)
    }
}

pub fn database_deployment_for_with_replicas(database: &Database, replicas: i32) -> Deployment {
    let mut deployment = database_deployment_for(database);
    if let Some(spec) = deployment.spec.as_mut() {
        spec.replicas = Some(replicas);
    }
    deployment
}

pub fn cache_deployment_for_with_replicas(cache: &Cache, replicas: i32) -> Deployment {
    let mut deployment = cache_deployment_for(cache);
    if let Some(spec) = deployment.spec.as_mut() {
        spec.replicas = Some(replicas);
    }
    deployment
}

/// The wake proxy's own labels; the managed Service selects these so clients
/// reach the proxy instead of the (possibly scaled-to-zero) workload.
pub fn wake_proxy_labels(name: &str) -> BTreeMap<String, String> {
    BTreeMap::from([
        ("app.kubernetes.io/name".to_string(), format!("{name}-wake")),
        ("app.kubernetes.io/managed-by".to_string(), "stratus".to_string()),
        ("stratus.dev/wake-proxy".to_string(), name.to_string()),
    ])
}

/// Direct Service that points at the workload pods, bypassing the wake proxy.
pub fn database_direct_service_for(database: &Database) -> Service {
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());
    let labels = database_labels(database);

    Service {
        metadata: ObjectMeta {
            name: Some(format!("{}-direct", database.name_any())),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: database.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            selector: Some({
                let mut selector = labels;
                selector.insert("stratus.dev/component".to_string(), "database".to_string());
                selector
            }),
            ports: Some(vec![ServicePort {
                name: Some(database_port_name(database).to_string()),
                port: database_port(database),
                target_port: Some(IntOrString::Int(database_port(database))),
                protocol: Some("TCP".to_string()),
                ..Default::default()
            }]),
            type_: Some("ClusterIP".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn cache_direct_service_for(cache: &Cache) -> Service {
    let namespace = cache.namespace().unwrap_or_else(|| "default".to_string());
    let labels = cache_labels(cache);

    Service {
        metadata: ObjectMeta {
            name: Some(format!("{}-direct", cache.name_any())),
            namespace: Some(namespace),
            labels: Some(labels.clone()),
            owner_references: cache.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(ServiceSpec {
            selector: Some(labels),
            ports: Some(vec![ServicePort {
                name: Some("redis".to_string()),
                port: 6379,
                target_port: Some(IntOrString::Int(6379)),
                protocol: Some("TCP".to_string()),
                ..Default::default()
            }]),
            type_: Some("ClusterIP".to_string()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn database_wake_deployment_for(database: &Database) -> Deployment {
    let seconds = database_auto_sleep(database).expect("auto-sleep database");
    wake_proxy_deployment(
        &database.name_any(),
        &database.namespace().unwrap_or_else(|| "default".to_string()),
        database_port(database),
        seconds,
        database.controller_owner_ref(&()).map(|owner| vec![owner]),
    )
}

pub fn cache_wake_deployment_for(cache: &Cache) -> Deployment {
    let seconds = cache_auto_sleep(cache).expect("auto-sleep cache");
    wake_proxy_deployment(
        &cache.name_any(),
        &cache.namespace().unwrap_or_else(|| "default".to_string()),
        6379,
        seconds,
        cache.controller_owner_ref(&()).map(|owner| vec![owner]),
    )
}

fn wake_proxy_deployment(
    name: &str,
    namespace: &str,
    port: i32,
    sleep_after_seconds: u64,
    owner_references: Option<Vec<k8s_openapi::apimachinery::pkg::apis::meta::v1::OwnerReference>>,
) -> Deployment {
    let labels = wake_proxy_labels(name);
    let image = std::env::var("STRATUS_WAKE_PROXY_IMAGE").unwrap_or_else(|_| "stratus-wake-proxy:local".to_string());
    let env = |key: &str, value: String| EnvVar {
        name: key.to_string(),
        value: Some(value),
        ..Default::default()
    };

    let container = Container {
        name: "wake-proxy".to_string(),
        image: Some(image),
        env: Some(vec![
            env("WAKE_PROXY_LISTEN", format!("0.0.0.0:{port}")),
            env("WAKE_TARGET_DEPLOYMENT", name.to_string()),
            env("WAKE_TARGET_NAMESPACE", namespace.to_string()),
            env("WAKE_TARGET_SERVICE", format!("{name}-direct")),
            env("WAKE_TARGET_PORT", port.to_string()),
            env("WAKE_SLEEP_AFTER_SECONDS", sleep_after_seconds.to_string()),
            env("RUST_LOG", "info".to_string()),
        ]),
        ports: Some(vec![ContainerPort {
            name: Some("proxy".to_string()),
            container_port: port,
            protocol: Some("TCP".to_string()),
            ..Default::default()
        }]),
        security_context: Some(SecurityContext {
            run_as_non_root: Some(true),
            run_as_user: Some(65532),
            allow_privilege_escalation: Some(false),
            read_only_root_filesystem: Some(true),
            capabilities: Some(Capabilities {
                drop: Some(vec!["ALL".to_string()]),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };

    Deployment {
        metadata: ObjectMeta {
            name: Some(format!("{name}-wake")),
            namespace: Some(namespace.to_string()),
            labels: Some(labels.clone()),
            owner_references,
            ..Default::default()
        },
        spec: Some(DeploymentSpec {
            replicas: Some(1),
            selector: LabelSelector {
                match_labels: Some(labels.clone()),
                ..Default::default()
            },
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(labels),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    service_account_name: Some("stratus-wake-proxy".to_string()),
                    automount_service_account_token: Some(true),
                    containers: vec![container],
                    ..Default::default()
                }),
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Shared identity the wake proxy uses to scale its target and read endpoints.
pub fn wake_proxy_service_account(namespace: &str) -> ServiceAccount {
    ServiceAccount {
        metadata: ObjectMeta {
            name: Some("stratus-wake-proxy".to_string()),
            namespace: Some(namespace.to_string()),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn wake_proxy_role(namespace: &str) -> Role {
    Role {
        metadata: ObjectMeta {
            name: Some("stratus-wake-proxy".to_string()),
            namespace: Some(namespace.to_string()),
            ..Default::default()
        },
        rules: Some(vec![
            PolicyRule {
                api_groups: Some(vec!["apps".to_string()]),
                resources: Some(vec!["deployments".to_string()]),
                verbs: vec!["get".to_string(), "patch".to_string(), "update".to_string()],
                ..Default::default()
            },
            PolicyRule {
                api_groups: Some(vec![String::new()]),
                resources: Some(vec!["endpoints".to_string(), "pods".to_string()]),
                verbs: vec!["get".to_string(), "list".to_string(), "watch".to_string()],
                ..Default::default()
            },
        ]),
    }
}

pub fn wake_proxy_role_binding(namespace: &str) -> RoleBinding {
    RoleBinding {
        metadata: ObjectMeta {
            name: Some("stratus-wake-proxy".to_string()),
            namespace: Some(namespace.to_string()),
            ..Default::default()
        },
        role_ref: RoleRef {
            api_group: "rbac.authorization.k8s.io".to_string(),
            kind: "Role".to_string(),
            name: "stratus-wake-proxy".to_string(),
        },
        subjects: Some(vec![Subject {
            kind: "ServiceAccount".to_string(),
            name: "stratus-wake-proxy".to_string(),
            namespace: Some(namespace.to_string()),
            ..Default::default()
        }]),
    }
}

pub fn autoscaler_for(environment: &Environment) -> k8s_openapi::api::autoscaling::v2::HorizontalPodAutoscaler {
    use k8s_openapi::api::autoscaling::v2::{
        CrossVersionObjectReference, HorizontalPodAutoscaler, HorizontalPodAutoscalerSpec, MetricSpec, MetricTarget,
        ResourceMetricSource,
    };

    let name = environment.name_any();
    let namespace = environment.namespace().unwrap_or_else(|| "default".to_string());
    let max = environment
        .spec
        .max_replicas
        .unwrap_or(environment.spec.replicas.max(2));
    let min = environment.spec.min_replicas.unwrap_or(1).min(max);
    let cpu = environment.spec.target_cpu_percent.unwrap_or(70).clamp(1, 100);

    HorizontalPodAutoscaler {
        metadata: ObjectMeta {
            name: Some(format!("{name}-hpa")),
            namespace: Some(namespace),
            labels: Some(labels(environment)),
            owner_references: environment.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        spec: Some(HorizontalPodAutoscalerSpec {
            scale_target_ref: CrossVersionObjectReference {
                api_version: Some("apps/v1".to_string()),
                kind: "Deployment".to_string(),
                name,
            },
            min_replicas: Some(min as i32),
            max_replicas: max as i32,
            metrics: Some(vec![MetricSpec {
                type_: "Resource".to_string(),
                resource: Some(ResourceMetricSource {
                    name: "cpu".to_string(),
                    target: MetricTarget {
                        type_: "Utilization".to_string(),
                        average_utilization: Some(cpu as i32),
                        ..Default::default()
                    },
                }),
                ..Default::default()
            }]),
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crd::{CacheSpec, DatabaseSpec, EnvironmentSpec, QueueSpec, ReverbSpec};

    fn environment() -> Environment {
        let mut environment = Environment::new(
            "production",
            EnvironmentSpec {
                application: "siren".to_string(),
                organization: None,
                branch: "main".to_string(),
                replicas: 2,
                image: Some("registry.stratus-system.svc:5000/siren:abc123".to_string()),
                command: vec!["/usr/local/bin/siren".to_string(), "reverb:start".to_string()],
                env: BTreeMap::from([("APP_ENV".to_string(), "production".to_string())]),
                resources: vec!["siren-db".to_string()],
                scheduler: false,
                scheduler_command: Vec::new(),
                schedule_wake_times: Vec::new(),
                deploy_command: None,
                post_deploy_command: None,
                canary_weight: None,
                canary_auto_promote: None,
                canary_start_requests: None,
                canary_start_5xx: None,
                paused: false,
                deploy_locked: false,
                require_approval: false,
                maintenance: false,
                maintenance_message: None,
                security_headers: true,
                allowed_cidrs: Vec::new(),
                rate_limit_per_second: None,
                rate_limit_burst: None,
                force_https: false,
                blocked_paths: Vec::new(),
                awake_start_utc: None,
                awake_end_utc: None,
                scheduled_replicas: None,
                schedule_start_utc: None,
                schedule_end_utc: None,
                scale_to_zero: true,
                basic_auth_secret: None,
                image_pull_secrets: Vec::new(),
                min_replicas: None,
                max_replicas: None,
                target_cpu_percent: None,
                sleep_timeout_seconds: 300,
                hosts: vec!["siren.local".to_string()],
                health_path: None,
                health_initial_delay_seconds: None,
                health_period_seconds: None,
                cpu_request: None,
                cpu_limit: None,
                memory_request: None,
                memory_limit: None,
                canary_image: None,
                canary_replicas: None,
            },
        );
        environment.metadata.uid = Some("test-uid".to_string());
        environment.metadata.namespace = Some("stratus-system".to_string());
        environment
    }

    #[test]
    fn deployment_matches_the_environment() {
        let deployment = deployment_for(&environment());
        let spec = deployment.spec.expect("deployment spec");
        let template = spec.template.spec.expect("pod spec");
        let container = &template.containers[0];

        assert_eq!(deployment.metadata.name.as_deref(), Some("production"));
        assert_eq!(spec.replicas, Some(2));
        assert_eq!(
            container.image.as_deref(),
            Some("registry.stratus-system.svc:5000/siren:abc123")
        );
        assert_eq!(container.ports.as_ref().unwrap()[0].container_port, 8080);
        assert_eq!(
            container.command.as_ref().unwrap(),
            &["/usr/local/bin/siren".to_string(), "reverb:start".to_string()]
        );
        assert!(container.readiness_probe.as_ref().unwrap().tcp_socket.is_some());
        assert_eq!(container.env.as_ref().unwrap()[0].name, "APP_ENV".to_string());
        assert!(
            container.env_from.as_ref().unwrap().iter().any(|source| source
                .secret_ref
                .as_ref()
                .map(|secret| secret.name.as_str())
                == Some("siren-db-env"))
        );
        assert!(deployment.metadata.owner_references.is_some());
    }

    #[test]
    fn egress_policy_blocks_metadata_and_allows_dns() {
        let environment = environment();
        let policy = egress_network_policy_for(&environment);
        let spec = policy.spec.expect("policy spec");

        assert_eq!(policy.metadata.name.as_deref(), Some("production"));
        assert_eq!(spec.policy_types, Some(vec!["Egress".to_string()]));
        let selector = spec.pod_selector.match_labels.expect("selector");
        assert_eq!(
            selector.get("stratus.dev/application").map(String::as_str),
            Some("siren")
        );
        assert_eq!(
            selector.get("stratus.dev/environment").map(String::as_str),
            Some("production")
        );

        let rules = spec.egress.expect("egress rules");
        assert_eq!(rules.len(), 3);

        let general = rules.last().expect("general rule");
        let block = general
            .to
            .as_ref()
            .and_then(|peers| peers.first())
            .and_then(|peer| peer.ip_block.as_ref())
            .expect("ip block");
        assert_eq!(block.cidr, "0.0.0.0/0");
        assert_eq!(block.except, Some(vec!["169.254.0.0/16".to_string()]));

        for rule in &rules[..2] {
            let port = &rule.ports.as_ref().expect("ports")[0];
            assert_eq!(port.port, Some(IntOrString::Int(53)));
        }
    }

    #[test]
    fn applies_registry_pull_secrets_to_workloads() {
        let mut environment = environment();
        environment.spec.image_pull_secrets = vec!["production-registry".to_string()];

        let deployment = deployment_for(&environment);
        let pod = deployment
            .spec
            .expect("deployment spec")
            .template
            .spec
            .expect("pod spec");
        let secrets = pod.image_pull_secrets.expect("pull secrets");
        assert_eq!(secrets[0].name, "production-registry");
        assert_eq!(pod.automount_service_account_token, Some(false));

        let scheduler = scheduler_cronjob_for(&environment);
        let pod = scheduler
            .spec
            .expect("cronjob spec")
            .job_template
            .spec
            .expect("job spec")
            .template
            .spec
            .expect("pod spec");
        let secrets = pod.image_pull_secrets.expect("pull secrets");
        assert_eq!(secrets[0].name, "production-registry");
        assert_eq!(pod.automount_service_account_token, Some(false));
    }

    #[test]
    fn injects_org_resources_then_env_secrets_in_priority_order() {
        let mut environment = environment();
        environment.spec.organization = Some("acme".to_string());

        let refs = env_from_for(&environment).expect("env_from");
        let names = refs
            .iter()
            .filter_map(|source| source.secret_ref.as_ref().map(|secret| secret.name.clone()))
            .collect::<Vec<_>>();

        assert_eq!(
            names,
            vec![
                "org-acme-secrets".to_string(),
                "siren-db-env".to_string(),
                "production-secrets".to_string(),
            ]
        );
    }

    #[test]
    fn service_targets_the_app_port() {
        let service = service_for(&environment());
        let spec = service.spec.expect("service spec");
        let port = &spec.ports.unwrap()[0];

        assert_eq!(port.port, 80);
        assert_eq!(port.target_port, Some(IntOrString::Int(8080)));
        assert!(service.metadata.owner_references.is_some());
    }

    #[test]
    fn labels_include_application_and_environment() {
        let labels = labels(&environment());

        assert_eq!(labels.get("stratus.dev/application").map(String::as_str), Some("siren"));
        assert_eq!(
            labels.get("stratus.dev/environment").map(String::as_str),
            Some("production")
        );
        assert_eq!(
            labels.get("app.kubernetes.io/managed-by").map(String::as_str),
            Some("stratus")
        );
    }

    #[test]
    fn reverb_creates_a_deployment_and_service() {
        let mut reverb = Reverb::new(
            "siren-reverb",
            ReverbSpec {
                image: "siren:linux".to_string(),
                command: vec!["/usr/local/bin/siren".to_string(), "reverb:start".to_string()],
                port: 8080,
                replicas: 1,
                env: BTreeMap::from([("REVERB_APP_KEY".to_string(), "key".to_string())]),
                hosts: vec!["ws.siren.local".to_string()],
            },
        );
        reverb.metadata.uid = Some("test-uid".to_string());
        reverb.metadata.namespace = Some("default".to_string());

        let deployment = reverb_deployment_for(&reverb);
        let spec = deployment.spec.expect("deployment spec");
        let pod = spec.template.spec.expect("pod spec");
        assert_eq!(pod.automount_service_account_token, Some(false));
        let container = &pod.containers[0];

        assert_eq!(container.image.as_deref(), Some("siren:linux"));
        assert_eq!(
            container.command.as_ref().unwrap(),
            &["/usr/local/bin/siren".to_string(), "reverb:start".to_string()]
        );
        assert_eq!(container.ports.as_ref().unwrap()[0].container_port, 8080);
        assert!(deployment.metadata.owner_references.is_some());

        let service = reverb_service_for(&reverb);
        let port = &service.spec.unwrap().ports.unwrap()[0];
        assert_eq!(port.port, 8080);
        assert_eq!(port.target_port, Some(IntOrString::Int(8080)));
    }

    #[test]
    fn preview_derives_an_environment_from_the_base() {
        let base = environment();
        let mut preview = Preview::new(
            "siren-pr-7",
            crate::crd::PreviewSpec {
                application: "siren".to_string(),
                pull_request: 7,
                branch: "feature/incidents".to_string(),
                environment: Some("production".to_string()),
                image: Some("stratus/siren:pr-7".to_string()),
                hosts: Vec::new(),
                env: BTreeMap::from([("PREVIEW".to_string(), "true".to_string())]),
                replicas: None,
                scale_to_zero: None,
                sleep_timeout_seconds: None,
                resources: Some(vec!["keepcache".to_string()]),
            },
        );
        preview.metadata.uid = Some("preview-uid".to_string());
        preview.metadata.namespace = Some("stratus-system".to_string());

        let environment = environment_for_preview(&preview, Some(&base));
        let spec = &environment.spec;

        assert_eq!(environment.metadata.name.as_deref(), Some("siren-pr-7"));
        assert_eq!(environment.metadata.namespace.as_deref(), Some("stratus-system"));
        assert_eq!(spec.application, "siren");
        assert_eq!(spec.branch, "feature/incidents");
        assert_eq!(spec.image.as_deref(), Some("stratus/siren:pr-7"));
        assert_eq!(spec.replicas, 2);
        assert!(spec.scale_to_zero);
        assert_eq!(spec.env.get("APP_ENV").map(String::as_str), Some("production"));
        assert_eq!(spec.env.get("PREVIEW").map(String::as_str), Some("true"));
        assert_eq!(spec.hosts, vec!["pr-7.siren.local".to_string()]);
        assert_eq!(spec.resources, vec!["keepcache".to_string()]);
        assert!(environment.metadata.owner_references.is_some());
        assert_eq!(
            environment
                .metadata
                .labels
                .as_ref()
                .and_then(|labels| labels.get("stratus.dev/preview"))
                .map(String::as_str),
            Some("siren-pr-7")
        );
    }

    #[test]
    fn preview_secrets_inherit_base_and_keep_preview_overrides() {
        let base = BTreeMap::from([
            ("APP_KEY".to_string(), ByteString(b"base-key".to_vec())),
            ("SHARED".to_string(), ByteString(b"base-shared".to_vec())),
        ]);
        let current = BTreeMap::from([
            ("PREVIEW_ONLY".to_string(), ByteString(b"preview".to_vec())),
            ("SHARED".to_string(), ByteString(b"preview-shared".to_vec())),
        ]);

        let (merged, inherited) = merge_preview_secrets(&base, &current, &[]);

        assert_eq!(merged.get("APP_KEY"), Some(&ByteString(b"base-key".to_vec())));
        assert_eq!(merged.get("PREVIEW_ONLY"), Some(&ByteString(b"preview".to_vec())));
        assert_eq!(merged.get("SHARED"), Some(&ByteString(b"preview-shared".to_vec())));
        assert_eq!(inherited, vec!["APP_KEY".to_string()]);
    }

    #[test]
    fn preview_secrets_follow_base_rotation_and_removal() {
        let base = BTreeMap::from([("APP_KEY".to_string(), ByteString(b"rotated".to_vec()))]);
        let current = BTreeMap::from([
            ("APP_KEY".to_string(), ByteString(b"old".to_vec())),
            ("OLD".to_string(), ByteString(b"old-secret".to_vec())),
            ("KEEP".to_string(), ByteString(b"preview".to_vec())),
        ]);

        let (merged, inherited) = merge_preview_secrets(&base, &current, &["APP_KEY".to_string(), "OLD".to_string()]);

        assert_eq!(merged.get("APP_KEY"), Some(&ByteString(b"rotated".to_vec())));
        assert!(!merged.contains_key("OLD"));
        assert_eq!(merged.get("KEEP"), Some(&ByteString(b"preview".to_vec())));
        assert_eq!(inherited, vec!["APP_KEY".to_string()]);
    }

    #[test]
    fn preview_without_a_base_gets_defaults() {
        let mut preview = Preview::new(
            "app-pr-1",
            crate::crd::PreviewSpec {
                application: "My App".to_string(),
                pull_request: 1,
                branch: "pr-1".to_string(),
                environment: None,
                image: None,
                hosts: vec!["preview.example.test".to_string()],
                env: BTreeMap::new(),
                replicas: Some(0),
                scale_to_zero: None,
                sleep_timeout_seconds: Some(30),
                resources: None,
            },
        );
        preview.metadata.namespace = Some("default".to_string());

        let environment = environment_for_preview(&preview, None);
        let spec = &environment.spec;

        assert_eq!(environment.metadata.name.as_deref(), Some("my-app-pr-1"));
        assert_eq!(spec.replicas, 0);
        assert!(spec.image.is_none());
        assert!(spec.scale_to_zero);
        assert_eq!(spec.sleep_timeout_seconds, 30);
        assert_eq!(spec.hosts, vec!["preview.example.test".to_string()]);
    }

    #[test]
    fn database_builds_secret_pvc_deployment_and_service() {
        let mut database = Database::new(
            "siren-db",
            DatabaseSpec {
                application: "siren".to_string(),
                external: false,
                external_host: None,
                external_port: None,
                external_provider: None,
                preview: true,
                engine: "postgres".to_string(),
                version: "17".to_string(),
                storage_gb: 2,
                extensions: vec!["vector".to_string()],
                retention: None,
                backup_schedule: None,
                paused: false,
                sleep_after_seconds: None,
                pool_size: None,
                read_replicas: None,
                promoted_replica: None,
            },
        );
        database.metadata.uid = Some("db-uid".to_string());
        database.metadata.namespace = Some("default".to_string());

        let secret = database_secret_for(&database, "hunter2");
        assert_eq!(secret.metadata.name.as_deref(), Some("siren-db-credentials"));
        assert_eq!(
            secret.string_data.as_ref().unwrap().get("password").map(String::as_str),
            Some("hunter2")
        );

        let pvc = database_pvc_for(&database);
        let spec = pvc.spec.unwrap();
        assert_eq!(
            spec.resources.unwrap().requests.unwrap().get("storage"),
            Some(&Quantity("2Gi".to_string()))
        );

        let deployment = database_deployment_for(&database);
        let pod = deployment.spec.unwrap().template.spec.unwrap();
        let container = &pod.containers[0];

        assert_eq!(pod.containers.len(), 2);
        let exporter = &pod.containers[1];
        assert_eq!(exporter.name, "exporter");
        assert_eq!(
            exporter.image.as_deref(),
            Some("prometheuscommunity/postgres-exporter:v0.15.0")
        );
        assert_eq!(exporter.ports.as_ref().unwrap()[0].container_port, 9187);
        assert_eq!(container.image.as_deref(), Some("pgvector/pgvector:pg17"));
        assert_eq!(container.ports.as_ref().unwrap()[0].container_port, 5432);
        assert!(
            container
                .args
                .as_ref()
                .unwrap()
                .contains(&"shared_preload_libraries=pg_stat_statements".to_string())
        );
        assert!(container.env.as_ref().unwrap().iter().any(|env| {
            env.name == "POSTGRES_PASSWORD"
                && env
                    .value_from
                    .as_ref()
                    .and_then(|source| source.secret_key_ref.as_ref())
                    .map(|key| key.name.as_str())
                    == Some("siren-db-credentials")
        }));
        assert!(pod.volumes.unwrap()[0].persistent_volume_claim.is_some());

        let env_secret = database_env_secret_for(&database, "hunter2");
        let data = env_secret.string_data.as_ref().unwrap();
        let url = &data["DATABASE_URL"];
        assert!(url.contains("postgres://stratus:hunter2@"));
        assert!(url.contains("siren-db.default.svc.cluster.local:5432/stratus"));
        assert_eq!(data["DB_CONNECTION"], "pgsql");
        assert_eq!(data["DB_HOST"], "siren-db.default.svc.cluster.local");
        assert_eq!(data["DB_PORT"], "5432");
        assert_eq!(data["DB_DATABASE"], "stratus");
        assert_eq!(data["DB_USERNAME"], "stratus");
        assert_eq!(data["DB_PASSWORD"], "hunter2");

        let service = database_service_for(&database);
        let service_spec = service.spec.unwrap();
        assert_eq!(service_spec.ports.as_ref().unwrap()[0].port, 5432);
        assert!(
            service_spec
                .ports
                .as_ref()
                .unwrap()
                .iter()
                .any(|port| port.name.as_deref() == Some("metrics") && port.port == 9187)
        );
    }

    #[test]
    fn mysql_uses_its_own_image_env_and_port() {
        let mut database = Database::new(
            "siren-mysql",
            DatabaseSpec {
                application: "siren".to_string(),
                external: false,
                external_host: None,
                external_port: None,
                external_provider: None,
                preview: true,
                engine: "mysql".to_string(),
                version: "8.4".to_string(),
                storage_gb: 2,
                extensions: Vec::new(),
                retention: None,
                backup_schedule: Some("0 2 * * *".to_string()),
                paused: false,
                sleep_after_seconds: Some(120),
                pool_size: None,
                read_replicas: None,
                promoted_replica: None,
            },
        );
        database.metadata.uid = Some("mysql-uid".to_string());
        database.metadata.namespace = Some("default".to_string());

        let deployment = database_deployment_for(&database);
        let pod = deployment.spec.unwrap().template.spec.unwrap();
        let container = &pod.containers[0];

        assert_eq!(container.image.as_deref(), Some("mysql:8.4"));
        let mut old = database.clone();
        old.spec.version = "8.0".to_string();
        let old_pod = database_deployment_for(&old).spec.unwrap().template.spec.unwrap();
        assert_eq!(old_pod.containers[0].image.as_deref(), Some("mysql:8.0"));
        assert_eq!(pod.containers.len(), 2);
        let exporter = &pod.containers[1];
        assert_eq!(exporter.name, "exporter");
        assert_eq!(exporter.image.as_deref(), Some("prom/mysqld-exporter:v0.16.0"));
        assert_eq!(exporter.ports.as_ref().unwrap()[0].container_port, 9104);
        assert!(
            exporter
                .env
                .as_ref()
                .unwrap()
                .iter()
                .any(|env| env.name == "MYSQLD_EXPORTER_PASSWORD")
        );
        assert_eq!(exporter.args.as_ref().unwrap()[1], "--mysqld.username=stratus_exporter");
        assert!(
            container
                .volume_mounts
                .as_ref()
                .unwrap()
                .iter()
                .any(|mount| mount.name == "exporter-init" && mount.mount_path == "/docker-entrypoint-initdb.d")
        );

        let exporter_secret = mysql_exporter_secret_for(&database, "exporter-pw");
        assert_eq!(exporter_secret.metadata.name.as_deref(), Some("siren-mysql-exporter"));
        let sql = &exporter_secret.string_data.as_ref().unwrap()["init.sql"];
        assert!(sql.contains("CREATE USER IF NOT EXISTS 'stratus_exporter'@'%'"));
        assert!(sql.contains("GRANT PROCESS, REPLICATION CLIENT"));
        assert!(sql.contains("exporter-pw"));
        assert_eq!(container.ports.as_ref().unwrap()[0].container_port, 3306);
        assert_eq!(
            container.volume_mounts.as_ref().unwrap()[0].mount_path,
            "/var/lib/mysql"
        );
        let names: Vec<&str> = container
            .env
            .as_ref()
            .unwrap()
            .iter()
            .map(|env| env.name.as_str())
            .collect();
        assert!(names.contains(&"MYSQL_DATABASE"));
        assert!(names.contains(&"MYSQL_USER"));
        assert!(names.contains(&"MYSQL_PASSWORD"));
        assert!(names.contains(&"MYSQL_ROOT_PASSWORD"));
        assert!(!names.contains(&"POSTGRES_DB"));

        let env_secret = database_env_secret_for(&database, "hunter2");
        let data = env_secret.string_data.as_ref().unwrap();
        let url = &data["DATABASE_URL"];
        assert!(url.contains("mysql://stratus:hunter2@"));
        assert!(url.contains("siren-mysql.default.svc.cluster.local:3306/stratus"));
        assert_eq!(data["DB_CONNECTION"], "mysql");
        assert_eq!(data["DB_HOST"], "siren-mysql.default.svc.cluster.local");
        assert_eq!(data["DB_PORT"], "3306");
        assert_eq!(data["DB_DATABASE"], "stratus");
        assert_eq!(data["DB_PASSWORD"], "hunter2");

        let service = database_service_for(&database);
        let spec = service.spec.unwrap();
        assert_eq!(spec.ports.as_ref().unwrap()[0].port, 3306);
        assert_eq!(spec.ports.as_ref().unwrap()[0].name.as_deref(), Some("mysql"));
        assert!(
            spec.ports
                .as_ref()
                .unwrap()
                .iter()
                .any(|port| port.name.as_deref() == Some("metrics") && port.port == 9104)
        );

        let direct = database_direct_service_for(&database);
        assert_eq!(direct.spec.unwrap().ports.unwrap()[0].port, 3306);

        let wake = database_wake_deployment_for(&database);
        let wake_pod = wake.spec.unwrap().template.spec.unwrap();
        assert!(
            wake_pod.containers[0]
                .env
                .as_ref()
                .unwrap()
                .iter()
                .any(|env| env.name == "WAKE_TARGET_PORT" && env.value.as_deref() == Some("3306"))
        );

        // Scheduled backups run mysqldump into the shared volume.
        let cronjob = database_backup_cronjob_for(&database).expect("mysql backup cronjob");
        let cron_pod = cronjob.spec.unwrap().job_template.spec.unwrap().template.spec.unwrap();
        let backup = &cron_pod.containers[0];
        assert_eq!(backup.image.as_deref(), Some("mysql:8.4"));
        assert!(backup.command.as_ref().unwrap()[2].contains("mysqldump"));
        assert!(
            backup
                .env
                .as_ref()
                .unwrap()
                .iter()
                .any(|env| env.name == "MYSQL_PASSWORD")
        );
        assert_eq!(
            cron_pod.volumes.as_ref().unwrap()[0]
                .persistent_volume_claim
                .as_ref()
                .unwrap()
                .claim_name,
            "stratus-backups"
        );

        // Postgres-only extras are skipped even if the spec asks for them.
        let mut with_extensions = database.clone();
        with_extensions.spec.extensions = vec!["vector".to_string()];
        assert!(database_extensions_job(&with_extensions).is_none());
    }

    #[test]
    fn scheduler_waits_for_a_deployed_image() {
        let mut environment = environment();
        environment.spec.scheduler = true;
        assert!(scheduler_active(&environment), "deployed image should schedule");

        environment.spec.image = None;
        assert!(!scheduler_active(&environment), "no image should defer the scheduler");

        environment.spec.image = Some("  ".to_string());
        assert!(
            !scheduler_active(&environment),
            "blank image should defer the scheduler"
        );

        environment.spec.image = Some("registry/siren:abc123".to_string());
        environment.spec.scheduler = false;
        assert!(!scheduler_active(&environment), "disabled scheduler stays off");
    }

    #[test]
    fn scheduler_builds_a_cronjob_for_the_environment() {
        let mut environment = environment();
        environment.spec.scheduler = true;
        environment.spec.scheduler_command = vec!["/usr/local/bin/siren".to_string(), "schedule:run".to_string()];

        let cronjob = scheduler_cronjob_for(&environment);
        let spec = cronjob.spec.unwrap();
        let job = spec.job_template.spec.unwrap();
        let container = &job.template.spec.unwrap().containers[0];

        assert_eq!(cronjob.metadata.name.as_deref(), Some("production-scheduler"));
        assert_eq!(spec.schedule, "* * * * *");
        assert_eq!(spec.concurrency_policy.as_deref(), Some("Forbid"));
        assert_eq!(
            container.command.as_ref().unwrap(),
            &["/usr/local/bin/siren".to_string(), "schedule:run".to_string()]
        );
        assert!(cronjob.metadata.owner_references.is_some());
    }

    #[test]
    fn canary_has_its_own_image_labels_and_service() {
        let mut environment = environment();
        environment.spec.canary_image = Some("registry/siren:canary".to_string());
        environment.spec.canary_replicas = Some(2);

        let deployment = canary_deployment_for(&environment);
        assert_eq!(deployment.metadata.name.as_deref(), Some("production-canary"));
        let pod = deployment.spec.unwrap().template.spec.unwrap();
        assert_eq!(pod.containers[0].image.as_deref(), Some("registry/siren:canary"));
        assert_eq!(pod.containers[0].ports.as_ref().unwrap()[0].container_port, 8080);

        let service = canary_service_for(&environment);
        assert_eq!(service.metadata.name.as_deref(), Some("production-canary"));
        let selector = service.spec.unwrap().selector.unwrap();
        assert_eq!(
            selector.get("stratus.dev/component").map(String::as_str),
            Some("canary")
        );
        assert_eq!(
            selector.get("stratus.dev/environment").map(String::as_str),
            Some("production")
        );
    }

    #[test]
    fn environment_instance_sizing_sets_container_resources() {
        let mut environment = environment();
        environment.spec.cpu_request = Some("250m".to_string());
        environment.spec.cpu_limit = Some("1".to_string());
        environment.spec.memory_request = Some("256Mi".to_string());
        environment.spec.memory_limit = Some("512Mi".to_string());

        let deployment = deployment_for_with_replicas(&environment, Some(1));
        let pod = deployment.spec.unwrap().template.spec.unwrap();
        let resources = pod.containers[0].resources.clone().unwrap();

        assert_eq!(
            resources.requests.unwrap().get("cpu"),
            Some(&Quantity("250m".to_string()))
        );
        assert_eq!(
            resources.limits.unwrap().get("memory"),
            Some(&Quantity("512Mi".to_string()))
        );
    }

    #[test]
    fn autoscaler_tracks_min_max_and_cpu() {
        let mut environment = environment();
        environment.spec.min_replicas = Some(2);
        environment.spec.max_replicas = Some(6);
        environment.spec.target_cpu_percent = Some(65);

        let autoscaler = autoscaler_for(&environment);
        assert_eq!(autoscaler.metadata.name.as_deref(), Some("production-hpa"));

        let spec = autoscaler.spec.unwrap();
        assert_eq!(spec.min_replicas, Some(2));
        assert_eq!(spec.max_replicas, 6);

        // The HPA owns the replica count while autoscaling is on.
        let deployment = deployment_for(&environment);
        assert_eq!(deployment.spec.unwrap().replicas, None);
    }

    #[test]
    fn queue_workers_follow_the_autoscaler_within_bounds() {
        let environment = environment();

        let mut queue = Queue::new(
            "siren-worker",
            QueueSpec {
                application: "siren".to_string(),
                environment: "production".to_string(),
                name: "default".to_string(),
                fifo: false,
                max_workers: 5,
                min_workers: 1,
                desired_workers: Some(3),
                paused: false,
                alert_depth: None,
                keep_awake: true,
                command: vec!["/usr/local/bin/siren".to_string(), "queue:work".to_string()],
                preview: true,
                backend: "redis".to_string(),
                sqs_url: None,
                sqs_region: None,
                sqs_endpoint: None,
            },
        );
        queue.metadata.namespace = Some("default".to_string());

        let deployment = queue_deployment_for(&queue, &environment);
        assert_eq!(deployment.spec.unwrap().replicas, Some(3));

        queue.spec.desired_workers = Some(9);
        let deployment = queue_deployment_for(&queue, &environment);
        assert_eq!(deployment.spec.unwrap().replicas, Some(5));

        queue.spec.paused = true;
        let deployment = queue_deployment_for(&queue, &environment);
        assert_eq!(deployment.spec.unwrap().replicas, Some(0));
    }

    #[test]
    fn read_replicas_build_clones_a_service_and_env_url() {
        let mut database = Database::new(
            "siren-db",
            DatabaseSpec {
                application: "siren".to_string(),
                external: false,
                external_host: None,
                external_port: None,
                external_provider: None,
                preview: true,
                engine: "postgres".to_string(),
                version: "17".to_string(),
                storage_gb: 2,
                extensions: Vec::new(),
                retention: None,
                backup_schedule: None,
                paused: false,
                sleep_after_seconds: None,
                pool_size: None,
                read_replicas: Some(2),
                promoted_replica: None,
            },
        );
        database.metadata.uid = Some("db-uid".to_string());
        database.metadata.namespace = Some("default".to_string());

        let deployment = database_replica_deployment_for(&database, 1);
        assert_eq!(deployment.metadata.name.as_deref(), Some("siren-db-replica-1"));
        let pod = deployment.spec.unwrap().template.spec.unwrap();
        let init = &pod.init_containers.unwrap()[0];
        assert_eq!(init.name, "clone");
        let script = init.command.as_ref().unwrap().join(" ");
        assert!(script.contains("pg_basebackup -h siren-db"));
        assert!(script.contains("-R"));
        let container = &pod.containers[0];
        assert!(container.args.as_ref().unwrap().contains(&"hot_standby=on".to_string()));

        let pvc = database_replica_pvc_for(&database, 1);
        assert_eq!(pvc.metadata.name.as_deref(), Some("siren-db-replica-1-data"));
        assert_eq!(
            pvc.spec.unwrap().resources.unwrap().requests.unwrap().get("storage"),
            Some(&Quantity("2Gi".to_string()))
        );

        let service = database_replica_service_for(&database);
        assert_eq!(service.metadata.name.as_deref(), Some("siren-db-replica"));
        let selector = service.spec.unwrap().selector.unwrap();
        assert_eq!(
            selector.get("stratus.dev/component").map(String::as_str),
            Some("replica")
        );
        assert_eq!(selector.get("stratus.dev/promoted").map(String::as_str), Some("false"));

        // Regression: the primary Service used to match replica pods because
        // all database pods shared the same labels. It must target only the
        // primary, so writes never land on a read-only replica.
        let primary = database_deployment_for(&database);
        let primary_template = primary.spec.unwrap().template;
        assert_eq!(
            primary_template
                .metadata
                .unwrap()
                .labels
                .unwrap()
                .get("stratus.dev/component")
                .map(String::as_str),
            Some("database")
        );
        let primary_selector = database_service_for(&database).spec.unwrap().selector.unwrap();
        assert_eq!(
            primary_selector.get("stratus.dev/component").map(String::as_str),
            Some("database")
        );
        assert_eq!(
            primary_selector.get("stratus.dev/database").map(String::as_str),
            Some("siren-db")
        );

        let env = database_env_secret_for(&database, "hunter2");
        assert!(
            env.string_data
                .unwrap()
                .get("DATABASE_REPLICA_URL")
                .is_some_and(|url| url.ends_with("@siren-db-replica.default.svc.cluster.local:5432/stratus"))
        );
    }

    #[test]
    fn promoted_replica_drops_the_standby_signal_and_archives() {
        let mut database = Database::new(
            "siren-db",
            DatabaseSpec {
                application: "siren".to_string(),
                external: false,
                external_host: None,
                external_port: None,
                external_provider: None,
                preview: true,
                engine: "postgres".to_string(),
                version: "17".to_string(),
                storage_gb: 2,
                extensions: Vec::new(),
                retention: None,
                backup_schedule: None,
                paused: false,
                sleep_after_seconds: None,
                pool_size: None,
                read_replicas: Some(2),
                promoted_replica: Some(1),
            },
        );
        database.metadata.uid = Some("db-uid".to_string());
        database.metadata.namespace = Some("default".to_string());

        let standby = database_replica_deployment_for_with_promotion(&database, 0, false);
        let standby_template = standby.spec.unwrap().template;
        assert_eq!(
            standby_template
                .metadata
                .unwrap()
                .labels
                .unwrap()
                .get("stratus.dev/promoted")
                .map(String::as_str),
            Some("false")
        );
        assert_eq!(
            standby_template.spec.unwrap().volumes.as_ref().unwrap().len(),
            1,
            "standbys only mount their data volume"
        );

        let promoted = database_replica_deployment_for_with_promotion(&database, 1, true);
        let template = promoted.spec.unwrap().template;
        let labels = template.metadata.unwrap().labels.unwrap();
        let pod = template.spec.unwrap();
        assert_eq!(labels.get("stratus.dev/promoted").map(String::as_str), Some("true"));
        assert_eq!(
            labels.get("stratus.dev/component").map(String::as_str),
            Some("replica"),
            "the deployment selector is immutable, so component stays replica"
        );

        let init = &pod.init_containers.as_ref().unwrap()[0];
        let script = init.command.as_ref().unwrap().join(" ");
        assert!(script.contains("rm -f \"$PGDATA/standby.signal\""));
        assert!(
            init.env
                .as_ref()
                .unwrap()
                .iter()
                .any(|env| { env.name == "PROMOTE" && env.value.as_deref() == Some("1") })
        );

        let container = &pod.containers[0];
        let args = container.args.as_ref().unwrap();
        assert!(args.contains(&"archive_mode=on".to_string()));
        assert!(args.contains(&"hba_file=/etc/postgresql/pg_hba.conf".to_string()));
        assert!(!args.contains(&"hot_standby=on".to_string()));
        let readiness = container.readiness_probe.as_ref().unwrap().exec.as_ref().unwrap();
        assert!(
            readiness
                .command
                .as_ref()
                .unwrap()
                .join(" ")
                .contains("pg_is_in_recovery")
        );

        let volumes = pod.volumes.unwrap();
        assert!(volumes.iter().any(|volume| {
            volume
                .persistent_volume_claim
                .as_ref()
                .is_some_and(|claim| claim.claim_name == "siren-db-wal")
        }));
        assert!(volumes.iter().any(|volume| {
            volume
                .config_map
                .as_ref()
                .is_some_and(|config| config.name == "siren-db-pg-hba")
        }));
    }

    #[test]
    fn paused_resources_scale_their_deployments_to_zero() {
        let database = Database::new(
            "siren-db",
            DatabaseSpec {
                application: "siren".to_string(),
                external: false,
                external_host: None,
                external_port: None,
                external_provider: None,
                preview: true,
                engine: "postgres".to_string(),
                version: "17".to_string(),
                storage_gb: 1,
                extensions: Vec::new(),
                retention: None,
                backup_schedule: None,
                paused: true,
                sleep_after_seconds: None,
                pool_size: None,
                read_replicas: None,
                promoted_replica: None,
            },
        );
        assert_eq!(database_deployment_for(&database).spec.unwrap().replicas, Some(0));

        let cache = Cache::new(
            "siren-cache",
            CacheSpec {
                application: "siren".to_string(),
                size_mb: 256,
                eviction_policy: "allkeys-lru".to_string(),
                external: false,
                external_host: None,
                external_port: None,
                external_provider: None,
                preview: true,
                paused: true,
                sleep_after_seconds: None,
            },
        );
        assert_eq!(cache_deployment_for(&cache).spec.unwrap().replicas, Some(0));
    }

    #[test]
    fn cache_builds_a_valkey_deployment_and_service() {
        let mut cache = Cache::new(
            "siren-cache",
            CacheSpec {
                application: "siren".to_string(),
                size_mb: 512,
                eviction_policy: "allkeys-lru".to_string(),
                external: false,
                external_host: None,
                external_port: None,
                external_provider: None,
                preview: true,
                paused: false,
                sleep_after_seconds: None,
            },
        );
        cache.metadata.uid = Some("cache-uid".to_string());
        cache.metadata.namespace = Some("default".to_string());

        let deployment = cache_deployment_for(&cache);
        let container = &deployment
            .spec
            .as_ref()
            .unwrap()
            .template
            .spec
            .as_ref()
            .unwrap()
            .containers[0];

        assert_eq!(container.image.as_deref(), Some("valkey/valkey:8"));
        assert_eq!(container.ports.as_ref().unwrap()[0].container_port, 6379);
        assert_eq!(
            container.args.as_ref().unwrap(),
            &[
                "--maxmemory".to_string(),
                "512mb".to_string(),
                "--maxmemory-policy".to_string(),
                "allkeys-lru".to_string(),
                "--appendonly".to_string(),
                "yes".to_string(),
                "--appendfsync".to_string(),
                "everysec".to_string(),
                "--dir".to_string(),
                "/data".to_string()
            ]
        );

        let service = cache_service_for(&cache);
        assert_eq!(service.spec.unwrap().ports.unwrap()[0].port, 6379);

        let env_secret = cache_env_secret_for(&cache);
        let data = env_secret.string_data.as_ref().unwrap();
        let url = &data["REDIS_URL"];
        assert_eq!(url, "redis://siren-cache.default.svc.cluster.local:6379");
        assert_eq!(data["REDIS_HOST"], "siren-cache.default.svc.cluster.local");
        assert_eq!(data["REDIS_PORT"], "6379");
        assert_eq!(data["REDIS_DB"], "0");
        assert_eq!(data["REDIS_CACHE_DB"], "1");
    }

    #[test]
    fn queue_builds_a_worker_deployment_from_the_environment() {
        let environment = environment();
        let mut queue = Queue::new(
            "siren-worker",
            QueueSpec {
                application: "siren".to_string(),
                environment: "production".to_string(),
                name: "default".to_string(),
                fifo: false,
                max_workers: 2,
                min_workers: 1,
                desired_workers: None,
                paused: false,
                alert_depth: None,
                keep_awake: true,
                command: vec!["/usr/local/bin/siren".to_string(), "queue:work".to_string()],
                preview: true,
                backend: "redis".to_string(),
                sqs_url: None,
                sqs_region: None,
                sqs_endpoint: None,
            },
        );
        queue.metadata.uid = Some("queue-uid".to_string());
        queue.metadata.namespace = Some("default".to_string());

        let deployment = queue_deployment_for(&queue, &environment);
        let spec = deployment.spec.unwrap();
        let pod = spec.template.spec.unwrap();
        assert_eq!(pod.automount_service_account_token, Some(false));
        let container = &pod.containers[0];

        assert_eq!(spec.replicas, Some(2));
        assert_eq!(
            container.image.as_deref(),
            Some("registry.stratus-system.svc:5000/siren:abc123")
        );
        assert_eq!(
            container.command.as_ref().unwrap(),
            &["/usr/local/bin/siren".to_string(), "queue:work".to_string()]
        );
        assert!(
            container.env_from.as_ref().unwrap().iter().any(|source| source
                .secret_ref
                .as_ref()
                .map(|secret| secret.name.as_str())
                == Some("siren-db-env"))
        );
        assert_eq!(
            container
                .security_context
                .as_ref()
                .and_then(|context| context.allow_privilege_escalation),
            Some(false)
        );
        assert_eq!(
            pod.security_context
                .as_ref()
                .and_then(|context| context.run_as_non_root),
            Some(true)
        );
        assert_eq!(pod.termination_grace_period_seconds, Some(90));
        assert!(deployment.metadata.owner_references.is_some());
    }

    #[test]
    fn queue_workers_inherit_environment_sizing() {
        let mut environment = environment();
        environment.spec.cpu_request = Some("250m".to_string());
        environment.spec.memory_limit = Some("512Mi".to_string());
        let mut queue = Queue::new(
            "siren-worker",
            QueueSpec {
                application: "siren".to_string(),
                environment: "production".to_string(),
                name: "default".to_string(),
                fifo: false,
                max_workers: 1,
                min_workers: 1,
                desired_workers: None,
                paused: false,
                alert_depth: None,
                keep_awake: true,
                command: vec!["php".to_string(), "artisan".to_string(), "queue:work".to_string()],
                preview: true,
                backend: "redis".to_string(),
                sqs_url: None,
                sqs_region: None,
                sqs_endpoint: None,
            },
        );
        queue.metadata.namespace = Some("default".to_string());

        let deployment = queue_deployment_for(&queue, &environment);
        let resources = deployment.spec.unwrap().template.spec.unwrap().containers[0]
            .resources
            .clone()
            .expect("worker resources inherit the environment sizing");
        let requests = resources.requests.unwrap();
        assert_eq!(requests["cpu"].0, "250m");
        assert_eq!(resources.limits.unwrap()["memory"].0, "512Mi");
    }
    #[test]
    fn sqs_queues_get_the_queue_url_and_credentials() {
        let environment = environment();
        let mut queue = Queue::new(
            "siren-sqs-worker",
            QueueSpec {
                application: "siren".to_string(),
                environment: "production".to_string(),
                name: "default".to_string(),
                fifo: false,
                max_workers: 2,
                min_workers: 1,
                desired_workers: None,
                paused: false,
                alert_depth: None,
                keep_awake: true,
                command: vec!["/usr/local/bin/siren".to_string(), "queue:work".to_string()],
                preview: true,
                backend: "sqs".to_string(),
                sqs_url: Some("https://sqs.us-east-1.amazonaws.com/1/probe".to_string()),
                sqs_region: Some("us-east-1".to_string()),
                sqs_endpoint: None,
            },
        );
        queue.metadata.namespace = Some("default".to_string());

        let deployment = queue_deployment_for(&queue, &environment);
        let pod = deployment
            .spec
            .expect("deployment spec")
            .template
            .spec
            .expect("pod spec");
        let env = pod.containers[0].env.as_ref().expect("env");

        assert!(env.iter().any(|variable| {
            variable.name == "SQS_QUEUE_URL"
                && variable.value.as_deref() == Some("https://sqs.us-east-1.amazonaws.com/1/probe")
        }));
        assert!(
            env.iter()
                .any(|variable| variable.name == "SQS_REGION" && variable.value.as_deref() == Some("us-east-1"))
        );
        for (name, key) in [
            ("AWS_ACCESS_KEY_ID", "access_key_id"),
            ("AWS_SECRET_ACCESS_KEY", "secret_access_key"),
        ] {
            let variable = env
                .iter()
                .find(|variable| variable.name == name)
                .unwrap_or_else(|| panic!("{name} missing"));
            let reference = variable
                .value_from
                .as_ref()
                .and_then(|source| source.secret_key_ref.as_ref())
                .expect("secret reference");
            assert_eq!(reference.name, "siren-sqs-worker-sqs");
            assert_eq!(reference.key, key);
        }
    }

    #[test]
    fn auto_sleep_routes_through_the_wake_proxy() {
        let mut database = Database::new(
            "siren-db",
            DatabaseSpec {
                application: "siren".to_string(),
                external: false,
                external_host: None,
                external_port: None,
                external_provider: None,
                preview: true,
                engine: "postgres".to_string(),
                version: "17".to_string(),
                storage_gb: 1,
                extensions: Vec::new(),
                retention: None,
                backup_schedule: None,
                paused: false,
                sleep_after_seconds: Some(120),
                pool_size: None,
                read_replicas: None,
                promoted_replica: None,
            },
        );
        database.metadata.uid = Some("db-uid".to_string());
        database.metadata.namespace = Some("default".to_string());

        assert_eq!(database_auto_sleep(&database), Some(120));

        let service = database_service_for(&database);
        let selector = service.spec.unwrap().selector.unwrap();
        assert_eq!(selector.get("stratus.dev/wake-proxy"), Some(&"siren-db".to_string()));

        let proxy = database_wake_deployment_for(&database);
        assert_eq!(proxy.metadata.name.as_deref(), Some("siren-db-wake"));
        let pod = proxy.spec.unwrap().template.spec.unwrap();
        assert_eq!(pod.service_account_name.as_deref(), Some("stratus-wake-proxy"));
        let env = pod.containers[0].env.as_ref().unwrap();
        assert!(
            env.iter()
                .any(|env| env.name == "WAKE_SLEEP_AFTER_SECONDS" && env.value.as_deref() == Some("120"))
        );
        assert!(
            env.iter()
                .any(|env| env.name == "WAKE_TARGET_SERVICE" && env.value.as_deref() == Some("siren-db-direct"))
        );
    }

    #[test]
    fn paused_resources_do_not_wake_or_sleep() {
        let database = Database::new(
            "siren-db",
            DatabaseSpec {
                application: "siren".to_string(),
                external: false,
                external_host: None,
                external_port: None,
                external_provider: None,
                preview: true,
                engine: "postgres".to_string(),
                version: "17".to_string(),
                storage_gb: 1,
                extensions: Vec::new(),
                retention: None,
                backup_schedule: None,
                paused: true,
                sleep_after_seconds: Some(60),
                pool_size: None,
                read_replicas: None,
                promoted_replica: None,
            },
        );
        assert_eq!(database_auto_sleep(&database), None);

        let cache = Cache::new(
            "siren-cache",
            CacheSpec {
                application: "siren".to_string(),
                size_mb: 256,
                eviction_policy: "allkeys-lru".to_string(),
                external: false,
                external_host: None,
                external_port: None,
                external_provider: None,
                preview: true,
                paused: true,
                sleep_after_seconds: Some(60),
            },
        );
        assert_eq!(cache_auto_sleep(&cache), None);
    }

    #[test]
    fn cache_auto_sleep_uses_its_own_port() {
        let mut cache = Cache::new(
            "siren-cache",
            CacheSpec {
                application: "siren".to_string(),
                size_mb: 256,
                eviction_policy: "allkeys-lru".to_string(),
                external: false,
                external_host: None,
                external_port: None,
                external_provider: None,
                preview: true,
                paused: false,
                sleep_after_seconds: Some(45),
            },
        );
        cache.metadata.uid = Some("cache-uid".to_string());
        cache.metadata.namespace = Some("default".to_string());

        assert_eq!(cache_auto_sleep(&cache), Some(45));

        let service = cache_service_for(&cache);
        let selector = service.spec.unwrap().selector.unwrap();
        assert_eq!(selector.get("stratus.dev/wake-proxy"), Some(&"siren-cache".to_string()));

        let proxy = cache_wake_deployment_for(&cache);
        let env = proxy.spec.unwrap().template.spec.unwrap().containers[0]
            .env
            .clone()
            .unwrap();
        assert!(
            env.iter()
                .any(|env| env.name == "WAKE_TARGET_PORT" && env.value.as_deref() == Some("6379"))
        );
    }
    #[test]
    fn environments_roll_out_without_dropping_below_desired() {
        let environment = environment();
        let deployment = deployment_for(&environment);
        let spec = deployment.spec.unwrap();
        let strategy = spec.strategy.unwrap();

        assert_eq!(strategy.type_.as_deref(), Some("RollingUpdate"));
        let rolling = strategy.rolling_update.unwrap();
        assert_eq!(rolling.max_unavailable, Some(IntOrString::Int(0)));
        assert_eq!(rolling.max_surge, Some(IntOrString::Int(1)));
        assert_eq!(spec.min_ready_seconds, Some(5));
        assert_eq!(spec.progress_deadline_seconds, Some(300));
    }

    #[test]
    fn caches_persist_data_and_roll_with_recreate() {
        let cache = Cache::new(
            "siren-cache",
            CacheSpec {
                application: "siren".to_string(),
                size_mb: 512,
                eviction_policy: "allkeys-lru".to_string(),
                external: false,
                external_host: None,
                external_port: None,
                external_provider: None,
                preview: true,
                paused: false,
                sleep_after_seconds: None,
            },
        );
        let pvc = cache_pvc_for(&cache);
        let spec = pvc.spec.unwrap();
        assert_eq!(
            spec.resources.unwrap().requests.unwrap().get("storage"),
            Some(&Quantity("1Gi".to_string()))
        );

        let deployment = cache_deployment_for(&cache);
        let spec = deployment.spec.unwrap();
        assert_eq!(spec.strategy.unwrap().type_.as_deref(), Some("Recreate"));
        let pod = spec.template.spec.unwrap();
        assert_eq!(pod.volumes.as_ref().unwrap()[0].name, "data");
        assert!(
            pod.containers[0]
                .args
                .as_ref()
                .unwrap()
                .windows(2)
                .any(|pair| pair == ["--appendonly", "yes"])
        );
        assert!(
            pod.containers[0]
                .volume_mounts
                .as_ref()
                .unwrap()
                .iter()
                .any(|mount| mount.mount_path == "/data")
        );
    }

    #[test]
    fn sleeping_environments_wake_when_a_captured_schedule_is_due() {
        let mut env = environment();
        env.spec.replicas = 0;
        env.spec.scale_to_zero = true;
        env.spec.scheduler = true;
        env.spec.schedule_wake_times = vec!["0 3 * * *".to_string()];
        // 2026-12-17 03:00:00 UTC.
        let due = 1_797_476_400;
        assert!(schedule_wake_due(&env, due));
        assert!(!schedule_wake_due(&env, due + 60));

        env.spec.replicas = 1;
        assert!(!schedule_wake_due(&env, due));
        env.spec.replicas = 0;
        env.spec.scale_to_zero = false;
        assert!(!schedule_wake_due(&env, due));
        env.spec.scale_to_zero = true;
        env.spec.paused = true;
        assert!(!schedule_wake_due(&env, due));
    }

    #[test]
    fn replica_schedules_apply_only_inside_the_window() {
        let mut env = environment();
        env.spec.scheduled_replicas = Some(4);
        env.spec.schedule_start_utc = Some("08:00".to_string());
        env.spec.schedule_end_utc = Some("18:00".to_string());

        assert_eq!(scheduled_replicas(&env, 9 * 60), Some(4));
        assert_eq!(scheduled_replicas(&env, 19 * 60), None);
        env.spec.scheduled_replicas = None;
        assert_eq!(scheduled_replicas(&env, 9 * 60), None);
    }

    #[test]
    fn runtime_class_names_are_trimmed_and_empty_is_default() {
        assert_eq!(normalized_runtime_class(Some(" runsc ")), Some("runsc".to_string()));
        assert_eq!(normalized_runtime_class(Some("   ")), None);
        assert_eq!(normalized_runtime_class(None), None);
    }

    #[test]
    fn a_multi_replica_environment_gets_one_at_a_time_disruptions() {
        let env = environment();
        let pdb = pod_disruption_budget_for(&env);
        let spec = pdb.spec.expect("pdb spec");
        assert_eq!(spec.max_unavailable, Some(IntOrString::Int(1)));
        assert_eq!(
            spec.selector
                .and_then(|selector| selector.match_labels)
                .and_then(|labels| labels.get("stratus.dev/environment").cloned()),
            Some(env.name_any())
        );
    }

    #[test]
    fn awake_windows_handle_wrap_around() {
        assert!(within_awake_window(9 * 60, 8 * 60, 18 * 60));
        assert!(!within_awake_window(19 * 60, 8 * 60, 18 * 60));
        assert!(within_awake_window(23 * 60, 22 * 60, 6 * 60));
        assert!(within_awake_window(5 * 60, 22 * 60, 6 * 60));
        assert!(!within_awake_window(12 * 60, 22 * 60, 6 * 60));
    }
}
