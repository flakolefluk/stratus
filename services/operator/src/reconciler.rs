use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use k8s_openapi::api::apps::v1::Deployment;
use k8s_openapi::api::autoscaling::v2::HorizontalPodAutoscaler;
use k8s_openapi::api::batch::v1::{CronJob, Job};
use k8s_openapi::api::core::v1::{ConfigMap, PersistentVolumeClaim, Secret, Service, ServiceAccount};
use k8s_openapi::api::networking::v1::NetworkPolicy;
use k8s_openapi::api::policy::v1::PodDisruptionBudget;
use k8s_openapi::api::rbac::v1::{Role, RoleBinding};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use kube::api::{Api, ListParams, Patch, PatchParams};
use kube::runtime::controller::Action;
use kube::{Resource, ResourceExt};
use serde_json::json;
use tracing::{info, warn};

use crate::crd::{
    App, Cache, CacheStatus, Database, DatabaseStatus, Environment, EnvironmentStatus, Preview, PreviewStatus, Queue,
    QueueStatus, Reverb, ReverbStatus,
};
use crate::resources::{
    PREVIEW_INHERITED_SECRET_KEYS, autoscaler_for, awake_window, backup_pvc, block_metadata, cache_auto_sleep,
    cache_deployment_for_with_replicas, cache_direct_service_for, cache_env_secret_for, cache_service_for,
    cache_wake_deployment_for, canary_deployment_for, canary_service_for, database_auto_sleep,
    database_backup_cronjob_for, database_basebackup_cronjob_for, database_deployment_for_with_replicas,
    database_direct_service_for, database_env_secret_for, database_extensions_job, database_hba_configmap,
    database_is_mysql, database_pvc_for, database_replica_deployment_for_with_promotion, database_replica_pvc_for,
    database_replica_service_for, database_secret_for, database_service_for, database_wake_deployment_for,
    database_wal_pvc_for, deployment_for_with_replicas, egress_network_policy_for, environment_for_preview,
    environment_has_image, merge_preview_secrets, pod_disruption_budget_for, queue_deployment_for,
    reverb_deployment_for, reverb_service_for, schedule_wake_due, scheduled_replicas, scheduler_active,
    scheduler_cronjob_for, service_for, wake_proxy_role, wake_proxy_role_binding, wake_proxy_service_account,
    within_awake_window,
};

/// Apply the shared wake-proxy identity into a namespace.
async fn apply_wake_proxy_rbac(client: kube::Client, namespace: &str, params: &PatchParams) -> Result<(), kube::Error> {
    let service_accounts: Api<ServiceAccount> = Api::namespaced(client.clone(), namespace);
    service_accounts
        .patch(
            "stratus-wake-proxy",
            params,
            &Patch::Apply(wake_proxy_service_account(namespace)),
        )
        .await?;

    let roles: Api<Role> = Api::namespaced(client.clone(), namespace);
    roles
        .patch("stratus-wake-proxy", params, &Patch::Apply(wake_proxy_role(namespace)))
        .await?;

    let bindings: Api<RoleBinding> = Api::namespaced(client.clone(), namespace);
    bindings
        .patch(
            "stratus-wake-proxy",
            params,
            &Patch::Apply(wake_proxy_role_binding(namespace)),
        )
        .await?;

    Ok(())
}

fn is_asleep(deployment: Option<&Deployment>) -> bool {
    deployment
        .and_then(|deployment| deployment.metadata.annotations.as_ref())
        .and_then(|annotations| annotations.get("stratus.dev/asleep"))
        .is_some_and(|value| value == "true")
}
use rand::Rng;

fn generate_password() -> String {
    rand::rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}

pub struct Context {
    pub client: kube::Client,
}

pub async fn reconcile(app: Arc<App>, _ctx: Arc<Context>) -> Result<Action, kube::Error> {
    let name = app.name_any();
    let spec = &app.spec;

    info!(
        app = %name,
        repository = %spec.repository,
        branch = %spec.branch,
        runtime = %spec.runtime,
        "reconciling app"
    );

    // M1 owns the build/release path. Environment reconciliation already
    // creates the workload below.
    Ok(Action::requeue(Duration::from_secs(300)))
}

pub fn error_policy(app: Arc<App>, error: &kube::Error, _ctx: Arc<Context>) -> Action {
    warn!(app = %app.name_any(), error = %error, "reconcile failed");
    Action::requeue(Duration::from_secs(30))
}

