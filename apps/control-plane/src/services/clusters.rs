//! Kubernetes clusters the control plane can target.
//!
//! v1.0 multi-cluster starts with a registry: an operator stores a kubeconfig
//! (sealed at rest) and the namespace to use. Deploy routing consumes it via
//! [`target`]; every other service still uses the local cluster until routed.

use kube::config::{KubeConfigOptions, Kubeconfig};

use crate::models::Cluster;
use laravel::model::create;

/// One cluster with an authenticated client and its working namespace.
pub struct ClusterTarget {
    pub client: kube::Client,
    pub namespace: String,
    pub name: String,
}

fn sealed(value: &str) -> String {
    stratus_secrets::seal(value)
}

fn opened(value: &str) -> String {
    stratus_secrets::open(value).unwrap_or_else(|| value.to_string())
}

/// Register a cluster; the kubeconfig is sealed before it hits Postgres.
pub async fn create(
    name: &str,
    api_url: &str,
    namespace: &str,
    kubeconfig: &str,
) -> Result<serde_json::Value, String> {
    if Cluster::query().filter(Cluster::name.eq(name.to_string())).first().await.map_err(|error| error.to_string())?.is_some() {
        return Err(format!("cluster `{name}` already exists"));
    }

    let cluster = create!(Cluster {
        name: name.to_string(),
        api_url: api_url.to_string(),
        namespace: namespace.to_string(),
        kubeconfig: sealed(kubeconfig),
    })
    .await
    .map_err(|error| error.to_string())?;

    Ok(summary(&cluster))
}

/// Every registered cluster, without the kubeconfig.
pub async fn list() -> Result<Vec<serde_json::Value>, String> {
    let clusters = Cluster::query()
        .order_by(Cluster::name.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?;

    Ok(clusters.iter().map(summary).collect())
}

/// Remove a cluster by name.
pub async fn remove(name: &str) -> Result<(), String> {
    let cluster = Cluster::query()
        .filter(Cluster::name.eq(name.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("cluster `{name}` not found"))?;

    cluster.delete().await.map_err(|error| error.to_string())
}

/// Build a client for a registered cluster.
pub async fn target(name: &str) -> Result<ClusterTarget, String> {
    let cluster = Cluster::query()
        .filter(Cluster::name.eq(name.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("cluster `{name}` not found"))?;

    let kubeconfig = Kubeconfig::from_yaml(&opened(&cluster.kubeconfig)).map_err(|error| error.to_string())?;
    let config = kube::Config::from_custom_kubeconfig(kubeconfig, &KubeConfigOptions::default())
        .await
        .map_err(|error| error.to_string())?;
    let client = kube::Client::try_from(config).map_err(|error| error.to_string())?;

    Ok(ClusterTarget {
        client,
        namespace: cluster.namespace.clone(),
        name: cluster.name.clone(),
    })
}

/// Reachability and server version for a registered cluster.
pub async fn health(name: &str) -> Result<serde_json::Value, String> {
    let target = target(name).await?;
    let version = target
        .client
        .apiserver_version()
        .await
        .map_err(|error| error.to_string())?;

    let namespaces: kube::Api<k8s_openapi::api::core::v1::Namespace> =
        kube::Api::all(target.client.clone());
    let namespace_exists = namespaces
        .get_opt(&target.namespace)
        .await
        .map_err(|error| error.to_string())?
        .is_some();

    Ok(serde_json::json!({
        "name": target.name,
        "namespace": target.namespace,
        "namespaceExists": namespace_exists,
        "ready": true,
        "version": version.git_version,
    }))
}

fn summary(cluster: &Cluster) -> serde_json::Value {
    serde_json::json!({
        "id": cluster.id,
        "name": cluster.name,
        "apiUrl": cluster.api_url,
        "namespace": cluster.namespace,
        "createdAt": cluster.created_at,
    })
}
