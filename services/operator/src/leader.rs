use std::time::Duration;

use k8s_openapi::api::coordination::v1::{Lease, LeaseSpec};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::{MicroTime, ObjectMeta};
use k8s_openapi::chrono::{DateTime, Utc};
use kube::Client;
use kube::api::{Api, PostParams};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep};
use tracing::{info, warn};

/// Lease-based leader election for the Stratus operator.
///
/// One replica holds the `coordination.k8s.io/v1` Lease and runs the
/// reconcilers. Standby replicas poll the lease and take over when the holder
/// stops renewing it.
#[derive(Clone, Debug)]
pub struct LeaseConfig {
    pub enabled: bool,
    pub namespace: String,
    pub name: String,
    pub identity: String,
    pub lease_duration: Duration,
    pub renew_interval: Duration,
    pub retry_interval: Duration,
}

impl LeaseConfig {
    pub fn from_env() -> Self {
        let enabled = env_bool("STRATUS_OPERATOR_LEADER_ELECTION", true);
        let namespace = first_env(&["POD_NAMESPACE", "STRATUS_NAMESPACE"]).unwrap_or_else(|| "default".to_string());
        let name =
            std::env::var("STRATUS_OPERATOR_LEASE_NAME").unwrap_or_else(|_| "stratus-operator-leader".to_string());
        let identity =
            first_env(&["POD_NAME", "HOSTNAME"]).unwrap_or_else(|| format!("stratus-operator-{}", std::process::id()));
        let lease_duration_secs = env_u64("STRATUS_OPERATOR_LEASE_DURATION_SECONDS", 15).clamp(5, 300);
        let renew_interval_secs =
            env_u64("STRATUS_OPERATOR_LEASE_RENEW_SECONDS", 5).clamp(1, lease_duration_secs.saturating_sub(1).max(1));
        let retry_interval_secs = env_u64("STRATUS_OPERATOR_LEASE_RETRY_SECONDS", 2).clamp(1, 60);
        Self {
            enabled,
            namespace,
            name,
            identity,
            lease_duration: Duration::from_secs(lease_duration_secs),
            renew_interval: Duration::from_secs(renew_interval_secs),
            retry_interval: Duration::from_secs(retry_interval_secs),
        }
    }
}

fn first_env(names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| {
        std::env::var(name)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    })
}

fn env_bool(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(value) => matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        Err(_) => default,
    }
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(default)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Acquire,
    Renew,
    Standby,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leadership {
    Acquired,
    Standby,
}

/// Decide what to do with the current Lease without mutating it.
pub fn decide(lease: Option<&Lease>, identity: &str, now: DateTime<Utc>, lease_duration: Duration) -> Decision {
    let Some(spec) = lease.and_then(|lease| lease.spec.as_ref()) else {
        return Decision::Acquire;
    };
    let holder = spec.holder_identity.as_deref().unwrap_or("");
    if holder.is_empty() {
        return Decision::Acquire;
    }
    if holder == identity {
        return Decision::Renew;
    }
    let duration_secs = spec
        .lease_duration_seconds
        .filter(|seconds| *seconds > 0)
        .map(i64::from)
        .unwrap_or_else(|| lease_duration.as_secs() as i64);
    match spec.renew_time.as_ref() {
        Some(MicroTime(renew_time)) => {
            if now.signed_duration_since(*renew_time) >= k8s_openapi::chrono::Duration::seconds(duration_secs) {
                Decision::Acquire
            } else {
                Decision::Standby
            }
        }
        None => Decision::Acquire,
    }
}