pub async fn reconcile_environment(environment: Arc<Environment>, ctx: Arc<Context>) -> Result<Action, kube::Error> {
    let name = environment.name_any();
    let namespace = environment.namespace().unwrap_or_else(|| "default".to_string());
    let params = PatchParams::apply("stratus-operator").force();

    let deployments: Api<Deployment> = Api::namespaced(ctx.client.clone(), &namespace);
    let environments: Api<Environment> = Api::namespaced(ctx.client.clone(), &namespace);
    let now_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let now_minutes = ((now_seconds % 86_400) / 60) as u16;
    let awake_window = awake_window(&environment);
    let scheduled_asleep = awake_window.is_some_and(|(start, end)| !within_awake_window(now_minutes, start, end));
    let wake_now = !scheduled_asleep && schedule_wake_due(&environment, now_seconds);
    if wake_now {
        environments
            .patch(
                &name,
                &PatchParams::default(),
                &Patch::Merge(json!({ "spec": { "replicas": 1 } })),
            )
            .await?;
        info!(environment = %name, "waking sleeping environment for scheduled task");
    }
    let replica_schedule = scheduled_replicas(&environment, now_minutes);
    let replicas = if environment.spec.paused || scheduled_asleep {
        Some(0)
    } else if environment.spec.max_replicas.is_none() {
        Some(if wake_now {
            1
        } else {
            replica_schedule.unwrap_or(environment.spec.replicas) as i32
        })
    } else {
        None
    };
    let has_image = environment_has_image(&environment);
    if has_image {
        deployments
            .patch(
                &name,
                &params,
                &Patch::Apply(deployment_for_with_replicas(&environment, replicas)),
            )
            .await?;
    } else if deployments.get_opt(&name).await?.is_some() {
        deployments.delete(&name, &Default::default()).await?;
    }

    let budgets: Api<PodDisruptionBudget> = Api::namespaced(ctx.client.clone(), &namespace);
    let protected = has_image && (replicas.is_none() || replicas.unwrap_or(0) > 1);
    if protected {
        budgets
            .patch(&name, &params, &Patch::Apply(pod_disruption_budget_for(&environment)))
            .await?;
    } else {
        let _ = budgets.delete(&name, &Default::default()).await;
    }

    let services: Api<Service> = Api::namespaced(ctx.client.clone(), &namespace);
    services
        .patch(&name, &params, &Patch::Apply(service_for(&environment)))
        .await?;

    // Metadata blocking is an egress allow-list on the environment's pods.
    let policies: Api<NetworkPolicy> = Api::namespaced(ctx.client.clone(), &namespace);
    if block_metadata() {
        policies
            .patch(&name, &params, &Patch::Apply(egress_network_policy_for(&environment)))
            .await?;
    } else {
        let _ = policies.delete(&name, &Default::default()).await;
    }

    let canary_name = format!("{name}-canary");
    let canary_ready_replicas = if environment.spec.canary_image.is_some() && !environment.spec.paused {
        services
            .patch(&canary_name, &params, &Patch::Apply(canary_service_for(&environment)))
            .await?;
        deployments
            .patch(
                &canary_name,
                &params,
                &Patch::Apply(canary_deployment_for(&environment)),
            )
            .await?;

        deployments
            .get_opt(&canary_name)
            .await?
            .and_then(|deployment| deployment.status)
            .and_then(|status| status.ready_replicas)
            .unwrap_or(0)
            .max(0) as u32
    } else {
        if deployments.get_opt(&canary_name).await?.is_some() {
            deployments.delete(&canary_name, &Default::default()).await?;
        }
        if services.get_opt(&canary_name).await?.is_some() {
            services.delete(&canary_name, &Default::default()).await?;
        }

        0
    };

    let cronjobs: Api<CronJob> = Api::namespaced(ctx.client.clone(), &namespace);
    let scheduler_name = format!("{name}-scheduler");
    if scheduler_active(&environment) {
        cronjobs
            .patch(
                &scheduler_name,
                &params,
                &Patch::Apply(scheduler_cronjob_for(&environment)),
            )
            .await?;
    } else if cronjobs.get_opt(&scheduler_name).await?.is_some() {
        cronjobs.delete(&scheduler_name, &Default::default()).await?;
    }

    let autoscalers: Api<HorizontalPodAutoscaler> = Api::namespaced(ctx.client.clone(), &namespace);
    let autoscaler_name = format!("{name}-hpa");
    if environment.spec.max_replicas.is_some() && !environment.spec.paused {
        autoscalers
            .patch(&autoscaler_name, &params, &Patch::Apply(autoscaler_for(&environment)))
            .await?;
    } else if autoscalers.get_opt(&autoscaler_name).await?.is_some() {
        autoscalers.delete(&autoscaler_name, &Default::default()).await?;
    }

    let current = deployments.get_opt(&name).await?;
    let (ready_replicas, updated_replicas, available_replicas, unavailable_replicas, observed_generation, rollout) =
        if let Some(deployment) = current {
            let generation = deployment.metadata.generation.unwrap_or(0);
            let spec = deployment.spec.as_ref();
            let desired = spec
                .and_then(|spec| spec.replicas)
                .unwrap_or(environment.spec.replicas as i32);
            let status = deployment.status.unwrap_or_default();
            let ready = status.ready_replicas.unwrap_or(0);
            let updated = status.updated_replicas.unwrap_or(0);
            let available = status.available_replicas.unwrap_or(0);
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

            (
                ready,
                updated,
                available,
                unavailable,
                Some(observed),
                rollout.to_string(),
            )
        } else {
            (0, 0, 0, 0, None, "pending".to_string())
        };

    let rollout_state = rollout.clone();
    let status = EnvironmentStatus {
        ready_replicas: ready_replicas.max(0) as u32,
        updated_replicas: updated_replicas.max(0) as u32,
        available_replicas: available_replicas.max(0) as u32,
        unavailable_replicas: unavailable_replicas.max(0) as u32,
        observed_generation,
        rollout: Some(rollout),
        canary_ready_replicas,
        url: Some(format!("https://{name}")),
    };
    environments
        .patch_status(
            &name,
            &PatchParams::default(),
            &Patch::Merge(json!({ "status": status })),
        )
        .await?;

    info!(environment = %name, replicas = environment.spec.replicas, %rollout_state, "environment reconciled");
    let mut requeue = match rollout_state.as_str() {
        "complete" => 300,
        "failed" => 60,
        "pending" => 15,
        _ => 5,
    };
    if awake_window.is_some() || environment.spec.scheduled_replicas.is_some() {
        requeue = requeue.min(60);
    }
    if !environment.spec.schedule_wake_times.is_empty() {
        requeue = requeue.min(15);
    }
    Ok(Action::requeue(Duration::from_secs(requeue)))
}

