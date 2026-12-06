//! Stratus TCP wake proxy.
//!
//! Sits in front of a managed database or cache Service. On a client
//! connection it scales the workload up and waits for a ready endpoint before
//! forwarding. When nothing has connected for the configured idle period it
//! scales the workload back to zero while keeping the data volume.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use k8s_openapi::api::apps::v1::Deployment;
use k8s_openapi::api::core::v1::Endpoints;
use kube::Client;
use kube::api::{Api, Patch, PatchParams};
use serde_json::json;
use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use stratus_wake_proxy::{parse_sleep_after, should_sleep};

const ASLEEP_ANNOTATION: &str = "stratus.dev/asleep";

#[derive(Debug, Clone)]
struct Config {
    listen: String,
    target_deployment: String,
    target_namespace: String,
    target_service: String,
    target_port: u16,
    sleep_after: Duration,
    wake_timeout: Duration,
}

impl Config {
    fn from_env() -> Result<Self> {
        let listen = std::env::var("WAKE_PROXY_LISTEN").unwrap_or_else(|_| "0.0.0.0:5432".to_string());
        let target_deployment =
            std::env::var("WAKE_TARGET_DEPLOYMENT").context("WAKE_TARGET_DEPLOYMENT is required")?;
        let target_service = std::env::var("WAKE_TARGET_SERVICE").context("WAKE_TARGET_SERVICE is required")?;
        let target_port = std::env::var("WAKE_TARGET_PORT")
            .ok()
            .and_then(|port| port.parse().ok())
            .unwrap_or(5432);
        let sleep_after = parse_sleep_after(std::env::var("WAKE_SLEEP_AFTER_SECONDS").ok().as_deref());
        let wake_timeout = std::env::var("WAKE_TIMEOUT_SECONDS")
            .ok()
            .and_then(|seconds| seconds.parse::<u64>().ok())
            .map(Duration::from_secs)
            .unwrap_or(Duration::from_secs(90));

        Ok(Self {
            listen,
            target_deployment,
            target_namespace: std::env::var("WAKE_TARGET_NAMESPACE").unwrap_or_else(|_| "default".to_string()),
            target_service,
            target_port,
            sleep_after,
            wake_timeout,
        })
    }
}

struct State {
    config: Config,
    deployments: Api<Deployment>,
    endpoints: Api<Endpoints>,
    active: AtomicUsize,
    last_activity: Mutex<Instant>,
}

impl State {
    fn touch(&self) {
        *self.last_activity.lock().expect("activity lock poisoned") = Instant::now();
    }

    fn idle_for(&self) -> Duration {
        self.last_activity.lock().expect("activity lock poisoned").elapsed()
    }
}

struct ConnectionGuard {
    state: Arc<State>,
}