fn desired_lease(existing: Option<&Lease>, config: &LeaseConfig, now: DateTime<Utc>, decision: Decision) -> Lease {
    let micro = MicroTime(now);
    let previous = existing.and_then(|lease| lease.spec.as_ref());
    let spec = match (previous, decision) {
        (Some(previous), Decision::Renew) => LeaseSpec {
            acquire_time: previous.acquire_time.clone().or_else(|| Some(micro.clone())),
            holder_identity: Some(config.identity.clone()),
            lease_duration_seconds: Some(config.lease_duration.as_secs() as i32),
            lease_transitions: Some(previous.lease_transitions.unwrap_or(0)),
            renew_time: Some(micro),
            ..Default::default()
        },
        (previous, _) => {
            let transitions = match previous.and_then(|spec| spec.holder_identity.as_deref()) {
                Some(holder) if holder == config.identity => {
                    previous.and_then(|spec| spec.lease_transitions).unwrap_or(0)
                }
                Some(_) => previous.and_then(|spec| spec.lease_transitions).unwrap_or(0) + 1,
                None => previous.and_then(|spec| spec.lease_transitions).unwrap_or(0),
            };
            LeaseSpec {
                acquire_time: Some(micro.clone()),
                holder_identity: Some(config.identity.clone()),
                lease_duration_seconds: Some(config.lease_duration.as_secs() as i32),
                lease_transitions: Some(transitions),
                renew_time: Some(micro),
                ..Default::default()
            }
        }
    };
    let metadata = existing
        .map(|lease| {
            let mut metadata = lease.metadata.clone();
            metadata.managed_fields = None;
            metadata
        })
        .unwrap_or_else(|| ObjectMeta {
            name: Some(config.name.clone()),
            namespace: Some(config.namespace.clone()),
            ..Default::default()
        });
    Lease {
        metadata,
        spec: Some(spec),
    }
}

/// Try to acquire or renew the operator Lease once.
pub async fn try_acquire(client: &Client, config: &LeaseConfig, now: DateTime<Utc>) -> Result<Leadership, kube::Error> {
    let leases: Api<Lease> = Api::namespaced(client.clone(), &config.namespace);
    let existing = leases.get_opt(&config.name).await?;
    let decision = decide(existing.as_ref(), &config.identity, now, config.lease_duration);
    if decision == Decision::Standby {
        return Ok(Leadership::Standby);
    }
    let desired = desired_lease(existing.as_ref(), config, now, decision);
    let result = if existing.is_some() {
        leases.replace(&config.name, &PostParams::default(), &desired).await
    } else {
        leases.create(&PostParams::default(), &desired).await
    };
    match result {
        Ok(_) => Ok(Leadership::Acquired),
        Err(kube::Error::Api(error)) if error.code == 409 => Ok(Leadership::Standby),
        Err(error) => Err(error),
    }
}

/// Renew the Lease until it is lost or renewal stays failed past the deadline.
pub async fn maintain_leadership(client: Client, config: LeaseConfig, lost: oneshot::Sender<()>) {
    let mut last_renewed = Instant::now();
    loop {
        sleep(config.renew_interval).await;
        match try_acquire(&client, &config, Utc::now()).await {
            Ok(Leadership::Acquired) => {
                last_renewed = Instant::now();
            }
            Ok(Leadership::Standby) => {
                warn!(
                    identity = %config.identity,
                    lease = %config.name,
                    "operator lease is held by another instance; stepping down"
                );
                let _ = lost.send(());
                return;
            }
            Err(error) => {
                warn!(%error, "operator lease renewal failed");
                if last_renewed.elapsed() >= config.lease_duration {
                    warn!(
                        identity = %config.identity,
                        lease = %config.name,
                        "operator lease renewal deadline passed; stepping down"
                    );
                    let _ = lost.send(());
                    return;
                }
            }
        }
    }
}

