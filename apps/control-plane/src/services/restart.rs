//! Restart a managed workload by deleting its pods; the operator's Deployment
//! recreates them.

use kube::api::{Api, DeleteParams, ListParams};

pub struct PodRestart {
    client: kube::Client,
    namespace: String,
}

impl PodRestart {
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

    pub async fn restart(&self, selector: &str) -> Result<Vec<String>, String> {
        let pods: Api<k8s_openapi::api::core::v1::Pod> = Api::namespaced(self.client.clone(), &self.namespace);
        let list = pods
            .list(&ListParams::default().labels(selector))
            .await
            .map_err(|error| error.to_string())?;

        let mut deleted = Vec::new();
        for pod in list.items {
            let Some(name) = pod.metadata.name else {
                continue;
            };
            pods.delete(&name, &DeleteParams::default())
                .await
                .map_err(|error| error.to_string())?;
            deleted.push(name);
        }

        if deleted.is_empty() {
            return Err("no running pods matched".to_string());
        }

        Ok(deleted)
    }
}