pub fn error_policy_environment(environment: Arc<Environment>, error: &kube::Error, _ctx: Arc<Context>) -> Action {
    warn!(environment = %environment.name_any(), error = %error, "environment reconcile failed");
    Action::requeue(Duration::from_secs(30))
}

pub async fn reconcile_preview(preview: Arc<Preview>, ctx: Arc<Context>) -> Result<Action, kube::Error> {
    let name = preview.name_any();
    let namespace = preview.namespace().unwrap_or_else(|| "default".to_string());
    let base_name = preview
        .spec
        .environment
        .clone()
        .unwrap_or_else(|| "production".to_string());

    let environments: Api<Environment> = Api::namespaced(ctx.client.clone(), &namespace);
    let base = environments.get_opt(&base_name).await?;
    let derived = environment_for_preview(&preview, base.as_ref());
    let derived_name = derived.name_any();

    // Create the derived environment once; later reconciles patch only the
    // fields the preview owns so a deployed image is never reset.
    let existing = environments.get_opt(&derived_name).await?;

    if existing.is_none() {
        let params = PatchParams::apply("stratus-operator").force();
        environments
            .patch(&derived_name, &params, &Patch::Apply(&derived))
            .await?;
        info!(preview = %name, environment = %derived_name, "preview environment created");
    } else {
        let mut spec = json!({
            "application": &derived.spec.application,
            "branch": &derived.spec.branch,
            "hosts": &derived.spec.hosts,
        });

        if preview.spec.image.is_some() {
            spec["image"] = json!(&derived.spec.image);
        }
        if !preview.spec.env.is_empty() {
            spec["env"] = json!(&preview.spec.env);
        }
        if preview.spec.replicas.is_some() {
            spec["replicas"] = json!(derived.spec.replicas);
        }
        if preview.spec.scale_to_zero.is_some() {
            spec["scaleToZero"] = json!(derived.spec.scale_to_zero);
        }
        if preview.spec.sleep_timeout_seconds.is_some() {
            spec["sleepTimeoutSeconds"] = json!(derived.spec.sleep_timeout_seconds);
        }

        environments
            .patch(
                &derived_name,
                &PatchParams::default(),
                &Patch::Merge(json!({ "spec": spec })),
            )
            .await?;
    }

    if base.is_some() {
        sync_preview_secrets(&ctx.client, &namespace, &preview, &base_name, &derived_name).await?;
    }

    let ready = environments.get_opt(&derived_name).await?.is_some();
    let url = derived.spec.hosts.first().map(|host| format!("https://{host}"));
    let status = PreviewStatus {
        ready,
        environment: Some(derived_name.clone()),
        url,
    };
    let previews: Api<Preview> = Api::namespaced(ctx.client.clone(), &namespace);
    previews
        .patch_status(
            &name,
            &PatchParams::default(),
            &Patch::Merge(json!({ "status": status })),
        )
        .await?;

    info!(preview = %name, environment = %derived_name, ready, "preview reconciled");
    Ok(Action::requeue(Duration::from_secs(30)))
}

