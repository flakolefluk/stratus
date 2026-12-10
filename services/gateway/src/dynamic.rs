use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use kube::Client;
use kube::api::{Api, ApiResource, DynamicObject, ListParams};
use serde_json::Value;
use tokio::sync::RwLock;
use tracing::{info, warn};

use crate::ResponseCache;

/// What the purge watcher remembers between polls.
#[derive(Debug, Clone, PartialEq, Eq)]
struct EnvironmentVersion {
    image: Option<String>,
    purge: Option<String>,
    purge_tag: Option<String>,
    purge_path: Option<String>,
    purge_path_at: Option<String>,
    hosts: Vec<String>,
}

/// Split a `tag@stamp` purge marker into its tag; a bare marker yields none.
pub fn tagged_purge(marker: Option<&str>) -> Option<&str> {
    let (tag, _) = marker?.rsplit_once('@')?;
    (!tag.is_empty()).then_some(tag)
}

use crate::routes::{RouteTarget, Routes};

/// One environment's hosts and the Service they point at.
#[derive(Debug, Clone, Default)]
pub struct EnvironmentRoutes {
    pub name: String,
    pub namespace: String,
    pub hosts: Vec<String>,
    pub canary: Option<String>,
    pub canary_weight: u8,
    pub maintenance: Option<String>,
    pub paused: bool,
    pub scale_to_zero: bool,
    pub sleep_seconds: u64,
    pub basic_auth_secret: Option<String>,
    pub security_headers: bool,
    pub allowed_cidrs: Vec<String>,
    pub rate_limit: Option<(f64, f64)>,
    pub force_https: bool,
    pub blocked_paths: Vec<String>,
    pub max_body_bytes: Option<u64>,
    /// The image the environment currently runs; a change purges its cache.
    pub image: Option<String>,
    /// `stratus.dev/cache-purged-at`; a change purges its cache.
    pub purge: Option<String>,
    /// `stratus.dev/cache-purge-tag` (`tag@stamp`); a change purges that tag.
    pub purge_tag: Option<String>,
    /// `stratus.dev/cache-purge-path`; the URL to purge.
    pub purge_path: Option<String>,
    /// `stratus.dev/cache-purge-path-at`; a change purges `purge_path`.
    pub purge_path_at: Option<String>,
}

/// One Reverb server's hosts and Service port.
#[derive(Debug, Clone)]
pub struct ReverbRoutes {
    pub name: String,
    pub namespace: String,
    pub hosts: Vec<String>,
    pub port: u16,
}

pub fn routes_from_environments(items: &[EnvironmentRoutes]) -> Routes {
    let mut routes = Routes::default();

    for item in items {
        let upstream = format!("http://{}.{}.svc.cluster.local:80", item.name, item.namespace);
        let canary_upstream = item
            .canary
            .as_ref()
            .map(|_| format!("http://{}-canary.{}.svc.cluster.local:80", item.name, item.namespace));

        for host in &item.hosts {
            routes.insert(
                host,
                RouteTarget {
                    upstream: upstream.clone(),
                    canary_upstream: canary_upstream.clone(),
                    canary_weight: item.canary_weight,
                    maintenance_message: item.maintenance.clone(),
                    paused: item.paused,
                    environment: item.name.clone(),
                    namespace: item.namespace.clone(),
                    scale_to_zero: item.scale_to_zero,
                    sleep_seconds: item.sleep_seconds,
                    fan_out: false,
                    sticky_ws: false,
                    basic_auth_secret: item.basic_auth_secret.clone(),
                    security_headers: Some(item.security_headers),
                    allowed_cidrs: item.allowed_cidrs.clone(),
                    rate_limit: item.rate_limit,
                    force_https: item.force_https,
                    blocked_paths: item.blocked_paths.clone(),
                    max_body_bytes: item.max_body_bytes,
                },
            );
        }
    }

    routes
}

