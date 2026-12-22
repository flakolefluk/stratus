//! Failed queue jobs through the environment's database and queue.
//!
//! Jobs are read from the tenant's `failed_jobs` table by running `psql` in
//! the database pod, so the control plane never needs the database to be
//! reachable from its own network. Retrying pushes the stored payload back
//! onto the environment's Redis queue and forgets the row.

use std::time::Duration;

use k8s_openapi::api::core::v1::Pod;
use kube::api::{Api, AttachParams, ListParams};
use laravel::redis::{self, Commands};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

pub struct FailedJobs {
    client: kube::Client,
    namespace: String,
}

impl FailedJobs {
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

    async fn pod_for(&self, host: &str) -> Result<(String, Option<String>), String> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let primary = format!("stratus.dev/database={host},stratus.dev/component=database");
        let labelled = pods
            .list(&ListParams::default().labels(&primary))
            .await
            .map_err(|error| error.to_string())?;

        let mut candidates = labelled.items;
        if candidates.is_empty() {
            candidates = pods
                .list(&ListParams::default())
                .await
                .map_err(|error| error.to_string())?
                .items;
        }

        let pod = candidates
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
                    .is_some_and(|name| name.starts_with(&format!("{host}-")))
            })
            .ok_or_else(|| format!("no running pod for `{host}`; failed jobs need an in-cluster database"))?;
        let name = pod.metadata.name.clone().unwrap_or_default();
        Ok((name, exec_container(&pod)))
    }

    async fn exec(&self, pod: &str, container: Option<String>, command: Vec<String>) -> Result<String, String> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);

        timeout(async {
            let mut attached = pods
                .exec(
                    pod,
                    command,
                    &AttachParams {
                        container,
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
                return Err(format!("command failed: {}", stderr.trim()));
            }

            Ok(stdout)
        })
        .await
    }

    async fn sql(&self, database_url: &str, sql: &str) -> Result<String, String> {
        let host = url_host(database_url).ok_or_else(|| "invalid DATABASE_URL".to_string())?;
        let (pod, container) = self.pod_for(pod_host(&host)).await?;

        self.exec(
            &pod,
            container,
            vec![
                "psql".to_string(),
                database_url.to_string(),
                "-tAc".to_string(),
                sql.to_string(),
            ],
        )
        .await
    }

    /// Run a command in a running environment app pod's main container.
    async fn exec_in_environment(&self, environment: &str, command: Vec<String>) -> Result<String, String> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let selector = format!("stratus.dev/environment={environment}");
        let list = pods
            .list(&ListParams::default().labels(&selector))
            .await
            .map_err(|error| error.to_string())?;
        let pod = list
            .items
            .into_iter()
            .filter(|pod| {
                pod.status
                    .as_ref()
                    .and_then(|status| status.phase.as_deref())
                    .is_some_and(|phase| phase == "Running")
            })
            .next()
            .ok_or_else(|| {
                format!("no running app pod for `{environment}`; retrying failed jobs needs a running environment")
            })?;
        let name = pod.metadata.name.clone().unwrap_or_default();
        let container = exec_container(&pod);
        self.exec(&name, container, command).await
    }

    /// Recent failed jobs, newest first. A missing table yields
    /// `available: false` instead of an error.
    pub async fn list(&self, database_url: &str, limit: u32) -> Result<Value, String> {
        let limit = limit.clamp(1, 200);
        let rows = self
            .sql(
                database_url,
                &format!(
                    "select coalesce(json_agg(t), '[]'::json)::text from (\
                       select f.id, \
                              coalesce(to_jsonb(f)->>'job_id', to_jsonb(f)->>'uuid') as job_id, \
                              coalesce(to_jsonb(f)->>'uuid', to_jsonb(f)->>'job_id') as uuid, \
                              f.connection, f.queue, \
                              left(coalesce(to_jsonb(f)->>'error', to_jsonb(f)->>'exception', ''), 600) as exception, \
                              f.failed_at::text as failed_at \
                       from failed_jobs f order by f.failed_at desc limit {limit}\
                     ) t"
                ),
            )
            .await;

        let rows = match rows {
            Ok(rows) => rows,
            Err(error) if error.contains("failed_jobs") => {
                return Ok(json!({
                    "available": false,
                    "total": 0,
                    "jobs": [],
                    "error": "the environment database has no failed_jobs table",
                }));
            }
            Err(error) => return Err(error),
        };

        let total = self
            .sql(database_url, "select count(*) from failed_jobs")
            .await?
            .trim()
            .parse::<i64>()
            .unwrap_or(0);
        let jobs = serde_json::from_str::<Value>(rows.trim()).unwrap_or_else(|_| json!([]));

        Ok(json!({
            "available": true,
            "total": total,
            "jobs": jobs,
        }))
    }

    /// Push a failed job's payload back onto its queue and forget the row.
    pub async fn retry(
        &self,
        database_url: &str,
        redis_url: &str,
        id: i64,
        prefix: &str,
        braced: bool,
    ) -> Result<Value, String> {
        let row = self
            .sql(
                database_url,
                &format!(
                    "select payload || chr(31) || queue || chr(31) || coalesce(connection, '') \
                     from failed_jobs where id = {id}"
                ),
            )
            .await?;
        let Some((payload, queue, connection)) = split_row(row.trim()) else {
            return Err(format!("failed job {id} not found"));
        };
        if !connection.is_empty() && connection != "redis" {
            return Err(format!(
                "failed job {id} uses the `{connection}` connection; only redis jobs can be retried"
            ));
        }

        push_redis(
            &self.client,
            &self.namespace,
            redis_url,
            &queue,
            &payload,
            prefix,
            braced,
        )
        .await?;

        let deleted = self
            .sql(
                database_url,
                &format!("delete from failed_jobs where id = {id} returning id"),
            )
            .await?;

        if deleted.trim().is_empty() {
            return Err(format!("failed job {id} disappeared before it could be forgotten"));
        }

        Ok(json!({ "retried": id, "queue": queue }))
    }

    /// Retry a Laravel Go failed job through the app's own `queue:retry`,
    /// which re-dispatches to the job's configured connection (database,
    /// Redis, or SQS) using the framework's payload and key layout.
    pub async fn retry_go(&self, environment: &str, database_url: &str, id: i64) -> Result<Value, String> {
        let row = self
            .sql(
                database_url,
                &format!(
                    "select job_id || chr(31) || queue || chr(31) || coalesce(connection, '') \
                     from failed_jobs where id = {id}"
                ),
            )
            .await?;
        let Some((job_id, queue, _connection)) = split_row(row.trim()) else {
            return Err(format!("failed job {id} not found"));
        };

        self.exec_in_environment(environment, go_retry_command(&job_id))
            .await
            .map_err(|error| format!("failed job {id} retry failed: {error}"))?;

        Ok(json!({ "retried": id, "job_id": job_id, "queue": queue }))
    }

    /// Retry the oldest `limit` Laravel Go failed jobs.
    pub async fn retry_all_go(&self, environment: &str, database_url: &str, limit: u32) -> Result<Value, String> {
        let limit = limit.clamp(1, 200);
        let ids = self
            .sql(
                database_url,
                &format!("select id from failed_jobs order by failed_at asc limit {limit}"),
            )
            .await?
            .lines()
            .filter_map(|line| line.trim().parse::<i64>().ok())
            .collect::<Vec<_>>();
        let mut retried = 0;
        let mut errors = Vec::new();

        for id in ids {
            match self.retry_go(environment, database_url, id).await {
                Ok(_) => retried += 1,
                Err(error) => errors.push(json!({ "id": id, "error": error })),
            }
        }

        Ok(json!({
            "retried": retried,
            "failed": errors.len(),
            "errors": errors,
        }))
    }

    /// Delete the oldest `limit` failed jobs without retrying them.
    pub async fn purge(&self, database_url: &str, limit: u32) -> Result<Value, String> {
        let limit = limit.clamp(1, 200);
        let output = self
            .sql(
                database_url,
                &format!(
                    "with deleted as (\
                       delete from failed_jobs where id in (\
                         select id from failed_jobs order by failed_at asc limit {limit}\
                       ) returning id\
                     ) select count(*) from deleted"
                ),
            )
            .await?;
        let deleted = output.trim().parse::<i64>().unwrap_or(0);

        Ok(json!({ "deleted": deleted }))
    }

    /// Retry the oldest `limit` failed jobs, collecting per-job errors.
    pub async fn retry_all(
        &self,
        database_url: &str,
        redis_url: &str,
        limit: u32,
        prefix: &str,
        braced: bool,
    ) -> Result<Value, String> {
        let limit = limit.clamp(1, 200);
        let ids = self
            .sql(
                database_url,
                &format!("select id from failed_jobs order by failed_at asc limit {limit}"),
            )
            .await?
            .lines()
            .filter_map(|line| line.trim().parse::<i64>().ok())
            .collect::<Vec<_>>();
        let mut retried = 0;
        let mut errors = Vec::new();

        for id in ids {
            match self.retry(database_url, redis_url, id, prefix, braced).await {
                Ok(_) => retried += 1,
                Err(error) => errors.push(json!({ "id": id, "error": error })),
            }
        }

        Ok(json!({
            "retried": retried,
            "failed": errors.len(),
            "errors": errors,
        }))
    }

    /// Delete a failed job without retrying it.
    pub async fn forget(&self, database_url: &str, id: i64) -> Result<Value, String> {
        let deleted = self
            .sql(
                database_url,
                &format!("delete from failed_jobs where id = {id} returning id"),
            )
            .await?;

        if deleted.trim().is_empty() {
            return Err(format!("failed job {id} not found"));
        }

        Ok(json!({ "forgotten": id }))
    }
}