/// Copy the base environment's secrets into the derived preview secret.
///
/// The base Secret stays the source of truth: rotating or removing a base key
/// updates the preview, while keys owned by the preview are left untouched.
async fn sync_preview_secrets(
    client: &kube::Client,
    namespace: &str,
    preview: &Preview,
    base_name: &str,
    derived_name: &str,
) -> Result<(), kube::Error> {
    let secrets: Api<Secret> = Api::namespaced(client.clone(), namespace);
    let base = secrets.get_opt(&format!("{base_name}-secrets")).await?;
    let base_data = base.and_then(|secret| secret.data).unwrap_or_default();

    let secret_name = format!("{derived_name}-secrets");
    let current = secrets.get_opt(&secret_name).await?;
    let current_data = current
        .as_ref()
        .and_then(|secret| secret.data.clone())
        .unwrap_or_default();
    let previous_annotation = current
        .as_ref()
        .and_then(|secret| secret.metadata.annotations.as_ref())
        .and_then(|annotations| annotations.get(PREVIEW_INHERITED_SECRET_KEYS))
        .cloned()
        .unwrap_or_default();
    let previous: Vec<String> = serde_json::from_str(&previous_annotation).unwrap_or_default();

    let (merged, inherited) = merge_preview_secrets(&base_data, &current_data, &previous);
    if merged.is_empty() {
        if current.is_some() {
            secrets.delete(&secret_name, &Default::default()).await?;
        }
        return Ok(());
    }

    let annotation = serde_json::to_string(&inherited).unwrap_or_else(|_| "[]".to_string());
    if current.is_some() && current_data == merged && previous_annotation == annotation {
        return Ok(());
    }

    let secret = Secret {
        metadata: ObjectMeta {
            name: Some(secret_name.clone()),
            namespace: Some(namespace.to_string()),
            annotations: Some(BTreeMap::from([(
                PREVIEW_INHERITED_SECRET_KEYS.to_string(),
                annotation,
            )])),
            owner_references: preview.controller_owner_ref(&()).map(|owner| vec![owner]),
            ..Default::default()
        },
        data: Some(merged),
        type_: Some("Opaque".to_string()),
        ..Default::default()
    };
    secrets
        .patch(
            &secret_name,
            &PatchParams::apply("stratus-operator").force(),
            &Patch::Apply(secret),
        )
        .await?;

    Ok(())
}

pub fn error_policy_preview(preview: Arc<Preview>, error: &kube::Error, _ctx: Arc<Context>) -> Action {
    warn!(preview = %preview.name_any(), error = %error, "preview reconcile failed");
    Action::requeue(Duration::from_secs(30))
}