pub fn routes_from_reverbs(items: &[ReverbRoutes]) -> Routes {
    let mut routes = Routes::default();

    for item in items {
        let upstream = format!(
            "http://{}.{}.svc.cluster.local:{}",
            item.name, item.namespace, item.port
        );

        for host in &item.hosts {
            routes.insert(
                host,
                RouteTarget {
                    upstream: upstream.clone(),
                    canary_upstream: None,
                    canary_weight: 0,
                    maintenance_message: None,
                    paused: false,
                    environment: item.name.clone(),
                    namespace: item.namespace.clone(),
                    scale_to_zero: false,
                    sleep_seconds: 300,
                    fan_out: true,
                    sticky_ws: true,
                    basic_auth_secret: None,
                    security_headers: Some(true),
                    allowed_cidrs: Vec::new(),
                    rate_limit: None,
                    force_https: false,
                    blocked_paths: Vec::new(),
                    max_body_bytes: None,
                },
            );
        }
    }

    routes
}

fn resource(kind: &str, plural: &str) -> ApiResource {
    ApiResource {
        group: "stratus.dev".to_string(),
        version: "v1alpha1".to_string(),
        api_version: "stratus.dev/v1alpha1".to_string(),
        kind: kind.to_string(),
        plural: plural.to_string(),
    }
}