async fn timeout<F, T>(future: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>>,
{
    tokio::time::timeout(Duration::from_secs(20), future)
        .await
        .map_err(|_| "database command timed out".to_string())?
}

/// Laravel Go's `queue:retry` takes the failed job's UUID (`job_id`).
pub fn go_retry_command(job_id: &str) -> Vec<String> {
    vec![
        "/usr/local/bin/app".to_string(),
        "queue:retry".to_string(),
        job_id.to_string(),
    ]
}

/// Redis list key for a Laravel queue. Cluster-style Laravel apps (and
/// Laravel Rust) use `<prefix>queues:{name}`; standalone Laravel PHP uses
/// `<prefix>queues:name` with Laravel's `<slug(APP_NAME)>-database-` prefix.
pub fn queue_key(prefix: &str, braced: bool, queue: &str) -> String {
    if braced {
        format!("{prefix}queues:{{{queue}}}")
    } else {
        format!("{prefix}queues:{queue}")
    }
}

async fn push_redis(
    client: &kube::Client,
    namespace: &str,
    redis_url: &str,
    queue: &str,
    payload: &str,
    prefix: &str,
    braced: bool,
) -> Result<(), String> {
    let host = url_host(redis_url).ok_or_else(|| "invalid REDIS_URL".to_string())?;
    let host = pod_host(&host);
    let key = queue_key(prefix, braced, queue);
    let pods: Api<Pod> = Api::namespaced(client.clone(), namespace);
    let candidate = pods
        .list(&ListParams::default())
        .await
        .map_err(|error| error.to_string())?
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
                .is_some_and(|name| name.starts_with(&format!("{host}-")))
        });

    if let Some(candidate) = candidate {
        let pod = candidate.metadata.name.clone().unwrap_or_default();
        let container = exec_container(&candidate);
        let mut attached = pods
            .exec(
                &pod,
                vec![
                    "redis-cli".to_string(),
                    "-u".to_string(),
                    redis_url.to_string(),
                    "rpush".to_string(),
                    key,
                    payload.to_string(),
                ],
                &AttachParams {
                    container,
                    stdout: true,
                    stderr: true,
                    ..Default::default()
                },
            )
            .await
            .map_err(|error| error.to_string())?;
        let status = attached.take_status();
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

        if exit == "Success" {
            return Ok(());
        }

        return Err(format!("redis push failed: {}", stderr.trim()));
    }

    // External Redis: connect from the control plane (in-cluster in production).
    let connection = format!("failed-jobs-{queue}");
    redis::manager().add_connection(
        &connection,
        laravel::config::redis::ConnectionConfig::new(redis_url.to_string()),
    );
    let result = async {
        let mut connection = redis::connection(&connection).map_err(|error| error.to_string())?;
        let _: usize = connection
            .rpush(key, payload)
            .await
            .map_err(|error| error.to_string())?;
        Ok(())
    }
    .await;
    redis::manager().remove_connection(&connection);
    result
}

