//! Queue depth and purge through the environment's Redis.
//!
//! The URL comes from the environment's effective `REDIS_URL` (explicit env
//! or an attached resource/env secret, which covers operator-managed caches)
//! and falls back to `STRATUS_QUEUE_REDIS_URL` for dev setups without one.
//! When the URL's host matches a running pod in the resource's namespace
//! (`stratus-valkey`, `<managed-cache>`, ...) the command runs inside that pod
//! via `redis-cli`, so a host-run control plane never needs a port-forward.
//! External Redis hosts connect directly from the control plane instead.

use std::collections::BTreeMap;
use std::time::Duration;

use k8s_openapi::api::core::v1::Pod;
use kube::api::{Api, AttachParams, ListParams};
use laravel::redis::{self, Commands};
use serde_json::Value;
use tokio::io::AsyncReadExt;

use crate::services::clusters::ResourceScope;
use crate::services::failed_jobs::{pod_host, url_host};

/// Resolve the queue Redis URL. The environment's effective `REDIS_URL` wins
/// over the process-level `STRATUS_QUEUE_REDIS_URL` override.
pub fn resolve_url(spec: &Value, env_from: &[BTreeMap<String, String>]) -> Option<String> {
    resolve_url_with(spec, env_from, std::env::var("STRATUS_QUEUE_REDIS_URL").ok().as_deref())
}

pub fn resolve_url_with(
    spec: &Value,
    env_from: &[BTreeMap<String, String>],
    override_url: Option<&str>,
) -> Option<String> {
    crate::services::environments::resolve_variable(spec, "REDIS_URL", env_from).or_else(|| {
        override_url
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(ToString::to_string)
    })
}

async fn pod_for(scope: &ResourceScope, url: &str) -> Option<String> {
    let host = url_host(url)?;
    let prefix = format!("{}-", pod_host(&host));
    let pods: Api<Pod> = Api::namespaced(scope.client.clone(), &scope.namespace);
    pods.list(&ListParams::default())
        .await
        .ok()?
        .items
        .into_iter()
        .filter(|pod| {
            pod.status
                .as_ref()
                .and_then(|status| status.phase.as_deref())
                .is_some_and(|phase| phase == "Running")
        })
        .find(|pod| {
            pod.metadata
                .name
                .as_deref()
                .is_some_and(|name| name.starts_with(&prefix))
        })
        .and_then(|pod| pod.metadata.name)
}

async fn exec_pod(scope: &ResourceScope, pod: &str, url: &str, command: &[&str]) -> Result<String, String> {
    let pods: Api<Pod> = Api::namespaced(scope.client.clone(), &scope.namespace);
    let mut args = vec!["redis-cli".to_string(), "-u".to_string(), url.to_string()];
    args.extend(command.iter().map(ToString::to_string));

    timeout(async {
        let mut attached = pods
            .exec(
                pod,
                args,
                &AttachParams {
                    stdout: true,
                    stderr: true,
                    ..Default::default()
                },
            )
            .await
            .map_err(|error| error.to_string())?;

        let status = attached.take_status();
        let mut stdout = String::new();
        if let Some(mut reader) = attached.stdout() {
            reader
                .read_to_string(&mut stdout)
                .await
                .map_err(|error| error.to_string())?;
        }
        let mut stderr = String::new();
        if let Some(mut reader) = attached.stderr() {
            reader
                .read_to_string(&mut stderr)
                .await
                .map_err(|error| error.to_string())?;
        }
        let exit = match status {
            Some(status) => status
                .await
                .and_then(|status| status.status)
                .unwrap_or_else(|| "Success".to_string()),
            None => "Success".to_string(),
        };
        attached.join().await.map_err(|error| error.to_string())?;

        if exit != "Success" {
            return Err(format!("redis command failed: {}", stderr.trim()));
        }

        Ok(stdout)
    })
    .await
}

