//! Cluster access is intentionally behind a trait so the control plane can be
//! tested without a Kubernetes API and a future Docker/Nomad target can be
//! added without touching handlers.

#[derive(Debug, Clone)]
pub struct ClusterInfo {
    pub name: String,
    pub version: String,
    pub ready: bool,
}

pub trait Cluster {
    fn info(&self) -> ClusterInfo;
}

#[derive(Debug, Default)]
pub struct UnconfiguredCluster;

impl Cluster for UnconfiguredCluster {
    fn info(&self) -> ClusterInfo {
        ClusterInfo {
            name: "unconfigured".to_string(),
            version: "unknown".to_string(),
            ready: false,
        }
    }
}
