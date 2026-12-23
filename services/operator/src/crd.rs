// CRDs are the data-plane contract. Some specs are not constructed by the
// controller yet; M1 grows into them.
#![allow(dead_code)]

use std::collections::BTreeMap;

use kube::CustomResource;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// An application: repository + build/start contract.
#[derive(CustomResource, Deserialize, Serialize, Clone, Debug, JsonSchema)]
#[kube(group = "stratus.dev", version = "v1alpha1", kind = "App", namespaced)]
#[kube(status = "AppStatus")]
#[serde(rename_all = "camelCase")]
pub struct AppSpec {
    pub repository: String,
    #[serde(default = "default_branch")]
    pub branch: String,
    #[serde(default)]
    pub root_directory: Option<String>,
    pub build_command: String,
    pub start_command: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_runtime")]
    pub runtime: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
    pub ready: bool,
    pub message: String,
}

/// A deployed environment of an app.
#[derive(CustomResource, Deserialize, Serialize, Clone, Debug, JsonSchema)]
#[kube(group = "stratus.dev", version = "v1alpha1", kind = "Environment", namespaced)]
#[kube(status = "EnvironmentStatus")]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentSpec {
    pub application: String,
    /// Organization slug whose shared secret is injected (lowest priority).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organization: Option<String>,
    pub branch: String,
    #[serde(default = "default_replicas")]
    pub replicas: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Managed resource names (Database/Cache) whose env secrets are injected.
    #[serde(default)]
    pub resources: Vec<String>,
    #[serde(default)]
    pub scheduler: bool,
    #[serde(default)]
    pub scheduler_command: Vec<String>,
    /// UTC cron expressions captured from `schedule:list` at deploy time;
    /// sleeping environments wake when a task is due.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schedule_wake_times: Vec<String>,
    /// Command run as a one-shot Job before the new image takes traffic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deploy_command: Option<String>,
    /// Command run as a one-shot Job after the new image is live.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_deploy_command: Option<String>,
    /// Keep the environment awake only within this UTC window (`HH:MM`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub awake_start_utc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub awake_end_utc: Option<String>,
    /// Replicas used inside the optional replica schedule window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_replicas: Option<u32>,
    /// Start of the daily replica schedule (`HH:MM`, UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_start_utc: Option<String>,
    /// End of the daily replica schedule (`HH:MM`, UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_end_utc: Option<String>,
    #[serde(default)]
    pub scale_to_zero: bool,
    /// Secret name holding Basic-auth credentials for the environment's hosts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basic_auth_secret: Option<String>,
    /// Docker-registry Secrets used to pull a private environment image.
    #[serde(default)]
    pub image_pull_secrets: Vec<String>,
    /// Lower bound for the autoscaler; requires `max_replicas`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_replicas: Option<u32>,
    /// Enables a CPU autoscaler with this upper bound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_replicas: Option<u32>,
    /// Target average CPU utilization percent for the autoscaler.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_cpu_percent: Option<u32>,
    #[serde(default = "default_sleep_timeout")]
    pub sleep_timeout_seconds: u32,
    #[serde(default)]
    pub hosts: Vec<String>,
    /// HTTP readiness path. Defaults to `/up`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_path: Option<String>,
    /// Readiness probe initial delay in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_initial_delay_seconds: Option<u32>,
    /// Readiness probe period in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_period_seconds: Option<u32>,
    /// Container CPU request, e.g. `250m`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_request: Option<String>,
    /// Container CPU limit, e.g. `1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_limit: Option<String>,
    /// Container memory request, e.g. `256Mi`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_request: Option<String>,
    /// Container memory limit, e.g. `512Mi`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_limit: Option<String>,
    /// Candidate image served only to canary requests (`x-stratus-canary`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canary_image: Option<String>,
    /// Canary replica count. Defaults to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canary_replicas: Option<u32>,
    /// Percentage of non-header traffic sent to the canary (0-100).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canary_weight: Option<u32>,
    /// Promote the canary automatically after enough healthy traffic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canary_auto_promote: Option<bool>,
    /// Gateway canary counters when this canary started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canary_start_requests: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canary_start_5xx: Option<u64>,
    /// Scale the workload to zero and answer with a paused page until resumed.
    #[serde(default)]
    pub paused: bool,
    /// Refuse deploys, rollbacks, retries, and canary promotes.
    #[serde(default)]
    pub deploy_locked: bool,
    /// Hold deployments until an approver releases them.
    #[serde(default)]
    pub require_approval: bool,
    /// Serve a maintenance page from the gateway instead of the app.
    #[serde(default)]
    pub maintenance: bool,
    /// Optional maintenance page message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintenance_message: Option<String>,
    /// Send HSTS/nosniff/frame/referrer headers from the gateway.
    #[serde(default = "default_true")]
    pub security_headers: bool,
    /// CIDRs allowed to reach the environment; empty allows everyone.
    #[serde(default)]
    pub allowed_cidrs: Vec<String>,
    /// Per-environment requests per second (0 disables).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limit_per_second: Option<u32>,
    /// Per-environment token bucket burst.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limit_burst: Option<u32>,
    /// Redirect plain HTTP to HTTPS for this environment.
    #[serde(default)]
    pub force_https: bool,
    /// Path prefixes blocked at the edge (403).
    #[serde(default)]
    pub blocked_paths: Vec<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentStatus {
    #[serde(default)]
    pub ready_replicas: u32,
    #[serde(default)]
    pub updated_replicas: u32,
    #[serde(default)]
    pub available_replicas: u32,
    #[serde(default)]
    pub unavailable_replicas: u32,
    pub observed_generation: Option<i64>,
    /// `pending`, `progressing`, `complete`, or `failed`.
    pub rollout: Option<String>,
    #[serde(default)]
    pub canary_ready_replicas: u32,
    pub url: Option<String>,
}