pub async fn reconcile_database(database: Arc<Database>, ctx: Arc<Context>) -> Result<Action, kube::Error> {
    let name = database.name_any();
    let namespace = database.namespace().unwrap_or_else(|| "default".to_string());
    let params = PatchParams::apply("stratus-operator").force();

    // An external database is a pointer to someone else's server. The control
    // plane owns `<name>-env`; there is nothing to reconcile here.
    if database.spec.external {
        let status = DatabaseStatus {
            ready: true,
            sleeping: false,
            read_replicas_ready: 0,
            promoted_replica: None,
            promotion_phase: None,
            host: database.spec.external_host.clone(),
            port: database.spec.external_port,
        };
        let databases: Api<Database> = Api::namespaced(ctx.client.clone(), &namespace);
        databases
            .patch_status(
                &name,
                &PatchParams::default(),
                &Patch::Merge(json!({ "status": status })),
            )
            .await?;

        info!(database = %name, "external database reconciled");
        return Ok(Action::requeue(Duration::from_secs(300)));
    }

    let secrets: Api<Secret> = Api::namespaced(ctx.client.clone(), &namespace);
    let secret_name = format!("{name}-credentials");
    let password = match secrets.get_opt(&secret_name).await? {
        Some(secret) => secret
            .data
            .and_then(|data| data.get("password").cloned())
            .map(|password| String::from_utf8_lossy(&password.0).to_string())
            .unwrap_or_else(generate_password),
        None => {
            let password = generate_password();
            secrets
                .patch(
                    &secret_name,
                    &params,
                    &Patch::Apply(database_secret_for(&database, &password)),
                )
                .await?;
            password
        }
    };

    secrets
        .patch(
            &format!("{name}-env"),
            &params,
            &Patch::Apply(database_env_secret_for(&database, &password)),
        )
        .await?;

    if database_is_mysql(&database) {
        let exporter_name = format!("{name}-exporter");
        let exporter_password = match secrets.get_opt(&exporter_name).await? {
            Some(secret) => secret
                .data
                .and_then(|data| data.get("password").cloned())
                .map(|password| String::from_utf8_lossy(&password.0).to_string())
                .unwrap_or_else(generate_password),
            None => generate_password(),
        };
        secrets
            .patch(
                &exporter_name,
                &params,
                &Patch::Apply(crate::resources::mysql_exporter_secret_for(
                    &database,
                    &exporter_password,
                )),
            )
            .await?;
    }

    let mysql = database_is_mysql(&database);

    let pvcs: Api<PersistentVolumeClaim> = Api::namespaced(ctx.client.clone(), &namespace);
    pvcs.patch(
        &format!("{name}-data"),
        &params,
        &Patch::Apply(database_pvc_for(&database)),
    )
    .await?;

    let configmaps: Api<ConfigMap> = Api::namespaced(ctx.client.clone(), &namespace);
    if mysql {
        // Postgres-only resources from a previous engine must not linger.
        if pvcs.get_opt(&format!("{name}-wal")).await?.is_some() {
            pvcs.delete(&format!("{name}-wal"), &Default::default()).await?;
        }
        if configmaps.get_opt(&format!("{name}-pg-hba")).await?.is_some() {
            configmaps
                .delete(&format!("{name}-pg-hba"), &Default::default())
                .await?;
        }
    } else {
        pvcs.patch(
            &format!("{name}-wal"),
            &params,
            &Patch::Apply(database_wal_pvc_for(&database)),
        )
        .await?;
        configmaps
            .patch(
                &format!("{name}-pg-hba"),
                &params,
                &Patch::Apply(database_hba_configmap(&database)),
            )
            .await?;
    }

    let deployments: Api<Deployment> = Api::namespaced(ctx.client.clone(), &namespace);
    let auto_sleep = database_auto_sleep(&database);
    let current = deployments.get_opt(&name).await?;

    // Read replicas: one Deployment + PVC per replica behind `<name>-replica`.
    let desired_replicas = if mysql {
        0
    } else {
        database.spec.read_replicas.unwrap_or(0).min(5)
    };
    let promotion = if mysql {
        None
    } else {
        database.spec.promoted_replica.filter(|index| *index < desired_replicas)
    };

    let asleep = auto_sleep.is_some() && is_asleep(current.as_ref());
    let replicas = if database.spec.paused || promotion.is_some() || asleep {
        0
    } else {
        1
    };
    let primary = deployments
        .patch(
            &name,
            &params,
            &Patch::Apply(database_deployment_for_with_replicas(&database, replicas)),
        )
        .await?;
    let primary_ready = primary
        .status
        .as_ref()
        .and_then(|status| status.ready_replicas)
        .unwrap_or(0);
    let primary_stopped = promotion.is_some() && primary_ready == 0;

    let services: Api<Service> = Api::namespaced(ctx.client.clone(), &namespace);
    let replica_service = format!("{name}-replica");
    if desired_replicas > 0 {
        services
            .patch(
                &replica_service,
                &params,
                &Patch::Apply(database_replica_service_for(&database)),
            )
            .await?;
    } else if services.get_opt(&replica_service).await?.is_some() {
        services.delete(&replica_service, &Default::default()).await?;
    }

    for index in 0..desired_replicas {
        pvcs.patch(
            &format!("{name}-replica-{index}-data"),
            &params,
            &Patch::Apply(database_replica_pvc_for(&database, index)),
        )
        .await?;
        deployments
            .patch(
                &format!("{name}-replica-{index}"),
                &params,
                &Patch::Apply(database_replica_deployment_for_with_promotion(
                    &database,
                    index,
                    promotion == Some(index) && primary_stopped,
                )),
            )
            .await?;
    }

    let replica_selector = format!("stratus.dev/database={name},stratus.dev/component=replica");
    let existing_replicas = deployments
        .list(&ListParams::default().labels(&replica_selector))
        .await?;
    for deployment in existing_replicas.items {
        let index = deployment
            .metadata
            .labels
            .as_ref()
            .and_then(|labels| labels.get("stratus.dev/replica-index"))
            .and_then(|index| index.parse::<u32>().ok());

        if index.is_some_and(|index| index < desired_replicas) {
            continue;
        }
        // The promoted replica must never be pruned, even if the configured
        // replica count is later reduced.
        if index == database.spec.promoted_replica {
            continue;
        }

        if let Some(replica_name) = deployment.metadata.name {
            deployments.delete(&replica_name, &Default::default()).await?;
        }
        if let Some(index) = index {
            let pvc = format!("{name}-replica-{index}-data");
            if pvcs.get_opt(&pvc).await?.is_some() {
                pvcs.delete(&pvc, &Default::default()).await?;
            }
        }
    }

    let mut read_replicas_ready = 0;
    for index in 0..desired_replicas {
        if promotion == Some(index) {
            continue;
        }
        read_replicas_ready += deployments
            .get_opt(&format!("{name}-replica-{index}"))
            .await?
            .and_then(|deployment| deployment.status)
            .and_then(|status| status.ready_replicas)
            .unwrap_or(0)
            .max(0) as u32;
    }

    let promoted_ready = match promotion {
        Some(index) => {
            deployments
                .get_opt(&format!("{name}-replica-{index}"))
                .await?
                .and_then(|deployment| deployment.status)
                .and_then(|status| status.ready_replicas)
                .unwrap_or(0)
                > 0
        }
        None => false,
    };

    // Keep the primary Service on the old primary while the replica catches
    // up, then repoint `<name>` at the promoted pod.
    let mut service = database_service_for(&database);
    if promoted_ready && let Some(spec) = service.spec.as_mut() {
        spec.selector = Some(std::collections::BTreeMap::from([
            ("stratus.dev/database".to_string(), name.clone()),
            ("stratus.dev/promoted".to_string(), "true".to_string()),
        ]));
    }
    services.patch(&name, &params, &Patch::Apply(service)).await?;

    if auto_sleep.is_some() {
        apply_wake_proxy_rbac(ctx.client.clone(), &namespace, &params).await?;
        services
            .patch(
                &format!("{name}-direct"),
                &params,
                &Patch::Apply(database_direct_service_for(&database)),
            )
            .await?;
        deployments
            .patch(
                &format!("{name}-wake"),
                &params,
                &Patch::Apply(database_wake_deployment_for(&database)),
            )
            .await?;
    } else {
        if deployments.get_opt(&format!("{name}-wake")).await?.is_some() {
            deployments.delete(&format!("{name}-wake"), &Default::default()).await?;
        }
        if services.get_opt(&format!("{name}-direct")).await?.is_some() {
            services.delete(&format!("{name}-direct"), &Default::default()).await?;
        }
    }

    let cronjobs: Api<CronJob> = Api::namespaced(ctx.client.clone(), &namespace);
    let backup_cronjob = format!("{name}-backups");

    if let Some(cronjob) = database_backup_cronjob_for(&database) {
        if pvcs.get_opt("stratus-backups").await?.is_none() {
            pvcs.patch("stratus-backups", &params, &Patch::Apply(backup_pvc()))
                .await?;
        }

        cronjobs.patch(&backup_cronjob, &params, &Patch::Apply(cronjob)).await?;
    } else if cronjobs.get_opt(&backup_cronjob).await?.is_some() {
        cronjobs.delete(&backup_cronjob, &Default::default()).await?;
    }

    if mysql {
        if cronjobs.get_opt(&format!("{name}-basebackup")).await?.is_some() {
            cronjobs
                .delete(&format!("{name}-basebackup"), &Default::default())
                .await?;
        }
    } else {
        cronjobs
            .patch(
                &format!("{name}-basebackup"),
                &params,
                &Patch::Apply(database_basebackup_cronjob_for(&database)),
            )
            .await?;
    }

    let ready = promoted_ready
        || deployments
            .get_opt(&name)
            .await?
            .and_then(|deployment| deployment.status)
            .and_then(|status| status.ready_replicas)
            .unwrap_or(0)
            > 0;

    let jobs: Api<Job> = Api::namespaced(ctx.client.clone(), &namespace);
    let extensions_name = format!("{name}-extensions");

    if let Some(job) = database_extensions_job(&database).filter(|_| ready) {
        let desired = job
            .metadata
            .annotations
            .as_ref()
            .and_then(|annotations| annotations.get("stratus.dev/extensions"))
            .cloned();

        if let Some(existing) = jobs.get_opt(&extensions_name).await? {
            let current = existing
                .metadata
                .annotations
                .as_ref()
                .and_then(|annotations| annotations.get("stratus.dev/extensions"))
                .cloned();

            if current != desired {
                jobs.delete(&extensions_name, &Default::default()).await?;
            }
        }

        jobs.patch(&extensions_name, &params, &Patch::Apply(job)).await?;
    } else if database.spec.extensions.is_empty() && jobs.get_opt(&extensions_name).await?.is_some() {
        jobs.delete(&extensions_name, &Default::default()).await?;
    }

    let promotion_phase = promotion.map(|_| {
        if !primary_stopped {
            "stopping-primary"
        } else if promoted_ready {
            "promoted"
        } else {
            "promoting"
        }
    });
    let status = DatabaseStatus {
        ready,
        sleeping: auto_sleep.is_some() && replicas == 0 && promotion.is_none(),
        read_replicas_ready,
        promoted_replica: promotion,
        promotion_phase: promotion_phase.map(str::to_string),
        host: Some(format!("{name}.{namespace}.svc.cluster.local")),
        port: Some(if database_is_mysql(&database) { 3306 } else { 5432 }),
    };
    let databases: Api<Database> = Api::namespaced(ctx.client.clone(), &namespace);
    databases
        .patch_status(
            &name,
            &PatchParams::default(),
            &Patch::Merge(json!({ "status": status })),
        )
        .await?;

    info!(database = %name, ready, "database reconciled");
    let requeue = if auto_sleep.is_some() {
        30
    } else if ready {
        300
    } else {
        15
    };
    Ok(Action::requeue(Duration::from_secs(requeue)))
}

