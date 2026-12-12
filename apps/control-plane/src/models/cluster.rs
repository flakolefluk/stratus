use laravel::model::model;
use laravel::time::Timestamp;

/// A Kubernetes cluster the control plane can target.
///
/// `kubeconfig` is sealed at rest with the same key as other secrets.
#[model]
pub struct Cluster {
    pub id: i64,
    pub name: String,
    pub api_url: String,
    pub namespace: String,
    /// Public edge URL of a gateway running in this cluster, when it has one.
    pub gateway_url: Option<String>,
    /// Namespace the edge gateway (and its TLS Secrets) runs in.
    pub edge_namespace: Option<String>,
    pub kubeconfig: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
