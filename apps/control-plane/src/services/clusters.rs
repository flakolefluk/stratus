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

/// The client and namespace an environment deploys into.
pub async fn for_environment(environment: &Environment) -> Result<ClusterTarget, String> {
    let application = Application::find_or_fail(environment.application_id)
        .await
        .map_err(|error| error.to_string())?;

    for_application(&application).await
}

/// Reject features that still write to the local cluster for a routed app.
///
/// Previews and managed Reverb are not cluster-scoped yet, so enabling them
/// for a remote-cluster application would silently write to the control
/// plane's namespace.
pub fn ensure_local(application: &Application, feature: &str) -> Result<(), String> {
    ensure_local_cluster(application.cluster.as_deref(), feature)
}

/// The registry name when an application opts into another cluster.
pub fn routed_cluster(cluster: Option<&str>) -> Option<&str> {
    cluster.map(str::trim).filter(|name| !name.is_empty())
}

/// The cluster client and namespace a managed resource lives in.
pub struct ResourceScope {
    pub client: kube::Client,
    pub namespace: String,
    /// `None` when the resource lives on the local cluster.
    pub cluster: Option<String>,
}

impl ResourceScope {
    fn from_target(target: ClusterTarget) -> Self {
        let cluster = (target.name != "local").then_some(target.name);

        Self {
            client: target.client,
            namespace: target.namespace,
            cluster,
        }
    }

    /// A scope pinned to an application's cluster.
    pub async fn for_application(application: &Application) -> Result<Self, String> {
        Ok(Self::from_target(for_application(application).await?))
    }

    /// A scope pinned to an environment's application cluster.
    pub async fn for_environment(environment: &Environment) -> Result<Self, String> {
        Ok(Self::from_target(for_environment(environment).await?))
    }

    /// A scope pinned to a registered cluster (or the local one by name).
    pub async fn for_cluster(name: &str) -> Result<Self, String> {
        Ok(Self::from_target(target(name).await?))
    }

    /// Find the scope that owns a managed resource by name.
    pub async fn locate(kind: &str, plural: &str, name: &str) -> Result<Option<Self>, String> {
        for scope in candidate_scopes().await? {
            if scope.resources().get(kind, plural, name).await?.is_some() {
                return Ok(Some(scope));
            }
        }

        Ok(None)
    }

    pub fn resources(&self) -> crate::services::resources::ResourceTarget {
        crate::services::resources::ResourceTarget::with_client(self.client.clone(), self.namespace.clone())
    }

    pub fn secrets(&self) -> crate::services::secrets::EnvironmentSecrets {
        crate::services::secrets::EnvironmentSecrets::with_client(self.client.clone(), self.namespace.clone())
    }

    pub fn backups(&self) -> crate::services::backups::BackupTarget {
        crate::services::backups::BackupTarget::with_client(self.client.clone(), self.namespace.clone())
    }

    pub fn stats(&self) -> crate::services::database_stats::DatabaseStats {
        crate::services::database_stats::DatabaseStats::with_client(self.client.clone(), self.namespace.clone())
    }

    pub fn users(&self) -> crate::services::database_users::DatabaseUsers {
        crate::services::database_users::DatabaseUsers::with_client(self.client.clone(), self.namespace.clone())
    }

    pub fn valkey(&self) -> crate::services::valkey::ValkeyTarget {
        crate::services::valkey::ValkeyTarget::with_client(self.client.clone(), self.namespace.clone())
    }

    pub fn restart(&self) -> crate::services::restart::PodRestart {
        crate::services::restart::PodRestart::with_client(self.client.clone(), self.namespace.clone())
    }

    pub fn previews(&self) -> crate::services::previews::PreviewTarget {
        crate::services::previews::PreviewTarget::with_client(self.client.clone(), self.namespace.clone())
    }

    pub fn preview_branches(&self) -> crate::services::preview_branches::PreviewBranches {
        crate::services::preview_branches::PreviewBranches::with_client(self.client.clone(), self.namespace.clone())
    }
}

/// A managed resource plus the application that owns it.
pub struct LocatedResource {
    pub scope: ResourceScope,
    pub object: serde_json::Value,
    pub application: Application,
}