impl ConnectionGuard {
    fn new(state: Arc<State>) -> Self {
        state.active.fetch_add(1, Ordering::SeqCst);
        state.touch();
        Self { state }
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.state.active.fetch_sub(1, Ordering::SeqCst);
        self.state.touch();
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let config = Config::from_env()?;
    let client = Client::try_default().await?;
    let state = Arc::new(State {
        deployments: Api::namespaced(client.clone(), &config.target_namespace),
        endpoints: Api::namespaced(client.clone(), &config.target_namespace),
        config,
        active: AtomicUsize::new(0),
        last_activity: Mutex::new(Instant::now()),
    });

    info!(
        listen = %state.config.listen,
        target = %state.config.target_deployment,
        service = %state.config.target_service,
        sleep_after_seconds = state.config.sleep_after.as_secs(),
        "wake proxy started"
    );

    tokio::spawn(idle_monitor(state.clone()));
    serve(state).await
}

async fn serve(state: Arc<State>) -> Result<()> {
    let listener = TcpListener::bind(&state.config.listen)
        .await
        .with_context(|| format!("bind {}", state.config.listen))?;

    loop {
        let (client, address) = match listener.accept().await {
            Ok(connection) => connection,
            Err(error) => {
                warn!(%error, "accept failed");
                continue;
            }
        };

        let state = state.clone();
        tokio::spawn(async move {
            let _guard = ConnectionGuard::new(state.clone());
            if let Err(error) = forward(state.clone(), client).await {
                warn!(%address, %error, "connection failed");
            }
        });
    }
}

async fn forward(state: Arc<State>, mut client: TcpStream) -> Result<()> {
    let started = Instant::now();
    let mut upstream = connect_when_ready(&state).await?;
    info!(
        wake_ms = started.elapsed().as_millis() as u64,
        "target ready; forwarding"
    );
    copy_bidirectional(&mut client, &mut upstream).await?;
    Ok(())
}

async fn connect_when_ready(state: &State) -> Result<TcpStream> {
    ensure_awake(state).await?;

    let deadline = Instant::now() + state.config.wake_timeout;
    let mut last_error = None;

    loop {
        match state.endpoints.get_opt(&state.config.target_service).await {
            Ok(Some(endpoints)) => {
                for address in ready_addresses(&endpoints) {
                    match TcpStream::connect((address.as_str(), state.config.target_port)).await {
                        Ok(stream) => return Ok(stream),
                        Err(error) => last_error = Some(error.to_string()),
                    }
                }
            }
            Ok(None) => last_error = Some(format!("endpoints {} not found", state.config.target_service)),
            Err(error) => last_error = Some(error.to_string()),
        }

        if Instant::now() >= deadline {
            anyhow::bail!(
                "target {} was not ready after {}s: {}",
                state.config.target_deployment,
                state.config.wake_timeout.as_secs(),
                last_error.unwrap_or_else(|| "no ready endpoints".to_string())
            );
        }

        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

async fn ensure_awake(state: &State) -> Result<()> {
    let Some(deployment) = state.deployments.get_opt(&state.config.target_deployment).await? else {
        anyhow::bail!("deployment {} not found", state.config.target_deployment);
    };

    let replicas = deployment.spec.as_ref().and_then(|spec| spec.replicas).unwrap_or(1);
    let asleep = deployment
        .metadata
        .annotations
        .as_ref()
        .and_then(|annotations| annotations.get(ASLEEP_ANNOTATION))
        .is_some_and(|value| value == "true");

    if replicas > 0 && !asleep {
        return Ok(());
    }

    info!(deployment = %state.config.target_deployment, "waking target");
    state
        .deployments
        .patch(
            &state.config.target_deployment,
            &PatchParams::default(),
            &Patch::Merge(json!({
                "metadata": { "annotations": { "stratus.dev/asleep": null } },
                "spec": { "replicas": 1 }
            })),
        )
        .await?;
    Ok(())
}

async fn idle_monitor(state: Arc<State>) {
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;

        let active = state.active.load(Ordering::SeqCst);
        if !should_sleep(active, state.idle_for(), state.config.sleep_after) {
            continue;
        }

        let Ok(Some(deployment)) = state.deployments.get_opt(&state.config.target_deployment).await else {
            continue;
        };
        let replicas = deployment.spec.as_ref().and_then(|spec| spec.replicas).unwrap_or(1);
        if replicas == 0 {
            continue;
        }

        info!(deployment = %state.config.target_deployment, "sleeping idle target");
        let patch = Patch::Merge(json!({
            "metadata": { "annotations": { "stratus.dev/asleep": "true" } },
            "spec": { "replicas": 0 }
        }));

        if let Err(error) = state
            .deployments
            .patch(&state.config.target_deployment, &PatchParams::default(), &patch)
            .await
        {
            warn!(deployment = %state.config.target_deployment, %error, "sleep patch failed");
        }
    }
}

fn ready_addresses(endpoints: &Endpoints) -> Vec<String> {
    let mut addresses = Vec::new();

    for subset in endpoints.subsets.iter().flatten() {
        for address in subset.addresses.iter().flatten() {
            if !addresses.contains(&address.ip) {
                addresses.push(address.ip.clone());
            }
        }
    }

    addresses
}

#[cfg(test)]
mod tests {
    use super::*;
    use k8s_openapi::api::core::v1::{EndpointAddress, EndpointSubset};

    #[test]
    fn ready_addresses_skip_not_ready_endpoints() {
        let endpoints = Endpoints {
            subsets: Some(vec![EndpointSubset {
                addresses: Some(vec![
                    EndpointAddress {
                        ip: "10.0.0.1".to_string(),
                        ..Default::default()
                    },
                    EndpointAddress {
                        ip: "10.0.0.2".to_string(),
                        ..Default::default()
                    },
                ]),
                not_ready_addresses: Some(vec![EndpointAddress {
                    ip: "10.0.0.3".to_string(),
                    ..Default::default()
                }]),
                ..Default::default()
            }]),
            ..Default::default()
        };

        assert_eq!(ready_addresses(&endpoints), vec!["10.0.0.1", "10.0.0.2"]);
    }
}
