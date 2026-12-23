//! Generated Stratus API client.
//!
//! Regenerate with `python3 packages/api-client/generate-rust.py`; do not edit
//! this file by hand. Operations with a JSON response schema return a generated
//! model; the rest return `serde_json::Value` so the whole API stays reachable.

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Application {
    pub id: i64,
    pub organization_id: Option<i64>,
    pub name: String,
    pub slug: String,
    pub region: String,
    pub repository: Option<String>,
    pub branch: String,
    pub root_directory: Option<String>,
    pub framework: Option<String>,
    pub runtime: String,
    pub notifications_url: Option<String>,
    pub notifications_email: Option<String>,
    pub approval_webhook_url: Option<String>,
    pub build_commands: Option<String>,
    pub preview_database_branch: Option<bool>,
    pub buildkit_addr: Option<String>,
    pub cluster: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ApplicationImport {
    pub application: Application,
    pub environments: Vec<String>,
    pub resources: i64,
    pub domains: i64,
    pub buckets: i64,
    pub reverbs: i64,
    pub pending_bucket_credentials: Vec<String>,
    pub skipped: ImportSkipped,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ImportSkipped {
    pub domains: Vec<String>,
    pub buckets: Vec<String>,
    pub previews: Vec<String>,
    pub redacted_env_keys: Vec<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ImportPreview {
    pub application: ImportApplication,
    pub environments: Vec<ImportEnvironment>,
    pub skipped_previews: Vec<String>,
    pub resources: serde_json::Value,
    pub buckets: Vec<ImportBucket>,
    pub reverbs: Vec<ImportReverb>,
    pub conflicts: Vec<String>,
    pub creatable: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ImportApplication {
    pub slug: String,
    pub name: String,
    pub exists: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ImportEnvironment {
    pub old_slug: String,
    pub slug: String,
    pub host: String,
    pub exists: bool,
    pub domains: Vec<ImportDomain>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ImportDomain {
    pub hostname: String,
    pub exists: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ImportBucket {
    pub old: String,
    pub name: String,
    pub exists: bool,
    pub credentials: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ImportReverb {
    pub environment: String,
    pub name: String,
    pub host: Option<String>,
    pub host_conflict: bool,
    pub replicas: i64,
    pub exists: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Bucket {
    pub id: i64,
    pub application_id: i64,
    pub name: String,
    pub endpoint: String,
    pub region: String,
    pub bucket_name: String,
    pub path_style: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BuildPlan {
    pub image: String,
    pub binary: String,
    pub binary_path: String,
    pub base_image: String,
    pub dockerfile: String,
    pub deploy_command: String,
    pub build_env: serde_json::Value,
    pub build_secrets: Vec<String>,
    pub config_cache: bool,
    pub root_directory: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ManagedResource {
    pub name: String,
    pub spec: serde_json::Value,
    pub status: Option<serde_json::Value>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Environment {
    pub id: i64,
    pub application_id: i64,
    pub name: String,
    pub slug: String,
    pub branch: String,
    pub status: String,
    pub settings: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LogDrainRun {
    pub application: String,
    pub lines: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ApplicationMemberSummary {
    pub id: i64,
    pub user_id: i64,
    pub role: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ApplicationMemberSet {
    pub user: User,
    pub role: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub two_factor_enabled: bool,
    pub session_version: Option<i64>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NotificationDeliveryRecord {
    pub id: i64,
    pub application: String,
    pub event: String,
    pub url: String,
    pub status: String,
    pub attempts: i64,
    pub response_code: Option<i64>,
    pub error: Option<String>,
    pub payload: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NotificationTest {
    pub webhook: Option<String>,
    pub email: Option<String>,
    pub slack: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ApplicationOverview {
    pub application: OverviewApplication,
    pub environments: Vec<OverviewEnvironment>,
    pub previews: i64,
    pub deployments: OverviewDeployments,
    pub resources: OverviewResources,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OverviewApplication {
    pub slug: String,
    pub name: String,
    pub notifications_url: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OverviewEnvironment {
    pub slug: String,
    pub branch: String,
    pub status: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OverviewDeployments {
    pub total: i64,
    pub succeeded: i64,
    pub failed: i64,
    pub latest: Option<OverviewLatestDeployment>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OverviewLatestDeployment {
    pub id: i64,
    pub status: String,
    pub image: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OverviewResources {
    pub databases: i64,
    pub caches: i64,
    pub queues: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Preview {
    pub id: i64,
    pub application_id: i64,
    pub environment_id: i64,
    pub pull_request: i64,
    pub branch: String,
    pub host: String,
    pub status: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Approval {
    pub id: i64,
    pub kind: String,
    pub deployment_id: Option<i64>,
    pub application_id: Option<i64>,
    pub environment_id: Option<i64>,
    pub subject: String,
    pub digest: String,
    pub summary: String,
    pub status: String,
    pub requested_by: String,
    pub note: Option<String>,
    pub expires_at: String,
    pub decided_at: Option<String>,
    pub decided_by: Option<String>,
    pub decision_note: Option<String>,
    pub consumed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BulkDecisionResult {
    pub decision: Option<String>,
    pub decided: Option<Vec<i64>>,
    pub skipped: Option<Vec<serde_json::Value>>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuditLogRecord {
    pub id: i64,
    pub actor: String,
    pub action: String,
    pub subject_type: String,
    pub subject_id: String,
    pub metadata: Option<String>,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuditCheckpointResult {
    pub created: bool,
    pub id: Option<i64>,
    pub from_id: i64,
    pub up_to_id: i64,
    pub rows: i64,
    pub digest: String,
    pub message: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuditPrune {
    pub dry_run: bool,
    pub older_than_days: i64,
    pub deleted: i64,
    pub matched: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuditVerifyResult {
    pub ok: bool,
    pub reason: Option<String>,
    pub checkpoint_id: Option<i64>,
    pub from_id: Option<i64>,
    pub up_to_id: Option<i64>,
    pub expected_rows: Option<i64>,
    pub actual_rows: Option<i64>,
    pub expected_digest: Option<String>,
    pub actual_digest: Option<String>,
    pub uncheckpointed: i64,
    pub checked_at: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SentCount {
    pub sent: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BucketObjects {
    pub bucket: String,
    pub bucket_name: String,
    pub prefix: String,
    pub objects: Vec<BucketObject>,
    pub next_token: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BucketObject {
    pub key: String,
    pub size: i64,
    pub last_modified: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BucketUpload {
    pub key: String,
    pub status: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BucketCopy {
    pub bucket: String,
    pub from: String,
    pub to: String,
    pub bytes: i64,
    pub moved: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BucketPrefixDelete {
    pub bucket: String,
    pub prefix: String,
    pub deleted: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BucketPresign {
    pub bucket: String,
    pub key: String,
    pub expires_in: i64,
    pub content_type: Option<String>,
    pub url: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BucketPreview {
    pub bucket: String,
    pub key: String,
    pub size_bytes: i64,
    pub truncated: bool,
    pub text: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BucketRawUpload {
    pub key: String,
    pub size: i64,
    pub status: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheSample {
    pub sampled: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheUpsize {
    pub cache: String,
    pub current_mb: i64,
    pub samples: i64,
    pub used_percent: f64,
    pub threshold_percent: i64,
    pub target_mb: Option<i64>,
    pub upsize: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheFlush {
    pub cache: String,
    pub flushed: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheHistory {
    pub cache: String,
    pub hours: i64,
    pub samples: Vec<CacheStatSample>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheStatSample {
    pub id: i64,
    pub cache: String,
    pub memory_bytes: i64,
    pub keys: i64,
    pub connected_clients: i64,
    pub sampled_at: String,
    pub created_at: String,
    pub updated_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheKeys {
    pub cache: String,
    pub pattern: String,
    pub keys: Vec<CacheKey>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheKey {
    pub key: String,
    #[serde(rename = "type")]
    pub type_: String,
    pub ttl_seconds: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheKeyDelete {
    pub cache: String,
    pub key: String,
    pub deleted: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CachePatternDelete {
    pub cache: String,
    pub pattern: String,
    pub deleted: i64,
    pub more: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheValue {
    pub key: String,
    #[serde(rename = "type")]
    pub type_: String,
    pub ttl_seconds: i64,
    pub exists: bool,
    pub truncated: bool,
    pub value: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheRestart {
    pub cache: String,
    pub restarted: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheStats {
    pub memory_human: Option<String>,
    pub memory_bytes: i64,
    pub keys: i64,
    pub connected_clients: i64,
    pub commands_processed: i64,
    pub keyspace_hits: i64,
    pub keyspace_misses: i64,
    pub uptime_seconds: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CertificateAlerts {
    pub sent: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Cluster {
    pub id: i64,
    pub name: String,
    pub apiUrl: String,
    pub namespace: String,
    pub gatewayUrl: Option<String>,
    pub edgeNamespace: Option<String>,
    pub createdAt: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseActivity {
    pub pid: Option<i64>,
    pub client: String,
    pub state: String,
    pub wait_event: String,
    pub query: String,
    pub seconds: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseTerminate {
    pub database: String,
    pub pid: i64,
    pub terminated: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Backup {
    pub name: String,
    pub status: String,
    pub started_at: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BackupCleanup {
    pub database: String,
    pub deleted: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BackupSchedule {
    pub database: String,
    pub schedule: String,
    pub suspended: bool,
    pub last_schedule_time: Option<String>,
    pub last_successful_time: Option<String>,
    pub active: Vec<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BackupClone {
    pub clone: String,
    pub source: String,
    pub backup: String,
    pub restore: String,
    pub status: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BackupRestore {
    pub restore: String,
    pub status: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BackupUpload {
    pub backup: String,
    pub bucket: String,
    pub key: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BackupVerify {
    pub backup: String,
    pub verified: bool,
    pub tables: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseExtension {
    pub name: String,
    pub version: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseMaintenanceResult {
    pub database: String,
    pub operation: String,
    pub table: Option<String>,
    pub output: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseParameters {
    pub database: String,
    pub parameters: Vec<DatabaseParameter>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseParameter {
    pub name: String,
    pub setting: String,
    pub unit: Option<String>,
    pub pending_restart: bool,
    pub source: String,
    pub requires_restart: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseParameterHistory {
    pub database: String,
    pub changes: Vec<AuditChange>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuditChange {
    pub actor: String,
    pub metadata: Option<serde_json::Value>,
    pub created_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabasePromote {
    pub database: String,
    pub replica: i64,
    pub promoted: bool,
    pub status: Option<serde_json::Value>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseRestart {
    pub database: String,
    pub restarted: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseRestore {
    pub restore: String,
    pub target: String,
    pub to_time: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SlowQueries {
    pub available: bool,
    pub queries: Option<Vec<SlowQuery>>,
    pub error: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SlowQuery {
    pub queryid: Option<i64>,
    pub calls: Option<i64>,
    pub total_ms: Option<f64>,
    pub mean_ms: Option<f64>,
    pub rows: Option<i64>,
    pub query: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseReset {
    pub database: String,
    pub reset: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseStats {
    pub database: String,
    pub size_bytes: i64,
    pub connections: i64,
    pub active_connections: i64,
    pub tables: i64,
    pub cache_hit_percent: f64,
    pub uptime_seconds: i64,
    pub replicas: i64,
    pub replica_lag_bytes: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseTable {
    pub schema: String,
    pub table: String,
    pub rows: i64,
    pub size_bytes: i64,
    pub size: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DatabaseUser {
    pub name: String,
    pub privileges: String,
    pub url: String,
    pub created_at: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Deployment {
    pub id: i64,
    pub environment_id: i64,
    pub commit_sha: String,
    pub status: String,
    pub triggered_by: String,
    pub image: Option<String>,
    pub digest: Option<String>,
    pub failure_reason: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeploymentCompare {
    pub from: DeploymentSummary,
    pub to: DeploymentSummary,
    pub same_image: bool,
    pub same_digest: bool,
    pub same_commit: bool,
    pub same_environment: bool,
    pub config: ConfigChanges,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeploymentSummary {
    pub id: i64,
    pub status: String,
    pub commit_sha: String,
    pub image: Option<String>,
    pub digest: Option<String>,
    pub triggered_by: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub created_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ConfigChanges {
    pub available: bool,
    pub same: bool,
    pub changes: Vec<ConfigChange>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ConfigChange {
    pub key: String,
    pub from: serde_json::Value,
    pub to: serde_json::Value,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeploymentPrune {
    pub older_than_days: i64,
    pub matched: i64,
    pub deleted: i64,
    pub kept_latest: i64,
    pub dry_run: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeployAccepted {
    pub deployment_id: i64,
    pub image: Option<String>,
    pub commit: Option<String>,
    pub status: Option<String>,
    pub warnings: Option<Vec<String>>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeploymentLogSearch {
    pub query: String,
    pub total_lines: i64,
    pub match_count: i64,
    pub truncated: bool,
    pub matches: Vec<LogMatch>,
    pub groups: Vec<LogGroup>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LogMatch {
    pub line: i64,
    pub text: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LogGroup {
    pub start_line: i64,
    pub end_line: i64,
    pub lines: Vec<LogGroupLine>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LogGroupLine {
    pub line: i64,
    pub text: String,
    pub matched: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DomainCertificate {
    pub hostname: String,
    pub issuer: String,
    pub expires_at: String,
    pub certificate: String,
    pub ca: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Domain {
    pub id: i64,
    pub environment_id: i64,
    pub hostname: String,
    pub kind: String,
    pub status: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct HealthSample {
    pub sampled: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CanarySummary {
    pub canary: CanaryStatus,
    pub ready: i64,
    pub analysis: Option<serde_json::Value>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CanaryStatus {
    pub image: Option<String>,
    pub replicas: i64,
    pub weight: i64,
    pub auto_promote: bool,
    pub active: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CanaryStartResult {
    pub canary: CanaryStatus,
    pub hint: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CanaryPromoted {
    pub environment: String,
    pub promoted: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Command {
    pub name: String,
    pub command: Option<String>,
    pub status: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CommandQueued {
    pub name: String,
    pub environment: String,
    pub status: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeployHook {
    pub enabled: bool,
    pub url: Option<String>,
    pub created_at: Option<String>,
    pub rate_limit_per_minute: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeploymentDurations {
    pub count: i64,
    pub average_seconds: Option<i64>,
    pub p50_seconds: Option<i64>,
    pub p95_seconds: Option<i64>,
    pub max_seconds: Option<i64>,
    pub buckets: Option<serde_json::Value>,
    pub environment: Option<String>,
    pub days: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentDoctor {
    pub environment: String,
    pub doctor: DoctorReport,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DoctorReport {
    pub status: String,
    pub counts: DoctorCounts,
    pub checks: Vec<DoctorCheck>,
    pub runtime: RuntimeSummary,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DoctorCounts {
    pub blockers: i64,
    pub warnings: i64,
    pub info: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DoctorCheck {
    pub id: String,
    pub severity: String,
    pub message: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RuntimeSummary {
    pub runtime: String,
    pub php_version: Option<String>,
    pub go_version: Option<String>,
    pub server: Option<String>,
    pub octane_workers: Option<i64>,
    pub octane_workers_source: Option<String>,
    pub schedule_command: String,
    pub queue_command: String,
    pub deploy_command: Option<String>,
    pub health_path: String,
    pub health_initial_delay_seconds: Option<i64>,
    pub health_period_seconds: Option<i64>,
    pub worker_sizing: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentEvent {
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
    pub reason: Option<String>,
    pub message: Option<String>,
    pub count: Option<i64>,
    pub involved_kind: Option<String>,
    pub involved_name: Option<String>,
    pub first_seen: Option<String>,
    pub last_seen: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FailedJobs {
    pub available: bool,
    pub total: i64,
    pub jobs: Vec<serde_json::Value>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FailedJobRetryAll {
    pub retried: i64,
    pub failed: i64,
    pub errors: Vec<FailedJobError>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FailedJobError {
    pub id: i64,
    pub error: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FailedJobForget {
    pub forgotten: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FailedJobRetry {
    pub retried: i64,
    pub queue: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct HealthHistory {
    pub environment: String,
    pub hours: i64,
    pub samples: Vec<serde_json::Value>,
    pub uptime_percent: Option<f64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentLockState {
    pub environment: String,
    pub deploy_locked: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentMaintenance {
    pub environment: String,
    pub enabled: bool,
    pub message: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentMemberRow {
    pub id: i64,
    pub user_id: i64,
    pub role: String,
    pub user: Option<User>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentMetrics {
    pub environment: String,
    pub pods: PodMetrics,
    pub deployment: DeploymentStatus,
    pub latest_deployment: Option<LatestDeployment>,
    pub generated_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PodMetrics {
    pub total: i64,
    pub ready: i64,
    pub restarts: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeploymentStatus {
    pub found: bool,
    pub desired: i64,
    pub generation: Option<i64>,
    pub observed_generation: Option<i64>,
    pub ready_replicas: Option<i64>,
    pub available_replicas: Option<i64>,
    pub updated_replicas: Option<i64>,
    pub unavailable_replicas: Option<i64>,
    pub rollout: String,
    pub ready: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LatestDeployment {
    pub id: i64,
    pub status: String,
    pub image: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentPauseState {
    pub environment: String,
    pub paused: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PendingChanges {
    pub environment: String,
    pub pending: serde_json::Value,
    pub summary: PendingSummary,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PendingSummary {
    pub total: i64,
    pub changed: bool,
    pub sections: Vec<serde_json::Value>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentPendingDiscarded {
    pub environment: String,
    pub discarded: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Pod {
    pub name: String,
    pub phase: Option<String>,
    pub node: Option<String>,
    pub ready: bool,
    pub restarts: i64,
    pub images: Vec<String>,
    pub started_at: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentProtection {
    pub protected: bool,
    pub username: Option<String>,
    pub secret: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CachePurge {
    pub purged: bool,
    pub environment: String,
    pub tag: Option<String>,
    pub path: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RegistryAttach {
    pub server: String,
    pub secret: String,
    pub region: Option<String>,
    pub expires_at: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Release {
    pub id: i64,
    pub image: Option<String>,
    pub digest: Option<String>,
    pub commit_sha: String,
    pub created_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentRestart {
    pub status: String,
    pub environment: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ReverbStatus {
    pub enabled: bool,
    pub name: String,
    pub hosts: Option<Vec<String>>,
    pub replicas: Option<i64>,
    pub allowed_origins: Option<Vec<String>>,
    pub ready_replicas: Option<i64>,
    pub url: Option<String>,
    pub image: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SchedulerRun {
    pub status: String,
    pub job: String,
    pub command: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentSecrets {
    pub environment: String,
    pub keys: Vec<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SecretsPromote {
    pub environment: String,
    pub promoted: Vec<String>,
    pub pending: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentStatus {
    pub environment: String,
    pub ready: bool,
    pub hosts: Vec<String>,
    pub url: Option<String>,
    pub replicas: EnvironmentReplicas,
    pub schedule_wake_times: Vec<String>,
    pub schedule_wake_count: i64,
    pub schedule_next_wake_at: Option<String>,
    pub deployment: DeploymentStatus,
    pub resources: Vec<serde_json::Value>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentReplicas {
    pub desired: i64,
    pub scale_to_zero: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentVariables {
    pub environment: String,
    pub variables: serde_json::Value,
    pub effective: serde_json::Value,
    pub pending: serde_json::Value,
    pub summary: PendingSummary,
    pub revealed: bool,
    pub masked_keys: Vec<String>,
    pub pending_secrets: Vec<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentVariableDiff {
    pub only_left: Vec<VariablePair>,
    pub only_right: Vec<VariablePair>,
    pub changed: Vec<VariableChange>,
    pub same_count: i64,
    pub differences: i64,
    pub environment: String,
    pub with: String,
    pub secrets: SecretDiff,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct VariablePair {
    pub key: String,
    pub value: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct VariableChange {
    pub key: String,
    pub left: Option<String>,
    pub right: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SecretDiff {
    pub only_left: Vec<String>,
    pub only_right: Vec<String>,
    pub same_count: i64,
    pub differences: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MaintenanceStatus {
    pub log_sink: MaintenanceLogSink,
    pub build_cache: MaintenanceBuildCache,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MaintenanceLogSink {
    pub bucket: Option<String>,
    pub prefix: String,
    pub retention_days: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MaintenanceBuildCache {
    pub pvc: Option<String>,
    pub limit_mb: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BuildCachePrune {
    pub enabled: bool,
    pub reason: Option<String>,
    pub pvc: Option<String>,
    pub limit_mb: Option<i64>,
    pub size_mb: Option<i64>,
    pub dry_run: Option<bool>,
    pub pruned: Option<bool>,
    pub logs: Option<Vec<String>>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LogSinkReport {
    pub enabled: bool,
    pub reason: Option<String>,
    pub bucket: Option<String>,
    pub prefix: Option<String>,
    pub dry_run: Option<bool>,
    pub window_hours: Option<i64>,
    pub environments: Option<serde_json::Value>,
    pub objects: Option<i64>,
    pub bytes: Option<i64>,
    pub skipped: Option<serde_json::Value>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LogSinkPrune {
    pub enabled: bool,
    pub reason: Option<String>,
    pub disabled: Option<String>,
    pub bucket: Option<String>,
    pub prefix: Option<String>,
    pub days: Option<i64>,
    pub dry_run: Option<bool>,
    pub matched: Option<i64>,
    pub deleted: Option<i64>,
    pub bytes: Option<i64>,
    pub errors: Option<serde_json::Value>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SecretsReseal {
    pub dry_run: bool,
    pub environments: i64,
    pub settings_values: i64,
    pub cr_values: i64,
    pub snapshot_values: i64,
    pub unopenable: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NotificationRetry {
    pub delivery: i64,
    pub retried: i64,
    pub url: String,
    pub event: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Organization {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub max_applications: Option<i64>,
    pub max_environments: Option<i64>,
    pub max_databases: Option<i64>,
    pub max_caches: Option<i64>,
    pub max_queues: Option<i64>,
    pub max_previews: Option<i64>,
    pub audit_retention_days: Option<i64>,
    pub retention_tier: Option<String>,
    pub usage_retention_days: Option<i64>,
    pub api_ip_allowlist: Option<String>,
    pub api_request_budget: Option<i64>,
    pub api_requests_used: Option<i64>,
    pub api_requests_window_started_at: Option<String>,
    pub max_compute_seconds: Option<i64>,
    pub max_database_gib_seconds: Option<i64>,
    pub max_cache_mib_seconds: Option<i64>,
    pub max_queue_worker_seconds: Option<i64>,
    pub notification_url: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuditSubscription {
    pub id: i64,
    pub organization_id: i64,
    pub url: String,
    pub actions: String,
    pub actors: String,
    pub active: bool,
    pub has_secret: bool,
    pub last_audit_id: i64,
    pub last_delivered_at: Option<String>,
    pub created_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuditDelivery {
    pub id: i64,
    pub event: String,
    pub status: Option<serde_json::Value>,
    pub events: Option<serde_json::Value>,
    pub error: Option<serde_json::Value>,
    pub created_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuditDispatchResult {
    pub id: i64,
    pub delivered: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuditTestResult {
    pub id: i64,
    pub status: i64,
    pub delivered: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GitConnection {
    pub connected: bool,
    pub organization: Option<String>,
    pub login: Option<String>,
    pub api_url: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Branch {
    pub name: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BitbucketRepository {
    pub full_name: Option<String>,
    pub default_branch: Option<String>,
    pub web_url: Option<String>,
    pub private: Option<bool>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RepositoryDetection {
    pub repository: String,
    pub framework: String,
    pub supported: bool,
    pub dockerfile: bool,
    pub files: Vec<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GithubRepository {
    pub full_name: Option<String>,
    pub private: Option<bool>,
    pub default_branch: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GitlabProject {
    pub path_with_namespace: Option<String>,
    pub default_branch: Option<String>,
    pub web_url: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ForgePreview {
    pub organization: String,
    pub server: i64,
    pub sites: Vec<ForgeSite>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ForgeSite {
    pub id: Option<i64>,
    pub name: Option<String>,
    pub repository: Option<String>,
    pub branch: Option<String>,
    pub project_type: Option<String>,
    pub env_keys: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct HerokuPreview {
    pub organization: String,
    pub apps: Vec<HerokuApp>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct HerokuApp {
    pub id: Option<String>,
    pub name: Option<String>,
    pub region: Option<String>,
    pub stack: Option<String>,
    pub web_url: Option<String>,
    pub env_keys: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CloudPreview {
    pub organization: String,
    pub applications: Vec<CloudApp>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CloudApp {
    pub id: Option<String>,
    pub name: Option<String>,
    pub slug: Option<String>,
    pub region: Option<String>,
    pub repository: Option<String>,
    pub framework: Option<String>,
    pub environments: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Invitation {
    pub id: i64,
    pub email: String,
    pub role: String,
    pub expires_at: Option<String>,
    pub accepted_at: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct InvitationCreated {
    pub id: i64,
    pub email: String,
    pub role: String,
    pub expires_at: Option<String>,
    pub url: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Membership {
    pub id: i64,
    pub role: String,
    pub user_id: i64,
    pub user: Option<User>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MembershipAdd {
    pub id: i64,
    pub role: String,
    pub user: User,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MembershipUpdate {
    pub id: i64,
    pub role: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OrganizationOverview {
    pub usage: Vec<OrganizationUsage>,
    pub organization: OverviewOrganization,
    pub applications: Vec<OrganizationOverviewApplication>,
    pub totals: OrganizationOverviewTotals,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OrganizationUsage {
    pub kind: String,
    pub unit: String,
    pub label: String,
    pub used: f64,
    pub limit: Option<f64>,
    pub percent: Option<f64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OverviewOrganization {
    pub slug: String,
    pub name: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OrganizationOverviewApplication {
    pub slug: String,
    pub name: String,
    pub environments: i64,
    pub previews: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OrganizationOverviewTotals {
    pub applications: i64,
    pub environments: i64,
    pub previews: i64,
    pub deployments: i64,
    pub databases: i64,
    pub caches: i64,
    pub queues: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OrganizationRole {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub role: String,
    pub base_role: String,
    pub permissions: Vec<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OrganizationSecrets {
    pub organization: String,
    pub keys: Vec<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PreviewPrune {
    pub dry_run: bool,
    pub older_than_days: Option<i64>,
    pub pruned: i64,
    pub previews: Vec<PreviewPruneRow>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PreviewPruneRow {
    pub id: i64,
    pub application: String,
    pub pull_request: i64,
    pub host: String,
    pub created_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PreviewDatabase {
    pub preview: String,
    pub database: String,
    pub previous: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueueAlertsSent {
    pub sent: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueueAlertStates {
    pub states: Vec<QueueAlertState>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueueAlertState {
    pub id: i64,
    pub queue: String,
    pub alerted_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueueAlertCleared {
    pub deleted: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueueAlertStateCleared {
    pub queue: String,
    pub deleted: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueueChanges {
    pub dry_run: bool,
    pub changes: Vec<QueueChange>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueueChange {
    pub queue: String,
    pub environment: String,
    pub depth: i64,
    pub workers: i64,
    pub desired: i64,
    pub min: i64,
    pub max: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueueSample {
    pub sampled: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueueDepth {
    pub queue: String,
    pub depth: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueueDepthSample {
    pub id: i64,
    pub queue: String,
    pub depth: i64,
    pub sampled_at: String,
    pub created_at: String,
    pub updated_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueuePurged {
    pub queue: String,
    pub purged: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueueScaleHint {
    pub queue: String,
    pub environment: String,
    pub paused: bool,
    pub depth: i64,
    pub average_depth_24h: Option<i64>,
    pub peak_depth_24h: Option<i64>,
    pub jobs_per_worker: i64,
    pub min_workers: i64,
    pub max_workers: i64,
    pub current_workers: i64,
    pub suggested_workers: i64,
    pub drain_per_minute: Option<f64>,
    pub eta_minutes: Option<f64>,
    pub action: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RegistryPrune {
    pub keep: i64,
    pub dry_run: bool,
    pub applications: Vec<RegistryPruneReport>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RegistryPruneReport {
    pub application: String,
    pub repository: String,
    pub present: bool,
    pub kept: Vec<String>,
    pub deleted: Vec<String>,
    pub errors: Option<Vec<serde_json::Value>>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ResourceGrant {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub user_id: i64,
    pub role: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ReverbPrune {
    pub removed: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RoutePage {
    pub routes: Vec<Route>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
    pub pages: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Route {
    pub host: String,
    pub application: String,
    pub environment: String,
    pub paused: bool,
    pub scale_to_zero: bool,
    pub ready_replicas: i64,
    pub tls: CertificateSummary,
    pub domain_status: Option<String>,
    pub requests: i64,
    pub last_request_at: Option<String>,
    pub wake_ms: Option<i64>,
    pub errors_5xx: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CertificateSummary {
    pub hostname: String,
    pub issuer: Option<String>,
    pub expires_at: Option<String>,
    pub days_remaining: Option<i64>,
    pub state: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RouteAlertsSent {
    pub sent: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RouteAlertHistory {
    pub alerts: Vec<AuditEntry>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuditEntry {
    pub action: String,
    pub subject_type: String,
    pub subject_id: String,
    pub actor: String,
    pub metadata: Option<serde_json::Value>,
    pub created_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RouteAlertStates {
    pub states: Vec<RouteAlertState>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RouteAlertState {
    pub host: String,
    pub kind: String,
    pub last_value: i64,
    pub alerted_at: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RouteAlertCleared {
    pub deleted: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct HostAlertCleared {
    pub host: String,
    pub deleted: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RouteSampleResult {
    pub sampled: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RouteWakes {
    pub hours: i64,
    pub wakes: Vec<RouteWake>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RouteWake {
    pub host: String,
    pub wake_ms: i64,
    pub sampled_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScheduledRuns {
    pub runs: Vec<ScheduledRun>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScheduledRun {
    pub task: String,
    pub label: String,
    pub status: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub error: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RetentionPreview {
    pub days: i64,
    pub dry_run: bool,
    pub audit: RetentionMatch,
    pub deployments: RetentionDeployments,
    pub previews: RetentionPreviews,
    pub metric_samples: RetentionMetricSamples,
    pub idempotency_keys: RetentionMatch,
    pub organization_retention: Vec<OrganizationRetention>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RetentionMatch {
    pub matched: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RetentionDeployments {
    pub matched: i64,
    pub would_delete: i64,
    pub kept_latest: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RetentionPreviews {
    pub matched: i64,
    pub rows: Vec<serde_json::Value>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RetentionMetricSamples {
    pub matched: i64,
    pub tables: Option<serde_json::Value>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct OrganizationRetention {
    pub organization: String,
    pub days: i64,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScheduledTaskResult {
    pub task: String,
    pub status: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScimList {
    pub schemas: Vec<String>,
    pub totalResults: i64,
    pub startIndex: i64,
    pub itemsPerPage: i64,
    pub Resources: Vec<serde_json::Value>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScimGroup {
    pub schemas: Vec<String>,
    pub id: String,
    pub displayName: String,
    pub members: Vec<ScimGroupMember>,
    pub meta: ScimMeta,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScimGroupMember {
    pub value: String,
    pub display: Option<String>,
    #[serde(rename = "type")]
    pub type_: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScimMeta {
    pub resourceType: String,
    pub created: Option<String>,
    pub lastModified: Option<String>,
    pub location: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScimServiceConfig {
    pub schemas: Vec<String>,
    pub patch: ScimCapability,
    pub bulk: ScimCapability,
    pub filter: ScimCapability,
    pub changePassword: ScimCapability,
    pub sort: ScimCapability,
    pub etag: ScimCapability,
    pub authenticationSchemes: Vec<ScimAuthScheme>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScimCapability {
    pub supported: bool,
    pub maxOperations: Option<i64>,
    pub maxPayloadSize: Option<i64>,
    pub maxResults: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScimAuthScheme {
    #[serde(rename = "type")]
    pub type_: String,
    pub name: String,
    pub description: String,
    pub primary: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScimUser {
    pub schemas: Vec<String>,
    pub id: String,
    pub userName: String,
    pub name: ScimName,
    pub emails: Vec<ScimEmail>,
    pub active: bool,
    pub groups: Vec<ScimRoleGroup>,
    pub meta: ScimMeta,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScimName {
    pub formatted: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScimEmail {
    pub value: String,
    pub primary: bool,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScimRoleGroup {
    pub value: String,
    pub display: String,
    #[serde(rename = "type")]
    pub type_: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TokenSummary {
    pub id: i64,
    pub name: String,
    pub scopes: String,
    pub actor: String,
    pub budget_requests: Option<i64>,
    pub budget_used: Option<i64>,
    pub budget_remaining: Option<i64>,
    pub require_approval: Option<bool>,
    pub last_used_at: Option<String>,
    pub last_used_ip: Option<String>,
    pub last_used_client: Option<String>,
    pub previous_expires_at: Option<String>,
    pub allowed_clients: Option<String>,
    pub allowed_ips: Option<String>,
    pub rate_limit_override: Option<i64>,
    pub expires_at: Option<String>,
    pub days_remaining: Option<i64>,
    pub days_since_used: i64,
    pub stale: bool,
    pub organization: Option<String>,
    pub application: Option<String>,
    pub environment: Option<String>,
    pub rate_limit_per_minute: i64,
    pub rate_limit_used: i64,
    pub rate_limit_remaining: i64,
    pub rate_limit_reset_seconds: i64,
    pub created_at: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TokenCreated {
    pub id: i64,
    pub name: String,
    pub scopes: Option<String>,
    pub actor: Option<String>,
    pub budget_requests: Option<i64>,
    pub require_approval: Option<bool>,
    pub expires_at: Option<String>,
    pub application: Option<String>,
    pub environment: Option<String>,
    pub organization: Option<String>,
    pub token: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct UsageReport {
    pub days: Option<i64>,
    pub records: Option<i64>,
    pub totals: Option<Vec<UsageTotal>>,
    pub cost_micros: Option<i64>,
    pub pricing: Option<Pricing>,
    pub applications: Option<Vec<serde_json::Value>>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct UsageTotal {
    pub kind: Option<String>,
    pub unit: Option<String>,
    pub quantity: Option<f64>,
    pub daily_average: Option<f64>,
    pub monthly_forecast: Option<f64>,
    pub price_micros: Option<i64>,
    pub cost_micros: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Pricing {
    pub api_micros_per_1k_requests: Option<i64>,
    pub compute_micros_per_replica_hour: Option<i64>,
    pub scheduler_micros_per_hour: Option<i64>,
    pub queue_micros_per_worker_hour: Option<i64>,
    pub database_micros_per_gib_hour: Option<i64>,
    pub cache_micros_per_mib_hour: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ApiUsageReport {
    pub days: Option<i64>,
    pub requests: Option<i64>,
    pub tokens_used: Option<i64>,
    pub price_micros_per_1k_requests: Option<i64>,
    pub cost_micros: Option<i64>,
    pub tokens: Option<Vec<ApiUsageToken>>,
    pub clients: Option<Vec<ApiUsageClient>>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ApiUsageToken {
    pub token_id: Option<i64>,
    pub token_name: Option<String>,
    pub actor: Option<String>,
    pub organization_id: Option<i64>,
    pub requests: Option<i64>,
    pub share: Option<f64>,
    pub cost_micros: Option<i64>,
    pub clients: Option<Vec<ApiUsageClient>>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ApiUsageClient {
    pub client: Option<String>,
    pub requests: Option<i64>,
    pub share: Option<f64>,
    pub cost_micros: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ApiUsagePoint {
    pub period_start: Option<String>,
    pub requests: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ApiUsageSpike {
    pub token_id: Option<i64>,
    pub token_name: Option<String>,
    pub actor: Option<String>,
    pub organization_id: Option<i64>,
    pub requests_24h: Option<i64>,
    pub baseline_daily: Option<f64>,
    pub factor: Option<f64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CurrentUsage {
    pub application: Option<String>,
    pub organization_id: Option<i64>,
    pub subject: Option<String>,
    pub kind: Option<String>,
    pub quantity: Option<f64>,
    pub unit: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentUsageReport {
    pub days: Option<i64>,
    pub environments: Option<Vec<EnvironmentUsage>>,
    pub compute_replica_seconds: Option<f64>,
    pub api_requests: Option<i64>,
    pub unattributed_api_requests: Option<i64>,
    pub unattributed_api_cost_micros: Option<i64>,
    pub cost_micros: Option<i64>,
    pub pricing: Option<Pricing>,
    pub compute_boundary: Option<String>,
    pub api_request_boundary: Option<String>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EnvironmentUsage {
    pub environment_id: Option<i64>,
    pub environment: Option<String>,
    pub application: Option<String>,
    pub organization_id: Option<i64>,
    pub compute_replica_seconds: Option<f64>,
    pub api_requests: Option<i64>,
    pub requests_share: Option<f64>,
    pub compute_cost_micros: Option<i64>,
    pub api_cost_micros: Option<i64>,
    pub cost_micros: Option<i64>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PreviewWebhook {
    pub status: String,
    pub preview_id: Option<i64>,
    pub environment: Option<String>,
    pub pull_request: Option<i64>,
    pub reason: Option<String>,
    pub repository: Option<String>,
    pub event: Option<String>,
    pub action: Option<String>,
}

#[derive(Debug)]
pub struct Error {
    pub status: u16,
    pub body: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Stratus API {}: {}", self.status, self.body)
    }
}

impl std::error::Error for Error {}

pub struct Client {
    base_url: String,
    token: String,
    http: reqwest::Client,
}

impl Client {
    /// `base_url` is the control-plane origin (no `/api` suffix required).
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            token: token.into(),
            http: reqwest::Client::new(),
        }
    }

    async fn request<T: serde::de::DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&serde_json::Value>,
    ) -> Result<T, Error> {
        let text = self.send(method, path, query, body).await?;
        serde_json::from_str(&text).map_err(|error| Error {
            status: 0,
            body: format!("could not decode the response: {error}"),
        })
    }

    async fn request_value(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, Error> {
        let text = self.send(method, path, query, body).await?;
        if text.is_empty() {
            return Ok(serde_json::Value::Null);
        }
        Ok(serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text)))
    }

    async fn send(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&serde_json::Value>,
    ) -> Result<String, Error> {
        let mut url = format!("{}/api{}", self.base_url, path);
        if !query.is_empty() {
            let encoded = query
                .iter()
                .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
                .collect::<Vec<_>>()
                .join("&");
            url.push('?');
            url.push_str(&encoded);
        }

        let mut request = self
            .http
            .request(method_of(method), url)
            .header("authorization", format!("Bearer {}", self.token))
            .header("accept", "application/json");
        if let Some(body) = body {
            request = request
                .header("content-type", "application/json")
                .body(serde_json::to_vec(body).expect("JSON body"));
        }

        let response = request.send().await.map_err(|error| Error {
            status: 0,
            body: error.to_string(),
        })?;
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        if !(200..300).contains(&status) {
            return Err(Error { status, body: text });
        }
        Ok(text)
    }

    /// List applications
    pub async fn list_applications(&self) -> Result<Vec<Application>, Error> {
        self.request("GET", &"/applications", &[], None).await
    }
    /// Create an application
    pub async fn create_application(&self, body: &serde_json::Value) -> Result<Application, Error> {
        self.request("POST", &"/applications", &[], Some(body)).await
    }
    /// Download the caller's applications as CSV
    pub async fn export_applications(&self) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/applications/export", &[], None).await
    }
    /// Import an application manifest as an app with resources, buckets, domains, and paused environments
    pub async fn import_application(&self, body: &serde_json::Value) -> Result<ApplicationImport, Error> {
        self.request("POST", &"/applications/import", &[], Some(body)).await
    }
    /// Dry-run an application import and report name conflicts
    pub async fn preview_application_import(&self, body: &serde_json::Value) -> Result<ImportPreview, Error> {
        self.request("POST", &"/applications/import/preview", &[], Some(body))
            .await
    }
    /// Update repository, branch, runtime, or deployment notifications
    pub async fn update_application(&self, application: &str, body: &serde_json::Value) -> Result<Application, Error> {
        self.request("PATCH", &format!("/applications/{application}"), &[], Some(body))
            .await
    }
    /// Download an application's audit timeline as CSV
    pub async fn export_application_activity(&self, application: &str) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/applications/{application}/activity.csv"), &[], None)
            .await
    }
    /// List object storage buckets for an application
    pub async fn list_buckets(&self, application: &str) -> Result<Vec<Bucket>, Error> {
        self.request("GET", &format!("/applications/{application}/buckets"), &[], None)
            .await
    }
    /// Attach an external S3-compatible bucket
    pub async fn create_bucket(&self, application: &str, body: &serde_json::Value) -> Result<Bucket, Error> {
        self.request("POST", &format!("/applications/{application}/buckets"), &[], Some(body))
            .await
    }
    /// Download an application's attached buckets as CSV
    pub async fn export_buckets(&self, application: &str) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/applications/{application}/buckets/export"), &[], None)
            .await
    }
    /// Show the deterministic build plan for an application
    pub async fn get_build_plan(&self, application: &str, query: &[(&str, &str)]) -> Result<BuildPlan, Error> {
        self.request("GET", &format!("/applications/{application}/build-plan"), query, None)
            .await
    }
    /// List managed caches for an application
    pub async fn list_caches(&self, application: &str) -> Result<Vec<ManagedResource>, Error> {
        self.request("GET", &format!("/applications/{application}/caches"), &[], None)
            .await
    }
    /// Create a managed cache
    pub async fn create_cache(&self, application: &str, body: &serde_json::Value) -> Result<ManagedResource, Error> {
        self.request("POST", &format!("/applications/{application}/caches"), &[], Some(body))
            .await
    }
    /// List managed databases for an application
    pub async fn list_databases(&self, application: &str) -> Result<Vec<ManagedResource>, Error> {
        self.request("GET", &format!("/applications/{application}/databases"), &[], None)
            .await
    }
    /// Create a managed database
    pub async fn create_database(&self, application: &str, body: &serde_json::Value) -> Result<ManagedResource, Error> {
        self.request(
            "POST",
            &format!("/applications/{application}/databases"),
            &[],
            Some(body),
        )
        .await
    }
    /// Copy an application's config and environments (paused; no resources)
    pub async fn duplicate_application(
        &self,
        application: &str,
        body: &serde_json::Value,
    ) -> Result<ApplicationImport, Error> {
        self.request(
            "POST",
            &format!("/applications/{application}/duplicate"),
            &[],
            Some(body),
        )
        .await
    }
    /// List environments for an application
    pub async fn list_environments(&self, application: &str) -> Result<Vec<Environment>, Error> {
        self.request("GET", &format!("/applications/{application}/environments"), &[], None)
            .await
    }
    /// Create an environment
    pub async fn create_environment(&self, application: &str, body: &serde_json::Value) -> Result<Environment, Error> {
        self.request(
            "POST",
            &format!("/applications/{application}/environments"),
            &[],
            Some(body),
        )
        .await
    }
    /// Download one application's environments as CSV
    pub async fn export_environments(&self, application: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/applications/{application}/environments/export"),
            &[],
            None,
        )
        .await
    }
    /// Export a portable application manifest
    pub async fn export_application(
        &self,
        application: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request("GET", &format!("/applications/{application}/export"), query, None)
            .await
    }
    /// Ship the application's new container log lines to its drain URL now
    pub async fn run_log_drain(&self, application: &str) -> Result<LogDrainRun, Error> {
        self.request("POST", &format!("/applications/{application}/log-drain/run"), &[], None)
            .await
    }
    /// List explicit application members
    pub async fn list_application_members(&self, application: &str) -> Result<Vec<ApplicationMemberSummary>, Error> {
        self.request("GET", &format!("/applications/{application}/members"), &[], None)
            .await
    }
    /// Add or update an application member
    pub async fn set_application_member(
        &self,
        application: &str,
        body: &serde_json::Value,
    ) -> Result<ApplicationMemberSet, Error> {
        self.request("POST", &format!("/applications/{application}/members"), &[], Some(body))
            .await
    }
    /// Remove an application member
    pub async fn remove_application_member(&self, application: &str, member: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "DELETE",
            &format!("/applications/{application}/members/{member}"),
            &[],
            None,
        )
        .await
    }
    /// List notification deliveries
    pub async fn list_notification_deliveries(
        &self,
        application: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<NotificationDeliveryRecord>, Error> {
        self.request(
            "GET",
            &format!("/applications/{application}/notifications"),
            query,
            None,
        )
        .await
    }
    /// Export the filtered notification delivery log as CSV
    pub async fn export_notification_deliveries(
        &self,
        application: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/applications/{application}/notifications/export"),
            query,
            None,
        )
        .await
    }
    /// Send a test webhook/email for the application's notification settings
    pub async fn test_notification(&self, application: &str) -> Result<NotificationTest, Error> {
        self.request(
            "POST",
            &format!("/applications/{application}/notifications/test"),
            &[],
            None,
        )
        .await
    }
    /// Usage and deployment summary
    pub async fn get_application_overview(&self, application: &str) -> Result<ApplicationOverview, Error> {
        self.request("GET", &format!("/applications/{application}/overview"), &[], None)
            .await
    }
    /// List pull-request previews for an application
    pub async fn list_previews(&self, application: &str) -> Result<Vec<Preview>, Error> {
        self.request("GET", &format!("/applications/{application}/previews"), &[], None)
            .await
    }
    /// Create or update a pull-request preview
    pub async fn create_preview(&self, application: &str, body: &serde_json::Value) -> Result<Preview, Error> {
        self.request(
            "POST",
            &format!("/applications/{application}/previews"),
            &[],
            Some(body),
        )
        .await
    }
    /// List queue workers for an application
    pub async fn list_queues(&self, application: &str) -> Result<Vec<ManagedResource>, Error> {
        self.request("GET", &format!("/applications/{application}/queues"), &[], None)
            .await
    }
    /// Create a queue worker
    pub async fn create_queue(&self, application: &str, body: &serde_json::Value) -> Result<ManagedResource, Error> {
        self.request("POST", &format!("/applications/{application}/queues"), &[], Some(body))
            .await
    }
    /// Attach or skip a managed resource in preview environments
    pub async fn set_resource_preview(
        &self,
        application: &str,
        kind: &str,
        name: &str,
        body: &serde_json::Value,
    ) -> Result<ManagedResource, Error> {
        self.request(
            "POST",
            &format!("/applications/{application}/resources/{kind}/{name}/preview"),
            &[],
            Some(body),
        )
        .await
    }
    /// Send a sample route alert to the application's notification channels
    pub async fn test_route_alert(&self, application: &str) -> Result<NotificationTest, Error> {
        self.request(
            "POST",
            &format!("/applications/{application}/route-alerts/test"),
            &[],
            None,
        )
        .await
    }
    /// List decision requests
    pub async fn list_approvals(&self, query: &[(&str, &str)]) -> Result<Vec<Approval>, Error> {
        self.request("GET", &"/approvals", query, None).await
    }
    /// Approve or reject several pending approvals in one call
    pub async fn bulk_decide_approvals(&self, body: &serde_json::Value) -> Result<BulkDecisionResult, Error> {
        self.request("POST", &"/approvals/bulk", &[], Some(body)).await
    }
    /// Show an approval, its digest, expiry, and signed link
    pub async fn get_approval(&self, approval: &str) -> Result<serde_json::Value, Error> {
        self.request("GET", &format!("/approvals/{approval}"), &[], None).await
    }
    /// Request changes; closes the deployment
    pub async fn amend_approval(&self, approval: &str, body: &serde_json::Value) -> Result<Approval, Error> {
        self.request("POST", &format!("/approvals/{approval}/amend"), &[], Some(body))
            .await
    }
    /// Approve a deployment or action request
    pub async fn approve_approval(&self, approval: &str) -> Result<Approval, Error> {
        self.request("POST", &format!("/approvals/{approval}/approve"), &[], None)
            .await
    }
    /// Ask the requester a question; the approval stays pending
    pub async fn ask_approval(&self, approval: &str, body: &serde_json::Value) -> Result<Approval, Error> {
        self.request("POST", &format!("/approvals/{approval}/ask"), &[], Some(body))
            .await
    }
    /// Reject a deployment or action request
    pub async fn reject_approval(&self, approval: &str) -> Result<Approval, Error> {
        self.request("POST", &format!("/approvals/{approval}/reject"), &[], None)
            .await
    }
    /// List audit events
    pub async fn list_audit_logs(&self, query: &[(&str, &str)]) -> Result<Vec<AuditLogRecord>, Error> {
        self.request("GET", &"/audit-logs", query, None).await
    }
    /// Hash and store the audit rows since the newest integrity checkpoint
    pub async fn checkpoint_audit_logs(&self) -> Result<AuditCheckpointResult, Error> {
        self.request("POST", &"/audit-logs/checkpoint", &[], None).await
    }
    /// Download filtered audit events as CSV
    pub async fn export_audit_logs(&self, query: &[(&str, &str)]) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/audit-logs/export", query, None).await
    }
    /// List or delete audit events older than N days
    pub async fn prune_audit_logs(&self, body: &serde_json::Value) -> Result<AuditPrune, Error> {
        self.request("POST", &"/audit-logs/prune", &[], Some(body)).await
    }
    /// Recompute the newest audit checkpoint and report whether it matches
    pub async fn verify_audit_logs(&self) -> Result<AuditVerifyResult, Error> {
        self.request("GET", &"/audit-logs/verify", &[], None).await
    }
    /// Email organizations whose databases have failed or stale backups
    pub async fn send_backup_alerts(&self) -> Result<SentCount, Error> {
        self.request("POST", &"/backups/alert", &[], None).await
    }
    /// Show an attached bucket
    pub async fn get_bucket(&self, bucket: &str) -> Result<Bucket, Error> {
        self.request("GET", &format!("/buckets/{bucket}"), &[], None).await
    }
    /// Detach a bucket
    pub async fn delete_bucket(&self, bucket: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/buckets/{bucket}"), &[], None)
            .await
    }
    /// Update bucket settings or rotate credentials
    pub async fn update_bucket(&self, bucket: &str, body: &serde_json::Value) -> Result<Bucket, Error> {
        self.request("PATCH", &format!("/buckets/{bucket}"), &[], Some(body))
            .await
    }
    /// Download a bucket's audit timeline as CSV
    pub async fn export_bucket_activity(&self, bucket: &str) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/buckets/{bucket}/activity.csv"), &[], None)
            .await
    }
    /// List objects in an attached bucket
    pub async fn list_bucket_objects(&self, bucket: &str, query: &[(&str, &str)]) -> Result<BucketObjects, Error> {
        self.request("GET", &format!("/buckets/{bucket}/objects"), query, None)
            .await
    }
    /// Upload a text object
    pub async fn put_bucket_object(&self, bucket: &str, body: &serde_json::Value) -> Result<BucketUpload, Error> {
        self.request("PUT", &format!("/buckets/{bucket}/objects"), &[], Some(body))
            .await
    }
    /// Delete an object
    pub async fn delete_bucket_object(&self, bucket: &str, query: &[(&str, &str)]) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/buckets/{bucket}/objects"), query, None)
            .await
    }
    /// Copy or move an object to another key
    pub async fn copy_bucket_object(&self, bucket: &str, body: &serde_json::Value) -> Result<BucketCopy, Error> {
        self.request("POST", &format!("/buckets/{bucket}/objects/copy"), &[], Some(body))
            .await
    }
    /// Delete every object under a prefix
    pub async fn delete_bucket_prefix(
        &self,
        bucket: &str,
        body: &serde_json::Value,
    ) -> Result<BucketPrefixDelete, Error> {
        self.request(
            "POST",
            &format!("/buckets/{bucket}/objects/delete-prefix"),
            &[],
            Some(body),
        )
        .await
    }
    /// Download an object from an attached bucket
    pub async fn download_bucket_object(
        &self,
        bucket: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/buckets/{bucket}/objects/download"), query, None)
            .await
    }
    /// Create a presigned download URL for a bucket object
    pub async fn presign_bucket_object(&self, bucket: &str, query: &[(&str, &str)]) -> Result<BucketPresign, Error> {
        self.request("GET", &format!("/buckets/{bucket}/objects/presign"), query, None)
            .await
    }
    /// Create a presigned PUT URL for uploading a bucket object
    pub async fn presign_bucket_upload(&self, bucket: &str, query: &[(&str, &str)]) -> Result<BucketPresign, Error> {
        self.request("GET", &format!("/buckets/{bucket}/objects/presign-upload"), query, None)
            .await
    }
    /// Return a UTF-8 text preview (up to 64 KiB)
    pub async fn preview_bucket_object(&self, bucket: &str, query: &[(&str, &str)]) -> Result<BucketPreview, Error> {
        self.request("GET", &format!("/buckets/{bucket}/objects/preview"), query, None)
            .await
    }
    /// Upload binary object bytes (25 MB limit)
    pub async fn put_bucket_object_raw(
        &self,
        bucket: &str,
        query: &[(&str, &str)],
        body: &serde_json::Value,
    ) -> Result<BucketRawUpload, Error> {
        self.request("PUT", &format!("/buckets/{bucket}/objects/raw"), query, Some(body))
            .await
    }
    /// Record a stat sample for every cache now
    pub async fn sample_cache_stats(&self) -> Result<CacheSample, Error> {
        self.request("POST", &"/caches/history/sample", &[], None).await
    }
    /// Show one managed cache
    pub async fn get_cache(&self, cache: &str) -> Result<ManagedResource, Error> {
        self.request("GET", &format!("/caches/{cache}"), &[], None).await
    }
    /// Update a cache's size or eviction policy
    pub async fn update_cache(&self, cache: &str, body: &serde_json::Value) -> Result<ManagedResource, Error> {
        self.request("PATCH", &format!("/caches/{cache}"), &[], Some(body))
            .await
    }
    /// Delete a managed cache
    pub async fn delete_cache(&self, cache: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/caches/{cache}"), &[], None)
            .await
    }
    /// Download a cache's audit timeline as CSV
    pub async fn export_cache_activity(&self, cache: &str) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/caches/{cache}/activity.csv"), &[], None)
            .await
    }
    /// Grow a cache when three samples stay at or above 90% of its size
    pub async fn auto_upsize_cache(&self, cache: &str, body: &serde_json::Value) -> Result<CacheUpsize, Error> {
        self.request("POST", &format!("/caches/{cache}/auto-upsize"), &[], Some(body))
            .await
    }
    /// Delete all keys in a cache
    pub async fn flush_cache(&self, cache: &str) -> Result<CacheFlush, Error> {
        self.request("POST", &format!("/caches/{cache}/flush"), &[], None).await
    }
    /// Sampled memory/key/client history for a cache
    pub async fn get_cache_history(&self, cache: &str, query: &[(&str, &str)]) -> Result<CacheHistory, Error> {
        self.request("GET", &format!("/caches/{cache}/history"), query, None)
            .await
    }
    /// Scan keys with their type and TTL
    pub async fn list_cache_keys(&self, cache: &str, query: &[(&str, &str)]) -> Result<CacheKeys, Error> {
        self.request("GET", &format!("/caches/{cache}/keys"), query, None).await
    }
    /// Delete one key
    pub async fn delete_cache_key(&self, cache: &str, query: &[(&str, &str)]) -> Result<CacheKeyDelete, Error> {
        self.request("DELETE", &format!("/caches/{cache}/keys"), query, None)
            .await
    }
    /// Delete up to a limit of keys matching a glob pattern
    pub async fn delete_cache_pattern(
        &self,
        cache: &str,
        body: &serde_json::Value,
    ) -> Result<CachePatternDelete, Error> {
        self.request("POST", &format!("/caches/{cache}/keys/delete-pattern"), &[], Some(body))
            .await
    }
    /// Download cached keys matching a pattern as CSV
    pub async fn export_cache_keys(&self, cache: &str, query: &[(&str, &str)]) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/caches/{cache}/keys/export"), query, None)
            .await
    }
    /// Show a key's type, TTL, and value preview
    pub async fn get_cache_key(&self, cache: &str, query: &[(&str, &str)]) -> Result<CacheValue, Error> {
        self.request("GET", &format!("/caches/{cache}/keys/value"), query, None)
            .await
    }
    /// Stop a managed cache while keeping its volume
    pub async fn pause_cache(&self, cache: &str) -> Result<ManagedResource, Error> {
        self.request("POST", &format!("/caches/{cache}/pause"), &[], None).await
    }
    /// Restart a cache's pods
    pub async fn restart_cache(&self, cache: &str) -> Result<CacheRestart, Error> {
        self.request("POST", &format!("/caches/{cache}/restart"), &[], None)
            .await
    }
    /// Start a paused cache
    pub async fn resume_cache(&self, cache: &str) -> Result<ManagedResource, Error> {
        self.request("POST", &format!("/caches/{cache}/resume"), &[], None)
            .await
    }
    /// Live memory, key, client, and hit statistics
    pub async fn get_cache_stats(&self, cache: &str) -> Result<CacheStats, Error> {
        self.request("GET", &format!("/caches/{cache}/stats"), &[], None).await
    }
    /// Email/webhook owners about certificates close to expiry
    pub async fn send_certificate_alerts(&self, query: &[(&str, &str)]) -> Result<CertificateAlerts, Error> {
        self.request("POST", &"/certificates/alerts", query, None).await
    }
    /// Download routed hosts' certificate state as CSV
    pub async fn export_certificates(&self) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/certificates/export", &[], None).await
    }
    /// List registered clusters
    pub async fn list_clusters(&self) -> Result<serde_json::Value, Error> {
        self.request("GET", &"/clusters", &[], None).await
    }
    /// Register a cluster from a kubeconfig
    pub async fn create_cluster(&self, body: &serde_json::Value) -> Result<Cluster, Error> {
        self.request("POST", &"/clusters", &[], Some(body)).await
    }
    /// Remove a registered cluster
    pub async fn delete_cluster(&self, cluster: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/clusters/{cluster}"), &[], None)
            .await
    }
    /// Check a registered cluster
    pub async fn cluster_health(&self, cluster: &str) -> Result<serde_json::Value, Error> {
        self.request("GET", &format!("/clusters/{cluster}/health"), &[], None)
            .await
    }
    /// Show one managed database
    pub async fn get_database(&self, database: &str) -> Result<ManagedResource, Error> {
        self.request("GET", &format!("/databases/{database}"), &[], None).await
    }
    /// Update a database's storage, extensions, or backup retention
    pub async fn update_database(&self, database: &str, body: &serde_json::Value) -> Result<ManagedResource, Error> {
        self.request("PATCH", &format!("/databases/{database}"), &[], Some(body))
            .await
    }
    /// Delete a managed database
    pub async fn delete_database(&self, database: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/databases/{database}"), &[], None)
            .await
    }
    /// List active queries with state, wait event, and duration
    pub async fn list_database_activity(&self, database: &str) -> Result<Vec<DatabaseActivity>, Error> {
        self.request("GET", &format!("/databases/{database}/activity"), &[], None)
            .await
    }
    /// Download a database's audit timeline as CSV
    pub async fn export_database_activity(&self, database: &str) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/databases/{database}/activity.csv"), &[], None)
            .await
    }
    /// Terminate one active backend in this database
    pub async fn terminate_database_query(
        &self,
        database: &str,
        pid: &str,
        body: &serde_json::Value,
    ) -> Result<DatabaseTerminate, Error> {
        self.request(
            "POST",
            &format!("/databases/{database}/activity/{pid}/terminate"),
            &[],
            Some(body),
        )
        .await
    }
    /// List backups for a managed database
    pub async fn list_backups(&self, database: &str) -> Result<Vec<Backup>, Error> {
        self.request("GET", &format!("/databases/{database}/backups"), &[], None)
            .await
    }
    /// Start an on-demand backup
    pub async fn create_backup(&self, database: &str) -> Result<serde_json::Value, Error> {
        self.request("POST", &format!("/databases/{database}/backups"), &[], None)
            .await
    }
    /// Apply the database's backup retention now
    pub async fn cleanup_backups(&self, database: &str) -> Result<BackupCleanup, Error> {
        self.request("POST", &format!("/databases/{database}/backups/cleanup"), &[], None)
            .await
    }
    /// Download a database's backups as CSV
    pub async fn export_backups(&self, database: &str) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/databases/{database}/backups/export"), &[], None)
            .await
    }
    /// Show the database's automatic backup schedule
    pub async fn get_backup_schedule(&self, database: &str) -> Result<BackupSchedule, Error> {
        self.request("GET", &format!("/databases/{database}/backups/schedule"), &[], None)
            .await
    }
    /// Delete a backup Job
    pub async fn delete_backup(&self, database: &str, backup: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/databases/{database}/backups/{backup}"), &[], None)
            .await
    }
    /// Create a new managed database and restore a finished backup into it
    pub async fn clone_database_from_backup(
        &self,
        database: &str,
        backup: &str,
        body: &serde_json::Value,
    ) -> Result<BackupClone, Error> {
        self.request(
            "POST",
            &format!("/databases/{database}/backups/{backup}/clone"),
            &[],
            Some(body),
        )
        .await
    }
    /// Download a backup file
    pub async fn download_backup(&self, database: &str, backup: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/databases/{database}/backups/{backup}/download"),
            &[],
            None,
        )
        .await
    }
    /// Restore a backup
    pub async fn restore_backup(
        &self,
        database: &str,
        backup: &str,
        body: &serde_json::Value,
    ) -> Result<BackupRestore, Error> {
        self.request(
            "POST",
            &format!("/databases/{database}/backups/{backup}/restore"),
            &[],
            Some(body),
        )
        .await
    }
    /// Copy a finished backup dump to an attached S3 bucket
    pub async fn upload_backup(
        &self,
        database: &str,
        backup: &str,
        body: &serde_json::Value,
    ) -> Result<BackupUpload, Error> {
        self.request(
            "POST",
            &format!("/databases/{database}/backups/{backup}/upload"),
            &[],
            Some(body),
        )
        .await
    }
    /// Restore a backup into a scratch database and verify it
    pub async fn verify_backup(&self, database: &str, backup: &str) -> Result<BackupVerify, Error> {
        self.request(
            "POST",
            &format!("/databases/{database}/backups/{backup}/verify"),
            &[],
            None,
        )
        .await
    }
    /// List installed PostgreSQL extensions and versions
    pub async fn list_database_extensions(&self, database: &str) -> Result<Vec<DatabaseExtension>, Error> {
        self.request("GET", &format!("/databases/{database}/extensions"), &[], None)
            .await
    }
    /// Run VACUUM (ANALYZE) or ANALYZE on a database or table
    pub async fn run_database_maintenance(
        &self,
        database: &str,
        body: &serde_json::Value,
    ) -> Result<DatabaseMaintenanceResult, Error> {
        self.request("POST", &format!("/databases/{database}/maintenance"), &[], Some(body))
            .await
    }
    /// List allowlisted PostgreSQL settings with current values
    pub async fn list_database_parameters(&self, database: &str) -> Result<DatabaseParameters, Error> {
        self.request("GET", &format!("/databases/{database}/parameters"), &[], None)
            .await
    }
    /// Recent parameter changes recorded for a database
    pub async fn database_parameter_history(
        &self,
        database: &str,
        query: &[(&str, &str)],
    ) -> Result<DatabaseParameterHistory, Error> {
        self.request("GET", &format!("/databases/{database}/parameters/history"), query, None)
            .await
    }
    /// Apply an allowlisted PostgreSQL setting with ALTER SYSTEM and reload
    pub async fn set_database_parameter(
        &self,
        database: &str,
        name: &str,
        body: &serde_json::Value,
    ) -> Result<DatabaseParameters, Error> {
        self.request(
            "PUT",
            &format!("/databases/{database}/parameters/{name}"),
            &[],
            Some(body),
        )
        .await
    }
    /// Stop a managed database while keeping its data
    pub async fn pause_database(&self, database: &str) -> Result<ManagedResource, Error> {
        self.request("POST", &format!("/databases/{database}/pause"), &[], None)
            .await
    }
    /// Promote a read replica to primary
    pub async fn promote_database_replica(
        &self,
        database: &str,
        body: &serde_json::Value,
    ) -> Result<DatabasePromote, Error> {
        self.request(
            "POST",
            &format!("/databases/{database}/promote-replica"),
            &[],
            Some(body),
        )
        .await
    }
    /// Restart a managed database's pods
    pub async fn restart_database(&self, database: &str) -> Result<DatabaseRestart, Error> {
        self.request("POST", &format!("/databases/{database}/restart"), &[], None)
            .await
    }
    /// Recover a copy of the database as of an RFC3339 time from the WAL archive
    pub async fn restore_database_to_time(
        &self,
        database: &str,
        body: &serde_json::Value,
    ) -> Result<DatabaseRestore, Error> {
        self.request(
            "POST",
            &format!("/databases/{database}/restore-to-time"),
            &[],
            Some(body),
        )
        .await
    }
    /// Start a paused database
    pub async fn resume_database(&self, database: &str) -> Result<ManagedResource, Error> {
        self.request("POST", &format!("/databases/{database}/resume"), &[], None)
            .await
    }
    /// Top statements by total execution time from pg_stat_statements
    pub async fn list_slow_queries(&self, database: &str, query: &[(&str, &str)]) -> Result<SlowQueries, Error> {
        self.request("GET", &format!("/databases/{database}/slow-queries"), query, None)
            .await
    }
    /// Download the slow-query report as CSV
    pub async fn export_slow_queries(
        &self,
        database: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/databases/{database}/slow-queries/export"),
            query,
            None,
        )
        .await
    }
    /// Clear pg_stat_statements for a managed database
    pub async fn reset_slow_queries(&self, database: &str, body: &serde_json::Value) -> Result<DatabaseReset, Error> {
        self.request(
            "POST",
            &format!("/databases/{database}/slow-queries/reset"),
            &[],
            Some(body),
        )
        .await
    }
    /// Size, connections, tables, cache hit ratio, uptime, and replicas
    pub async fn get_database_stats(&self, database: &str) -> Result<DatabaseStats, Error> {
        self.request("GET", &format!("/databases/{database}/stats"), &[], None)
            .await
    }
    /// List user tables with row counts and total sizes
    pub async fn list_database_tables(&self, database: &str) -> Result<Vec<DatabaseTable>, Error> {
        self.request("GET", &format!("/databases/{database}/tables"), &[], None)
            .await
    }
    /// List extra database users and their connection URLs
    pub async fn list_database_users(&self, database: &str) -> Result<Vec<DatabaseUser>, Error> {
        self.request("GET", &format!("/databases/{database}/users"), &[], None)
            .await
    }
    /// Create a read-only or read-write database user
    pub async fn create_database_user(&self, database: &str, body: &serde_json::Value) -> Result<DatabaseUser, Error> {
        self.request("POST", &format!("/databases/{database}/users"), &[], Some(body))
            .await
    }
    /// Drop a database user and its credentials
    pub async fn delete_database_user(&self, database: &str, user: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/databases/{database}/users/{user}"), &[], None)
            .await
    }
    /// Rotate a database user's password and update its Secret
    pub async fn rotate_database_user(&self, database: &str, user: &str) -> Result<DatabaseUser, Error> {
        self.request("POST", &format!("/databases/{database}/users/{user}/rotate"), &[], None)
            .await
    }
    /// Recent deployments across applications (platform admin)
    pub async fn list_fleet_deployments(&self, query: &[(&str, &str)]) -> Result<Vec<Deployment>, Error> {
        self.request("GET", &"/deployments", query, None).await
    }
    /// Compare two deployments' image, digest, commit, and environment
    pub async fn compare_deployments(&self, query: &[(&str, &str)]) -> Result<DeploymentCompare, Error> {
        self.request("GET", &"/deployments/compare", query, None).await
    }
    /// Delete terminal deployment history older than the retention window
    pub async fn prune_deployments(&self, body: &serde_json::Value) -> Result<DeploymentPrune, Error> {
        self.request("POST", &"/deployments/prune", &[], Some(body)).await
    }
    /// Show a deployment
    pub async fn get_deployment(&self, deployment: &str) -> Result<Deployment, Error> {
        self.request("GET", &format!("/deployments/{deployment}"), &[], None)
            .await
    }
    /// Release a deployment that is awaiting approval
    pub async fn approve_deployment(&self, deployment: &str) -> Result<DeployAccepted, Error> {
        self.request("POST", &format!("/deployments/{deployment}/approve"), &[], None)
            .await
    }
    /// Cancel a queued or running deployment
    pub async fn cancel_deployment(&self, deployment: &str) -> Result<DeployAccepted, Error> {
        self.request("POST", &format!("/deployments/{deployment}/cancel"), &[], None)
            .await
    }
    /// Read build logs for a deployment
    pub async fn get_deployment_logs(&self, deployment: &str) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/deployments/{deployment}/logs"), &[], None)
            .await
    }
    /// Search a deployment's stored build logs
    pub async fn search_deployment_logs(
        &self,
        deployment: &str,
        query: &[(&str, &str)],
    ) -> Result<DeploymentLogSearch, Error> {
        self.request("GET", &format!("/deployments/{deployment}/logs/search"), query, None)
            .await
    }
    /// Reject a deployment that is awaiting approval
    pub async fn reject_deployment(&self, deployment: &str) -> Result<DeployAccepted, Error> {
        self.request("POST", &format!("/deployments/{deployment}/reject"), &[], None)
            .await
    }
    /// Retry a deployment using its stored image
    pub async fn retry_deployment(&self, deployment: &str) -> Result<DeployAccepted, Error> {
        self.request("POST", &format!("/deployments/{deployment}/retry"), &[], None)
            .await
    }
    /// Remove a custom domain
    pub async fn delete_domain(&self, domain: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/domains/{domain}"), &[], None)
            .await
    }
    /// Show the certificate issued for a custom domain
    pub async fn get_domain_certificate(&self, domain: &str) -> Result<DomainCertificate, Error> {
        self.request("GET", &format!("/domains/{domain}/certificate"), &[], None)
            .await
    }
    /// Issue or renew a certificate for a custom domain
    pub async fn issue_domain_certificate(&self, domain: &str) -> Result<DomainCertificate, Error> {
        self.request("POST", &format!("/domains/{domain}/certificate"), &[], None)
            .await
    }
    /// Check DNS resolution for a custom domain
    pub async fn verify_domain(&self, domain: &str) -> Result<Domain, Error> {
        self.request("POST", &format!("/domains/{domain}/verify"), &[], None)
            .await
    }
    /// Record readiness samples for every environment now
    pub async fn sample_environment_health(&self) -> Result<HealthSample, Error> {
        self.request("POST", &"/environments/health/sample", &[], None).await
    }
    /// Delete an environment and its Kubernetes objects
    pub async fn delete_environment(&self, environment: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/environments/{environment}"), &[], None)
            .await
    }
    /// Update an environment
    pub async fn update_environment(&self, environment: &str, body: &serde_json::Value) -> Result<Environment, Error> {
        self.request("PATCH", &format!("/environments/{environment}"), &[], Some(body))
            .await
    }
    /// Download an environment's audit timeline as CSV
    pub async fn export_environment_activity(&self, environment: &str) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/environments/{environment}/activity.csv"), &[], None)
            .await
    }
    /// Show the canary image, readiness, and error-rate analysis
    pub async fn get_canary(&self, environment: &str) -> Result<CanarySummary, Error> {
        self.request("GET", &format!("/environments/{environment}/canary"), &[], None)
            .await
    }
    /// Start a canary Deployment with a candidate image
    pub async fn start_canary(&self, environment: &str, body: &serde_json::Value) -> Result<CanaryStartResult, Error> {
        self.request("POST", &format!("/environments/{environment}/canary"), &[], Some(body))
            .await
    }
    /// Discard the canary Deployment
    pub async fn abort_canary(&self, environment: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/environments/{environment}/canary"), &[], None)
            .await
    }
    /// Promote the canary image to the environment
    pub async fn promote_canary(&self, environment: &str) -> Result<CanaryPromoted, Error> {
        self.request(
            "POST",
            &format!("/environments/{environment}/canary/promote"),
            &[],
            None,
        )
        .await
    }
    /// Clone an environment
    pub async fn clone_environment(&self, environment: &str, body: &serde_json::Value) -> Result<Environment, Error> {
        self.request("POST", &format!("/environments/{environment}/clone"), &[], Some(body))
            .await
    }
    /// List recent one-off command Jobs
    pub async fn list_commands(&self, environment: &str) -> Result<Vec<Command>, Error> {
        self.request("GET", &format!("/environments/{environment}/commands"), &[], None)
            .await
    }
    /// Run a one-off shell command in the environment image
    pub async fn run_command(&self, environment: &str, body: &serde_json::Value) -> Result<CommandQueued, Error> {
        self.request(
            "POST",
            &format!("/environments/{environment}/commands"),
            &[],
            Some(body),
        )
        .await
    }
    /// Delete a one-off command Job
    pub async fn delete_command(&self, environment: &str, name: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "DELETE",
            &format!("/environments/{environment}/commands/{name}"),
            &[],
            None,
        )
        .await
    }
    /// Logs for a one-off command Job
    pub async fn command_logs(&self, environment: &str, name: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/environments/{environment}/commands/{name}/logs"),
            &[],
            None,
        )
        .await
    }
    /// Trigger a deployment
    pub async fn deploy_environment(
        &self,
        environment: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, Error> {
        self.request("POST", &format!("/environments/{environment}/deploy"), &[], Some(body))
            .await
    }
    /// Show an environment's public deploy hook
    pub async fn get_deploy_hook(&self, environment: &str) -> Result<DeployHook, Error> {
        self.request("GET", &format!("/environments/{environment}/deploy-hook"), &[], None)
            .await
    }
    /// Create or replace an environment's deploy hook
    pub async fn rotate_deploy_hook(&self, environment: &str) -> Result<DeployHook, Error> {
        self.request("POST", &format!("/environments/{environment}/deploy-hook"), &[], None)
            .await
    }
    /// Delete an environment's deploy hook
    pub async fn revoke_deploy_hook(&self, environment: &str) -> Result<DeployHook, Error> {
        self.request("DELETE", &format!("/environments/{environment}/deploy-hook"), &[], None)
            .await
    }
    /// List deployments for an environment
    pub async fn list_deployments(&self, environment: &str) -> Result<Vec<Deployment>, Error> {
        self.request("GET", &format!("/environments/{environment}/deployments"), &[], None)
            .await
    }
    /// Trigger a deployment
    pub async fn create_deployment(&self, environment: &str) -> Result<Deployment, Error> {
        self.request("POST", &format!("/environments/{environment}/deployments"), &[], None)
            .await
    }
    /// Summarize deployment durations for an environment
    pub async fn deployment_durations(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<DeploymentDurations, Error> {
        self.request(
            "GET",
            &format!("/environments/{environment}/deployments/durations"),
            query,
            None,
        )
        .await
    }
    /// Download per-deployment durations as CSV
    pub async fn export_deployment_durations(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/environments/{environment}/deployments/durations/export"),
            query,
            None,
        )
        .await
    }
    /// Download an environment's deployment history as CSV
    pub async fn export_deployments(&self, environment: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/environments/{environment}/deployments/export"),
            &[],
            None,
        )
        .await
    }
    /// Check an environment's configuration against its runtime's doctor rules and show the effective runtime summary
    pub async fn environment_doctor(&self, environment: &str) -> Result<EnvironmentDoctor, Error> {
        self.request("GET", &format!("/environments/{environment}/doctor"), &[], None)
            .await
    }
    /// List custom domains
    pub async fn list_domains(&self, environment: &str) -> Result<Vec<Domain>, Error> {
        self.request("GET", &format!("/environments/{environment}/domains"), &[], None)
            .await
    }
    /// Attach a custom domain
    pub async fn create_domain(&self, environment: &str, body: &serde_json::Value) -> Result<Domain, Error> {
        self.request("POST", &format!("/environments/{environment}/domains"), &[], Some(body))
            .await
    }
    /// Recent Kubernetes events for an environment
    pub async fn environment_events(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<EnvironmentEvent>, Error> {
        self.request("GET", &format!("/environments/{environment}/events"), query, None)
            .await
    }
    /// Download Kubernetes events for an environment as CSV
    pub async fn export_environment_events(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/environments/{environment}/events/export"),
            query,
            None,
        )
        .await
    }
    /// List failed queue jobs from the environment database
    pub async fn list_failed_jobs(&self, environment: &str, query: &[(&str, &str)]) -> Result<FailedJobs, Error> {
        self.request("GET", &format!("/environments/{environment}/failed-jobs"), query, None)
            .await
    }
    /// Retry the oldest failed jobs in an environment
    pub async fn retry_all_failed_jobs(
        &self,
        environment: &str,
        body: &serde_json::Value,
    ) -> Result<FailedJobRetryAll, Error> {
        self.request(
            "POST",
            &format!("/environments/{environment}/failed-jobs/retry-all"),
            &[],
            Some(body),
        )
        .await
    }
    /// Delete a failed job without retrying it
    pub async fn forget_failed_job(
        &self,
        environment: &str,
        job: &str,
        body: &serde_json::Value,
    ) -> Result<FailedJobForget, Error> {
        self.request(
            "POST",
            &format!("/environments/{environment}/failed-jobs/{job}/forget"),
            &[],
            Some(body),
        )
        .await
    }
    /// Push a failed job's payload back onto its queue
    pub async fn retry_failed_job(&self, environment: &str, job: &str) -> Result<FailedJobRetry, Error> {
        self.request(
            "POST",
            &format!("/environments/{environment}/failed-jobs/{job}/retry"),
            &[],
            None,
        )
        .await
    }
    /// Readiness samples and uptime percentage
    pub async fn get_environment_health(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<HealthHistory, Error> {
        self.request(
            "GET",
            &format!("/environments/{environment}/health-history"),
            query,
            None,
        )
        .await
    }
    /// Download readiness samples for an environment as CSV
    pub async fn export_environment_health(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/environments/{environment}/health-history/export"),
            query,
            None,
        )
        .await
    }
    /// Refuse deploys, rollbacks, retries, and canary promotes
    pub async fn lock_environment(&self, environment: &str) -> Result<EnvironmentLockState, Error> {
        self.request("POST", &format!("/environments/{environment}/lock"), &[], None)
            .await
    }
    /// Read container logs for an environment
    pub async fn environment_logs(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/environments/{environment}/logs"), query, None)
            .await
    }
    /// Capture the environment's current logs into the retained archive
    pub async fn archive_environment_logs(&self, environment: &str) -> Result<serde_json::Value, Error> {
        self.request("POST", &format!("/environments/{environment}/logs/archive"), &[], None)
            .await
    }
    /// List retained log chunks (metadata only)
    pub async fn list_log_archives(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request("GET", &format!("/environments/{environment}/logs/archive"), query, None)
            .await
    }
    /// Delete archived chunks older than N days
    pub async fn prune_log_archives(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request(
            "DELETE",
            &format!("/environments/{environment}/logs/archive"),
            query,
            None,
        )
        .await
    }
    /// Download retained log chunks as newline-delimited JSON
    pub async fn export_log_archives(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/environments/{environment}/logs/archive/export"),
            query,
            None,
        )
        .await
    }
    /// Search retained log chunks for a case-insensitive substring
    pub async fn search_log_archives(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request(
            "GET",
            &format!("/environments/{environment}/logs/archive/search"),
            query,
            None,
        )
        .await
    }
    /// Read one retained log chunk
    pub async fn get_log_archive(&self, environment: &str, archive: &str) -> Result<serde_json::Value, Error> {
        self.request(
            "GET",
            &format!("/environments/{environment}/logs/archive/{archive}"),
            &[],
            None,
        )
        .await
    }
    /// Follow an environment's logs as a plain-text stream
    pub async fn stream_environment_logs(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/environments/{environment}/logs/stream"), query, None)
            .await
    }
    /// Show maintenance mode
    pub async fn get_maintenance(&self, environment: &str) -> Result<EnvironmentMaintenance, Error> {
        self.request("GET", &format!("/environments/{environment}/maintenance"), &[], None)
            .await
    }
    /// Serve a maintenance page from the gateway
    pub async fn enable_maintenance(
        &self,
        environment: &str,
        body: &serde_json::Value,
    ) -> Result<EnvironmentMaintenance, Error> {
        self.request(
            "POST",
            &format!("/environments/{environment}/maintenance"),
            &[],
            Some(body),
        )
        .await
    }
    /// Disable maintenance mode
    pub async fn disable_maintenance(&self, environment: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/environments/{environment}/maintenance"), &[], None)
            .await
    }
    /// List explicit environment grants
    pub async fn list_environment_members(&self, environment: &str) -> Result<Vec<EnvironmentMemberRow>, Error> {
        self.request("GET", &format!("/environments/{environment}/members"), &[], None)
            .await
    }
    /// Grant or update access to one environment
    pub async fn set_environment_member(
        &self,
        environment: &str,
        body: &serde_json::Value,
    ) -> Result<ApplicationMemberSet, Error> {
        self.request("POST", &format!("/environments/{environment}/members"), &[], Some(body))
            .await
    }
    /// Download explicit environment grants as CSV
    pub async fn export_environment_members(&self, environment: &str) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/environments/{environment}/members/export"), &[], None)
            .await
    }
    /// Remove an environment grant
    pub async fn remove_environment_member(&self, environment: &str, member: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "DELETE",
            &format!("/environments/{environment}/members/{member}"),
            &[],
            None,
        )
        .await
    }
    /// Pod, restart, and deployment metrics summary
    pub async fn get_environment_metrics(&self, environment: &str) -> Result<EnvironmentMetrics, Error> {
        self.request("GET", &format!("/environments/{environment}/metrics"), &[], None)
            .await
    }
    /// Scale an environment to zero and serve a paused page
    pub async fn pause_environment(&self, environment: &str) -> Result<EnvironmentPauseState, Error> {
        self.request("POST", &format!("/environments/{environment}/pause"), &[], None)
            .await
    }
    /// Staged configuration waiting for the next deploy
    pub async fn get_pending_changes(&self, environment: &str) -> Result<PendingChanges, Error> {
        self.request("GET", &format!("/environments/{environment}/pending"), &[], None)
            .await
    }
    /// Drop every staged change
    pub async fn discard_pending_changes(&self, environment: &str) -> Result<EnvironmentPendingDiscarded, Error> {
        self.request("DELETE", &format!("/environments/{environment}/pending"), &[], None)
            .await
    }
    /// List pods, readiness, and restart counts
    pub async fn list_environment_pods(&self, environment: &str) -> Result<Vec<Pod>, Error> {
        self.request("GET", &format!("/environments/{environment}/pods"), &[], None)
            .await
    }
    /// Require HTTP Basic auth for an environment's hosts
    pub async fn protect_environment(
        &self,
        environment: &str,
        body: &serde_json::Value,
    ) -> Result<EnvironmentProtection, Error> {
        self.request(
            "POST",
            &format!("/environments/{environment}/protection"),
            &[],
            Some(body),
        )
        .await
    }
    /// Remove HTTP Basic auth from an environment
    pub async fn unprotect_environment(&self, environment: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/environments/{environment}/protection"), &[], None)
            .await
    }
    /// Purge the gateway's cached responses for an environment, one tag, or one URL
    pub async fn purge_environment_cache(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<CachePurge, Error> {
        self.request("POST", &format!("/environments/{environment}/purge-cache"), query, None)
            .await
    }
    /// Attach private registry credentials for the environment image
    pub async fn set_environment_registry(
        &self,
        environment: &str,
        body: &serde_json::Value,
    ) -> Result<RegistryAttach, Error> {
        self.request("PUT", &format!("/environments/{environment}/registry"), &[], Some(body))
            .await
    }
    /// Remove the environment's registry credentials
    pub async fn clear_environment_registry(&self, environment: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/environments/{environment}/registry"), &[], None)
            .await
    }
    /// Attach AWS ECR credentials and fetch a temporary token
    pub async fn set_environment_registry_ecr(
        &self,
        environment: &str,
        body: &serde_json::Value,
    ) -> Result<RegistryAttach, Error> {
        self.request(
            "PUT",
            &format!("/environments/{environment}/registry/ecr"),
            &[],
            Some(body),
        )
        .await
    }
    /// List succeeded releases
    pub async fn list_releases(&self, environment: &str) -> Result<Vec<Release>, Error> {
        self.request("GET", &format!("/environments/{environment}/releases"), &[], None)
            .await
    }
    /// Restart the environment's pods
    pub async fn restart_environment(&self, environment: &str) -> Result<EnvironmentRestart, Error> {
        self.request("POST", &format!("/environments/{environment}/restart"), &[], None)
            .await
    }
    /// Resume a paused environment
    pub async fn resume_environment(&self, environment: &str) -> Result<EnvironmentPauseState, Error> {
        self.request("POST", &format!("/environments/{environment}/resume"), &[], None)
            .await
    }
    /// Managed Reverb state for an environment
    pub async fn get_environment_reverb(&self, environment: &str) -> Result<ReverbStatus, Error> {
        self.request("GET", &format!("/environments/{environment}/reverb"), &[], None)
            .await
    }
    /// Create the environment's Reverb resource and inject REVERB_* variables
    pub async fn enable_environment_reverb(
        &self,
        environment: &str,
        body: &serde_json::Value,
    ) -> Result<ReverbStatus, Error> {
        self.request("POST", &format!("/environments/{environment}/reverb"), &[], Some(body))
            .await
    }
    /// Delete the environment's Reverb resource and remove its variables
    pub async fn disable_environment_reverb(&self, environment: &str) -> Result<ReverbStatus, Error> {
        self.request("DELETE", &format!("/environments/{environment}/reverb"), &[], None)
            .await
    }
    /// Redeploy a succeeded release (defaults to the latest)
    pub async fn rollback_environment(
        &self,
        environment: &str,
        body: &serde_json::Value,
    ) -> Result<DeployAccepted, Error> {
        self.request(
            "POST",
            &format!("/environments/{environment}/rollback"),
            &[],
            Some(body),
        )
        .await
    }
    /// Run the environment's scheduler command once as a Job
    pub async fn run_scheduler(&self, environment: &str) -> Result<SchedulerRun, Error> {
        self.request("POST", &format!("/environments/{environment}/scheduler/run"), &[], None)
            .await
    }
    /// List secret keys (values are never returned)
    pub async fn list_environment_secret_keys(&self, environment: &str) -> Result<EnvironmentSecrets, Error> {
        self.request("GET", &format!("/environments/{environment}/secrets"), &[], None)
            .await
    }
    /// Merge secrets and restart the environment
    pub async fn set_environment_secrets(
        &self,
        environment: &str,
        body: &serde_json::Value,
    ) -> Result<EnvironmentSecrets, Error> {
        self.request("PUT", &format!("/environments/{environment}/secrets"), &[], Some(body))
            .await
    }
    /// Move sensitive variables from the spec into the environment Secret
    pub async fn promote_environment_secrets(&self, environment: &str) -> Result<SecretsPromote, Error> {
        self.request(
            "POST",
            &format!("/environments/{environment}/secrets/promote"),
            &[],
            None,
        )
        .await
    }
    /// Remove one secret and restart the environment
    pub async fn delete_environment_secret(&self, environment: &str, key: &str) -> Result<EnvironmentSecrets, Error> {
        self.request(
            "DELETE",
            &format!("/environments/{environment}/secrets/{key}"),
            &[],
            None,
        )
        .await
    }
    /// Deployment, linked-resource readiness, and captured scheduled wake times
    pub async fn get_environment_status(&self, environment: &str) -> Result<EnvironmentStatus, Error> {
        self.request("GET", &format!("/environments/{environment}/status"), &[], None)
            .await
    }
    /// Allow deployments again
    pub async fn unlock_environment(&self, environment: &str) -> Result<EnvironmentLockState, Error> {
        self.request("POST", &format!("/environments/{environment}/unlock"), &[], None)
            .await
    }
    /// List an environment's non-secret variables
    pub async fn list_environment_variables(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<EnvironmentVariables, Error> {
        self.request("GET", &format!("/environments/{environment}/variables"), query, None)
            .await
    }
    /// Merge variables into an environment
    pub async fn set_environment_variables(
        &self,
        environment: &str,
        query: &[(&str, &str)],
        body: &serde_json::Value,
    ) -> Result<EnvironmentVariables, Error> {
        self.request(
            "PUT",
            &format!("/environments/{environment}/variables"),
            query,
            Some(body),
        )
        .await
    }
    /// Compare non-secret variables with another environment
    pub async fn diff_environment_variables(
        &self,
        environment: &str,
        query: &[(&str, &str)],
    ) -> Result<EnvironmentVariableDiff, Error> {
        self.request(
            "GET",
            &format!("/environments/{environment}/variables/diff"),
            query,
            None,
        )
        .await
    }
    /// Download non-secret variables as a .env file
    pub async fn export_environment_variables(&self, environment: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/environments/{environment}/variables/export"),
            &[],
            None,
        )
        .await
    }
    /// Merge a .env file into an environment
    pub async fn import_environment_variables(
        &self,
        environment: &str,
        body: &serde_json::Value,
    ) -> Result<EnvironmentVariables, Error> {
        self.request(
            "POST",
            &format!("/environments/{environment}/variables/import"),
            &[],
            Some(body),
        )
        .await
    }
    /// Remove one environment variable
    pub async fn delete_environment_variable(
        &self,
        environment: &str,
        key: &str,
    ) -> Result<EnvironmentVariables, Error> {
        self.request(
            "DELETE",
            &format!("/environments/{environment}/variables/{key}"),
            &[],
            None,
        )
        .await
    }
    /// Platform log-sink and build-cache settings
    pub async fn get_maintenance_status(&self) -> Result<MaintenanceStatus, Error> {
        self.request("GET", &"/maintenance", &[], None).await
    }
    /// Measure and prune the shared BuildKit cache
    pub async fn prune_build_cache(&self, body: &serde_json::Value) -> Result<BuildCachePrune, Error> {
        self.request("POST", &"/maintenance/build-cache/prune", &[], Some(body))
            .await
    }
    /// Copy retained logs to the configured sink now
    pub async fn run_log_sink(&self, body: &serde_json::Value) -> Result<LogSinkReport, Error> {
        self.request("POST", &"/maintenance/log-sink", &[], Some(body)).await
    }
    /// Delete sink objects beyond retention
    pub async fn prune_log_sink(&self, body: &serde_json::Value) -> Result<LogSinkPrune, Error> {
        self.request("POST", &"/maintenance/log-sink/prune", &[], Some(body))
            .await
    }
    /// Re-seal secrets at rest with the current key
    pub async fn reseal_secrets(&self, body: &serde_json::Value) -> Result<SecretsReseal, Error> {
        self.request("POST", &"/maintenance/secrets/reseal", &[], Some(body))
            .await
    }
    /// Re-send a stored notification delivery
    pub async fn retry_notification_delivery(&self, delivery: &str) -> Result<NotificationRetry, Error> {
        self.request("POST", &format!("/notification-deliveries/{delivery}/retry"), &[], None)
            .await
    }
    /// List organizations
    pub async fn list_organizations(&self) -> Result<Vec<Organization>, Error> {
        self.request("GET", &"/organizations", &[], None).await
    }
    /// Create an organization
    pub async fn create_organization(&self, body: &serde_json::Value) -> Result<Organization, Error> {
        self.request("POST", &"/organizations", &[], Some(body)).await
    }
    /// Download the caller's organizations as CSV
    pub async fn export_organizations(&self) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/organizations/export", &[], None).await
    }
    /// Show an organization
    pub async fn get_organization(&self, organization: &str) -> Result<Organization, Error> {
        self.request("GET", &format!("/organizations/{organization}"), &[], None)
            .await
    }
    /// Update an organization
    pub async fn update_organization(
        &self,
        organization: &str,
        body: &serde_json::Value,
    ) -> Result<Organization, Error> {
        self.request("PATCH", &format!("/organizations/{organization}"), &[], Some(body))
            .await
    }
    /// Delete an organization (optionally with its applications)
    pub async fn delete_organization(
        &self,
        organization: &str,
        query: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/organizations/{organization}"), query, None)
            .await
    }
    /// Download an organization's audit stream as CSV
    pub async fn export_organization_activity(&self, organization: &str) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/organizations/{organization}/activity.csv"), &[], None)
            .await
    }
    /// Download recent audit webhook deliveries as CSV
    pub async fn export_audit_deliveries(&self, organization: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/organizations/{organization}/audit-deliveries/export"),
            &[],
            None,
        )
        .await
    }
    /// List the organization's audit webhook subscriptions
    pub async fn list_audit_subscriptions(&self, organization: &str) -> Result<Vec<AuditSubscription>, Error> {
        self.request(
            "GET",
            &format!("/organizations/{organization}/audit-subscriptions"),
            &[],
            None,
        )
        .await
    }
    /// Create an audit webhook with per-action filters (admin or owner)
    pub async fn create_audit_subscription(
        &self,
        organization: &str,
        body: &serde_json::Value,
    ) -> Result<AuditSubscription, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/audit-subscriptions"),
            &[],
            Some(body),
        )
        .await
    }
    /// Update a subscription's URL, filters, secret, or active state
    pub async fn update_audit_subscription(
        &self,
        organization: &str,
        subscription: &str,
        body: &serde_json::Value,
    ) -> Result<AuditSubscription, Error> {
        self.request(
            "PATCH",
            &format!("/organizations/{organization}/audit-subscriptions/{subscription}"),
            &[],
            Some(body),
        )
        .await
    }
    /// Delete an audit webhook subscription (admin or owner)
    pub async fn delete_audit_subscription(
        &self,
        organization: &str,
        subscription: &str,
    ) -> Result<serde_json::Value, Error> {
        self.request_value(
            "DELETE",
            &format!("/organizations/{organization}/audit-subscriptions/{subscription}"),
            &[],
            None,
        )
        .await
    }
    /// List recent delivery attempts for a subscription
    pub async fn list_audit_subscription_deliveries(
        &self,
        organization: &str,
        subscription: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<AuditDelivery>, Error> {
        self.request(
            "GET",
            &format!("/organizations/{organization}/audit-subscriptions/{subscription}/deliveries"),
            query,
            None,
        )
        .await
    }
    /// Deliver pending matching events for a subscription now
    pub async fn dispatch_audit_subscription(
        &self,
        organization: &str,
        subscription: &str,
    ) -> Result<AuditDispatchResult, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/audit-subscriptions/{subscription}/dispatch"),
            &[],
            None,
        )
        .await
    }
    /// Send a sample event without moving the delivery cursor
    pub async fn test_audit_subscription(
        &self,
        organization: &str,
        subscription: &str,
    ) -> Result<AuditTestResult, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/audit-subscriptions/{subscription}/test"),
            &[],
            None,
        )
        .await
    }
    /// Bitbucket connection status (never returns the token)
    pub async fn get_bitbucket_connection(&self, organization: &str) -> Result<GitConnection, Error> {
        self.request("GET", &format!("/organizations/{organization}/bitbucket"), &[], None)
            .await
    }
    /// Validate and store a Bitbucket token sealed at rest
    pub async fn connect_bitbucket(
        &self,
        organization: &str,
        body: &serde_json::Value,
    ) -> Result<GitConnection, Error> {
        self.request(
            "PUT",
            &format!("/organizations/{organization}/bitbucket"),
            &[],
            Some(body),
        )
        .await
    }
    /// Forget the Bitbucket token and login
    pub async fn disconnect_bitbucket(&self, organization: &str) -> Result<GitConnection, Error> {
        self.request("DELETE", &format!("/organizations/{organization}/bitbucket"), &[], None)
            .await
    }
    /// Branches for one Bitbucket repository
    pub async fn list_bitbucket_branches(
        &self,
        organization: &str,
        query: &[(&str, &str)],
    ) -> Result<Vec<Branch>, Error> {
        self.request(
            "GET",
            &format!("/organizations/{organization}/bitbucket/branches"),
            query,
            None,
        )
        .await
    }
    /// Repositories the connected Bitbucket token can see
    pub async fn list_bitbucket_repositories(&self, organization: &str) -> Result<Vec<BitbucketRepository>, Error> {
        self.request(
            "GET",
            &format!("/organizations/{organization}/bitbucket/repositories"),
            &[],
            None,
        )
        .await
    }
    /// GitHub connection status (never returns the token)
    pub async fn get_github_connection(&self, organization: &str) -> Result<GitConnection, Error> {
        self.request("GET", &format!("/organizations/{organization}/github"), &[], None)
            .await
    }
    /// Validate and store a GitHub token sealed at rest
    pub async fn connect_github(&self, organization: &str, body: &serde_json::Value) -> Result<GitConnection, Error> {
        self.request("PUT", &format!("/organizations/{organization}/github"), &[], Some(body))
            .await
    }
    /// Forget the GitHub token and login
    pub async fn disconnect_github(&self, organization: &str) -> Result<GitConnection, Error> {
        self.request("DELETE", &format!("/organizations/{organization}/github"), &[], None)
            .await
    }
    /// Branches for one repository
    pub async fn list_github_branches(&self, organization: &str, query: &[(&str, &str)]) -> Result<Vec<Branch>, Error> {
        self.request(
            "GET",
            &format!("/organizations/{organization}/github/branches"),
            query,
            None,
        )
        .await
    }
    /// Detect the runtime from the repository root files
    pub async fn detect_github_repository(
        &self,
        organization: &str,
        query: &[(&str, &str)],
    ) -> Result<RepositoryDetection, Error> {
        self.request(
            "GET",
            &format!("/organizations/{organization}/github/detection"),
            query,
            None,
        )
        .await
    }
    /// Repositories the connected token can push to
    pub async fn list_github_repositories(&self, organization: &str) -> Result<Vec<GithubRepository>, Error> {
        self.request(
            "GET",
            &format!("/organizations/{organization}/github/repositories"),
            &[],
            None,
        )
        .await
    }
    /// GitLab connection status (never returns the token)
    pub async fn get_gitlab_connection(&self, organization: &str) -> Result<GitConnection, Error> {
        self.request("GET", &format!("/organizations/{organization}/gitlab"), &[], None)
            .await
    }
    /// Validate and store a GitLab token sealed at rest
    pub async fn connect_gitlab(&self, organization: &str, body: &serde_json::Value) -> Result<GitConnection, Error> {
        self.request("PUT", &format!("/organizations/{organization}/gitlab"), &[], Some(body))
            .await
    }
    /// Forget the GitLab token and login
    pub async fn disconnect_gitlab(&self, organization: &str) -> Result<GitConnection, Error> {
        self.request("DELETE", &format!("/organizations/{organization}/gitlab"), &[], None)
            .await
    }
    /// Branches for one GitLab project
    pub async fn list_gitlab_branches(&self, organization: &str, query: &[(&str, &str)]) -> Result<Vec<Branch>, Error> {
        self.request(
            "GET",
            &format!("/organizations/{organization}/gitlab/branches"),
            query,
            None,
        )
        .await
    }
    /// Projects the connected GitLab token can see
    pub async fn list_gitlab_projects(&self, organization: &str) -> Result<Vec<GitlabProject>, Error> {
        self.request(
            "GET",
            &format!("/organizations/{organization}/gitlab/projects"),
            &[],
            None,
        )
        .await
    }
    /// Import one Forge site as an application with a paused environment
    pub async fn import_forge_site(
        &self,
        organization: &str,
        body: &serde_json::Value,
    ) -> Result<ApplicationImport, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/importers/forge/import"),
            &[],
            Some(body),
        )
        .await
    }
    /// List sites on a Forge server with repository and env key count
    pub async fn preview_forge_import(
        &self,
        organization: &str,
        body: &serde_json::Value,
    ) -> Result<ForgePreview, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/importers/forge/preview"),
            &[],
            Some(body),
        )
        .await
    }
    /// Import one Heroku app with its config vars (paused, no repository)
    pub async fn import_heroku_app(
        &self,
        organization: &str,
        body: &serde_json::Value,
    ) -> Result<ApplicationImport, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/importers/heroku/import"),
            &[],
            Some(body),
        )
        .await
    }
    /// List Heroku apps with config var counts
    pub async fn preview_heroku_import(
        &self,
        organization: &str,
        body: &serde_json::Value,
    ) -> Result<HerokuPreview, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/importers/heroku/preview"),
            &[],
            Some(body),
        )
        .await
    }
    /// Import one Laravel Cloud application with its environments
    pub async fn import_laravel_cloud_application(
        &self,
        organization: &str,
        body: &serde_json::Value,
    ) -> Result<ApplicationImport, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/importers/laravel-cloud/import"),
            &[],
            Some(body),
        )
        .await
    }
    /// List Laravel Cloud applications with environment counts
    pub async fn preview_laravel_cloud_import(
        &self,
        organization: &str,
        body: &serde_json::Value,
    ) -> Result<CloudPreview, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/importers/laravel-cloud/preview"),
            &[],
            Some(body),
        )
        .await
    }
    /// List pending organization invitations
    pub async fn list_invitations(&self, organization: &str) -> Result<Vec<Invitation>, Error> {
        self.request("GET", &format!("/organizations/{organization}/invitations"), &[], None)
            .await
    }
    /// Invite an email to the organization (admin or owner)
    pub async fn create_invitation(
        &self,
        organization: &str,
        body: &serde_json::Value,
    ) -> Result<InvitationCreated, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/invitations"),
            &[],
            Some(body),
        )
        .await
    }
    /// Download pending organization invitations as CSV
    pub async fn export_invitations(&self, organization: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/organizations/{organization}/invitations/export"),
            &[],
            None,
        )
        .await
    }
    /// Revoke a pending invitation
    pub async fn revoke_invitation(&self, organization: &str, invitation: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "DELETE",
            &format!("/organizations/{organization}/invitations/{invitation}"),
            &[],
            None,
        )
        .await
    }
    /// Regenerate a pending invitation's one-time link
    pub async fn resend_invitation(&self, organization: &str, invitation: &str) -> Result<InvitationCreated, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/invitations/{invitation}/resend"),
            &[],
            None,
        )
        .await
    }
    /// List organization members and roles
    pub async fn list_members(&self, organization: &str) -> Result<Vec<Membership>, Error> {
        self.request("GET", &format!("/organizations/{organization}/members"), &[], None)
            .await
    }
    /// Add a user to the organization (admin or owner)
    pub async fn add_member(&self, organization: &str, body: &serde_json::Value) -> Result<MembershipAdd, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/members"),
            &[],
            Some(body),
        )
        .await
    }
    /// Download organization members as CSV
    pub async fn export_organization_members(&self, organization: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "GET",
            &format!("/organizations/{organization}/members/export"),
            &[],
            None,
        )
        .await
    }
    /// Change a member's role (admin or owner)
    pub async fn update_member(&self, organization: &str, membership: &str) -> Result<MembershipUpdate, Error> {
        self.request(
            "PATCH",
            &format!("/organizations/{organization}/members/{membership}"),
            &[],
            None,
        )
        .await
    }
    /// Remove a member (admin or owner)
    pub async fn remove_member(&self, organization: &str, membership: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "DELETE",
            &format!("/organizations/{organization}/members/{membership}"),
            &[],
            None,
        )
        .await
    }
    /// Usage summary for an organization
    pub async fn get_organization_overview(&self, organization: &str) -> Result<OrganizationOverview, Error> {
        self.request("GET", &format!("/organizations/{organization}/overview"), &[], None)
            .await
    }
    /// List custom roles
    pub async fn list_organization_roles(&self, organization: &str) -> Result<Vec<OrganizationRole>, Error> {
        self.request("GET", &format!("/organizations/{organization}/roles"), &[], None)
            .await
    }
    /// Create a named custom role with an explicit permission set
    pub async fn create_organization_role(
        &self,
        organization: &str,
        body: &serde_json::Value,
    ) -> Result<OrganizationRole, Error> {
        self.request("POST", &format!("/organizations/{organization}/roles"), &[], Some(body))
            .await
    }
    /// Replace a custom role's permissions
    pub async fn update_organization_role_permissions(
        &self,
        organization: &str,
        role: &str,
        body: &serde_json::Value,
    ) -> Result<OrganizationRole, Error> {
        self.request(
            "PATCH",
            &format!("/organizations/{organization}/roles/{role}"),
            &[],
            Some(body),
        )
        .await
    }
    /// Delete a custom role that no member or invitation uses
    pub async fn delete_organization_role(&self, organization: &str, role: &str) -> Result<serde_json::Value, Error> {
        self.request_value(
            "DELETE",
            &format!("/organizations/{organization}/roles/{role}"),
            &[],
            None,
        )
        .await
    }
    /// List the organization-wide secrets injected into every environment
    pub async fn list_organization_secrets(&self, organization: &str) -> Result<OrganizationSecrets, Error> {
        self.request("GET", &format!("/organizations/{organization}/secrets"), &[], None)
            .await
    }
    /// Set organization-wide secrets
    pub async fn set_organization_secrets(&self, organization: &str) -> Result<OrganizationSecrets, Error> {
        self.request("PUT", &format!("/organizations/{organization}/secrets"), &[], None)
            .await
    }
    /// Remove one organization-wide secret
    pub async fn remove_organization_secret(
        &self,
        organization: &str,
        key: &str,
    ) -> Result<OrganizationSecrets, Error> {
        self.request(
            "DELETE",
            &format!("/organizations/{organization}/secrets/{key}"),
            &[],
            None,
        )
        .await
    }
    /// Send a sample event to the organization webhook
    pub async fn test_organization_webhook(&self, organization: &str) -> Result<serde_json::Value, Error> {
        self.request(
            "POST",
            &format!("/organizations/{organization}/webhook-test"),
            &[],
            None,
        )
        .await
    }
    /// List or delete previews older than N days
    pub async fn prune_previews(&self, body: &serde_json::Value) -> Result<PreviewPrune, Error> {
        self.request("POST", &"/previews/prune", &[], Some(body)).await
    }
    /// Update a preview's branch, host, image, env vars, or scale settings
    pub async fn update_preview(&self, preview: &str, body: &serde_json::Value) -> Result<Preview, Error> {
        self.request("PATCH", &format!("/previews/{preview}"), &[], Some(body))
            .await
    }
    /// Delete a preview and its derived environment
    pub async fn delete_preview(&self, preview: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/previews/{preview}"), &[], None)
            .await
    }
    /// Copy the base database into a fresh preview branch
    pub async fn refresh_preview_database(&self, preview: &str) -> Result<PreviewDatabase, Error> {
        self.request("POST", &format!("/previews/{preview}/database/refresh"), &[], None)
            .await
    }
    /// Send queue backlog alerts now
    pub async fn send_queue_alerts(&self) -> Result<QueueAlertsSent, Error> {
        self.request("POST", &"/queues/alerts", &[], None).await
    }
    /// List queue backlog alert dedupe windows
    pub async fn list_queue_alert_states(&self) -> Result<QueueAlertStates, Error> {
        self.request("GET", &"/queues/alerts/states", &[], None).await
    }
    /// Clear every queue backlog alert dedupe window (platform admin)
    pub async fn clear_all_queue_alert_states(&self, query: &[(&str, &str)]) -> Result<QueueAlertCleared, Error> {
        self.request("DELETE", &"/queues/alerts/states", query, None).await
    }
    /// Download queue backlog alert dedupe windows as CSV
    pub async fn export_queue_alert_states(&self) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/queues/alerts/states/export", &[], None)
            .await
    }
    /// Clear one queue's backlog alert dedupe window (platform admin)
    pub async fn clear_queue_alert_state(
        &self,
        queue: &str,
        query: &[(&str, &str)],
    ) -> Result<QueueAlertStateCleared, Error> {
        self.request("DELETE", &format!("/queues/alerts/states/{queue}"), query, None)
            .await
    }
    /// Recompute queue worker counts from backlog depth
    pub async fn autoscale_queues(&self, body: &serde_json::Value) -> Result<QueueChanges, Error> {
        self.request("POST", &"/queues/autoscale", &[], Some(body)).await
    }
    /// Record a backlog sample for every queue now
    pub async fn sample_queue_depths(&self) -> Result<QueueSample, Error> {
        self.request("POST", &"/queues/history/sample", &[], None).await
    }
    /// Show one queue worker
    pub async fn get_queue(&self, queue: &str) -> Result<ManagedResource, Error> {
        self.request("GET", &format!("/queues/{queue}"), &[], None).await
    }
    /// Update a queue worker's replicas, queue, command, FIFO, or keep-awake
    pub async fn update_queue(&self, queue: &str, body: &serde_json::Value) -> Result<ManagedResource, Error> {
        self.request("PATCH", &format!("/queues/{queue}"), &[], Some(body))
            .await
    }
    /// Delete a queue worker
    pub async fn delete_queue(&self, queue: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/queues/{queue}"), &[], None)
            .await
    }
    /// Download a queue's audit timeline as CSV
    pub async fn export_queue_activity(&self, queue: &str) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/queues/{queue}/activity.csv"), &[], None)
            .await
    }
    /// Read the pending job depth from the queue's Valkey
    pub async fn get_queue_depth(&self, queue: &str) -> Result<QueueDepth, Error> {
        self.request("GET", &format!("/queues/{queue}/depth"), &[], None).await
    }
    /// Sampled backlog history for a queue
    pub async fn get_queue_history(&self, queue: &str, query: &[(&str, &str)]) -> Result<Vec<QueueDepthSample>, Error> {
        self.request("GET", &format!("/queues/{queue}/history"), query, None)
            .await
    }
    /// Download a queue's sampled backlog history as CSV
    pub async fn export_queue_history(&self, queue: &str, query: &[(&str, &str)]) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/queues/{queue}/history/export"), query, None)
            .await
    }
    /// Stop a queue's workers without deleting the queue
    pub async fn pause_queue(&self, queue: &str) -> Result<ManagedResource, Error> {
        self.request("POST", &format!("/queues/{queue}/pause"), &[], None).await
    }
    /// Delete every pending job in a queue
    pub async fn purge_queue(&self, queue: &str, body: &serde_json::Value) -> Result<QueuePurged, Error> {
        self.request("POST", &format!("/queues/{queue}/purge"), &[], Some(body))
            .await
    }
    /// Resume a paused queue's workers
    pub async fn resume_queue(&self, queue: &str) -> Result<ManagedResource, Error> {
        self.request("POST", &format!("/queues/{queue}/resume"), &[], None)
            .await
    }
    /// Suggest a worker count from the current backlog and 24h history
    pub async fn queue_scale_hint(&self, queue: &str) -> Result<QueueScaleHint, Error> {
        self.request("GET", &format!("/queues/{queue}/scale-hint"), &[], None)
            .await
    }
    /// Report or delete old image tags, keeping environment and recent deployment images
    pub async fn prune_registry(&self, body: &serde_json::Value) -> Result<RegistryPrune, Error> {
        self.request("POST", &"/registry/prune", &[], Some(body)).await
    }
    /// List explicit grants on a managed resource
    pub async fn list_resource_grants(&self, kind: &str, name: &str) -> Result<Vec<ResourceGrant>, Error> {
        self.request("GET", &format!("/resources/{kind}/{name}/grants"), &[], None)
            .await
    }
    /// Grant or update access to one managed resource
    pub async fn set_resource_grant(
        &self,
        kind: &str,
        name: &str,
        body: &serde_json::Value,
    ) -> Result<ApplicationMemberSet, Error> {
        self.request("POST", &format!("/resources/{kind}/{name}/grants"), &[], Some(body))
            .await
    }
    /// Remove a managed-resource grant
    pub async fn remove_resource_grant(&self, kind: &str, name: &str, grant: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/resources/{kind}/{name}/grants/{grant}"), &[], None)
            .await
    }
    /// Delete Reverb resources whose environment no longer exists
    pub async fn prune_reverbs(&self) -> Result<ReverbPrune, Error> {
        self.request("POST", &"/reverbs/prune", &[], None).await
    }
    /// List gateway hosts mapped to applications and environments
    pub async fn list_routes(&self, query: &[(&str, &str)]) -> Result<RoutePage, Error> {
        self.request("GET", &"/routes", query, None).await
    }
    /// Send gateway 5xx/wake threshold alerts now
    pub async fn send_route_alerts(&self) -> Result<RouteAlertsSent, Error> {
        self.request("POST", &"/routes/alerts", &[], None).await
    }
    /// List recent route alert deliveries and failures
    pub async fn list_route_alerts(&self, query: &[(&str, &str)]) -> Result<RouteAlertHistory, Error> {
        self.request("GET", &"/routes/alerts/history", query, None).await
    }
    /// Show current route alert dedupe windows
    pub async fn list_route_alert_states(&self) -> Result<RouteAlertStates, Error> {
        self.request("GET", &"/routes/alerts/states", &[], None).await
    }
    /// Clear every route alert dedupe window (admin, requires confirm)
    pub async fn clear_all_route_alert_states(&self, query: &[(&str, &str)]) -> Result<RouteAlertCleared, Error> {
        self.request("DELETE", &"/routes/alerts/states", query, None).await
    }
    /// Clear a host's route alert dedupe window (admin, requires confirm)
    pub async fn clear_route_alert_state(&self, host: &str, query: &[(&str, &str)]) -> Result<HostAlertCleared, Error> {
        self.request("DELETE", &format!("/routes/alerts/states/{host}"), query, None)
            .await
    }
    /// Download the filtered route table as CSV
    pub async fn export_routes(&self, query: &[(&str, &str)]) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/routes/export", query, None).await
    }
    /// Record a gateway traffic sample for every routed host now
    pub async fn sample_route_traffic(&self) -> Result<RouteSampleResult, Error> {
        self.request("POST", &"/routes/sample", &[], None).await
    }
    /// Download sampled gateway traffic as CSV
    pub async fn export_route_traffic(&self, query: &[(&str, &str)]) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/routes/traffic/export", query, None).await
    }
    /// List recent scale-to-zero wakes recorded in traffic samples
    pub async fn list_route_wakes(&self, query: &[(&str, &str)]) -> Result<RouteWakes, Error> {
        self.request("GET", &"/routes/wakes", query, None).await
    }
    /// Download one gateway host's audit timeline as CSV
    pub async fn export_host_activity(&self, host: &str) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &format!("/routes/{host}/activity.csv"), &[], None)
            .await
    }
    /// Remove a routed host's TLS certificate without deleting its domain
    pub async fn remove_route_certificate(&self, host: &str) -> Result<CertificateSummary, Error> {
        self.request("DELETE", &format!("/routes/{host}/certificate"), &[], None)
            .await
    }
    /// Issue or renew the TLS certificate for a routed host
    pub async fn issue_route_certificate(&self, host: &str) -> Result<CertificateSummary, Error> {
        self.request("POST", &format!("/routes/{host}/issue"), &[], None).await
    }
    /// Last run of each scheduled maintenance task
    pub async fn list_scheduled_runs(&self) -> Result<ScheduledRuns, Error> {
        self.request("GET", &"/scheduled-runs", &[], None).await
    }
    /// Download scheduled task run history as CSV
    pub async fn export_scheduled_runs(&self) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/scheduled-runs/export", &[], None).await
    }
    /// Count what retention tasks would delete, without deleting
    pub async fn preview_retention(&self, query: &[(&str, &str)]) -> Result<RetentionPreview, Error> {
        self.request("GET", &"/scheduled-runs/retention-preview", query, None)
            .await
    }
    /// Run one scheduled maintenance task now
    pub async fn run_scheduled_task(&self, task: &str, body: &serde_json::Value) -> Result<ScheduledTaskResult, Error> {
        self.request("POST", &format!("/scheduled-runs/{task}/run"), &[], Some(body))
            .await
    }
    /// List role groups
    pub async fn scim_list_groups(&self) -> Result<ScimList, Error> {
        self.request("GET", &"/scim/v2/Groups", &[], None).await
    }
    /// Add members to a role group
    pub async fn scim_create_group(&self, body: &serde_json::Value) -> Result<ScimGroup, Error> {
        self.request("POST", &"/scim/v2/Groups", &[], Some(body)).await
    }
    /// Show a role group and its members
    pub async fn scim_get_group(&self, id: &str) -> Result<ScimGroup, Error> {
        self.request("GET", &format!("/scim/v2/Groups/{id}"), &[], None).await
    }
    /// Add or remove members in a role group
    pub async fn scim_patch_group(&self, id: &str, body: &serde_json::Value) -> Result<ScimGroup, Error> {
        self.request("PATCH", &format!("/scim/v2/Groups/{id}"), &[], Some(body))
            .await
    }
    /// SCIM resource types
    pub async fn scim_resource_types(&self) -> Result<ScimList, Error> {
        self.request("GET", &"/scim/v2/ResourceTypes", &[], None).await
    }
    /// SCIM core schemas
    pub async fn scim_schemas(&self) -> Result<ScimList, Error> {
        self.request("GET", &"/scim/v2/Schemas", &[], None).await
    }
    /// SCIM service provider configuration
    pub async fn scim_config(&self) -> Result<ScimServiceConfig, Error> {
        self.request("GET", &"/scim/v2/ServiceProviderConfig", &[], None).await
    }
    /// List provisioned users
    pub async fn scim_list_users(&self, query: &[(&str, &str)]) -> Result<ScimList, Error> {
        self.request("GET", &"/scim/v2/Users", query, None).await
    }
    /// Provision or update a user
    pub async fn scim_create_user(&self, body: &serde_json::Value) -> Result<ScimUser, Error> {
        self.request("POST", &"/scim/v2/Users", &[], Some(body)).await
    }
    /// Show a provisioned user
    pub async fn scim_get_user(&self, id: &str) -> Result<ScimUser, Error> {
        self.request("GET", &format!("/scim/v2/Users/{id}"), &[], None).await
    }
    /// Replace a provisioned user's name, email, active state, and role
    pub async fn scim_replace_user(&self, id: &str, body: &serde_json::Value) -> Result<ScimUser, Error> {
        self.request("PUT", &format!("/scim/v2/Users/{id}"), &[], Some(body))
            .await
    }
    /// Update active state, name, or role group
    pub async fn scim_patch_user(&self, id: &str, body: &serde_json::Value) -> Result<ScimUser, Error> {
        self.request("PATCH", &format!("/scim/v2/Users/{id}"), &[], Some(body))
            .await
    }
    /// Remove the membership (and the user when unowned)
    pub async fn scim_delete_user(&self, id: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/scim/v2/Users/{id}"), &[], None)
            .await
    }
    /// List API tokens
    pub async fn list_tokens(&self) -> Result<Vec<TokenSummary>, Error> {
        self.request("GET", &"/tokens", &[], None).await
    }
    /// Create an API token
    pub async fn create_token(&self, body: &serde_json::Value) -> Result<serde_json::Value, Error> {
        self.request("POST", &"/tokens", &[], Some(body)).await
    }
    /// Download the API token inventory as CSV
    pub async fn export_tokens(&self) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/tokens/export", &[], None).await
    }
    /// Change a token's scopes, budget, expiry, clients, or approval policy
    pub async fn update_token(&self, token: &str, body: &serde_json::Value) -> Result<serde_json::Value, Error> {
        self.request_value("PATCH", &format!("/tokens/{token}"), &[], Some(body))
            .await
    }
    /// Revoke a token
    pub async fn delete_token(&self, token: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/tokens/{token}"), &[], None)
            .await
    }
    /// Rotate a token, returning the new plaintext once
    pub async fn rotate_token(&self, token: &str) -> Result<TokenCreated, Error> {
        self.request("POST", &format!("/tokens/{token}/rotate"), &[], None)
            .await
    }
    /// Hourly usage totals over the last N days
    pub async fn get_usage(&self, query: &[(&str, &str)]) -> Result<UsageReport, Error> {
        self.request("GET", &"/usage", query, None).await
    }
    /// Send usage threshold alerts now
    pub async fn send_usage_alerts(&self) -> Result<SentCount, Error> {
        self.request("POST", &"/usage/alerts", &[], None).await
    }
    /// API requests attributed to each token and client
    pub async fn get_api_usage(&self, query: &[(&str, &str)]) -> Result<ApiUsageReport, Error> {
        self.request("GET", &"/usage/api", query, None).await
    }
    /// Download the per-token/client API usage report as CSV
    pub async fn export_api_usage(&self, query: &[(&str, &str)]) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/usage/api/export", query, None).await
    }
    /// Daily API request totals for charts
    pub async fn get_api_usage_series(&self, query: &[(&str, &str)]) -> Result<Vec<ApiUsagePoint>, Error> {
        self.request("GET", &"/usage/api/series", query, None).await
    }
    /// Download the daily API request series as CSV
    pub async fn export_api_usage_series(&self, query: &[(&str, &str)]) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/usage/api/series/export", query, None)
            .await
    }
    /// Tokens whose last 24 hours dwarf their prior weekly API volume
    pub async fn get_api_usage_spikes(&self, query: &[(&str, &str)]) -> Result<Vec<ApiUsageSpike>, Error> {
        self.request("GET", &"/usage/api/spikes", query, None).await
    }
    /// Download the current usage spikes as CSV
    pub async fn export_api_usage_spikes(&self, query: &[(&str, &str)]) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/usage/api/spikes/export", query, None)
            .await
    }
    /// Live resource usage from the CRs
    pub async fn get_current_usage(&self) -> Result<Vec<CurrentUsage>, Error> {
        self.request("GET", &"/usage/current", &[], None).await
    }
    /// Email the 30-day usage digest to organizations with a notification email
    pub async fn send_usage_digest(&self) -> Result<SentCount, Error> {
        self.request("POST", &"/usage/digest", &[], None).await
    }
    /// Compute and API requests attributed per environment
    pub async fn get_environment_usage(&self, query: &[(&str, &str)]) -> Result<EnvironmentUsageReport, Error> {
        self.request("GET", &"/usage/environments", query, None).await
    }
    /// Download the per-environment compute/API usage report as CSV
    pub async fn export_environment_usage(&self, query: &[(&str, &str)]) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/usage/environments/export", query, None)
            .await
    }
    /// Download the usage report as CSV
    pub async fn export_usage(&self, query: &[(&str, &str)]) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/usage/export", query, None).await
    }
    /// List users
    pub async fn list_users(&self) -> Result<Vec<User>, Error> {
        self.request("GET", &"/users", &[], None).await
    }
    /// Create a user
    pub async fn create_user(&self, body: &serde_json::Value) -> Result<User, Error> {
        self.request("POST", &"/users", &[], Some(body)).await
    }
    /// Download the user directory as CSV
    pub async fn export_users(&self) -> Result<serde_json::Value, Error> {
        self.request_value("GET", &"/users/export", &[], None).await
    }
    /// Show one user
    pub async fn get_user(&self, user: &str) -> Result<User, Error> {
        self.request("GET", &format!("/users/{user}"), &[], None).await
    }
    /// Update a user (name, email, or dashboard password)
    pub async fn update_user(&self, user: &str, body: &serde_json::Value) -> Result<User, Error> {
        self.request("PATCH", &format!("/users/{user}"), &[], Some(body)).await
    }
    /// Delete a user and their memberships
    pub async fn delete_user(&self, user: &str) -> Result<serde_json::Value, Error> {
        self.request_value("DELETE", &format!("/users/{user}"), &[], None).await
    }
    /// Bitbucket pull-request webhook (previews)
    pub async fn bitbucket_webhook(&self, token: &str) -> Result<PreviewWebhook, Error> {
        self.request("POST", &format!("/webhooks/bitbucket/{token}"), &[], None)
            .await
    }
    /// Start a deployment through a public deploy hook
    pub async fn trigger_deploy_hook(&self, token: &str, body: &serde_json::Value) -> Result<DeployAccepted, Error> {
        self.request("POST", &format!("/webhooks/deploy/{token}"), &[], Some(body))
            .await
    }
    /// GitHub pull-request webhook
    pub async fn github_webhook(&self, body: &serde_json::Value) -> Result<serde_json::Value, Error> {
        self.request("POST", &"/webhooks/github", &[], Some(body)).await
    }
    /// GitLab merge-request webhook
    pub async fn gitlab_webhook(&self, body: &serde_json::Value) -> Result<PreviewWebhook, Error> {
        self.request("POST", &"/webhooks/gitlab", &[], Some(body)).await
    }
}

fn method_of(value: &str) -> reqwest::Method {
    match value {
        "POST" => reqwest::Method::POST,
        "PUT" => reqwest::Method::PUT,
        "PATCH" => reqwest::Method::PATCH,
        "DELETE" => reqwest::Method::DELETE,
        _ => reqwest::Method::GET,
    }
}

fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}