/// Log that this replica is now the leader.
pub fn log_acquired(config: &LeaseConfig) {
    info!(
        identity = %config.identity,
        lease = %config.name,
        namespace = %config.namespace,
        "operator acquired leadership"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use k8s_openapi::chrono::{Duration as ChronoDuration, TimeZone};

    fn at(seconds: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap() + ChronoDuration::seconds(seconds)
    }

    fn config(identity: &str) -> LeaseConfig {
        LeaseConfig {
            enabled: true,
            namespace: "stratus-system".to_string(),
            name: "stratus-operator-leader".to_string(),
            identity: identity.to_string(),
            lease_duration: Duration::from_secs(15),
            renew_interval: Duration::from_secs(5),
            retry_interval: Duration::from_secs(2),
        }
    }

    fn lease(holder: &str, renew_seconds: i64, transitions: i32) -> Lease {
        Lease {
            metadata: ObjectMeta {
                name: Some("stratus-operator-leader".to_string()),
                namespace: Some("stratus-system".to_string()),
                resource_version: Some("42".to_string()),
                ..Default::default()
            },
            spec: Some(LeaseSpec {
                acquire_time: Some(MicroTime(at(0))),
                holder_identity: Some(holder.to_string()),
                lease_duration_seconds: Some(15),
                lease_transitions: Some(transitions),
                renew_time: Some(MicroTime(at(renew_seconds))),
                ..Default::default()
            }),
        }
    }

    #[test]
    fn decides_acquire_when_lease_is_missing_or_empty() {
        assert_eq!(
            decide(None, "operator-a", at(0), Duration::from_secs(15)),
            Decision::Acquire
        );
        let mut empty = lease("", 0, 0);
        empty.spec.as_mut().unwrap().holder_identity = None;
        assert_eq!(
            decide(Some(&empty), "operator-a", at(0), Duration::from_secs(15)),
            Decision::Acquire
        );
    }

    #[test]
    fn decides_renew_for_current_holder() {
        let held = lease("operator-a", 0, 2);
        assert_eq!(
            decide(Some(&held), "operator-a", at(5), Duration::from_secs(15)),
            Decision::Renew
        );
    }

    #[test]
    fn decides_standby_until_other_holder_lease_expires() {
        let held = lease("operator-a", 0, 1);
        assert_eq!(
            decide(Some(&held), "operator-b", at(14), Duration::from_secs(15)),
            Decision::Standby
        );
        assert_eq!(
            decide(Some(&held), "operator-b", at(15), Duration::from_secs(15)),
            Decision::Acquire
        );
        assert_eq!(
            decide(Some(&held), "operator-b", at(30), Duration::from_secs(15)),
            Decision::Acquire
        );
    }

    #[test]
    fn decides_acquire_when_lease_has_no_renew_time() {
        let mut held = lease("operator-a", 0, 0);
        held.spec.as_mut().unwrap().renew_time = None;
        assert_eq!(
            decide(Some(&held), "operator-b", at(1), Duration::from_secs(15)),
            Decision::Acquire
        );
    }

    #[test]
    fn desired_lease_acquires_without_changing_metadata() {
        let cfg = config("operator-a");
        let desired = desired_lease(None, &cfg, at(10), Decision::Acquire);
        let spec = desired.spec.as_ref().unwrap();
        assert_eq!(desired.metadata.name.as_deref(), Some("stratus-operator-leader"));
        assert_eq!(desired.metadata.namespace.as_deref(), Some("stratus-system"));
        assert_eq!(spec.holder_identity.as_deref(), Some("operator-a"));
        assert_eq!(spec.lease_duration_seconds, Some(15));
        assert_eq!(spec.lease_transitions, Some(0));
        assert_eq!(spec.acquire_time, Some(MicroTime(at(10))));
        assert_eq!(spec.renew_time, Some(MicroTime(at(10))));
    }

    #[test]
    fn desired_lease_renew_keeps_acquire_time_and_transitions() {
        let cfg = config("operator-a");
        let existing = lease("operator-a", 0, 3);
        let desired = desired_lease(Some(&existing), &cfg, at(5), Decision::Renew);
        let spec = desired.spec.as_ref().unwrap();
        assert_eq!(desired.metadata.resource_version.as_deref(), Some("42"));
        assert_eq!(spec.holder_identity.as_deref(), Some("operator-a"));
        assert_eq!(spec.lease_transitions, Some(3));
        assert_eq!(spec.acquire_time, Some(MicroTime(at(0))));
        assert_eq!(spec.renew_time, Some(MicroTime(at(5))));
    }

    #[test]
    fn desired_lease_takeover_increments_transitions() {
        let cfg = config("operator-b");
        let existing = lease("operator-a", 0, 1);
        let desired = desired_lease(Some(&existing), &cfg, at(20), Decision::Acquire);
        let spec = desired.spec.as_ref().unwrap();
        assert_eq!(desired.metadata.resource_version.as_deref(), Some("42"));
        assert_eq!(spec.holder_identity.as_deref(), Some("operator-b"));
        assert_eq!(spec.lease_transitions, Some(2));
        assert_eq!(spec.acquire_time, Some(MicroTime(at(20))));
        assert_eq!(spec.renew_time, Some(MicroTime(at(20))));
    }

    #[test]
    fn default_config_uses_expected_timings() {
        let cfg = config("operator-a");
        assert!(cfg.enabled);
        assert_eq!(cfg.lease_duration, Duration::from_secs(15));
        assert_eq!(cfg.renew_interval, Duration::from_secs(5));
        assert_eq!(cfg.retry_interval, Duration::from_secs(2));
    }
}