/// Pick the container that owns the database/cache process. Managed database
/// pods also run a metrics exporter sidecar; passing no container to `exec`
/// fails when a pod has more than one container.
pub fn exec_container(pod: &Pod) -> Option<String> {
    let spec = pod.spec.as_ref()?;
    let containers = &spec.containers;
    for preferred in ["postgres", "mysql", "valkey", "redis"] {
        if let Some(container) = containers.iter().find(|container| container.name == preferred) {
            return Some(container.name.clone());
        }
    }
    containers.first().map(|container| container.name.clone())
}

/// Pod names carry only the service's first DNS label; strip any
/// `.namespace.svc.cluster.local` suffix from a managed-resource URL host
/// before matching pods by name.
pub fn pod_host(host: &str) -> &str {
    host.split('.').next().unwrap_or(host)
}

pub fn url_host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let authority = rest.split('/').next()?;
    let host_port = authority.rsplit('@').next()?;
    let host = host_port.split(':').next()?.trim();

    if host.is_empty() { None } else { Some(host.to_string()) }
}

pub fn split_row(row: &str) -> Option<(String, String, String)> {
    let mut parts = row.splitn(3, '\u{1f}');
    let payload = parts.next()?.to_string();
    let queue = parts.next()?.to_string();
    let connection = parts.next().unwrap_or_default().to_string();

    if payload.is_empty() || queue.is_empty() {
        return None;
    }

    Some((payload, queue, connection))
}

