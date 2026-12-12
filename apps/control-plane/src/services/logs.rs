//! Reads Pod logs for an environment through the Kubernetes API.

use k8s_openapi::api::core::v1::Pod;
use kube::api::{Api, ListParams, LogParams};

pub struct PodLogs {
    client: kube::Client,
    namespace: String,
}

impl PodLogs {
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

    pub async fn pods(&self, environment: &str) -> Result<Vec<serde_json::Value>, String> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let selector = format!("app.kubernetes.io/name={environment}");
        let list = pods
            .list(&ListParams::default().labels(&selector))
            .await
            .map_err(|error| error.to_string())?;

        let mut items = list
            .items
            .into_iter()
            .map(|pod| {
                let status = pod.status.clone().unwrap_or_default();
                let containers = status.container_statuses.unwrap_or_default();

                serde_json::json!({
                    "name": pod.metadata.name,
                    "phase": status.phase,
                    "node": pod.spec.and_then(|spec| spec.node_name),
                    "ready": !containers.is_empty() && containers.iter().all(|container| container.ready),
                    "restarts": containers.iter().map(|container| container.restart_count).sum::<i32>(),
                    "images": containers.iter().map(|container| container.image.clone()).collect::<Vec<_>>(),
                    "started_at": status.start_time,
                })
            })
            .collect::<Vec<_>>();

        items.sort_by(|left, right| {
            left["name"]
                .as_str()
                .unwrap_or_default()
                .cmp(right["name"].as_str().unwrap_or_default())
        });

        Ok(items)
    }

    /// Follow a running pod's logs from the Kubernetes API.
    pub async fn stream(
        &self,
        environment: &str,
        container: &str,
        tail_lines: i64,
    ) -> Result<impl tokio::io::AsyncRead + Unpin + use<>, String> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let selector = format!("app.kubernetes.io/name={environment}");
        let list = pods
            .list(&ListParams::default().labels(&selector))
            .await
            .map_err(|error| error.to_string())?;

        let pod = list
            .items
            .into_iter()
            .find(|pod| pod.status.as_ref().and_then(|status| status.phase.as_deref()) == Some("Running"))
            .and_then(|pod| pod.metadata.name)
            .ok_or_else(|| format!("no running pod for {environment}"))?;

        use tokio_util::compat::FuturesAsyncReadCompatExt;

        let stream = pods
            .log_stream(
                &pod,
                &LogParams {
                    container: Some(container.to_string()),
                    follow: true,
                    tail_lines: Some(tail_lines),
                    ..Default::default()
                },
            )
            .await
            .map_err(|error| error.to_string())?;

        Ok(stream.compat())
    }

    /// The most recent `max_lines` lines from every pod, since `since_seconds`
    /// ago. Used by log drains, which need a bounded window per run.
    pub async fn since(
        &self,
        environment: &str,
        container: &str,
        since_seconds: i64,
        max_lines: i64,
    ) -> Result<Vec<String>, String> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let selector = format!("app.kubernetes.io/name={environment}");
        let list = pods
            .list(&ListParams::default().labels(&selector))
            .await
            .map_err(|error| error.to_string())?;

        let mut lines = Vec::new();
        for pod in list.items {
            let Some(name) = pod.metadata.name else { continue };
            let Ok(text) = pods
                .logs(
                    &name,
                    &LogParams {
                        container: Some(container.to_string()),
                        since_seconds: Some(since_seconds),
                        tail_lines: Some(max_lines),
                        ..Default::default()
                    },
                )
                .await
            else {
                continue;
            };

            lines.extend(
                text.lines()
                    .filter(|line| !line.trim().is_empty())
                    .map(ToString::to_string),
            );
        }

        let skip = lines.len().saturating_sub(max_lines as usize);
        Ok(lines.split_off(skip))
    }

    pub async fn tail(&self, environment: &str, container: &str, tail_lines: i64) -> Result<String, String> {
        self.tail_filtered(environment, container, tail_lines, None, None).await
    }

    pub async fn tail_filtered(
        &self,
        environment: &str,
        container: &str,
        tail_lines: i64,
        since_seconds: Option<i64>,
        grep: Option<&str>,
    ) -> Result<String, String> {
        let pods: Api<Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let selector = format!("app.kubernetes.io/name={environment}");
        let list = pods
            .list(&ListParams::default().labels(&selector))
            .await
            .map_err(|error| error.to_string())?;

        let pod = list
            .items
            .iter()
            .find(|pod| pod.status.as_ref().and_then(|status| status.phase.as_deref()) == Some("Running"))
            .or_else(|| list.items.first())
            .ok_or_else(|| format!("no pods for environment {environment}"))?;

        let name = pod
            .metadata
            .name
            .as_deref()
            .ok_or_else(|| "pod has no name".to_string())?;

        let logs = pods
            .logs(
                name,
                &LogParams {
                    container: Some(container.to_string()),
                    tail_lines: Some(tail_lines.clamp(1, 5000)),
                    since_seconds: since_seconds.map(|seconds| seconds.clamp(1, 604_800)),
                    ..Default::default()
                },
            )
            .await
            .map_err(|error| error.to_string())?;

        Ok(match grep.map(str::trim).filter(|pattern| !pattern.is_empty()) {
            Some(pattern) => {
                let needle = pattern.to_ascii_lowercase();
                logs.lines()
                    .filter(|line| line.to_ascii_lowercase().contains(&needle))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            None => logs,
        })
    }
}