pub fn error_policy_database(database: Arc<Database>, error: &kube::Error, _ctx: Arc<Context>) -> Action {
    warn!(database = %database.name_any(), error = %error, "database reconcile failed");
    Action::requeue(Duration::from_secs(30))
}

pub async fn reconcile_cache(cache: Arc<Cache>, ctx: Arc<Context>) -> Result<Action, kube::Error> {
    let name = cache.name_any();
    let namespace = cache.namespace().unwrap_or_else(|| "default".to_string());
    let params = PatchParams::apply("stratus-operator").force();

    if cache.spec.external {
        let status = CacheStatus {
            ready: true,
            sleeping: false,
            host: cache.spec.external_host.clone(),
            port: cache.spec.external_port,
        };
        let caches: Api<Cache> = Api::namespaced(ctx.client.clone(), &namespace);
        caches
            .patch_status(
                &name,
                &PatchParams::default(),
                &Patch::Merge(json!({ "status": status })),
            )
            .await?;

        info!(cache = %name, host = ?cache.spec.external_host, "external cache reconciled");
        return Ok(Action::requeue(Duration::from_secs(300)));
    }

    let pvcs: Api<PersistentVolumeClaim> = Api::namespaced(ctx.client.clone(), &namespace);
    pvcs.patch(
        &format!("{name}-data"),
        &params,
        &Patch::Apply(crate::resources::cache_pvc_for(&cache)),
    )
    .await?;

    let deployments: Api<Deployment> = Api::namespaced(ctx.client.clone(), &namespace);
    let auto_sleep = cache_auto_sleep(&cache);
    let current = deployments.get_opt(&name).await?;
    let asleep = auto_sleep.is_some() && is_asleep(current.as_ref());
    let replicas = if cache.spec.paused || asleep { 0 } else { 1 };
    deployments
        .patch(
            &name,
            &params,
            &Patch::Apply(cache_deployment_for_with_replicas(&cache, replicas)),
        )
        .await?;

    let services: Api<Service> = Api::namespaced(ctx.client.clone(), &namespace);
    services
        .patch(&name, &params, &Patch::Apply(cache_service_for(&cache)))
        .await?;

    if auto_sleep.is_some() {
        apply_wake_proxy_rbac(ctx.client.clone(), &namespace, &params).await?;
        services
            .patch(
                &format!("{name}-direct"),
                &params,
                &Patch::Apply(cache_direct_service_for(&cache)),
            )
            .await?;
        deployments
            .patch(
                &format!("{name}-wake"),
                &params,
                &Patch::Apply(cache_wake_deployment_for(&cache)),
            )
            .await?;
    } else {
        if deployments.get_opt(&format!("{name}-wake")).await?.is_some() {
            deployments.delete(&format!("{name}-wake"), &Default::default()).await?;
        }
        if services.get_opt(&format!("{name}-direct")).await?.is_some() {
            services.delete(&format!("{name}-direct"), &Default::default()).await?;
        }
    }

    let secrets: Api<Secret> = Api::namespaced(ctx.client.clone(), &namespace);
    secrets
        .patch(
            &format!("{name}-env"),
            &params,
            &Patch::Apply(cache_env_secret_for(&cache)),
        )
        .await?;

    let ready = deployments
        .get_opt(&name)
        .await?
        .and_then(|deployment| deployment.status)
        .and_then(|status| status.ready_replicas)
        .unwrap_or(0)
        > 0;
    let status = CacheStatus {
        ready,
        sleeping: auto_sleep.is_some() && replicas == 0,
        host: Some(format!("{name}.{namespace}.svc.cluster.local")),
        port: Some(6379),
    };
    let caches: Api<Cache> = Api::namespaced(ctx.client.clone(), &namespace);
    caches
        .patch_status(
            &name,
            &PatchParams::default(),
            &Patch::Merge(json!({ "status": status })),
        )
        .await?;

    info!(cache = %name, ready, "cache reconciled");
    let requeue = if auto_sleep.is_some() {
        30
    } else if ready {
        300
    } else {
        15
    };
    Ok(Action::requeue(Duration::from_secs(requeue)))
}