#[cfg(test)]
mod tests {
    use super::{exec_container, go_retry_command, pod_host, queue_key, split_row, url_host};
    use k8s_openapi::api::core::v1::{Container, Pod, PodSpec};

    fn pod_with_containers(names: &[&str]) -> Pod {
        Pod {
            spec: Some(PodSpec {
                containers: names
                    .iter()
                    .map(|name| Container {
                        name: (*name).to_string(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn exec_container_skips_managed_metrics_sidecars() {
        assert_eq!(
            exec_container(&pod_with_containers(&["exporter", "postgres"])).as_deref(),
            Some("postgres")
        );
        assert_eq!(
            exec_container(&pod_with_containers(&["exporter", "mysql"])).as_deref(),
            Some("mysql")
        );
        assert_eq!(
            exec_container(&pod_with_containers(&["valkey"])).as_deref(),
            Some("valkey")
        );
        assert_eq!(
            exec_container(&pod_with_containers(&["exporter", "app"])).as_deref(),
            Some("exporter")
        );
        assert_eq!(exec_container(&pod_with_containers(&[])), None);
    }

    #[test]
    fn go_retry_uses_the_framework_uuid_command() {
        assert_eq!(
            go_retry_command("0193b6e0-0000-7000-8000-000000000001"),
            vec![
                "/usr/local/bin/app".to_string(),
                "queue:retry".to_string(),
                "0193b6e0-0000-7000-8000-000000000001".to_string()
            ]
        );
    }

    #[test]
    fn chooses_the_queue_key_for_the_runtime() {
        assert_eq!(queue_key("", true, "default"), "queues:{default}");
        assert_eq!(
            queue_key("horizonfixture-database-", false, "notifications"),
            "horizonfixture-database-queues:notifications"
        );
    }

    #[test]
    fn extracts_database_and_redis_hosts() {
        assert_eq!(
            url_host("postgres://postgres:secret@stratus-postgres:5432/siren").as_deref(),
            Some("stratus-postgres")
        );
        assert_eq!(
            url_host("redis://stratus-valkey:6379").as_deref(),
            Some("stratus-valkey")
        );
        assert_eq!(
            url_host("redis://:pw@cache.example.test/0").as_deref(),
            Some("cache.example.test")
        );
        assert_eq!(url_host("not a url"), Some("not a url".to_string()));
    }

    #[test]
    fn strips_service_domain_from_pod_hosts() {
        assert_eq!(
            pod_host("horizon-managed-cache.default.svc.cluster.local"),
            "horizon-managed-cache"
        );
        assert_eq!(pod_host("stratus-valkey"), "stratus-valkey");
        assert_eq!(pod_host("10.244.0.5"), "10");
    }

    #[test]
    fn splits_payload_queue_and_connection() {
        let row = "{\"uuid\":\"abc\"}\u{1f}default\u{1f}redis";
        let (payload, queue, connection) = split_row(row).unwrap();

        assert_eq!(payload, "{\"uuid\":\"abc\"}");
        assert_eq!(queue, "default");
        assert_eq!(connection, "redis");

        let (_, queue, connection) = split_row("payload\u{1f}mail").unwrap();
        assert_eq!(queue, "mail");
        assert!(connection.is_empty());
        assert!(split_row("\u{1f}default\u{1f}redis").is_none());
        assert!(split_row("payload").is_none());
    }
}