/// Every registered cluster with a client, ordered by name.
pub async fn all_targets() -> Result<Vec<ClusterTarget>, String> {
    let clusters = Cluster::query()
        .order_by(Cluster::name.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?;

    let mut targets = Vec::new();
    for cluster in clusters {
        targets.push(target(&cluster.name).await?);
    }

    Ok(targets)
}

/// Local scope first, then every registered cluster.
pub async fn candidate_scopes() -> Result<Vec<ResourceScope>, String> {
    let mut candidates = vec![ResourceScope::from_target(local_target().await?)];

    // A registration whose kubeconfig no longer works must not take down
    // background sampling; skip it and keep the rest.
    let clusters = Cluster::query()
        .order_by(Cluster::name.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?;
    for cluster in clusters {
        if let Ok(target) = target(&cluster.name).await {
            candidates.push(ResourceScope::from_target(target));
        }
    }

    Ok(candidates)
}

/// Find a managed resource and the application that owns it.
///
/// Managed resources are CRs with no database row, so the namespace is not
/// known up front; the local cluster is checked first, then registrations.
pub async fn locate_resource(kind: &str, plural: &str, name: &str) -> Result<Option<LocatedResource>, String> {
    for scope in candidate_scopes().await? {
        let Some(object) = scope.resources().get(kind, plural, name).await? else {
            continue;
        };
        let Some(slug) = object.pointer("/spec/application").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(application) = Application::query()
            .filter(Application::slug.eq(slug.to_string()))
            .first()
            .await
            .map_err(|error| error.to_string())?
        else {
            continue;
        };

        return Ok(Some(LocatedResource {
            scope,
            object,
            application,
        }));
    }

    Ok(None)
}

async fn local_target() -> Result<ClusterTarget, String> {
    let client = kube::Client::try_default().await.map_err(|error| error.to_string())?;

    Ok(ClusterTarget {
        client,
        namespace: local_namespace(),
        name: "local".to_string(),
    })
}

/// The client and namespace an application deploys into.
pub async fn for_application(application: &Application) -> Result<ClusterTarget, String> {
    match routed_cluster(application.cluster.as_deref()) {
        Some(name) => target(name).await,
        None => local_target().await,
    }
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
pub async fn create(
    name: &str,
    api_url: &str,
    namespace: &str,
    gateway_url: Option<&str>,
    edge_namespace: Option<&str>,
    kubeconfig: &str,
) -> Result<serde_json::Value, String> {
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
        gateway_url: gateway_url
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .map(ToString::to_string),
        edge_namespace: edge_namespace
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string),
        kubeconfig: sealed(kubeconfig),
    })
    .await
    .map_err(|error| error.to_string())?;

    // A registered edge receives the gateway's TLS material right away.
    if cluster.gateway_url.is_some() {
        let edge_namespace = cluster
            .edge_namespace
            .clone()
            .unwrap_or_else(crate::services::certificates::default_edge_namespace);
        let _ = crate::services::certificates::sync_cluster(&cluster.name, &edge_namespace).await;
    }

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
    let cluster = Cluster::query()
        .filter(Cluster::name.eq(name.to_string()))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("cluster `{name}` not found"))?;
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

    let (gateway_ready, gateway_latency_ms, gateway_error) = match cluster.gateway_url.as_deref() {
        Some(url) => probe_gateway(url).await,
        None => (None, None, None),
    };

    Ok(serde_json::json!({
        "name": target.name,
        "namespace": target.namespace,
        "namespaceExists": namespace_exists,
        "ready": true,
        "version": version.git_version,
        "gatewayUrl": cluster.gateway_url,
        "gatewayReady": gateway_ready,
        "gatewayLatencyMs": gateway_latency_ms,
        "gatewayError": gateway_error,
    }))
}

/// Head request against a cluster's edge, if one is registered.
async fn probe_gateway(url: &str) -> (Option<bool>, Option<u64>, Option<String>) {
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .build()
    {
        Ok(client) => client,
        Err(error) => return (Some(false), None, Some(error.to_string())),
    };
    let started = std::time::Instant::now();
    let endpoint = format!("{}/healthz", url.trim_end_matches('/'));

    match client.get(endpoint).send().await {
        Ok(response) => (
            Some(response.status().is_success()),
            Some(started.elapsed().as_millis() as u64),
            None,
        ),
        Err(error) => (
            Some(false),
            Some(started.elapsed().as_millis() as u64),
            Some(error.to_string()),
        ),
    }
}

fn summary(cluster: &Cluster) -> serde_json::Value {
    serde_json::json!({
        "id": cluster.id,
        "name": cluster.name,
        "apiUrl": cluster.api_url,
        "namespace": cluster.namespace,
        "gatewayUrl": cluster.gateway_url,
        "edgeNamespace": cluster.edge_namespace.as_deref().unwrap_or("stratus-edge"),
        "createdAt": cluster.created_at,
    })
}