pub fn error_policy_cache(cache: Arc<Cache>, error: &kube::Error, _ctx: Arc<Context>) -> Action {
    warn!(cache = %cache.name_any(), error = %error, "cache reconcile failed");
    Action::requeue(Duration::from_secs(30))
}

pub async fn reconcile_queue(queue: Arc<Queue>, ctx: Arc<Context>) -> Result<Action, kube::Error> {
    let name = queue.name_any();
    let namespace = queue.namespace().unwrap_or_else(|| "default".to_string());

    let environments: Api<Environment> = Api::namespaced(ctx.client.clone(), &namespace);
    let Some(environment) = environments.get_opt(&queue.spec.environment).await? else {
        warn!(queue = %name, environment = %queue.spec.environment, "queue environment not found");
        return Ok(Action::requeue(Duration::from_secs(30)));
    };

    let params = PatchParams::apply("stratus-operator").force();
    let deployments: Api<Deployment> = Api::namespaced(ctx.client.clone(), &namespace);
    if environment_has_image(&environment) {
        deployments
            .patch(
                &name,
                &params,
                &Patch::Apply(queue_deployment_for(&queue, &environment)),
            )
            .await?;
    } else if deployments.get_opt(&name).await?.is_some() {
        deployments.delete(&name, &Default::default()).await?;
    }

    let ready = deployments
        .get_opt(&name)
        .await?
        .and_then(|deployment| deployment.status)
        .and_then(|status| status.ready_replicas)
        .unwrap_or(0) as u32;
    let status = QueueStatus {
        ready_replicas: ready,
        workers: ready,
        depth: 0,
    };
    let queues: Api<Queue> = Api::namespaced(ctx.client.clone(), &namespace);
    queues
        .patch_status(
            &name,
            &PatchParams::default(),
            &Patch::Merge(json!({ "status": status })),
        )
        .await?;

    info!(queue = %name, workers = ready, "queue reconciled");
    Ok(Action::requeue(Duration::from_secs(60)))
}