pub async fn watch_routes(
    client: Client,
    routes: Arc<RwLock<Routes>>,
    static_routes: Routes,
    cache: Arc<ResponseCache>,
) {
    let environments: Api<DynamicObject> = Api::all_with(client.clone(), &resource("Environment", "environments"));
    let reverbs: Api<DynamicObject> = Api::all_with(client.clone(), &resource("Reverb", "reverbs"));
    let mut versions: HashMap<String, EnvironmentVersion> = HashMap::new();

    loop {
        let mut next = static_routes.clone();

        match environments.list(&ListParams::default()).await {
            Ok(list) => {
                let items: Vec<EnvironmentRoutes> = list
                    .items
                    .into_iter()
                    .filter_map(|object| {
                        let hosts = hosts_of(&object)?;
                        let name = object.metadata.name?;
                        let namespace = object.metadata.namespace.unwrap_or_else(|| "default".to_string());

                        let paused = object
                            .data
                            .pointer("/spec/paused")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let maintenance = object
                            .data
                            .pointer("/spec/maintenance")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                            .then(|| {
                                object
                                    .data
                                    .pointer("/spec/maintenanceMessage")
                                    .and_then(Value::as_str)
                                    .unwrap_or("We'll be back shortly.")
                                    .to_string()
                            });
                        let canary_weight = object
                            .data
                            .pointer("/spec/canaryWeight")
                            .and_then(Value::as_u64)
                            .unwrap_or(0)
                            .min(100) as u8;
                        let canary = object
                            .data
                            .pointer("/spec/canaryImage")
                            .and_then(Value::as_str)
                            .map(ToString::to_string);
                        let scale_to_zero = object
                            .data
                            .pointer("/spec/scaleToZero")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let sleep_seconds = object
                            .data
                            .pointer("/spec/sleepTimeoutSeconds")
                            .and_then(Value::as_u64)
                            .unwrap_or(300);

                        let basic_auth_secret = object
                            .data
                            .pointer("/spec/basicAuthSecret")
                            .and_then(Value::as_str)
                            .map(ToString::to_string);
                        let security_headers = object
                            .data
                            .pointer("/spec/securityHeaders")
                            .and_then(Value::as_bool)
                            .unwrap_or(true);
                        let allowed_cidrs = object
                            .data
                            .pointer("/spec/allowedCidrs")
                            .and_then(Value::as_array)
                            .map(|cidrs| {
                                cidrs
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .map(ToString::to_string)
                                    .collect()
                            })
                            .unwrap_or_default();
                        let force_https = object
                            .data
                            .pointer("/spec/forceHttps")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let max_body_bytes = object
                            .data
                            .pointer("/spec/maxBodyBytes")
                            .and_then(Value::as_u64)
                            .filter(|value| *value > 0);
                        let blocked_paths = object
                            .data
                            .pointer("/spec/blockedPaths")
                            .and_then(Value::as_array)
                            .map(|paths| {
                                paths
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .map(ToString::to_string)
                                    .collect()
                            })
                            .unwrap_or_default();
                        let rate_limit = object
                            .data
                            .pointer("/spec/rateLimitPerSecond")
                            .and_then(Value::as_f64)
                            .filter(|rate| *rate > 0.0)
                            .map(|rate| {
                                let burst = object
                                    .data
                                    .pointer("/spec/rateLimitBurst")
                                    .and_then(Value::as_f64)
                                    .filter(|burst| *burst > 0.0)
                                    .unwrap_or(rate.max(1.0));
                                (rate, burst)
                            });

                        let image = object
                            .data
                            .pointer("/spec/image")
                            .and_then(Value::as_str)
                            .map(ToString::to_string);
                        let purge = object
                            .metadata
                            .annotations
                            .as_ref()
                            .and_then(|annotations| annotations.get("stratus.dev/cache-purged-at"))
                            .cloned();
                        let purge_tag = object
                            .metadata
                            .annotations
                            .as_ref()
                            .and_then(|annotations| annotations.get("stratus.dev/cache-purge-tag"))
                            .cloned();
                        let purge_path = object
                            .metadata
                            .annotations
                            .as_ref()
                            .and_then(|annotations| annotations.get("stratus.dev/cache-purge-path"))
                            .cloned();
                        let purge_path_at = object
                            .metadata
                            .annotations
                            .as_ref()
                            .and_then(|annotations| annotations.get("stratus.dev/cache-purge-path-at"))
                            .cloned();

                        Some(EnvironmentRoutes {
                            name,
                            namespace,
                            hosts,
                            canary,
                            canary_weight,
                            maintenance,
                            paused,
                            scale_to_zero,
                            sleep_seconds,
                            basic_auth_secret,
                            security_headers,
                            allowed_cidrs,
                            rate_limit,
                            force_https,
                            blocked_paths,
                            max_body_bytes,
                            image,
                            purge,
                            purge_tag,
                            purge_path,
                            purge_path_at,
                        })
                    })
                    .collect();

                // Purge a host's cached responses when its image, purge marker
                // or hosts change; a tag or path marker purges just that tag or
                // URL. The first poll only records versions.
                let current = items.iter().map(|item| item.name.as_str()).collect::<HashSet<_>>();
                for item in &items {
                    let version = EnvironmentVersion {
                        image: item.image.clone(),
                        purge: item.purge.clone(),
                        purge_tag: item.purge_tag.clone(),
                        purge_path: item.purge_path.clone(),
                        purge_path_at: item.purge_path_at.clone(),
                        hosts: item.hosts.clone(),
                    };
                    if let Some(previous) = versions.get(&item.name)
                        && *previous != version
                    {
                        let full = previous.image != version.image
                            || previous.purge != version.purge
                            || previous.hosts != version.hosts;
                        if full {
                            for host in &item.hosts {
                                let removed = cache.purge_host(host);
                                info!(host, removed, "gateway cache purged");
                            }
                        } else if previous.purge_tag != version.purge_tag {
                            if let Some(tag) = tagged_purge(item.purge_tag.as_deref()) {
                                for host in &item.hosts {
                                    let removed = cache.purge_tag(host, tag);
                                    info!(host, tag, removed, "gateway cache tag purged");
                                }
                            }
                        } else if (previous.purge_path != version.purge_path
                            || previous.purge_path_at != version.purge_path_at)
                            && let Some(path) = item.purge_path.as_deref().filter(|path| path.starts_with('/'))
                        {
                            for host in &item.hosts {
                                let removed = cache.purge_path(host, path);
                                info!(host, path, removed, "gateway cache path purged");
                            }
                        }
                    }
                    versions.insert(item.name.clone(), version);
                }
                let gone = versions
                    .keys()
                    .filter(|name| !current.contains(name.as_str()))
                    .cloned()
                    .collect::<Vec<_>>();
                for name in gone {
                    if let Some(version) = versions.remove(&name) {
                        for host in version.hosts {
                            cache.purge_host(&host);
                        }
                    }
                }

                next.merge(routes_from_environments(&items));
            }
            Err(error) => {
                warn!(%error, "failed to list environments; keeping current routes");
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            }
        }

        match reverbs.list(&ListParams::default()).await {
            Ok(list) => {
                let items: Vec<ReverbRoutes> = list
                    .items
                    .into_iter()
                    .filter_map(|object| {
                        let hosts = hosts_of(&object)?;
                        let name = object.metadata.name?;
                        let namespace = object.metadata.namespace.unwrap_or_else(|| "default".to_string());
                        let port = object
                            .data
                            .pointer("/spec/port")
                            .and_then(Value::as_u64)
                            .unwrap_or(8080) as u16;

                        Some(ReverbRoutes {
                            name,
                            namespace,
                            hosts,
                            port,
                        })
                    })
                    .collect();

                next.merge(routes_from_reverbs(&items));
            }
            Err(error) => {
                warn!(%error, "failed to list reverbs; keeping current routes");
            }
        }

        let count = next.len();
        *routes.write().await = next;
        info!(count, "gateway routes updated");
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

fn hosts_of(object: &DynamicObject) -> Option<Vec<String>> {
    let hosts = object
        .data
        .pointer("/spec/hosts")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(Value::as_str)
        .map(ToString::to_string)
        .collect::<Vec<_>>();

    if hosts.is_empty() { None } else { Some(hosts) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_tagged_purge_markers() {
        assert_eq!(tagged_purge(Some("sitemap@123-9")), Some("sitemap"));
        assert_eq!(tagged_purge(Some("blog:2024@1")), Some("blog:2024"));
        assert_eq!(tagged_purge(Some("stamp")), None);
        assert_eq!(tagged_purge(Some("@1")), None);
        assert_eq!(tagged_purge(None), None);
    }

    #[test]
    fn maps_hosts_to_environment_services() {
        let routes = routes_from_environments(&[EnvironmentRoutes {
            name: "production".to_string(),
            namespace: "default".to_string(),
            hosts: vec!["siren.local".to_string(), "127.0.0.1".to_string()],
            canary: None,
            canary_weight: 0,
            maintenance: None,
            paused: false,
            scale_to_zero: true,
            sleep_seconds: 20,
            basic_auth_secret: None,
            security_headers: true,
            allowed_cidrs: Vec::new(),
            rate_limit: None,
            force_https: false,
            blocked_paths: Vec::new(),
            max_body_bytes: None,
            image: None,
            purge: None,
            purge_tag: None,
            purge_path: None,
            purge_path_at: None,
        }]);

        assert_eq!(routes.len(), 2);
        let target = routes.resolve("siren.local").expect("route");
        assert_eq!(target.upstream, "http://production.default.svc.cluster.local:80");
        assert!(target.scale_to_zero);
        assert_eq!(target.sleep_seconds, 20);
        assert_eq!(target.environment, "production");
        assert!(!target.fan_out);
    }

    #[test]
    fn environment_canary_routes_to_the_canary_service() {
        let routes = routes_from_environments(&[EnvironmentRoutes {
            name: "production".to_string(),
            namespace: "default".to_string(),
            hosts: vec!["siren.local".to_string()],
            canary: Some("siren:next".to_string()),
            canary_weight: 0,
            maintenance: None,
            paused: false,
            scale_to_zero: false,
            sleep_seconds: 300,
            basic_auth_secret: None,
            security_headers: true,
            allowed_cidrs: Vec::new(),
            rate_limit: None,
            force_https: false,
            blocked_paths: Vec::new(),
            max_body_bytes: None,
            image: None,
            purge: None,
            purge_tag: None,
            purge_path: None,
            purge_path_at: None,
        }]);

        let target = routes.resolve("siren.local").expect("route");
        assert_eq!(
            target.canary_upstream.as_deref(),
            Some("http://production-canary.default.svc.cluster.local:80")
        );
    }

    #[test]
    fn maps_reverb_hosts_with_fan_out() {
        let routes = routes_from_reverbs(&[ReverbRoutes {
            name: "siren-reverb".to_string(),
            namespace: "default".to_string(),
            hosts: vec!["ws.siren.local".to_string()],
            port: 8080,
        }]);

        let target = routes.resolve("ws.siren.local").expect("route");
        assert_eq!(target.upstream, "http://siren-reverb.default.svc.cluster.local:8080");
        assert!(target.fan_out);
        assert!(target.sticky_ws);
        assert!(!target.scale_to_zero);
    }
}
