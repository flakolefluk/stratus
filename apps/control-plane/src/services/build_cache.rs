//! BuildKit cache quota: prune the shared cache when it grows past a limit.
//!
//! Runs a short Job that measures `/cache/buildkit` on the cache PVC and, when
//! over the limit, clears it. BuildKit repopulates the cache on the next build.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use k8s_openapi::api::batch::v1::{Job, JobSpec};
use k8s_openapi::api::core::v1::{
    Container, PersistentVolumeClaimVolumeSource, Pod, PodSecurityContext, PodSpec, PodTemplateSpec, SecurityContext,
    Volume, VolumeMount,
};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use kube::api::{Api, DeleteParams, ListParams, LogParams, Patch, PatchParams};
use serde_json::json;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

pub fn pvc() -> Option<String> {
    std::env::var("STRATUS_BUILD_CACHE_PVC")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub fn max_mb() -> u64 {
    std::env::var("STRATUS_BUILD_CACHE_MAX_MB")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(8000)
}

/// Measure the cache and clear it when it exceeds the limit.
pub async fn prune(dry_run: bool) -> Result<serde_json::Value, String> {
    let Some(claim) = pvc() else {
        return Ok(json!({ "enabled": false, "reason": "STRATUS_BUILD_CACHE_PVC is not set" }));
    };
    let limit = max_mb();
    let name = "stratus-build-cache-prune";
    let client = kube::Client::try_default().await.map_err(|error| error.to_string())?;
    let jobs: Api<Job> = Api::namespaced(client.clone(), &namespace());
    let pods: Api<Pod> = Api::namespaced(client.clone(), &namespace());

    let script = format!(
        "set -eu\nsize=$(du -sm /cache/buildkit 2>/dev/null | cut -f1 || true)\nsize=${{size:-0}}\n\
echo \"size_mb=$size\"\n\
if [ \"$size\" -gt {limit} ]; then\n\
  if [ \"{prune}\" = \"1\" ]; then rm -rf /cache/buildkit/*; echo pruned; else echo over_limit; fi\n\
else\n  echo under_limit\nfi\n",
        prune = if dry_run { "0" } else { "1" },
    );

    let job = Job {
        metadata: ObjectMeta {
            name: Some(name.to_string()),
            namespace: Some(namespace()),
            labels: Some(BTreeMap::from([(
                "stratus.dev/component".to_string(),
                "build-cache-prune".to_string(),
            )])),
            ..Default::default()
        },
        spec: Some(JobSpec {
            backoff_limit: Some(0),
            active_deadline_seconds: Some(120),
            template: PodTemplateSpec {
                metadata: Some(ObjectMeta {
                    labels: Some(BTreeMap::from([(
                        "stratus.dev/component".to_string(),
                        "build-cache-prune".to_string(),
                    )])),
                    ..Default::default()
                }),
                spec: Some(PodSpec {
                    restart_policy: Some("Never".to_string()),
                    security_context: Some(PodSecurityContext {
                        fs_group: Some(1000),
                        ..Default::default()
                    }),
                    containers: vec![Container {
                        name: "prune".to_string(),
                        image: Some(
                            std::env::var("STRATUS_BUILD_IMAGE")
                                .unwrap_or_else(|_| "moby/buildkit:rootless".to_string()),
                        ),
                        command: Some(vec!["sh".to_string(), "-c".to_string(), script]),
                        security_context: Some(SecurityContext {
                            run_as_user: Some(1000),
                            run_as_group: Some(1000),
                            ..Default::default()
                        }),
                        volume_mounts: Some(vec![VolumeMount {
                            name: "cache".to_string(),
                            mount_path: "/cache".to_string(),
                            ..Default::default()
                        }]),
                        ..Default::default()
                    }],
                    volumes: Some(vec![Volume {
                        name: "cache".to_string(),
                        persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
                            claim_name: claim.clone(),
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
    };

    jobs.patch(
        name,
        &PatchParams::apply("stratus-control-plane").force(),
        &Patch::Apply(&job),
    )
    .await
    .map_err(|error| error.to_string())?;

    let deadline = Instant::now() + Duration::from_secs(120);
    let mut logs = String::new();
    loop {
        let status = jobs
            .get_opt(name)
            .await
            .map_err(|error| error.to_string())?
            .and_then(|job| job.status)
            .unwrap_or_default();
        let finished = status
            .conditions
            .as_ref()
            .map(|conditions| {
                conditions
                    .iter()
                    .any(|condition| condition.type_ == "Complete" || condition.type_ == "Failed")
            })
            .unwrap_or(false);
        if finished {
            if let Ok(list) = pods
                .list(&ListParams::default().labels("stratus.dev/component=build-cache-prune"))
                .await
                && let Some(pod) = list.items.first()
                && let Some(pod_name) = pod.metadata.name.clone()
            {
                logs = pods.logs(&pod_name, &LogParams::default()).await.unwrap_or_default();
            }
            break;
        }
        if Instant::now() >= deadline {
            let _ = jobs.delete(name, &DeleteParams::background()).await;
            return Err("build cache prune timed out".to_string());
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    let _ = jobs.delete(name, &DeleteParams::background()).await;
    let size_mb = logs
        .lines()
        .find_map(|line| line.strip_prefix("size_mb="))
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(0);

    Ok(json!({
        "enabled": true,
        "pvc": claim,
        "limit_mb": limit,
        "size_mb": size_mb,
        "dry_run": dry_run,
        "pruned": logs.contains("pruned"),
        "logs": logs.lines().take(20).collect::<Vec<_>>(),
    }))
}