async fn timeout<F, T>(future: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>>,
{
    tokio::time::timeout(Duration::from_secs(20), future)
        .await
        .map_err(|_| "redis command timed out".to_string())?
}

fn parse_count(output: &str) -> Result<usize, String> {
    output
        .trim()
        .parse::<usize>()
        .map_err(|_| format!("unexpected redis reply: {}", output.trim()))
}

/// Sum the length of every candidate key for one queue.
pub async fn depth(scope: &ResourceScope, connection: &str, url: &str, keys: Vec<String>) -> Result<usize, String> {
    if let Some(pod) = pod_for(scope, url).await {
        let mut depth = 0usize;
        for key in keys {
            let output = exec_pod(scope, &pod, url, &["LLEN", &key]).await?;
            depth += parse_count(&output)?;
        }
        return Ok(depth);
    }

    redis::manager().add_connection(
        connection,
        laravel::config::redis::ConnectionConfig::new(url.to_string()),
    );
    let result = async {
        let mut connection = redis::connection(connection).map_err(|error| error.to_string())?;
        let mut depth = 0usize;
        for key in keys {
            let count: usize = connection.llen(key).await.map_err(|error| error.to_string())?;
            depth += count;
        }
        Ok(depth)
    }
    .await;
    redis::manager().remove_connection(connection);
    result
}

/// Keys holding a queue's pending/delayed/reserved state. Laravel Go's Redis
/// driver stores IDs in the list plus companion hashes/sets under suffixes;
/// deleting them with the list clears delayed/reserved jobs too.
pub fn purge_variants(key: &str) -> Vec<String> {
    let mut keys = vec![key.to_string()];
    for suffix in [":delayed", ":reserved", ":payloads", ":attempts", ":notify"] {
        keys.push(format!("{key}{suffix}"));
    }
    keys
}

/// Delete every candidate list key (and Laravel Go's companion keys),
/// returning how many jobs were pending.
pub async fn purge(scope: &ResourceScope, connection: &str, url: &str, keys: Vec<String>) -> Result<usize, String> {
    if let Some(pod) = pod_for(scope, url).await {
        let mut pending = 0usize;
        for key in keys {
            let output = exec_pod(scope, &pod, url, &["LLEN", &key]).await?;
            pending += parse_count(&output)?;
            for variant in purge_variants(&key) {
                exec_pod(scope, &pod, url, &["DEL", &variant]).await?;
            }
        }
        return Ok(pending);
    }

    redis::manager().add_connection(
        connection,
        laravel::config::redis::ConnectionConfig::new(url.to_string()),
    );
    let result = async {
        let mut connection = redis::connection(connection).map_err(|error| error.to_string())?;
        let mut pending = 0usize;
        for key in keys {
            let count: usize = connection.llen(&key).await.map_err(|error| error.to_string())?;
            for variant in purge_variants(&key) {
                let _: usize = connection.del(&variant).await.map_err(|error| error.to_string())?;
            }
            pending += count;
        }
        Ok(pending)
    }
    .await;
    redis::manager().remove_connection(connection);
    result
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::{parse_count, purge_variants, resolve_url_with};

    #[test]
    fn prefers_the_environment_redis_url_over_the_process_override() {
        let spec = json!({ "env": {} });
        let env_from = vec![BTreeMap::from([(
            "REDIS_URL".to_string(),
            "redis://horizon-managed-cache.default.svc.cluster.local:6379".to_string(),
        )])];

        assert_eq!(
            resolve_url_with(&spec, &env_from, Some("redis://127.0.0.1:56379")).as_deref(),
            Some("redis://horizon-managed-cache.default.svc.cluster.local:6379")
        );
        assert_eq!(
            resolve_url_with(&spec, &[], Some("redis://127.0.0.1:56379")).as_deref(),
            Some("redis://127.0.0.1:56379")
        );
        assert_eq!(resolve_url_with(&spec, &[], Some("  ")), None);
    }

    #[test]
    fn explicit_environment_variable_wins() {
        let spec = json!({ "env": { "REDIS_URL": "redis://explicit:6379" } });

        assert_eq!(
            resolve_url_with(&spec, &[], Some("redis://127.0.0.1:56379")).as_deref(),
            Some("redis://explicit:6379")
        );
    }

    #[test]
    fn purges_laravel_go_companion_keys_with_the_list() {
        let variants = purge_variants("queues:{default}");
        assert_eq!(variants[0], "queues:{default}");
        assert!(variants.contains(&"queues:{default}:payloads".to_string()));
        assert!(variants.contains(&"queues:{default}:delayed".to_string()));
        assert!(variants.contains(&"queues:{default}:notify".to_string()));
        assert_eq!(variants.len(), 6);
    }

    #[test]
    fn parses_redis_cli_counters() {
        assert_eq!(parse_count("42\n").unwrap(), 42);
        assert_eq!(parse_count("0").unwrap(), 0);
        assert!(parse_count("ERR wrong type").is_err());
    }
}
