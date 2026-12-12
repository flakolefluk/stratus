//! Kubernetes clusters the control plane can target.
//!
//! v1.0 multi-cluster starts with a registry: an operator stores a kubeconfig
//! (sealed at rest) and the namespace to use. Deploy routing consumes it via
//! [`target`]; every other service still uses the local cluster until routed.

use kube::config::{KubeConfigOptions, Kubeconfig};

use crate::models::{Application, Cluster, Environment};
use laravel::model::create;

/// One cluster with an authenticated client and its working namespace.
pub struct ClusterTarget {
    pub client: kube::Client,
    pub namespace: String,
    pub name: String,
}

/// Namespace a local (unrouted) application uses.
pub fn local_namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

/// Whether a cluster with this name is registered.
pub async fn exists(name: &str) -> Result<bool, String> {
    Ok(Cluster::query()
        .filter(Cluster::name.eq(name.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .is_some())
}

/// The client and namespace an application deploys into.
///
/// An application without a cluster deploys to the local cluster and the
/// control plane's namespace; one with a cluster uses that cluster's sealed
/// kubeconfig and namespace.
pub async fn for_application(application: &Application) -> Result<ClusterTarget, String> {
    match routed_cluster(application.cluster.as_deref()) {
        Some(name) => target(name).await,
        None => {
            let client = kube::Client::try_default().await.map_err(|error| error.to_string())?;

            Ok(ClusterTarget {
                client,
                namespace: local_namespace(),
                name: "local".to_string(),
            })
        }
    }
}

/// The client and namespace an environment deploys into.
pub async fn for_environment(environment: &Environment) -> Result<ClusterTarget, String> {
    let application = Application::find_or_fail(environment.application_id)
        .await
        .map_err(|error| error.to_string())?;

    for_application(&application).await
}

/// Reject features that still write to the local cluster for a routed app.
///
/// Managed resources, previews, Reverb, and canaries are not cluster-scoped
/// yet, so creating them for a remote-cluster application would silently put
/// them in the control plane's namespace.
pub fn ensure_local(application: &Application, feature: &str) -> Result<(), String> {
    ensure_local_cluster(application.cluster.as_deref(), feature)
}

/// The registry name when an application opts into another cluster.
pub fn routed_cluster(cluster: Option<&str>) -> Option<&str> {
    cluster.map(str::trim).filter(|name| !name.is_empty())
}

/// [`ensure_local`] without an application row.
pub fn ensure_local_cluster(cluster: Option<&str>, feature: &str) -> Result<(), String> {
    match routed_cluster(cluster) {
        Some(cluster) => Err(format!(
            "{feature} are not supported on remote cluster `{cluster}` yet; unset the application cluster first"
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_cluster_means_local() {
        assert_eq!(routed_cluster(None), None);
        assert_eq!(routed_cluster(Some("")), None);
        assert_eq!(routed_cluster(Some("   ")), None);
        assert_eq!(routed_cluster(Some(" alt ")), Some("alt"));
    }

    #[test]
    fn local_applications_may_use_local_features() {
        assert!(ensure_local_cluster(None, "managed databases").is_ok());
        assert!(ensure_local_cluster(Some(""), "managed caches").is_ok());
    }

    #[test]
    fn routed_applications_are_rejected_with_the_cluster_name() {
        let error = ensure_local_cluster(Some("alt"), "managed queues").unwrap_err();
        assert!(error.contains("`alt`"));
        assert!(error.contains("managed queues"));
    }
}

fn sealed(value: &str) -> String {
    stratus_secrets::seal(value)
}

fn opened(value: &str) -> String {
    stratus_secrets::open(value).unwrap_or_else(|| value.to_string())
}

/// Register a cluster; the kubeconfig is sealed before it hits Postgres.
pub async fn create(name: &str, api_url: &str, namespace: &str, kubeconfig: &str) -> Result<serde_json::Value, String> {
    if Cluster::query()
        .filter(Cluster::name.eq(name.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .is_some()
    {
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

    let namespaces: kube::Api<k8s_openapi::api::core::v1::Namespace> = kube::Api::all(target.client.clone());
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