/// An immutable release produced by the build service.
#[derive(CustomResource, Deserialize, Serialize, Clone, Debug, JsonSchema)]
#[kube(group = "stratus.dev", version = "v1alpha1", kind = "Release", namespaced)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseSpec {
    pub environment: String,
    pub image: String,
    pub digest: String,
    pub commit: String,
}

/// A hostname attached to an environment.
#[derive(CustomResource, Deserialize, Serialize, Clone, Debug, JsonSchema)]
#[kube(group = "stratus.dev", version = "v1alpha1", kind = "Domain", namespaced)]
#[serde(rename_all = "camelCase")]
pub struct DomainSpec {
    pub environment: String,
    pub hostname: String,
    #[serde(default)]
    pub wildcard: bool,
}

/// A managed database.
#[derive(CustomResource, Deserialize, Serialize, Clone, Debug, JsonSchema)]
#[kube(group = "stratus.dev", version = "v1alpha1", kind = "Database", namespaced)]
#[kube(status = "DatabaseStatus")]
#[serde(rename_all = "camelCase")]
pub struct DatabaseSpec {
    #[serde(default)]
    pub application: String,
    /// Attach an existing server: no Deployment, Service, PVC, or backups.
    #[serde(default)]
    pub external: bool,
    /// External host, reported in status only.
    #[serde(default)]
    pub external_host: Option<String>,
    /// External port, reported in status only.
    #[serde(default)]
    pub external_port: Option<i32>,
    /// Provider preset for external databases (`generic`, `aws-rds`, ...).
    #[serde(default)]
    pub external_provider: Option<String>,
    pub engine: String,
    pub version: String,
    pub storage_gb: u32,
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Backups retained for this database. Falls back to the platform default.
    #[serde(default)]
    pub retention: Option<u32>,
    /// Cron schedule for automatic backups, e.g. `0 2 * * *`.
    #[serde(default)]
    pub backup_schedule: Option<String>,
    /// Stop the database Deployment while keeping its PVC.
    #[serde(default)]
    pub paused: bool,
    /// Enable a PgBouncer sidecar with this server-pool size.
    #[serde(default)]
    pub pool_size: Option<u32>,
    /// Scale the Deployment to zero after this many idle seconds. The wake
    /// proxy scales it back up on the next connection.
    #[serde(default)]
    pub sleep_after_seconds: Option<u64>,
    /// Number of streaming read replicas. Each replica gets its own volume and
    /// is reachable through `<name>-replica`.
    #[serde(default)]
    pub read_replicas: Option<u32>,
    /// Promote this replica index to primary. One-way: the operator stops the
    /// old primary, restarts the replica without its standby signal, and
    /// repoints `<name>` at it. The old primary volume is retained.
    #[serde(default)]
    pub promoted_replica: Option<u32>,
    /// Attach this database to preview environments.
    #[serde(default = "default_true")]
    pub preview: bool,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseStatus {
    #[serde(default)]
    pub ready: bool,
    #[serde(default)]
    pub sleeping: bool,
    #[serde(default)]
    pub read_replicas_ready: u32,
    /// Replica index that has been promoted to primary, if any.
    #[serde(default)]
    pub promoted_replica: Option<u32>,
    /// `stopping-primary`, `promoting`, or `promoted` while a promotion runs.
    #[serde(default)]
    pub promotion_phase: Option<String>,
    pub host: Option<String>,
    pub port: Option<i32>,
}

/// A managed cache.
#[derive(CustomResource, Deserialize, Serialize, Clone, Debug, JsonSchema)]
#[kube(group = "stratus.dev", version = "v1alpha1", kind = "Cache", namespaced)]
#[kube(status = "CacheStatus")]
#[serde(rename_all = "camelCase")]
pub struct CacheSpec {
    #[serde(default)]
    pub application: String,
    pub size_mb: u32,
    #[serde(default = "default_eviction")]
    pub eviction_policy: String,
    /// Stop the cache Deployment while keeping its data volume.
    #[serde(default)]
    pub paused: bool,
    /// Scale the Deployment to zero after this many idle seconds. The wake
    /// proxy scales it back up on the next connection.
    #[serde(default)]
    pub sleep_after_seconds: Option<u64>,
    /// Attach an existing Redis server instead of provisioning one. The
    /// control plane owns the `<name>-env` Secret; the operator creates no
    /// Deployment, Service, or PVC.
    #[serde(default)]
    pub external: bool,
    #[serde(default)]
    pub external_host: Option<String>,
    #[serde(default)]
    pub external_port: Option<i32>,
    /// Provider preset for external caches (`generic`, `aws-elasticache`, ...).
    #[serde(default)]
    pub external_provider: Option<String>,
    /// Attach this cache to preview environments.
    #[serde(default = "default_true")]
    pub preview: bool,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CacheStatus {
    #[serde(default)]
    pub ready: bool,
    #[serde(default)]
    pub sleeping: bool,
    pub host: Option<String>,
    pub port: Option<i32>,
}

/// A managed queue and its worker pool.
#[derive(CustomResource, Deserialize, Serialize, Clone, Debug, JsonSchema)]
#[kube(group = "stratus.dev", version = "v1alpha1", kind = "Queue", namespaced)]
#[kube(status = "QueueStatus")]
#[serde(rename_all = "camelCase")]
pub struct QueueSpec {
    #[serde(default)]
    pub application: String,
    pub environment: String,
    pub name: String,
    #[serde(default)]
    pub fifo: bool,
    #[serde(default = "default_workers")]
    pub max_workers: u32,
    /// Lower bound the autoscaler may choose.
    #[serde(default = "default_workers")]
    pub min_workers: u32,
    /// Worker count chosen by the autoscaler; falls back to `max_workers`.
    #[serde(default)]
    pub desired_workers: Option<u32>,
    /// Stop the workers without deleting the queue definition.
    #[serde(default)]
    pub paused: bool,
    /// Alert when backlog depth reaches this value.
    #[serde(default)]
    pub alert_depth: Option<u32>,
    #[serde(default)]
    pub keep_awake: bool,
    #[serde(default)]
    pub command: Vec<String>,
    /// Attach this queue's workers to preview environments.
    #[serde(default = "default_true")]
    pub preview: bool,
    /// Backlog backend: `redis` (default) or `sqs`.
    #[serde(default = "default_backend")]
    pub backend: String,
    /// External SQS queue URL (backend = sqs).
    #[serde(default)]
    pub sqs_url: Option<String>,
    /// AWS region of the SQS queue.
    #[serde(default)]
    pub sqs_region: Option<String>,
    /// Override the SQS API endpoint (LocalStack, tests).
    #[serde(default)]
    pub sqs_endpoint: Option<String>,
}

fn default_backend() -> String {
    "redis".to_string()
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueueStatus {
    #[serde(default)]
    pub ready_replicas: u32,
    #[serde(default)]
    pub workers: u32,
    #[serde(default)]
    pub depth: u32,
}

/// A pull-request preview environment.
#[derive(CustomResource, Deserialize, Serialize, Clone, Debug, JsonSchema)]
#[kube(group = "stratus.dev", version = "v1alpha1", kind = "Preview", namespaced)]
#[kube(status = "PreviewStatus")]
#[serde(rename_all = "camelCase")]
pub struct PreviewSpec {
    pub application: String,
    pub pull_request: u64,
    pub branch: String,
    /// Base environment to derive from. Defaults to `production`.
    #[serde(default)]
    pub environment: Option<String>,
    /// Image override; otherwise inherited from the base environment.
    #[serde(default)]
    pub image: Option<String>,
    /// Hostnames; otherwise `pr-{number}.{base-host}`.
    #[serde(default)]
    pub hosts: Vec<String>,
    /// Extra environment variables merged over the base environment.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Replica override; otherwise inherited from the base environment.
    #[serde(default)]
    pub replicas: Option<u32>,
    /// Scale-to-zero override; previews default to enabled.
    #[serde(default)]
    pub scale_to_zero: Option<bool>,
    /// Idle timeout override; otherwise inherited from the base environment.
    #[serde(default)]
    pub sleep_timeout_seconds: Option<u32>,
    /// Resource names to attach. When set (even empty), replaces the base
    /// environment's resource list.
    #[serde(default)]
    pub resources: Option<Vec<String>>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PreviewStatus {
    #[serde(default)]
    pub ready: bool,
    /// The derived `Environment` object name.
    pub environment: Option<String>,
    pub url: Option<String>,
}

/// A managed Reverb WebSocket server.
#[derive(CustomResource, Deserialize, Serialize, Clone, Debug, JsonSchema)]
#[kube(group = "stratus.dev", version = "v1alpha1", kind = "Reverb", namespaced)]
#[kube(status = "ReverbStatus")]
#[serde(rename_all = "camelCase")]
pub struct ReverbSpec {
    pub image: String,
    pub command: Vec<String>,
    #[serde(default = "default_reverb_port")]
    pub port: u16,
    #[serde(default = "default_replicas")]
    pub replicas: u32,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub hosts: Vec<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReverbStatus {
    #[serde(default)]
    pub ready_replicas: u32,
    pub url: Option<String>,
}

fn default_branch() -> String {
    "main".to_string()
}

fn default_port() -> u16 {
    8080
}

fn default_runtime() -> String {
    "laravel-rust".to_string()
}

fn default_true() -> bool {
    true
}

fn default_replicas() -> u32 {
    1
}

fn default_sleep_timeout() -> u32 {
    300
}

fn default_eviction() -> String {
    "allkeys-lru".to_string()
}

fn default_workers() -> u32 {
    1
}

fn default_reverb_port() -> u16 {
    8080
}