pub fn error_policy_queue(queue: Arc<Queue>, error: &kube::Error, _ctx: Arc<Context>) -> Action {
    warn!(queue = %queue.name_any(), error = %error, "queue reconcile failed");
    Action::requeue(Duration::from_secs(30))
}

pub async fn reconcile_reverb(reverb: Arc<Reverb>, ctx: Arc<Context>) -> Result<Action, kube::Error> {
    let name = reverb.name_any();
    let namespace = reverb.namespace().unwrap_or_else(|| "default".to_string());
    let params = PatchParams::apply("stratus-operator").force();

    let deployments: Api<Deployment> = Api::namespaced(ctx.client.clone(), &namespace);
    deployments
        .patch(&name, &params, &Patch::Apply(reverb_deployment_for(&reverb)))
        .await?;

    let services: Api<Service> = Api::namespaced(ctx.client.clone(), &namespace);
    services
        .patch(&name, &params, &Patch::Apply(reverb_service_for(&reverb)))
        .await?;

    let status = ReverbStatus {
        ready_replicas: reverb.spec.replicas,
        url: Some(format!("ws://{name}:{}", reverb.spec.port)),
    };
    let reverbs: Api<Reverb> = Api::namespaced(ctx.client.clone(), &namespace);
    reverbs
        .patch_status(
            &name,
            &PatchParams::default(),
            &Patch::Merge(json!({ "status": status })),
        )
        .await?;

    info!(reverb = %name, replicas = reverb.spec.replicas, "reverb reconciled");
    Ok(Action::requeue(Duration::from_secs(300)))
}

pub fn error_policy_reverb(reverb: Arc<Reverb>, error: &kube::Error, _ctx: Arc<Context>) -> Action {
    warn!(reverb = %reverb.name_any(), error = %error, "reverb reconcile failed");
    Action::requeue(Duration::from_secs(30))
}
