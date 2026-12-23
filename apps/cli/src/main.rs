use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Stratus CLI — deploy and operate Laravel Rust apps on your own cloud.
#[derive(Debug, Parser)]
#[command(name = "stratus", version, about)]
struct Cli {
    /// Control-plane API URL (defaults to `.stratus` then 127.0.0.1:8000).
    #[arg(long, env = "STRATUS_API_URL")]
    api_url: Option<String>,

    /// API token. Prefer STRATUS_TOKEN in CI.
    #[arg(long, env = "STRATUS_TOKEN", hide_env_values = true)]
    token: Option<String>,

    /// Print JSON instead of tables.
    #[arg(long, global = true)]
    json: bool,

    /// Confirm destructive requests. Required when the token's actor is
    /// `agent`; also read from STRATUS_CONFIRM.
    #[arg(long, global = true, env = "STRATUS_CONFIRM")]
    yes: bool,

    /// Approved action-approval id to attach (`X-Stratus-Approval`) when
    /// retrying a request that returned 202 approval_required.
    #[arg(long, global = true, env = "STRATUS_APPROVAL")]
    approval: Option<i64>,

    #[command(subcommand)]
    command: Command,
}

/// Defaults from a `.stratus` file in the repo (searched upwards).
#[derive(Debug, Default, Clone)]
struct RepoConfig {
    env: Option<String>,
    api_url: Option<String>,
}

impl RepoConfig {
    fn load() -> Self {
        let mut directory = std::env::current_dir().ok();

        for _ in 0..6 {
            let Some(current) = directory else { break };
            if let Ok(content) = std::fs::read_to_string(current.join(".stratus")) {
                return Self::parse(&content);
            }
            directory = current.parent().map(std::path::Path::to_path_buf);
        }

        Self::default()
    }

    fn parse(content: &str) -> Self {
        let mut config = Self::default();

        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim().trim_matches('"').trim_matches('\'').to_string();
            if value.is_empty() {
                continue;
            }

            match key.trim() {
                "env" | "environment" => config.env = Some(value),
                "api_url" => config.api_url = Some(value),
                _ => {}
            }
        }

        config
    }
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Show control-plane health.
    Status,
    /// Search applications, environments, resources, buckets, and domains.
    Search { query: String },
    /// List gateway routes (host -> application/environment).
    Routes {
        #[arg(long)]
        application: Option<String>,
        #[arg(long)]
        state: Option<String>,
        #[arg(long)]
        tls: Option<String>,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long = "per-page", default_value_t = 50)]
        per_page: u32,
    },
    /// Issue or renew the certificate for a routed host.
    RoutesIssue { host: String },
    /// Remove a routed host's certificate without deleting its domain.
    RoutesRemoveTls { host: String },
    /// Record a traffic sample for every routed host now.
    RoutesSample,
    /// Send gateway threshold alerts now.
    RoutesAlerts,
    /// Alert application owners about unready environments.
    HealthAlerts,
    /// Email/webhook owners about certificates close to expiry.
    CertificatesAlerts {
        /// Override STRATUS_CERT_ALERT_DAYS for this run.
        #[arg(long)]
        days: Option<i64>,
    },
    /// List recent route alert deliveries.
    RoutesAlertsHistory {
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Show current route alert dedupe windows.
    RoutesAlertsStates,
    /// Clear a host's route alert dedupe window.
    RoutesAlertStateClear {
        host: String,
        #[arg(long)]
        kind: Option<String>,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// Clear every route alert dedupe window.
    RoutesAlertStatesClearAll {
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// List recent scale-to-zero wakes.
    RoutesWakes {
        #[arg(long, default_value_t = 24)]
        hours: u32,
    },
    /// Download sampled gateway traffic as CSV.
    RoutesTrafficExport {
        #[arg(long, default_value_t = 24)]
        hours: u32,
        #[arg(long)]
        host: Option<String>,
    },
    /// Show the last run of each scheduled maintenance task.
    Schedules,
    /// Preview what retention tasks would delete without deleting anything.
    SchedulesRetentionPreview {
        #[arg(long, default_value_t = 30)]
        days: u32,
    },
    /// Run one scheduled maintenance task now.
    SchedulesRun {
        task: String,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// Authenticate this machine with a control plane.
    Auth {
        #[arg(long, default_value = "cli")]
        name: String,
        /// Scope, repeatable: --scope read / --scope write
        #[arg(long = "scope")]
        scopes: Vec<String>,
        /// Expire the token after this many days.
        #[arg(long)]
        expires_in_days: Option<u32>,
    },
    /// List users.
    Users,
    /// Create a user.
    UserCreate {
        #[arg(long)]
        name: String,
        #[arg(long)]
        email: String,
        /// Dashboard password (at least 8 characters).
        #[arg(long)]
        password: Option<String>,
    },
    /// Set a user's dashboard password.
    UserPassword {
        user: i64,
        #[arg(long)]
        password: String,
    },
    /// Delete a user and their memberships.
    UserDelete { user: i64 },
    /// List organization members.
    Members { organization: String },
    /// List custom roles for an organization.
    Roles { organization: String },
    /// Create a named custom role backed by a built-in role.
    RoleCreate {
        organization: String,
        #[arg(long)]
        name: String,
        /// Built-in base role: viewer, finance, restricted, developer, member, or manager.
        #[arg(long, default_value = "developer")]
        base_role: String,
        /// `domain:action` permission; repeat for more (defaults to the base role's set).
        #[arg(long = "permission")]
        permissions: Vec<String>,
    },
    /// Replace a custom role's permissions.
    RoleUpdate {
        organization: String,
        role: String,
        /// `domain:action` permission; repeat for more; omit to remove all.
        #[arg(long = "permission")]
        permissions: Vec<String>,
    },
    /// Delete a custom role that no member or invitation uses.
    RoleDelete { organization: String, role: String },
    /// Add a user to an organization.
    MemberAdd {
        organization: String,
        #[arg(long)]
        user: String,
        #[arg(long, default_value = "member")]
        role: String,
    },
    /// Change a member's role.
    MemberRole {
        organization: String,
        #[arg(long)]
        membership: i64,
        #[arg(long)]
        role: String,
    },
    /// Remove a member from an organization.
    MemberRemove {
        organization: String,
        #[arg(long)]
        membership: i64,
    },
    /// Invite someone to an organization; prints the one-time link.
    Invite {
        organization: String,
        #[arg(long)]
        email: String,
        #[arg(long, default_value = "member")]
        role: String,
    },
    /// List pending organization invitations.
    Invitations { organization: String },
    /// Revoke a pending invitation.
    InvitationRevoke {
        organization: String,
        #[arg(long)]
        invitation: i64,
    },
    /// Regenerate a pending invitation's one-time link.
    InvitationResend {
        organization: String,
        #[arg(long)]
        invitation: i64,
    },
    /// List an organization's audit webhook subscriptions.
    AuditSubscriptions { organization: String },
    /// Create an audit webhook subscription.
    AuditSubscriptionCreate {
        organization: String,
        #[arg(long)]
        url: String,
        /// Comma-separated action filters such as deployment.* or token.rotated.
        #[arg(long, default_value = "*")]
        actions: String,
        /// Comma-separated actor filters such as system:* or ops@example.com.
        #[arg(long, default_value = "*")]
        actors: String,
        /// Comma-separated client filters such as stratus-mcp/*.
        #[arg(long, default_value = "*")]
        clients: String,
        /// Optional HMAC-SHA256 signing secret.
        #[arg(long)]
        secret: Option<String>,
    },
    /// Update an audit webhook subscription.
    AuditSubscriptionUpdate {
        organization: String,
        subscription: i64,
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        actions: Option<String>,
        /// Comma-separated actor filters such as system:* or ops@example.com.
        #[arg(long)]
        actors: Option<String>,
        /// Comma-separated client filters such as stratus-mcp/*.
        #[arg(long)]
        clients: Option<String>,
        #[arg(long)]
        secret: Option<String>,
        /// Pause deliveries.
        #[arg(long)]
        inactive: bool,
        /// Resume deliveries.
        #[arg(long)]
        active: bool,
    },
    /// Delete an audit webhook subscription.
    AuditSubscriptionDelete { organization: String, subscription: i64 },
    /// List recent delivery attempts for an audit webhook.
    AuditSubscriptionDeliveries {
        organization: String,
        subscription: i64,
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Send a sample event to an audit webhook.
    AuditSubscriptionTest { organization: String, subscription: i64 },
    /// Deliver pending audit events to a subscription now.
    AuditSubscriptionDispatch { organization: String, subscription: i64 },
    /// Re-send the newest matching audit event to one subscription.
    AuditSubscriptionRedeliver {
        organization: String,
        subscription: i64,
        /// Re-send this audit event instead of the newest match.
        #[arg(long)]
        event_id: Option<i64>,
    },
    /// List registered clusters.
    Clusters,
    /// Register a Kubernetes cluster from a kubeconfig file.
    ClusterAdd {
        name: String,
        #[arg(long)]
        api_url: String,
        #[arg(long, default_value = "default")]
        namespace: String,
        /// Public edge URL of a gateway in this cluster.
        #[arg(long)]
        gateway_url: Option<String>,
        /// Namespace the edge gateway runs in (default stratus-edge).
        #[arg(long)]
        edge_namespace: Option<String>,
        /// Path to the kubeconfig YAML.
        #[arg(long)]
        kubeconfig: String,
    },
    /// Remove a registered cluster.
    ClusterRemove { name: String },
    /// Check a registered cluster.
    ClusterHealth { name: String },
    /// List API tokens.
    Tokens,
    /// Create an API token (plaintext is printed once).
    TokenCreate {
        #[arg(long)]
        name: String,
        /// Comma-separated scopes: read, deploy, manage, admin (default read,write).
        #[arg(long)]
        scopes: Option<String>,
        /// Restrict the token to one organization slug.
        #[arg(long)]
        organization: Option<String>,
        /// Restrict the token to one application slug.
        #[arg(long)]
        application: Option<String>,
        /// Bind the token to a user (email or id).
        #[arg(long)]
        user: Option<String>,
        #[arg(long)]
        expires_in_days: Option<u32>,
        /// Who the token acts for: human (default) or agent. Agent tokens must
        /// confirm destructive requests.
        #[arg(long, value_name = "human|agent")]
        actor: Option<String>,
        /// Lifetime request budget; omit for unlimited.
        #[arg(long)]
        budget: Option<i64>,
        /// Destructive actions need an approved request instead of --yes.
        #[arg(long)]
        require_approval: bool,
        /// Comma-separated clients allowed to use the token (e.g. stratus-cli/*).
        #[arg(long)]
        allowed_clients: Option<String>,
        /// Comma-separated IP addresses/CIDRs allowed to use the token.
        #[arg(long)]
        allowed_ips: Option<String>,
        /// Per-token requests per minute; omit for the platform default.
        #[arg(long)]
        rate_limit: Option<i64>,
    },
    /// Change a token's scopes, budget, expiry, clients, or approval policy.
    TokenUpdate {
        token: i64,
        #[arg(long)]
        name: Option<String>,
        /// Comma-separated scopes: read, deploy, manage, admin.
        #[arg(long)]
        scopes: Option<String>,
        #[arg(long)]
        budget: Option<i64>,
        /// Remove the lifetime request budget.
        #[arg(long)]
        clear_budget: bool,
        #[arg(long)]
        require_approval: bool,
        #[arg(long)]
        no_require_approval: bool,
        /// Comma-separated client names/prefixes; empty clears the pin.
        #[arg(long)]
        allowed_clients: Option<String>,
        /// Comma-separated IP addresses/CIDRs; empty clears the list.
        #[arg(long)]
        allowed_ips: Option<String>,
        #[arg(long)]
        rate_limit: Option<i64>,
        /// Days until expiry; 0 clears expiry.
        #[arg(long)]
        expires_in_days: Option<u32>,
    },
    /// Delete an API token.
    TokenDelete { token: i64 },
    /// Rotate a token, returning the new plaintext once.
    TokenRotate { token: i64 },
    /// Create an application, environment, and first deployment.
    Ship {
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        slug: Option<String>,
        #[arg(long, default_value = "local")]
        region: String,
        #[arg(long, default_value_t = 1)]
        organization: i64,
        #[arg(long)]
        repository: Option<String>,
        #[arg(long, default_value = "main")]
        branch: String,
        #[arg(long, default_value = "production")]
        environment: String,
        #[arg(long)]
        host: Option<String>,
        #[arg(long)]
        image: Option<String>,
        /// Environment variable, repeatable: --env KEY=VALUE
        #[arg(long = "env", value_name = "KEY=VALUE")]
        env: Vec<String>,
        /// Registered cluster to deploy into (default: local).
        #[arg(long)]
        cluster: Option<String>,
        /// Runtime identifier: laravel-rust (default), php-laravel, or laravel-go.
        #[arg(long)]
        runtime: Option<String>,
        #[arg(long)]
        no_wait: bool,
        /// Reuse the same application on retries with this key.
        #[arg(long)]
        idempotency_key: Option<String>,
    },
    /// Deploy an environment.
    Deploy {
        /// Environment slug; falls back to `env` in `.stratus`.
        environment: Option<String>,
        /// Deploy an existing image instead of building one (prebuilt images do not inherit the runtime deploy command; set one with `env-update --deploy-command`).
        #[arg(long)]
        image: Option<String>,
        /// Build this commit instead of the branch head.
        #[arg(long)]
        commit: Option<String>,
        /// Return immediately instead of following the deployment.
        #[arg(long)]
        no_wait: bool,
        /// Reuse the same deployment on retries with this key.
        #[arg(long)]
        idempotency_key: Option<String>,
    },
    /// Roll an environment back to its last succeeded image.
    Rollback {
        environment: String,
        /// Release (deployment) to roll back to. Defaults to the latest.
        #[arg(long)]
        release: Option<i64>,
        /// Return immediately instead of following the deployment.
        #[arg(long)]
        no_wait: bool,
    },
    /// List succeeded releases for an environment.
    Releases { environment: String },
    /// Delete terminal deployment history older than the retention window.
    DeploymentsPrune {
        #[arg(long)]
        older_than_days: Option<u32>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Clone an environment.
    EnvClone {
        environment: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        slug: String,
        #[arg(long)]
        host: Option<String>,
        /// Copy the source environment secrets.
        #[arg(long)]
        copy_secrets: bool,
    },
    /// Print a ready-to-paste MCP client configuration for this install.
    McpConfig {
        /// claude, codex, cursor, opencode, or json.
        #[arg(long, default_value = "json")]
        client: String,
        /// MCP endpoint override (defaults to STRATUS_MCP_URL or <api>/mcp).
        #[arg(long)]
        url: Option<String>,
        /// Note the server profile (read, deploy, admin) in the output.
        #[arg(long)]
        profile: Option<String>,
    },
    /// List approval requests.
    Approvals {
        /// pending | approved | rejected | amended | expired
        #[arg(long)]
        status: Option<String>,
        /// deployment | action
        #[arg(long)]
        kind: Option<String>,
        /// Application slug.
        #[arg(long)]
        application: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: u32,
    },
    /// Show one approval, its digest, expiry, and signed link.
    ApprovalShow { approval: i64 },
    /// Decide an approval: approve, reject, amend, or ask.
    ApprovalDecide {
        approval: i64,
        /// approve | reject | amend | ask
        decision: String,
        /// Required for amend and ask.
        #[arg(long)]
        note: Option<String>,
    },
    /// Decide several approvals at once: approve or reject.
    ApprovalBulk {
        /// Comma-separated approval ids, e.g. 12,15,18.
        ids: String,
        /// approve | reject
        decision: String,
        #[arg(long)]
        note: Option<String>,
    },
    /// Approve a deployment that is awaiting approval.
    DeployApprove { deployment: i64 },
    /// Reject a deployment that is awaiting approval.
    DeployReject { deployment: i64 },
    /// Restart an environment's pods.
    Restart { environment: String },
    /// Run the environment's scheduler command once as a Job.
    SchedulerRun { environment: String },
    /// Check an environment's configuration against the runtime rules.
    Doctor { environment: String },
    /// Move sensitive variables from the environment spec into its Secret.
    SecretsPromote { environment: String },
    /// Organization-wide secrets injected into every environment.
    OrgSecrets { organization: String },
    /// Set an organization secret.
    OrgSecretSet {
        organization: String,
        key: String,
        value: String,
    },
    /// Remove an organization secret.
    OrgSecretDelete { organization: String, key: String },
    /// Show the organization's GitHub connection status.
    GithubStatus { organization: String },
    /// Connect a GitHub token (validated, sealed at rest).
    GithubConnect {
        organization: String,
        #[arg(long)]
        token: String,
    },
    /// Disconnect the organization's GitHub token.
    GithubDisconnect { organization: String },
    /// List GitHub repositories the token can push to.
    GithubRepos { organization: String },
    /// List branches for a repository (owner/name).
    GithubBranches {
        organization: String,
        #[arg(long)]
        repository: String,
    },
    /// Detect the runtime from a repository's root files.
    GithubDetect {
        organization: String,
        #[arg(long)]
        repository: String,
    },
    /// Preview sites on a Laravel Forge server.
    ForgePreview {
        organization: String,
        #[arg(long)]
        token: String,
        #[arg(long)]
        server: String,
    },
    /// Show platform maintenance settings.
    OpsStatus,
    /// Copy retained logs to the sink now (or dry-run).
    LogSinkRun {
        #[arg(long)]
        dry_run: bool,
    },
    /// Delete sink objects beyond retention (or dry-run).
    LogSinkPrune {
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        older_than_days: Option<u32>,
    },
    /// Measure and prune the shared BuildKit cache.
    BuildCachePrune {
        #[arg(long)]
        dry_run: bool,
    },
    /// Re-seal secrets at rest with the current key.
    SecretsReseal {
        #[arg(long)]
        dry_run: bool,
    },
    /// Show the organization's GitLab connection status.
    GitlabStatus { organization: String },
    /// Connect a GitLab token (validated, sealed at rest).
    GitlabConnect {
        organization: String,
        #[arg(long)]
        token: String,
    },
    /// Disconnect the organization's GitLab token.
    GitlabDisconnect { organization: String },
    /// List GitLab projects the token can see.
    GitlabProjects { organization: String },
    /// List branches for a GitLab project.
    GitlabBranches {
        organization: String,
        #[arg(long)]
        project: String,
    },
    /// Show the organization's Bitbucket connection status.
    BitbucketStatus { organization: String },
    /// Connect a Bitbucket access token (validated, sealed at rest).
    BitbucketConnect {
        organization: String,
        #[arg(long)]
        token: String,
    },
    /// Disconnect the organization's Bitbucket token.
    BitbucketDisconnect { organization: String },
    /// List Bitbucket repositories the token can see.
    BitbucketRepos { organization: String },
    /// List branches for a Bitbucket repository.
    BitbucketBranches {
        organization: String,
        #[arg(long)]
        repository: String,
    },
    /// Import one Laravel Forge site as an application.
    ForgeImport {
        organization: String,
        #[arg(long)]
        token: String,
        #[arg(long)]
        server: String,
        #[arg(long)]
        site: i64,
    },
    /// Preview Heroku apps and their config var counts.
    HerokuPreview {
        organization: String,
        #[arg(long)]
        token: String,
    },
    /// Import one Heroku app with its config vars.
    HerokuImport {
        organization: String,
        #[arg(long)]
        token: String,
        #[arg(long)]
        app: String,
    },
    /// Preview Laravel Cloud applications and environment counts.
    CloudPreview {
        organization: String,
        #[arg(long)]
        token: String,
    },
    /// Import one Laravel Cloud application with its environments.
    CloudImport {
        organization: String,
        #[arg(long)]
        token: String,
        #[arg(long)]
        application: String,
    },
    /// Purge the gateway's cached responses for an environment.
    PurgeCache {
        environment: String,
        /// Purge only responses carrying this cache tag.
        #[arg(long)]
        tag: Option<String>,
        /// Purge only this URL path, for example `/sitemap` or `/blog?page=2`.
        #[arg(long)]
        path: Option<String>,
    },
    /// Show, rotate, or revoke an environment's public deploy hook.
    DeployHook {
        environment: String,
        /// Create the hook or replace its token.
        #[arg(long)]
        rotate: bool,
        /// Delete the hook.
        #[arg(long)]
        revoke: bool,
    },
    /// Delete Reverb resources whose environment no longer exists.
    ReverbPrune,
    /// Show, enable, or disable managed Reverb for an environment.
    Reverb {
        environment: String,
        /// Create the Reverb resource and inject its variables.
        #[arg(long)]
        enable: bool,
        /// Delete the Reverb resource and remove its variables.
        #[arg(long)]
        disable: bool,
        /// Public WebSocket host when enabling.
        #[arg(long)]
        host: Option<String>,
        /// Reverb replicas when enabling.
        #[arg(long)]
        replicas: Option<u32>,
        /// Comma-separated browser origins when enabling.
        #[arg(long)]
        allowed_origins: Option<String>,
    },
    /// Show readiness samples and uptime for an environment.
    EnvHealth {
        environment: String,
        #[arg(long, default_value_t = 24)]
        hours: u32,
    },
    /// Record readiness samples for every environment now.
    EnvHealthSample,
    /// Download non-secret environment variables as a `.env` file.
    EnvExport {
        environment: String,
        #[arg(long, default_value = ".env")]
        output: String,
    },
    /// Merge a `.env` file into an environment.
    EnvImport {
        environment: String,
        #[arg(long)]
        file: String,
    },
    /// Require HTTP Basic auth for an environment's hosts.
    Protect {
        environment: String,
        #[arg(long)]
        username: String,
        #[arg(long)]
        password: String,
    },
    /// Remove HTTP Basic auth from an environment.
    Unprotect { environment: String },
    /// Attach private registry credentials for an environment's image.
    RegistrySet {
        environment: String,
        #[arg(long)]
        server: String,
        #[arg(long)]
        username: String,
        #[arg(long)]
        password: String,
    },
    /// Remove an environment's registry credentials.
    RegistryClear { environment: String },
    /// Attach AWS ECR credentials; temporary tokens refresh automatically.
    RegistryEcr {
        environment: String,
        /// AWS region of the registry, e.g. `us-east-1`.
        #[arg(long)]
        region: String,
        /// Registry host, e.g. `123456789012.dkr.ecr.us-east-1.amazonaws.com`.
        #[arg(long)]
        server: String,
        #[arg(long)]
        access_key_id: String,
        #[arg(long)]
        secret_access_key: String,
        /// Temporary session token, for assumed roles.
        #[arg(long)]
        session_token: Option<String>,
    },
    /// Report or delete old image tags from the registry.
    RegistryPrune {
        /// Restrict the prune to one application slug.
        #[arg(long)]
        application: Option<String>,
        /// Deployments per environment whose image survives (default 10).
        #[arg(long)]
        keep: Option<usize>,
        /// Delete the tags; without it the command only reports.
        #[arg(long)]
        apply: bool,
    },
    /// List custom domains for an environment.
    Domains { environment: String },
    /// Attach a custom domain.
    DomainAdd { environment: String, hostname: String },
    /// Remove a custom domain.
    DomainRemove { domain: String },
    /// Check DNS resolution for a custom domain.
    DomainVerify { domain: String },
    /// Show a domain's certificate.
    DomainCertificate { domain: String },
    /// Issue or renew a domain certificate.
    DomainCertificateIssue { domain: String },
    /// Show a deployment.
    Deployment { deployment: i64 },
    /// Print build logs for a deployment, optionally filtering by text.
    DeploymentLogs {
        deployment: i64,
        /// Case-insensitive text to find in the logs.
        #[arg(long)]
        grep: Option<String>,
        #[arg(long, default_value_t = 500)]
        limit: u32,
        /// Lines of context around each match.
        #[arg(long, default_value_t = 0)]
        context: u32,
    },
    /// Cancel a queued or running deployment.
    DeploymentCancel { deployment: i64 },
    /// Summarize deployment durations for an environment.
    DeploymentsDurations {
        environment: String,
        #[arg(long, default_value_t = 7)]
        days: u32,
    },
    /// Download per-deployment durations as CSV.
    DeploymentsDurationsExport {
        environment: String,
        #[arg(long, default_value_t = 7)]
        days: u32,
    },
    /// Compare two deployments' image, digest, and commit.
    DeployCompare {
        #[arg(long)]
        from: i64,
        #[arg(long)]
        to: i64,
    },
    /// Stream logs for an environment.
    Logs {
        /// Environment slug; falls back to `env` in `.stratus`.
        environment: Option<String>,
        #[arg(long, default_value = "app")]
        r#type: String,
        #[arg(long, default_value_t = 200)]
        tail: i64,
        /// Only lines containing this text (case-insensitive).
        #[arg(long)]
        grep: Option<String>,
        /// Only logs from the last N seconds.
        #[arg(long)]
        since_seconds: Option<i64>,
        #[arg(long)]
        follow: bool,
    },
    /// Capture an environment's current logs into the archive.
    LogsArchive {
        /// Environment slug; falls back to `env` in `.stratus`.
        environment: Option<String>,
    },
    /// List archived log chunks (metadata only).
    LogsArchives {
        /// Environment slug; falls back to `env` in `.stratus`.
        environment: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
    /// Download retained log chunks as newline-delimited JSON.
    LogsArchiveExport {
        /// Environment slug; falls back to `env` in `.stratus`.
        environment: Option<String>,
        #[arg(long, default_value_t = 200)]
        limit: i64,
    },
    /// Search retained log chunks for a case-insensitive substring.
    LogsArchiveSearch {
        /// Environment slug; falls back to `env` in `.stratus`.
        environment: Option<String>,
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
    /// Print one archived log chunk.
    LogsArchiveShow {
        /// Environment slug; falls back to `env` in `.stratus`.
        environment: Option<String>,
        archive: i64,
    },
    /// Delete archived logs older than N days.
    LogsArchivePrune {
        /// Environment slug; falls back to `env` in `.stratus`.
        environment: Option<String>,
        #[arg(long, default_value_t = 7)]
        older_than_days: u32,
    },
    /// Show Prometheus metrics.
    Metrics,
    /// Prune old metric samples (dry run unless --confirm).
    MetricsPrune {
        #[arg(long, default_value_t = 7)]
        older_than_days: u32,
        /// Required safety flag to delete.
        #[arg(long)]
        confirm: bool,
    },
    /// Show recent Kubernetes events for an environment.
    Events {
        environment: String,
        #[arg(long, default_value_t = 100)]
        limit: u32,
    },
    /// Show hourly usage totals.
    Usage {
        #[arg(long, default_value_t = 7)]
        days: u32,
        #[arg(long)]
        organization: Option<String>,
    },
    /// List explicit grants on a database, cache, or queue.
    ResourceGrants { kind: String, name: String },
    /// Grant a user access to one managed resource.
    ResourceGrantAdd {
        kind: String,
        name: String,
        user: String,
        #[arg(long, default_value = "developer")]
        role: String,
    },
    /// Remove a managed-resource grant.
    ResourceGrantRemove { kind: String, name: String, grant: i64 },
    /// Download the usage report as CSV.
    UsageExport {
        #[arg(long, default_value_t = 7)]
        days: u32,
        #[arg(long)]
        organization: Option<String>,
        /// Write to this file instead of stdout.
        #[arg(long)]
        output: Option<String>,
    },
    /// Show API requests attributed to each token and client.
    UsageApi {
        #[arg(long, default_value_t = 30)]
        days: u32,
        #[arg(long)]
        organization: Option<String>,
        /// Application slug.
        #[arg(long)]
        application: Option<String>,
        /// Environment slug.
        #[arg(long)]
        environment: Option<String>,
        /// human | agent
        #[arg(long)]
        actor: Option<String>,
    },
    /// Show compute and API requests attributed to each environment.
    UsageEnvironments {
        #[arg(long, default_value_t = 30)]
        days: u32,
        #[arg(long)]
        organization: Option<String>,
        /// Application slug.
        #[arg(long)]
        application: Option<String>,
        /// Environment slug.
        #[arg(long)]
        environment: Option<String>,
        /// Write CSV to this file instead of a table.
        #[arg(long)]
        output: Option<String>,
    },
    /// Show daily API request totals.
    UsageApiSeries {
        #[arg(long, default_value_t = 30)]
        days: u32,
        #[arg(long)]
        organization: Option<String>,
        #[arg(long)]
        token: Option<i64>,
        #[arg(long)]
        client: Option<String>,
        /// Application slug.
        #[arg(long)]
        application: Option<String>,
        /// Environment slug.
        #[arg(long)]
        environment: Option<String>,
        /// human | agent
        #[arg(long)]
        actor: Option<String>,
        /// Write CSV to this file instead of a table.
        #[arg(long)]
        output: Option<String>,
    },
    /// Show tokens whose API usage spiked versus the prior week.
    UsageApiSpikes {
        #[arg(long)]
        organization: Option<String>,
        /// Application slug.
        #[arg(long)]
        application: Option<String>,
        /// Environment slug.
        #[arg(long)]
        environment: Option<String>,
        /// human | agent
        #[arg(long)]
        actor: Option<String>,
        /// Write CSV to this file instead of a table.
        #[arg(long)]
        output: Option<String>,
    },
    /// Download the per-token/client API usage report as CSV.
    UsageApiExport {
        #[arg(long, default_value_t = 30)]
        days: u32,
        #[arg(long)]
        organization: Option<String>,
        /// Write to this file instead of stdout.
        #[arg(long)]
        output: Option<String>,
    },
    /// One-screen agent-fleet overview: usage, approvals, spikes, expiring tokens.
    Fleet {
        #[arg(long, default_value_t = 1)]
        days: u32,
        #[arg(long)]
        organization: Option<String>,
    },
    /// List recent notification deliveries across applications.
    NotificationDeliveries {
        #[arg(long, default_value_t = 50)]
        limit: u32,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        application: Option<String>,
        #[arg(long)]
        event: Option<String>,
    },
    /// Show recent audit events.
    Audit {
        #[arg(long, default_value_t = 50)]
        limit: u32,
        #[arg(long)]
        action: Option<String>,
        #[arg(long)]
        subject_type: Option<String>,
        #[arg(long)]
        subject_id: Option<String>,
        #[arg(long)]
        actor: Option<String>,
        /// Filter by client address.
        #[arg(long)]
        ip: Option<String>,
        /// Filter by self-reported client (exact or trailing * prefix).
        #[arg(long)]
        client: Option<String>,
        /// Filter by user agent.
        #[arg(long)]
        user_agent: Option<String>,
        /// Return events older than this id (pagination).
        #[arg(long)]
        before_id: Option<i64>,
        /// Only events from the last N days.
        #[arg(long)]
        days: Option<u32>,
    },
    /// Download the audit log as CSV.
    AuditExport {
        #[arg(long, default_value = "audit-log.csv")]
        output: String,
        #[arg(long, default_value_t = 5000)]
        limit: u32,
        #[arg(long)]
        days: Option<u32>,
    },
    /// Download one resource's audit timeline as CSV.
    ResourceActivity {
        /// database, cache, queue, bucket, or environment.
        kind: String,
        name: String,
        /// Write to this file instead of stdout.
        #[arg(long)]
        output: Option<String>,
    },
    /// Download an organization's audit stream as CSV.
    OrgActivity {
        organization: String,
        /// Write to this file instead of stdout.
        #[arg(long)]
        output: Option<String>,
    },
    /// Hash and store the audit rows since the newest checkpoint.
    AuditCheckpoint,
    /// Recompute the newest audit checkpoint and report whether it matches.
    AuditVerify,
    /// Dry-run or delete audit events older than N days.
    AuditPrune {
        #[arg(long)]
        older_than_days: u32,
        /// Actually delete; without this the command only reports.
        #[arg(long)]
        apply: bool,
    },
    /// Dry-run or delete previews older than N days.
    PreviewsPrune {
        #[arg(long)]
        older_than_days: u32,
        #[arg(long)]
        application: Option<String>,
        #[arg(long)]
        pull_request: Option<i64>,
        /// Actually delete; without this the command only reports.
        #[arg(long)]
        apply: bool,
    },
    /// Retry a deployment using its stored image.
    DeploymentRetry {
        deployment: i64,
        #[arg(long)]
        no_wait: bool,
    },
    /// List organizations.
    Orgs {
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        offset: Option<u64>,
    },
    /// Create an organization.
    OrgCreate {
        #[arg(long)]
        name: String,
        #[arg(long)]
        slug: String,
        #[arg(long)]
        max_applications: Option<u32>,
        #[arg(long)]
        max_environments: Option<u32>,
        #[arg(long)]
        max_databases: Option<u32>,
        #[arg(long)]
        max_caches: Option<u32>,
        #[arg(long)]
        max_queues: Option<u32>,
        #[arg(long)]
        max_previews: Option<u32>,
        /// Comma-separated IPv4/IPv6 addresses or CIDRs allowed to use the API.
        #[arg(long)]
        api_ip_allowlist: Option<String>,
        /// API requests allowed per rolling 30-day window across the organization's tokens.
        #[arg(long)]
        api_budget: Option<i64>,
        /// Named retention tier (standard, extended, compliance).
        #[arg(long)]
        retention_tier: Option<String>,
        /// Audit retention in days (cannot exceed the platform maximum).
        #[arg(long)]
        audit_retention_days: Option<i32>,
        /// Usage retention in days (cannot exceed the platform maximum).
        #[arg(long)]
        usage_retention_days: Option<i32>,
    },
    /// Show usage summary for an organization.
    OrgOverview { organization: String },
    /// Update an organization's name, slug, or quotas.
    OrgUpdate {
        organization: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        slug: Option<String>,
        #[arg(long)]
        max_applications: Option<u32>,
        #[arg(long)]
        max_environments: Option<u32>,
        #[arg(long)]
        max_databases: Option<u32>,
        #[arg(long)]
        max_caches: Option<u32>,
        #[arg(long)]
        max_queues: Option<u32>,
        #[arg(long)]
        max_previews: Option<u32>,
        #[arg(long)]
        max_compute_seconds: Option<i64>,
        #[arg(long)]
        max_database_gib_seconds: Option<i64>,
        #[arg(long)]
        max_cache_mib_seconds: Option<i64>,
        #[arg(long)]
        max_queue_worker_seconds: Option<i64>,
        /// Webhook URL for usage threshold alerts.
        #[arg(long)]
        notification_url: Option<String>,
        /// Email for usage threshold alerts.
        #[arg(long)]
        notification_email: Option<String>,
        /// Percent of a quota that triggers an alert (0-100).
        #[arg(long)]
        usage_alert_threshold: Option<i32>,
        /// Audit retention in days (cannot exceed the platform maximum).
        #[arg(long)]
        audit_retention_days: Option<i32>,
        /// Named retention tier (standard, extended, compliance).
        #[arg(long)]
        retention_tier: Option<String>,
        /// Usage retention in days (cannot exceed the platform maximum).
        #[arg(long)]
        usage_retention_days: Option<i32>,
        /// Comma-separated IPv4/IPv6 addresses or CIDRs allowed to use the API.
        #[arg(long)]
        api_ip_allowlist: Option<String>,
        /// API requests allowed per rolling 30-day window across the organization's tokens.
        #[arg(long)]
        api_budget: Option<i64>,
        /// HMAC secret for this organization's webhooks; empty clears it.
        #[arg(long)]
        webhook_secret: Option<String>,
    },
    /// Send a sample event to the organization webhook.
    OrgWebhookTest { organization: String },
    /// Delete an empty organization.
    OrgDelete {
        organization: String,
        #[arg(long)]
        confirm: bool,
        /// Delete the organization's applications and resources too.
        #[arg(long)]
        force: bool,
    },
    /// List applications.
    Apps {
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        offset: Option<u64>,
    },
    /// Update an application's repository or branch.
    AppUpdate {
        application: String,
        #[arg(long)]
        repository: Option<String>,
        #[arg(long)]
        branch: Option<String>,
        /// Webhook URL for deployment events.
        #[arg(long)]
        notifications_url: Option<String>,
        /// Email for deployment events.
        #[arg(long)]
        notifications_email: Option<String>,
        /// HMAC-SHA256 secret for notification webhooks.
        #[arg(long)]
        webhook_secret: Option<String>,
        /// Remove the notification signing secret.
        #[arg(long)]
        clear_webhook_secret: bool,
        /// Per-application webhook URL for approval events (empty falls back to the organization).
        #[arg(long)]
        approval_webhook_url: Option<String>,
        /// HMAC-SHA256 secret for the approval webhook.
        #[arg(long)]
        approval_webhook_secret: Option<String>,
        /// Remove the approval webhook signing secret.
        #[arg(long)]
        clear_approval_webhook_secret: bool,
        /// Move the application to this organization slug.
        #[arg(long)]
        organization: Option<String>,
        /// Repository root directory.
        #[arg(long)]
        root_directory: Option<String>,
        /// Framework label.
        #[arg(long)]
        framework: Option<String>,
        /// Build commands, newline-separated.
        #[arg(long)]
        build_commands: Option<String>,
        /// Alert when a host records this many 5xx responses (0 clears).
        #[arg(long)]
        traffic_alert_5xx: Option<u32>,
        /// Alert when a host wake takes this many milliseconds (0 clears).
        #[arg(long)]
        wake_alert_ms: Option<u64>,
        /// Branch the base database for each new preview.
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        preview_database_branch: Option<bool>,
        /// Remote BuildKit address for this application's builds.
        #[arg(long)]
        buildkit_addr: Option<String>,
        /// Registered cluster to deploy into; empty string returns to local.
        #[arg(long)]
        cluster: Option<String>,
        /// Runtime identifier: laravel-rust, php-laravel, or laravel-go.
        #[arg(long)]
        runtime: Option<String>,
    },
    /// Send a sample route alert to the application's notification channels.
    AppRouteAlertTest { application: String },
    /// Copy an application's configuration and environments.
    AppDuplicate {
        application: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        slug: String,
    },
    /// Show usage and deployment summary for an application.
    AppOverview { application: String },
    /// List explicit members for an application.
    AppMembers { application: String },
    /// Add or update an application member.
    AppMemberAdd {
        application: String,
        user: String,
        #[arg(long, default_value = "developer")]
        role: String,
    },
    /// Remove an application member.
    AppMemberRemove { application: String, member: i64 },
    /// List recent notification deliveries for an application.
    Notifications {
        application: String,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        offset: Option<u64>,
        /// delivered or failed.
        #[arg(long)]
        status: Option<String>,
        /// Exact event name, e.g. deployment.succeeded.
        #[arg(long)]
        event: Option<String>,
        /// Only deliveries from the last N days.
        #[arg(long)]
        days: Option<u32>,
    },
    /// Import an application manifest: app config plus paused environments.
    AppImport {
        #[arg(long)]
        organization_id: i64,
        #[arg(long)]
        file: String,
        #[arg(long)]
        slug: Option<String>,
        #[arg(long)]
        name: Option<String>,
        /// Prefix for imported environment slugs (default `<slug>-`).
        #[arg(long)]
        prefix: Option<String>,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
        /// Report planned names and conflicts without creating anything.
        #[arg(long)]
        dry_run: bool,
    },
    /// Export an application manifest as JSON.
    AppExport {
        application: String,
        /// Include credential-like values instead of redacting them.
        #[arg(long)]
        include_secrets: bool,
        /// Write the manifest to this file instead of stdout.
        #[arg(long, short)]
        output: Option<String>,
    },
    /// Delete an application and its environments.
    AppDelete {
        application: String,
        #[arg(long)]
        confirm: bool,
    },
    /// List environments for an application.
    Envs {
        application: String,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        offset: Option<u64>,
    },
    /// List explicit grants for an environment.
    EnvMembers { environment: String },
    /// Grant a user access to one environment.
    EnvMemberAdd {
        environment: String,
        user: String,
        #[arg(long, default_value = "developer")]
        role: String,
    },
    /// Remove an environment grant.
    EnvMemberRemove { environment: String, member: i64 },
    /// Create an environment and its Kubernetes objects.
    EnvCreate {
        application: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        slug: String,
        #[arg(long, default_value = "main")]
        branch: String,
        #[arg(long)]
        host: Option<String>,
        /// Prebuilt image to deploy (does not inherit the runtime deploy command; set --deploy-command if migrations are needed).
        #[arg(long)]
        image: Option<String>,
        /// Managed resource to link, repeatable: --resource siren-db
        #[arg(long = "resource")]
        resources: Vec<String>,
        /// Enable the per-minute scheduler.
        #[arg(long)]
        scheduler: bool,
        /// Scheduler command, split on whitespace.
        #[arg(long)]
        scheduler_command: Option<String>,
        /// One-shot command run before the new image takes traffic (required for prebuilt images that need migrations).
        #[arg(long)]
        deploy_command: Option<String>,
        /// One-shot command run after the new image is live.
        #[arg(long)]
        post_deploy_command: Option<String>,
        /// Keep awake only from this UTC time (HH:MM).
        #[arg(long)]
        awake_start_utc: Option<String>,
        /// Keep awake only until this UTC time (HH:MM).
        #[arg(long)]
        awake_end_utc: Option<String>,
        /// HTTP readiness path (default /up).
        #[arg(long)]
        health_path: Option<String>,
        #[arg(long)]
        health_initial_delay_seconds: Option<u32>,
        #[arg(long)]
        health_period_seconds: Option<u32>,
        /// Container CPU request, e.g. 250m.
        #[arg(long)]
        cpu_request: Option<String>,
        /// Container CPU limit, e.g. 1.
        #[arg(long)]
        cpu_limit: Option<String>,
        /// Container memory request, e.g. 256Mi.
        #[arg(long)]
        memory_request: Option<String>,
        /// Container memory limit, e.g. 512Mi.
        #[arg(long)]
        memory_limit: Option<String>,
        /// Environment variable, repeatable: --env KEY=VALUE
        #[arg(long = "env", value_name = "KEY=VALUE")]
        env: Vec<String>,
        /// Secret variable, repeatable: --secret KEY=VALUE
        #[arg(long = "secret", value_name = "KEY=VALUE")]
        secrets: Vec<String>,
    },
    /// Delete an environment and its Kubernetes objects.
    EnvDelete { environment: String },
    /// List an environment's non-secret variables.
    EnvVars {
        /// Environment slug; falls back to `env` in `.stratus`.
        environment: Option<String>,
        /// Show real values for sensitive keys (needs manage access).
        #[arg(long)]
        reveal: bool,
    },
    /// Compare non-secret variables with another environment.
    EnvVarsDiff {
        environment: String,
        #[arg(long)]
        with: String,
    },
    /// Show environment deployment and linked-resource readiness.
    EnvStatus { environment: String },
    /// List pods for an environment.
    EnvPods { environment: String },
    /// Show a metrics summary for an environment.
    EnvMetrics { environment: String },
    /// Run a one-off command in an environment.
    EnvRun {
        environment: String,
        #[arg(long)]
        command: String,
    },
    /// List recent one-off commands for an environment.
    EnvCommands { environment: String },
    /// Print logs for a one-off command.
    EnvCommandLogs {
        environment: String,
        #[arg(long)]
        name: String,
    },
    /// Delete a one-off command Job.
    EnvCommandDelete {
        environment: String,
        #[arg(long)]
        name: String,
    },
    /// Show the canary image and readiness for an environment.
    EnvCanary { environment: String },
    /// Start a canary Deployment with a candidate image.
    EnvCanaryStart {
        environment: String,
        #[arg(long)]
        image: String,
        #[arg(long, default_value_t = 1)]
        replicas: u32,
        /// Percentage of ordinary traffic to send to the canary.
        #[arg(long, default_value_t = 0)]
        weight: u32,
    },
    /// Promote the canary image to the environment.
    EnvCanaryPromote { environment: String },
    /// Discard the canary Deployment.
    EnvCanaryAbort { environment: String },
    /// Refuse deploys, rollbacks, retries, and canary promotes.
    EnvLock { environment: String },
    /// Allow deployments again.
    EnvUnlock { environment: String },
    /// Scale an environment to zero and serve a paused page.
    EnvPause { environment: String },
    /// Resume a paused environment.
    EnvResume { environment: String },
    /// Show maintenance mode for an environment.
    EnvMaintenance { environment: String },
    /// Serve a maintenance page from the gateway.
    EnvMaintenanceOn {
        environment: String,
        #[arg(long)]
        message: Option<String>,
    },
    /// Disable maintenance mode.
    EnvMaintenanceOff { environment: String },
    /// Set environment variables (merged): KEY=VALUE ...
    EnvSet {
        environment: String,
        #[arg(value_name = "KEY=VALUE", required = true)]
        variables: Vec<String>,
    },
    /// Remove an environment variable.
    EnvUnset { environment: String, key: String },
    /// List secret keys for an environment (values are never returned).
    EnvSecrets { environment: String },
    /// Set environment secrets (merged): KEY=VALUE ...
    EnvSecretSet {
        environment: String,
        #[arg(value_name = "KEY=VALUE", required = true)]
        secrets: Vec<String>,
    },
    /// Remove one environment secret.
    EnvSecretUnset { environment: String, key: String },
    /// List managed databases for an application.
    Databases {
        application: String,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        offset: Option<u64>,
    },
    /// Create a managed database.
    DatabaseCreate {
        application: String,
        #[arg(long)]
        name: String,
        /// `postgres` or `mysql`.
        #[arg(long, default_value = "postgres")]
        engine: String,
        /// Engine version; defaults to 17 for Postgres and 8.4 for MySQL.
        #[arg(long)]
        version: Option<String>,
        #[arg(long, default_value_t = 1)]
        storage_gb: u32,
        /// Extension, repeatable: --extension vector
        #[arg(long = "extension")]
        extensions: Vec<String>,
        /// Cron schedule for automatic backups.
        #[arg(long)]
        backup_schedule: Option<String>,
        /// Scale to zero after this many idle seconds (0 disables).
        #[arg(long)]
        sleep_after_seconds: Option<u64>,
        /// Enable PgBouncer with this server-pool size.
        #[arg(long)]
        pool_size: Option<u32>,
        /// Number of streaming read replicas (0–5).
        #[arg(long)]
        read_replicas: Option<u32>,
        /// Attach an existing database instead of provisioning one.
        #[arg(long)]
        external: bool,
        /// Connection URL for an external database.
        #[arg(long)]
        url: Option<String>,
        /// External provider preset (generic, aws-rds, aws-aurora, neon, planetscale, azure-flexible-server, gcp-cloud-sql, digitalocean).
        #[arg(long)]
        provider: Option<String>,
        /// Reuse the same database on retries with this key.
        #[arg(long)]
        idempotency_key: Option<String>,
    },
    /// Delete a managed database.
    DatabaseDelete { database: String },
    /// Restart a managed database's pods.
    DatabaseRestart { database: String },
    /// Promote a read replica to primary (one-way; stops the old primary).
    DatabasePromoteReplica {
        database: String,
        #[arg(long, default_value_t = 0)]
        replica: u32,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// Stop a managed database, keeping its data.
    DatabasePause { database: String },
    /// Start a paused database.
    DatabaseResume { database: String },
    /// Show one managed database.
    Database { database: String },
    /// Update a database's storage, extensions, or backup retention.
    DatabaseUpdate {
        database: String,
        #[arg(long)]
        storage_gb: Option<u32>,
        /// Extension, repeatable: --extension vector
        #[arg(long = "extension")]
        extensions: Vec<String>,
        #[arg(long)]
        retention: Option<u32>,
        /// Cron schedule; empty disables automatic backups.
        #[arg(long)]
        backup_schedule: Option<String>,
        /// Scale to zero after this many idle seconds (0 disables).
        #[arg(long)]
        sleep_after_seconds: Option<u64>,
        /// Enable PgBouncer with this server-pool size.
        #[arg(long)]
        pool_size: Option<u32>,
        /// Number of streaming read replicas (0 disables).
        #[arg(long)]
        read_replicas: Option<u32>,
    },
    /// List extra database users.
    DatabaseUsers { database: String },
    /// Create a read-only or read-write database user.
    DatabaseUserCreate {
        database: String,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "read-only")]
        privileges: String,
    },
    /// Rotate a database user's password and return the new URL.
    DatabaseUserRotate {
        database: String,
        #[arg(long)]
        user: String,
    },
    /// Drop a database user.
    DatabaseUserDelete {
        database: String,
        #[arg(long)]
        user: String,
    },
    /// Email the 30-day usage digest to organizations with a notification email.
    UsageDigest,
    /// Send usage threshold alerts now.
    UsageAlerts,
    /// Re-send a stored notification delivery.
    NotificationRetry { delivery: i64 },
    /// Send a test notification for an application.
    NotificationTest { application: String },
    /// Email organizations whose databases have failed or stale backups.
    BackupsAlert,
    /// Show a database's size, connections, tables, and cache-hit statistics.
    DatabaseStats { database: String },
    /// Clear pg_stat_statements for a managed database.
    DatabaseSlowQueriesReset {
        database: String,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// List the slowest statements by total execution time.
    DatabaseSlowQueries {
        database: String,
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// List tables with row counts and sizes.
    DatabaseTables { database: String },
    /// List editable PostgreSQL parameters.
    DatabaseParameters { database: String },
    /// Set an editable PostgreSQL parameter.
    DatabaseParameterSet {
        database: String,
        name: String,
        #[arg(long)]
        value: String,
    },
    /// Show recent parameter changes for a database.
    DatabaseParameterHistory { database: String },
    /// List active database queries with state and duration.
    DatabaseActivity { database: String },
    /// Terminate one active backend by PID.
    DatabaseTerminate {
        database: String,
        pid: i64,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// List installed PostgreSQL extensions.
    DatabaseExtensions { database: String },
    /// Run VACUUM (ANALYZE) or ANALYZE on a database or table.
    DatabaseMaintenance {
        database: String,
        #[arg(long, default_value = "vacuum")]
        operation: String,
        #[arg(long)]
        table: Option<String>,
    },
    /// Restart a cache's pods.
    CacheRestart { cache: String },
    /// Show a cache's live memory, key, and hit statistics.
    CacheStats { cache: String },
    /// List keys matching a pattern with their type and TTL.
    CacheKeys {
        cache: String,
        #[arg(long, default_value = "*")]
        pattern: String,
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Show a key's type, TTL, and value preview.
    CacheKeyGet { cache: String, key: String },
    /// Show sampled memory/key history for a cache.
    CacheHistory {
        cache: String,
        #[arg(long, default_value_t = 24)]
        hours: u32,
    },
    /// Record a stat sample for every cache now.
    CacheSample,
    /// Delete one key from a cache.
    CacheKeyDelete { cache: String, key: String },
    /// Delete up to a limit of keys matching a glob pattern.
    CacheDeletePattern {
        cache: String,
        #[arg(long)]
        pattern: String,
        #[arg(long, default_value_t = 500)]
        limit: u32,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// Delete all keys in a cache.
    CacheFlush { cache: String },
    /// Grow a cache when its sampled memory stays above 90%.
    CacheAutoUpsize {
        cache: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Apply the database's backup retention now.
    DatabaseBackupCleanup { database: String },
    /// Show the database's automatic backup schedule.
    DatabaseBackupSchedule { database: String },
    /// Run an on-demand backup of a managed database.
    DatabaseBackup { database: String },
    /// List backups for a managed database.
    DatabaseBackups { database: String },
    /// Restore a backup into a scratch database and verify it.
    DatabaseBackupVerify { database: String, backup: String },
    /// Restore a backup into a managed database.
    DatabaseRestore {
        database: String,
        backup: String,
        /// Restore into another managed database instead of the source.
        #[arg(long)]
        target: Option<String>,
        /// Confirm the destructive restore.
        #[arg(long)]
        confirm: bool,
    },
    /// Create a new managed database from a finished backup.
    DatabaseCloneBackup {
        database: String,
        backup: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        storage_gb: Option<u32>,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// Delete a backup Job and its file.
    DatabaseBackupDelete { database: String, backup: String },
    /// Copy a finished backup to an attached S3 bucket.
    DatabaseBackupUpload {
        database: String,
        backup: String,
        #[arg(long)]
        bucket: String,
    },
    /// Recover a copy of a database as of an RFC3339 time using the WAL archive.
    DatabaseRestoreTime {
        database: String,
        /// RFC3339 instant, e.g. 2026-12-06T02:01:37Z.
        #[arg(long)]
        to: String,
        /// New database name; defaults to <db>_pitr_<stamp>.
        #[arg(long)]
        target: Option<String>,
    },
    /// Download a backup file to disk.
    DatabaseBackupDownload {
        database: String,
        backup: String,
        #[arg(long, default_value = "backup.sql")]
        output: String,
    },
    /// List object storage buckets for an application.
    Buckets { application: String },
    /// Attach an external S3-compatible bucket.
    BucketCreate {
        application: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        endpoint: String,
        #[arg(long)]
        bucket_name: String,
        #[arg(long, default_value = "us-east-1")]
        region: String,
        #[arg(long)]
        access_key_id: String,
        #[arg(long)]
        secret_access_key: String,
        #[arg(long)]
        path_style: bool,
        /// Reuse the same bucket on retries with this key.
        #[arg(long)]
        idempotency_key: Option<String>,
    },
    /// Detach an object storage bucket.
    BucketDelete { bucket: String },
    /// List objects in an attached bucket.
    BucketObjects {
        bucket: String,
        #[arg(long)]
        prefix: Option<String>,
        #[arg(long)]
        continuation: Option<String>,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Upload a text object to a bucket.
    BucketPut {
        bucket: String,
        #[arg(long)]
        key: String,
        #[arg(long)]
        content: String,
        #[arg(long, default_value = "text/plain")]
        content_type: String,
    },
    /// Delete an object from a bucket.
    BucketObjectDelete {
        bucket: String,
        #[arg(long)]
        key: String,
    },
    /// Upload a local file to a bucket.
    BucketPutFile {
        bucket: String,
        #[arg(long)]
        key: String,
        #[arg(long)]
        file: String,
    },
    /// Download an object (stdout, or --output PATH).
    BucketObjectGet {
        bucket: String,
        #[arg(long)]
        key: String,
        #[arg(long)]
        output: Option<String>,
    },
    /// Update a bucket's endpoint, region, name, path-style flag, or credentials.
    BucketUpdate {
        bucket: String,
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        region: Option<String>,
        #[arg(long)]
        bucket_name: Option<String>,
        #[arg(long)]
        path_style: Option<bool>,
        #[arg(long)]
        access_key_id: Option<String>,
        #[arg(long)]
        secret_access_key: Option<String>,
    },
    /// Delete every object under a prefix.
    BucketDeletePrefix {
        bucket: String,
        #[arg(long)]
        prefix: String,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// Create a presigned download URL for a bucket object.
    BucketPresign {
        bucket: String,
        key: String,
        #[arg(long, default_value_t = 900)]
        expires: u64,
    },
    /// Create a presigned upload URL for a bucket object.
    BucketPresignUpload {
        bucket: String,
        key: String,
        #[arg(long, default_value_t = 900)]
        expires: u64,
        /// Require the client to upload with this Content-Type.
        #[arg(long)]
        content_type: Option<String>,
    },
    /// Copy or move an object to another key.
    BucketObjectCopy {
        bucket: String,
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        /// Delete the source after copying.
        #[arg(long)]
        move_source: bool,
    },
    /// Preview a text object (truncated to 64 KiB).
    BucketObjectPreview {
        bucket: String,
        #[arg(long)]
        key: String,
    },
    /// List managed caches for an application.
    Caches {
        application: String,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        offset: Option<u64>,
    },
    /// Create a managed cache.
    CacheCreate {
        application: String,
        #[arg(long)]
        name: String,
        #[arg(long, default_value_t = 256)]
        size_mb: u32,
        #[arg(long, default_value = "allkeys-lru")]
        eviction_policy: String,
        /// Scale to zero after this many idle seconds (0 disables).
        #[arg(long)]
        sleep_after_seconds: Option<u64>,
        /// Attach an existing Redis server instead of provisioning one.
        #[arg(long)]
        external: bool,
        /// Connection URL for an external cache (redis:// or rediss://).
        #[arg(long)]
        url: Option<String>,
        /// External provider preset (generic, aws-elasticache, upstash, azure-redis, gcp-memorystore, digitalocean).
        #[arg(long)]
        provider: Option<String>,
        /// Reuse the same cache on retries with this key.
        #[arg(long)]
        idempotency_key: Option<String>,
    },
    /// Attach or skip a resource in preview environments.
    ResourcePreview {
        application: String,
        /// databases, caches, or queues.
        kind: String,
        name: String,
        /// Skip this resource in previews (default attaches it).
        #[arg(long)]
        skip: bool,
    },
    /// Delete a managed cache.
    CacheDelete { cache: String },
    /// Stop a managed cache, keeping its volume.
    CachePause { cache: String },
    /// Start a paused cache.
    CacheResume { cache: String },
    /// Show one managed cache.
    Cache { cache: String },
    /// Update a cache's size or eviction policy.
    CacheUpdate {
        cache: String,
        #[arg(long)]
        size_mb: Option<u32>,
        #[arg(long)]
        eviction_policy: Option<String>,
        /// Scale to zero after this many idle seconds (0 disables).
        #[arg(long)]
        sleep_after_seconds: Option<u64>,
    },
    /// List queue workers for an application.
    Queues {
        application: String,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        offset: Option<u64>,
    },
    /// Create a queue worker.
    QueueCreate {
        application: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        environment: String,
        #[arg(long, default_value = "default")]
        queue_name: String,
        #[arg(long, default_value_t = 1)]
        max_workers: u32,
        #[arg(long, default_value_t = 1)]
        min_workers: u32,
        /// Alert when backlog depth reaches this value (0 = off).
        #[arg(long, default_value_t = 0)]
        alert_depth: u32,
        #[arg(long)]
        fifo: bool,
        #[arg(long, default_value = "true")]
        keep_awake: bool,
        /// Worker command, split on whitespace.
        #[arg(long, default_value = "./app queue:work")]
        command: String,
        /// Backlog backend: redis (default) or sqs.
        #[arg(long, default_value = "redis")]
        backend: String,
        /// SQS queue URL (backend = sqs).
        #[arg(long)]
        queue_url: Option<String>,
        /// AWS region of the SQS queue.
        #[arg(long)]
        region: Option<String>,
        /// Override the SQS API endpoint.
        #[arg(long)]
        endpoint: Option<String>,
        #[arg(long)]
        access_key_id: Option<String>,
        #[arg(long)]
        secret_access_key: Option<String>,
        /// Reuse the same queue worker on retries with this key.
        #[arg(long)]
        idempotency_key: Option<String>,
    },
    /// Delete a queue worker.
    QueueDelete { queue: String },
    /// Show one queue worker.
    Queue { queue: String },
    /// Show the pending job depth for a queue.
    QueueDepth { queue: String },
    /// Show the sampled backlog history for a queue.
    QueueHistory {
        queue: String,
        #[arg(long, default_value_t = 24)]
        hours: u32,
    },
    /// Suggest a worker count from the current backlog and 24h history.
    QueueScaleHint { queue: String },
    /// Download a queue's sampled backlog as CSV.
    QueueHistoryExport {
        queue: String,
        #[arg(long, default_value_t = 24)]
        hours: u32,
    },
    /// Record a backlog sample for every queue now.
    QueueSample,
    /// Send queue backlog alerts now.
    QueueAlerts,
    /// List queue backlog alert dedupe windows.
    QueuesAlertsStates,
    /// Clear one queue's backlog alert dedupe window.
    QueueAlertStateClear {
        queue: String,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// Clear every queue backlog alert dedupe window.
    QueueAlertStatesClearAll {
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// Stop a queue's workers without deleting the queue.
    QueuePause { queue: String },
    /// Resume a paused queue's workers.
    QueueResume { queue: String },
    /// Delete every pending job in a queue.
    QueuePurge {
        queue: String,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// List failed jobs from an environment's database.
    FailedJobs {
        environment: String,
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Push a failed job's payload back onto its queue.
    FailedJobRetry { environment: String, job: i64 },
    /// Delete the oldest failed jobs without retrying them.
    FailedJobsPurge {
        environment: String,
        #[arg(long, default_value_t = 50)]
        limit: u32,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// Retry the oldest failed jobs in an environment.
    FailedJobsRetryAll {
        environment: String,
        #[arg(long, default_value_t = 50)]
        limit: u32,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// Delete a failed job without retrying it.
    FailedJobForget {
        environment: String,
        job: i64,
        /// Required safety flag.
        #[arg(long)]
        confirm: bool,
    },
    /// Recompute worker counts from backlog depth.
    QueueAutoscale {
        #[arg(long)]
        dry_run: bool,
    },
    /// Update a queue worker's replicas, queue, command, FIFO, or keep-awake.
    QueueUpdate {
        queue: String,
        #[arg(long)]
        max_workers: Option<u32>,
        #[arg(long)]
        min_workers: Option<u32>,
        /// Alert when backlog depth reaches this value (0 = off).
        #[arg(long)]
        alert_depth: Option<u32>,
        #[arg(long)]
        queue_name: Option<String>,
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        fifo: Option<bool>,
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        keep_awake: Option<bool>,
        /// Worker command, split on whitespace.
        #[arg(long)]
        command: Option<String>,
    },
    /// Update an environment's branch, image, host, replicas, or env vars.
    EnvUpdate {
        environment: String,
        #[arg(long)]
        branch: Option<String>,
        #[arg(long)]
        image: Option<String>,
        /// Reject images that are not pinned by digest.
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        require_image_digest: Option<bool>,
        #[arg(long)]
        host: Option<String>,
        #[arg(long)]
        replicas: Option<u32>,
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        scale_to_zero: Option<bool>,
        #[arg(long)]
        sleep_timeout_seconds: Option<u32>,
        #[arg(long)]
        min_replicas: Option<u32>,
        #[arg(long)]
        max_replicas: Option<u32>,
        #[arg(long)]
        cpu_target: Option<u32>,
        /// Remove the autoscaler.
        #[arg(long)]
        no_autoscaling: bool,
        /// Managed resource to link, repeatable: --resource siren-db
        #[arg(long = "resource")]
        resources: Vec<String>,
        /// Enable or disable the scheduler.
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        scheduler: Option<bool>,
        /// Scheduler command, split on whitespace.
        #[arg(long)]
        scheduler_command: Option<String>,
        /// One-shot command run before the new image takes traffic.
        #[arg(long)]
        deploy_command: Option<String>,
        /// One-shot command run after the new image is live.
        #[arg(long)]
        post_deploy_command: Option<String>,
        /// Replicas used inside the UTC schedule window (0 clears).
        #[arg(long)]
        scheduled_replicas: Option<u32>,
        /// Schedule start UTC HH:MM.
        #[arg(long)]
        schedule_start_utc: Option<String>,
        /// Schedule end UTC HH:MM.
        #[arg(long)]
        schedule_end_utc: Option<String>,
        /// Hold deploys until approved.
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        require_approval: Option<bool>,
        /// Send gateway security headers.
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        security_headers: Option<bool>,
        /// Comma-separated CIDRs allowed to reach the environment (blank clears).
        #[arg(long)]
        allowed_cidrs: Option<String>,
        /// Comma-separated path prefixes blocked at the edge.
        #[arg(long)]
        blocked_paths: Option<String>,
        /// Maximum request body bytes (0 clears).
        #[arg(long)]
        max_body_bytes: Option<u64>,
        /// Per-environment requests per second (0 clears); tightens the gateway global ceiling, never raises it.
        #[arg(long)]
        rate_limit_per_second: Option<u32>,
        /// Per-environment token bucket burst; only tightens the gateway global ceiling.
        #[arg(long)]
        rate_limit_burst: Option<u32>,
        /// Redirect plain HTTP to HTTPS.
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        force_https: Option<bool>,
        /// Keep awake only from this UTC time (HH:MM).
        #[arg(long)]
        awake_start_utc: Option<String>,
        /// Keep awake only until this UTC time (HH:MM).
        #[arg(long)]
        awake_end_utc: Option<String>,
        /// HTTP readiness path (default /up).
        #[arg(long)]
        health_path: Option<String>,
        #[arg(long)]
        health_initial_delay_seconds: Option<u32>,
        #[arg(long)]
        health_period_seconds: Option<u32>,
        /// Container CPU request, e.g. 250m.
        #[arg(long)]
        cpu_request: Option<String>,
        /// Container CPU limit, e.g. 1.
        #[arg(long)]
        cpu_limit: Option<String>,
        /// Container memory request, e.g. 256Mi.
        #[arg(long)]
        memory_request: Option<String>,
        /// Container memory limit, e.g. 512Mi.
        #[arg(long)]
        memory_limit: Option<String>,
        /// Environment variable to merge, repeatable: --env KEY=VALUE
        #[arg(long = "env", value_name = "KEY=VALUE")]
        env: Vec<String>,
        /// Secret to merge, repeatable: --secret KEY=VALUE
        #[arg(long = "secret", value_name = "KEY=VALUE")]
        secrets: Vec<String>,
    },
    /// Configure the GitHub webhook for an application's PR previews and deploy-on-push.
    PreviewsSetup { application: String },
    /// List pull-request previews for an application.
    Previews {
        application: String,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        offset: Option<u64>,
    },
    /// Create or update a preview.
    PreviewCreate {
        application: String,
        #[arg(long)]
        pull_request: i64,
        #[arg(long)]
        branch: String,
        #[arg(long)]
        host: Option<String>,
        #[arg(long)]
        image: Option<String>,
        #[arg(long)]
        base_environment: Option<String>,
        /// Copy the base environment's database into a preview branch.
        #[arg(long)]
        database_branch: bool,
        /// Preview env var, repeatable: --env APP_URL=http://...
        #[arg(long = "env", value_name = "KEY=VALUE")]
        env: Vec<String>,
    },
    /// Delete a preview.
    PreviewDelete { preview: i64 },
    /// Copy the base database into a fresh preview branch.
    PreviewRefresh { preview: i64 },
    /// Update a preview's branch, host, image, base environment, or env vars.
    PreviewUpdate {
        preview: i64,
        #[arg(long)]
        branch: Option<String>,
        #[arg(long)]
        host: Option<String>,
        #[arg(long)]
        image: Option<String>,
        #[arg(long)]
        environment: Option<String>,
        #[arg(long)]
        replicas: Option<u32>,
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        scale_to_zero: Option<bool>,
        #[arg(long)]
        sleep_timeout_seconds: Option<u32>,
        /// Preview environment variable, repeatable: --env KEY=VALUE
        #[arg(long = "env", value_name = "KEY=VALUE")]
        env: Vec<String>,
    },
}

/// Ready-to-paste MCP client setup for this install.
fn mcp_snippet(client: &str, mcp_url: &str, profile: Option<&str>) -> anyhow::Result<String> {
    let profile_note = match profile {
        Some(profile) => {
            format!("# Start the MCP server with STRATUS_MCP_PROFILE={profile} (or --profile {profile}).\n")
        }
        None => String::new(),
    };
    let body = match client {
        "claude" => format!(
            "# Claude Code\nexport STRATUS_TOKEN=...\nclaude mcp add --transport http stratus {mcp_url} \\\n  --header \"Authorization: Bearer $STRATUS_TOKEN\"\n"
        ),
        "codex" => format!("# Codex CLI\nexport STRATUS_TOKEN=...\ncodex mcp add stratus --url {mcp_url}\n"),
        "cursor" => format!(
            "# Cursor (~/.cursor/mcp.json); replace <token> with your API token.\n{{\n  \"mcpServers\": {{\n    \"stratus\": {{\n      \"url\": \"{mcp_url}\",\n      \"headers\": {{ \"Authorization\": \"Bearer <token>\" }}\n    }}\n  }}\n}}\n"
        ),
        "opencode" => format!(
            "# OpenCode (~/.config/opencode/opencode.json); replace <token> with your API token.\n{{\n  \"mcp\": {{\n    \"stratus\": {{\n      \"type\": \"remote\",\n      \"url\": \"{mcp_url}\",\n      \"enabled\": true,\n      \"headers\": {{ \"Authorization\": \"Bearer <token>\" }}\n    }}\n  }}\n}}\n"
        ),
        "json" => format!(
            "# Generic MCP client\n{{\n  \"mcpServers\": {{\n    \"stratus\": {{\n      \"type\": \"http\",\n      \"url\": \"{mcp_url}\",\n      \"headers\": {{ \"Authorization\": \"Bearer <token>\" }}\n    }}\n  }}\n}}\n"
        ),
        other => anyhow::bail!("unknown client `{other}`; expected claude, codex, cursor, opencode, or json"),
    };

    Ok(format!("{profile_note}{body}"))
}

fn env_flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

#[derive(Clone)]
struct Client {
    base: String,
    token: Option<String>,
    http: reqwest::Client,
    confirm: bool,
    approval: Option<i64>,
}

impl Client {
    fn new(api_url: impl Into<String>, token: Option<String>, confirm: bool, approval: Option<i64>) -> Self {
        Self {
            base: api_url.into().trim_end_matches('/').to_string(),
            token,
            http: reqwest::Client::new(),
            confirm,
            approval,
        }
    }

    fn api(&self, path: &str) -> String {
        format!("{}/api{path}", self.base)
    }

    fn request(&self, method: reqwest::Method, url: String) -> reqwest::RequestBuilder {
        let mut request = self.http.request(method, url);

        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }

        request = request.header("x-stratus-client", concat!("stratus-cli/", env!("CARGO_PKG_VERSION")));

        // A human typed this command. Agent principals still need the control
        // plane's confirmation header, which `STRATUS_CONFIRM=true` supplies
        // when an agent drives the CLI. `STRATUS_DRY_RUN=true` asks for a plan.
        if self.confirm || env_flag("STRATUS_CONFIRM") {
            request = request.header("x-stratus-confirm", "true");
        }
        if env_flag("STRATUS_DRY_RUN") {
            request = request.header("x-stratus-dry-run", "true");
        }
        if let Some(approval) = self.approval {
            request = request.header("x-stratus-approval", approval.to_string());
        }

        request
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> anyhow::Result<T> {
        let response = self
            .request(reqwest::Method::GET, self.api(path))
            .send()
            .await
            .with_context(|| format!("GET {}", self.api(path)))?;

        decode(response).await
    }

    async fn post_with_key<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
        key: Option<&str>,
    ) -> anyhow::Result<T> {
        let mut request = self.request(reqwest::Method::POST, self.api(path)).json(body);
        if let Some(key) = key {
            request = request.header("Idempotency-Key", key);
        }
        let response = request
            .send()
            .await
            .with_context(|| format!("POST {}", self.api(path)))?;

        decode(response).await
    }

    async fn post<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> anyhow::Result<T> {
        let response = self
            .request(reqwest::Method::POST, self.api(path))
            .json(body)
            .send()
            .await
            .with_context(|| format!("POST {}", self.api(path)))?;

        decode(response).await
    }

    async fn patch<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> anyhow::Result<T> {
        let response = self
            .request(reqwest::Method::PATCH, self.api(path))
            .json(body)
            .send()
            .await
            .with_context(|| format!("PATCH {}", self.api(path)))?;

        decode(response).await
    }

    async fn put<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> anyhow::Result<T> {
        let response = self
            .request(reqwest::Method::PUT, self.api(path))
            .json(body)
            .send()
            .await
            .with_context(|| format!("PUT {}", self.api(path)))?;

        decode(response).await
    }

    async fn put_bytes<T: DeserializeOwned>(
        &self,
        path: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> anyhow::Result<T> {
        let response = self
            .request(reqwest::Method::PUT, self.api(path))
            .header(reqwest::header::CONTENT_TYPE, content_type)
            .body(bytes)
            .send()
            .await
            .with_context(|| format!("PUT {}", self.api(path)))?;

        decode(response).await
    }

    async fn get_bytes(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        let response = self
            .request(reqwest::Method::GET, self.api(path))
            .send()
            .await
            .with_context(|| format!("GET {}", self.api(path)))?;

        let status = response.status();
        let bytes = response.bytes().await?.to_vec();

        if !status.is_success() {
            anyhow::bail!("request failed: {status} {}", String::from_utf8_lossy(&bytes));
        }

        Ok(bytes)
    }

    async fn get_text(&self, path: &str) -> anyhow::Result<String> {
        let response = self
            .request(reqwest::Method::GET, self.api(path))
            .send()
            .await
            .with_context(|| format!("GET {}", self.api(path)))?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        if !status.is_success() {
            bail!("request failed: {status} {body}");
        }

        Ok(body)
    }

    async fn delete(&self, path: &str) -> anyhow::Result<()> {
        let response = self
            .request(reqwest::Method::DELETE, self.api(path))
            .send()
            .await
            .with_context(|| format!("DELETE {}", self.api(path)))?;
        let status = response.status();
        let body = response.text().await.unwrap_or_default();

        if let Some(message) = approval_required_message(&body) {
            bail!("{message}");
        }
        if status.is_success() {
            return Ok(());
        }

        bail!("DELETE {} failed: {} {}", self.api(path), status, body)
    }

    async fn delete_json<T: DeserializeOwned>(&self, path: &str) -> anyhow::Result<T> {
        let response = self
            .request(reqwest::Method::DELETE, self.api(path))
            .send()
            .await
            .with_context(|| format!("DELETE {}", self.api(path)))?;

        decode(response).await
    }

    async fn health(&self) -> anyhow::Result<String> {
        let url = format!("{}/up", self.base);
        let response = self.http.get(&url).send().await.with_context(|| format!("GET {url}"))?;

        if response.status().is_success() {
            Ok("ok".to_string())
        } else {
            bail!("control plane returned {}", response.status())
        }
    }
}

/// A `202 approval_required` body turned into an actionable error, if it is one.
fn approval_required_message(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    if value.get("code").and_then(serde_json::Value::as_str) != Some("approval_required") {
        return None;
    }
    let id = value
        .get("approval_id")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let summary = value
        .get("summary")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("destructive action");

    Some(format!(
        "approval required: {summary}. After a human approves it, retry the same command with --approval {id} (or STRATUS_APPROVAL={id})."
    ))
}

async fn decode<T: DeserializeOwned>(response: reqwest::Response) -> anyhow::Result<T> {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();

    if !status.is_success() {
        bail!("request failed: {status} {body}");
    }

    if status == reqwest::StatusCode::ACCEPTED
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(&body)
        && value.get("code").and_then(serde_json::Value::as_str) == Some("approval_required")
    {
        bail!(
            "approval required: {}. After a human approves it, retry the same command with --approval {} (or STRATUS_APPROVAL={}).",
            value
                .get("summary")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("destructive action"),
            value
                .get("approval_id")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
            value
                .get("approval_id")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0),
        );
    }

    serde_json::from_str(&body).with_context(|| format!("failed to decode response: {body}"))
}

#[derive(Debug, Deserialize, Serialize)]
struct Organization {
    id: i64,
    name: String,
    slug: String,
}

#[derive(Debug, Serialize)]
struct StoreOrganization {
    name: String,
    slug: String,
    max_applications: Option<u32>,
    max_environments: Option<u32>,
    max_databases: Option<u32>,
    max_caches: Option<u32>,
    max_queues: Option<u32>,
    max_previews: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_ip_allowlist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_request_budget: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retention_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    audit_retention_days: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage_retention_days: Option<i32>,
}

#[derive(Debug, Serialize)]
struct UpdateOrganization {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    slug: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_applications: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_environments: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_databases: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_caches: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_queues: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_previews: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_compute_seconds: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_database_gib_seconds: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_cache_mib_seconds: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_queue_worker_seconds: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notification_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notification_email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage_alert_threshold: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    audit_retention_days: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retention_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage_retention_days: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_ip_allowlist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_request_budget: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    webhook_secret: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Application {
    id: i64,
    organization_id: i64,
    name: String,
    slug: String,
    region: String,
    runtime: String,
    notifications_url: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Environment {
    id: i64,
    name: String,
    slug: String,
    branch: String,
    status: String,
    #[serde(default)]
    settings: Option<String>,
}

impl Environment {
    /// Staged configuration entries waiting for the next deploy.
    fn staged(&self) -> i64 {
        let Some(settings) = self
            .settings
            .as_deref()
            .and_then(|settings| serde_json::from_str::<serde_json::Value>(settings).ok())
        else {
            return 0;
        };

        settings
            .get("pending")
            .and_then(serde_json::Value::as_object)
            .map(|pending| {
                pending
                    .values()
                    .map(|section| match section {
                        serde_json::Value::Object(entries) => entries.len() as i64,
                        _ => 1,
                    })
                    .sum()
            })
            .unwrap_or(0)
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct Preview {
    id: i64,
    pull_request: i64,
    branch: String,
    host: String,
    status: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct Deployment {
    id: i64,
    environment_id: i64,
    commit_sha: String,
    status: String,
    failure_reason: Option<String>,
    image: Option<String>,
    digest: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct EnvironmentVariables {
    environment: String,
    variables: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct EnvironmentSecrets {
    environment: String,
    keys: Vec<String>,
}

#[derive(Debug, Serialize)]
struct DeployRequest {
    image: Option<String>,
    commit: Option<String>,
}

#[derive(Debug, Serialize)]
struct CreatePreview {
    pull_request: i64,
    branch: String,
    host: Option<String>,
    image: Option<String>,
    environment: Option<String>,
    database_branch: bool,
    env: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Debug, Serialize)]
struct CreateEnvironment {
    name: String,
    slug: String,
    branch: String,
    host: Option<String>,
    image: Option<String>,
    resources: Option<Vec<String>>,
    scheduler: Option<bool>,
    scheduler_command: Option<Vec<String>>,
    deploy_command: Option<String>,
    post_deploy_command: Option<String>,
    awake_start_utc: Option<String>,
    awake_end_utc: Option<String>,
    health_path: Option<String>,
    health_initial_delay_seconds: Option<u32>,
    health_period_seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu_request: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu_limit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_request: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_limit: Option<String>,
    env: Option<std::collections::BTreeMap<String, String>>,
    secrets: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Debug, Serialize)]
struct UpdateEnvironment {
    branch: Option<String>,
    image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    require_image_digest: Option<bool>,
    host: Option<String>,
    replicas: Option<u32>,
    scale_to_zero: Option<bool>,
    sleep_timeout_seconds: Option<u32>,
    min_replicas: Option<u32>,
    max_replicas: Option<u32>,
    target_cpu_percent: Option<u32>,
    autoscaling: Option<bool>,
    resources: Option<Vec<String>>,
    scheduler: Option<bool>,
    scheduler_command: Option<Vec<String>>,
    deploy_command: Option<String>,
    post_deploy_command: Option<String>,
    scheduled_replicas: Option<u32>,
    schedule_start_utc: Option<String>,
    schedule_end_utc: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    require_approval: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    security_headers: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    allowed_cidrs: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocked_paths: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_body_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rate_limit_per_second: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rate_limit_burst: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    force_https: Option<bool>,
    awake_start_utc: Option<String>,
    awake_end_utc: Option<String>,
    health_path: Option<String>,
    health_initial_delay_seconds: Option<u32>,
    health_period_seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu_request: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu_limit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_request: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_limit: Option<String>,
    secrets: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Resource {
    name: String,
    spec: serde_json::Value,
    status: serde_json::Value,
}

#[derive(Debug, Deserialize, Serialize)]
struct Backup {
    name: String,
    status: String,
    started_at: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct DomainRecord {
    id: i64,
    hostname: String,
    kind: String,
    status: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct AuditEvent {
    id: i64,
    actor: String,
    action: String,
    subject_type: String,
    subject_id: String,
    created_at: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct Release {
    id: i64,
    image: Option<String>,
    digest: Option<String>,
    commit_sha: String,
    created_at: String,
}

#[derive(Debug, Serialize)]
struct CreateApplication {
    organization_id: i64,
    name: String,
    slug: String,
    region: String,
    repository: Option<String>,
    branch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    cluster: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runtime: Option<String>,
}

#[derive(Debug, Serialize)]
struct UpdateApplication {
    repository: Option<String>,
    branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notifications_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notifications_email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notifications_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    approval_webhook_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    approval_webhook_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    organization: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    root_directory: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    framework: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    build_commands: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    traffic_alert_5xx: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wake_alert_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    preview_database_branch: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    buildkit_addr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cluster: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runtime: Option<String>,
}

#[derive(Debug, Serialize)]
struct CreateDatabase {
    name: String,
    engine: String,
    version: String,
    storage_gb: u32,
    extensions: Vec<String>,
    backup_schedule: Option<String>,
    sleep_after_seconds: Option<u64>,
    pool_size: Option<u32>,
    read_replicas: Option<u32>,
    external: bool,
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<String>,
}

#[derive(Debug, Serialize)]
struct CreateCache {
    name: String,
    size_mb: u32,
    eviction_policy: String,
    sleep_after_seconds: Option<u64>,
    external: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<String>,
}

#[derive(Debug, Serialize)]
struct CreateQueue {
    name: String,
    environment: String,
    queue_name: String,
    max_workers: u32,
    min_workers: u32,
    alert_depth: u32,
    fifo: bool,
    keep_awake: bool,
    command: Vec<String>,
    backend: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    queue_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    access_key_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    secret_access_key: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct DeployResponse {
    deployment_id: i64,
    status: String,
    #[serde(default)]
    environment: Option<String>,
    #[serde(default)]
    approval_id: Option<i64>,
    #[serde(default)]
    approval_digest: Option<String>,
    #[serde(default)]
    approval_expires_at: Option<String>,
    #[serde(default)]
    warnings: Vec<String>,
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let config = RepoConfig::load();
    let api_url = cli
        .api_url
        .clone()
        .or_else(|| config.api_url.clone())
        .unwrap_or_else(|| "http://127.0.0.1:8000".to_string());
    let client = Client::new(api_url, cli.token.clone(), cli.yes, cli.approval);

    match run(cli, client, &config).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli, client: Client, config: &RepoConfig) -> anyhow::Result<()> {
    match cli.command {
        Command::Search { query } => {
            let result: serde_json::Value = client.get(&format!("/search?q={}", url_encode(&query))).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{} result(s) for {query}", result["total"].as_i64().unwrap_or(0));
                for (field, title) in [
                    ("applications", "applications"),
                    ("environments", "environments"),
                    ("resources", "resources"),
                    ("buckets", "buckets"),
                    ("domains", "domains"),
                ] {
                    let entries = result[field].as_array().cloned().unwrap_or_default();
                    if entries.is_empty() {
                        continue;
                    }
                    println!("{title}:");
                    for entry in entries {
                        let label = entry["slug"]
                            .as_str()
                            .or_else(|| entry["name"].as_str())
                            .or_else(|| entry["hostname"].as_str())
                            .unwrap_or("-");
                        let kind = entry["kind"].as_str().unwrap_or("");
                        println!("  {label} {kind}");
                    }
                }
            }
        }
        Command::RoutesIssue { host } => {
            let result: serde_json::Value = client
                .post(&format!("/routes/{}/issue", url_encode(&host)), &serde_json::json!({}))
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "issued certificate for {host}: {} ({} days)",
                    result["issuer"].as_str().unwrap_or("?"),
                    result["days_remaining"].as_i64().unwrap_or(0)
                );
            }
        }
        Command::RoutesRemoveTls { host } => {
            let result: serde_json::Value = client
                .delete_json(&format!("/routes/{}/certificate", url_encode(&host)))
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "removed certificate for {host}: tls {}",
                    result["state"].as_str().unwrap_or("missing")
                );
            }
        }
        Command::HealthAlerts => {
            let result: serde_json::Value = client.post("/health/alerts", &serde_json::json!({})).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{} environment health alert(s) sent",
                    result["sent"].as_i64().unwrap_or(0)
                );
            }
        }
        Command::CertificatesAlerts { days } => {
            let mut path = String::from("/certificates/alerts");
            if let Some(days) = days {
                path.push_str(&format!("?days={days}"));
            }
            let result: serde_json::Value = client.post(&path, &serde_json::json!({})).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{} certificate alert(s) sent", result["sent"].as_i64().unwrap_or(0));
            }
        }
        Command::RoutesAlerts => {
            let result: serde_json::Value = client.post("/routes/alerts", &serde_json::json!({})).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{} route alert(s) sent", result["sent"].as_i64().unwrap_or(0));
            }
        }
        Command::RoutesAlertsHistory { limit } => {
            let result: serde_json::Value = client.get(&format!("/routes/alerts/history?limit={limit}")).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let rows = result["alerts"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|alert| {
                        let action = alert["action"].as_str().unwrap_or("");
                        let event = match action {
                            "route.alert_sent" => "sent",
                            "route.alert_failed" => "failed",
                            "route.alert_state_cleared" => "cleared",
                            _ => "cleared-all",
                        };
                        let detail = match action {
                            "route.alert_sent" => format!(
                                "{} {} / {}",
                                alert["metadata"]["kind"].as_str().unwrap_or("-"),
                                alert["metadata"]["value"].as_i64().unwrap_or(0),
                                alert["metadata"]["threshold"].as_i64().unwrap_or(0)
                            ),
                            "route.alert_failed" => alert["metadata"]["error"].as_str().unwrap_or("-").to_string(),
                            _ => format!(
                                "{} window(s){}",
                                alert["metadata"]["deleted"].as_i64().unwrap_or(0),
                                alert["metadata"]["kind"]
                                    .as_str()
                                    .map(|kind| format!(" · {kind}"))
                                    .unwrap_or_default()
                            ),
                        };
                        vec![
                            alert["created_at"].as_str().unwrap_or("-").to_string(),
                            alert["subject_id"].as_str().unwrap_or("-").to_string(),
                            event.to_string(),
                            detail,
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["WHEN", "HOST", "EVENT", "DETAIL"], &rows);
            }
        }
        Command::RoutesAlertsStates => {
            let result: serde_json::Value = client.get("/routes/alerts/states").await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let rows = result["states"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|state| {
                        vec![
                            state["host"].as_str().unwrap_or("-").to_string(),
                            state["kind"].as_str().unwrap_or("-").to_string(),
                            state["last_value"].as_i64().unwrap_or(0).to_string(),
                            state["alerted_at"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["HOST", "SIGNAL", "LAST", "ALERTED"], &rows);
            }
        }
        Command::RoutesAlertStateClear { host, kind, confirm } => {
            let mut path = format!("/routes/alerts/states/{}?confirm={confirm}", url_encode(&host));
            if let Some(kind) = kind.filter(|kind| !kind.is_empty()) {
                path.push_str(&format!("&kind={}", url_encode(&kind)));
            }
            let result: serde_json::Value = client.delete_json(&path).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "cleared {} alert window(s) for {host}",
                    result["deleted"].as_i64().unwrap_or(0)
                );
            }
        }
        Command::RoutesAlertStatesClearAll { confirm } => {
            let result: serde_json::Value = client
                .delete_json(&format!("/routes/alerts/states?confirm={confirm}"))
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("cleared {} alert window(s)", result["deleted"].as_i64().unwrap_or(0));
            }
        }
        Command::RoutesSample => {
            let result: serde_json::Value = client.post("/routes/sample", &serde_json::json!({})).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{} route sample(s) recorded", result["sampled"].as_i64().unwrap_or(0));
            }
        }
        Command::RoutesWakes { hours } => {
            let result: serde_json::Value = client.get(&format!("/routes/wakes?hours={hours}")).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let rows = result["wakes"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|wake| {
                        vec![
                            wake["host"].as_str().unwrap_or("-").to_string(),
                            wake["wake_ms"]
                                .as_i64()
                                .map(|milliseconds| format!("{:.1}s", milliseconds as f64 / 1000.0))
                                .unwrap_or_else(|| "-".to_string()),
                            wake["sampled_at"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["HOST", "WAKE", "WHEN"], &rows);
            }
        }
        Command::RoutesTrafficExport { hours, host } => {
            let mut path = format!("/routes/traffic/export?hours={hours}");
            if let Some(host) = host.filter(|host| !host.is_empty()) {
                path.push_str(&format!("&host={}", url_encode(&host)));
            }
            print!("{}", client.get_text(&path).await?);
        }
        Command::Schedules => {
            let result: serde_json::Value = client.get("/scheduled-runs").await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{:<22} {:<10} STARTED", "TASK", "STATUS");
                for run in result["runs"].as_array().cloned().unwrap_or_default() {
                    println!(
                        "{:<22} {:<10} {}",
                        run["task"].as_str().unwrap_or("-"),
                        run["status"].as_str().unwrap_or("-"),
                        run["started_at"].as_str().unwrap_or("-")
                    );
                }
            }
        }
        Command::SchedulesRetentionPreview { days } => {
            let result: serde_json::Value = client
                .get(&format!("/scheduled-runs/retention-preview?days={days}"))
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let rows = vec![
                    vec![
                        "audit".to_string(),
                        format!("{} event(s)", result["audit"]["matched"].as_u64().unwrap_or(0)),
                        format!("older than {days} days"),
                    ],
                    vec![
                        "deployments".to_string(),
                        format!(
                            "{} deployment(s)",
                            result["deployments"]["would_delete"].as_u64().unwrap_or(0)
                        ),
                        format!(
                            "keeps {} latest success(es); {} matched",
                            result["deployments"]["kept_latest"].as_u64().unwrap_or(0),
                            result["deployments"]["matched"].as_u64().unwrap_or(0)
                        ),
                    ],
                    vec![
                        "previews".to_string(),
                        format!("{} preview(s)", result["previews"]["matched"].as_u64().unwrap_or(0)),
                        result["previews"]["rows"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default()
                            .iter()
                            .map(|preview| {
                                format!(
                                    "{} #{}",
                                    preview["application"].as_str().unwrap_or("-"),
                                    preview["pull_request"].as_i64().unwrap_or(0)
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(", "),
                    ],
                    vec![
                        "metric samples".to_string(),
                        format!(
                            "{} sample(s)",
                            result["metric_samples"]["matched"].as_u64().unwrap_or(0)
                        ),
                        result["metric_samples"]["tables"]
                            .as_object()
                            .map(|tables| {
                                tables
                                    .iter()
                                    .map(|(table, count)| format!("{table} {count}"))
                                    .collect::<Vec<_>>()
                                    .join(" · ")
                            })
                            .unwrap_or_default(),
                    ],
                ];
                print_table(&["TASK", "WOULD DELETE", "DETAIL"], &rows);
            }
        }
        Command::SchedulesRun { task, confirm } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/scheduled-runs/{}/run", url_encode(&task)),
                    &serde_json::json!({ "confirm": confirm }),
                )
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{}: {}",
                    result["task"].as_str().unwrap_or(&task),
                    result["status"].as_str().unwrap_or("?")
                );
            }
        }
        Command::Routes {
            application,
            state,
            tls,
            page,
            per_page,
        } => {
            let mut path = String::from("/routes");
            let mut parts = Vec::new();
            for (key, value) in [("application", application), ("state", state), ("tls", tls)] {
                if let Some(value) = value.filter(|value| !value.is_empty()) {
                    parts.push(format!("{key}={}", url_encode(&value)));
                }
            }
            parts.push(format!("page={page}"));
            parts.push(format!("per_page={per_page}"));
            path.push('?');
            path.push_str(&parts.join("&"));
            let result: serde_json::Value = client.get(&path).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{:<40} {:<20} {:<18} {:<8} {:<9} {:<9} WAKE",
                    "HOST", "APPLICATION", "ENVIRONMENT", "TLS", "REQUESTS", "5XX"
                );
                for route in result["routes"].as_array().cloned().unwrap_or_default() {
                    let wake = route["wake_ms"]
                        .as_i64()
                        .map(|milliseconds| format!("{:.1}s", milliseconds as f64 / 1000.0))
                        .unwrap_or_else(|| "-".to_string());
                    println!(
                        "{:<40} {:<20} {:<18} {:<8} {:<9} {:<9} {}",
                        route["host"].as_str().unwrap_or("-"),
                        route["application"].as_str().unwrap_or("-"),
                        route["environment"].as_str().unwrap_or("-"),
                        route["tls"]["state"].as_str().unwrap_or("-"),
                        route["requests"].as_i64().unwrap_or(0),
                        route["errors_5xx"].as_i64().unwrap_or(0),
                        wake
                    );
                }
                println!(
                    "{} hosts · page {}/{}",
                    result["total"].as_i64().unwrap_or(0),
                    result["page"].as_i64().unwrap_or(1),
                    result["pages"].as_i64().unwrap_or(0).max(1)
                );
            }
        }
        Command::Status => {
            let status = client.health().await?;
            if cli.json {
                println!("{}", serde_json::json!({ "status": status }));
            } else {
                println!("control plane: {status} ({})", client.base);
            }
        }
        Command::Auth {
            name,
            scopes,
            expires_in_days,
        } => {
            let response: serde_json::Value = client
                .post(
                    "/tokens",
                    &serde_json::json!({
                        "name": name,
                        "scopes": (!scopes.is_empty()).then_some(scopes),
                        "expires_in_days": expires_in_days,
                    }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!(
                    "token created ({}): {}",
                    response["scopes"].as_str().unwrap_or("read,write"),
                    response["token"].as_str().unwrap_or("?")
                );
                println!("export STRATUS_TOKEN=<token>");
            }
        }
        Command::Users => {
            let users: Vec<serde_json::Value> = client.get("/users").await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&users)?);
            } else {
                let rows = users
                    .iter()
                    .map(|user| {
                        vec![
                            user["id"].to_string(),
                            user["name"].as_str().unwrap_or("-").to_string(),
                            user["email"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["ID", "NAME", "EMAIL"], &rows);
            }
        }
        Command::UserCreate { name, email, password } => {
            let user: serde_json::Value = client
                .post(
                    "/users",
                    &serde_json::json!({ "name": name, "email": email, "password": password }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&user)?);
            } else {
                println!(
                    "created user {} <{}>",
                    user["name"].as_str().unwrap_or("-"),
                    user["email"].as_str().unwrap_or("-")
                );
            }
        }
        Command::UserPassword { user, password } => {
            let _: serde_json::Value = client
                .patch(&format!("/users/{user}"), &serde_json::json!({ "password": password }))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "updated": user }));
            } else {
                println!("updated password for user {user}");
            }
        }
        Command::UserDelete { user } => {
            client.delete(&format!("/users/{user}")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": user }));
            } else {
                println!("deleted user {user}");
            }
        }
        Command::Roles { organization } => {
            let roles: Vec<serde_json::Value> = client.get(&format!("/organizations/{organization}/roles")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&roles)?);
            } else if roles.is_empty() {
                println!("no custom roles");
            } else {
                println!("{:<24} {:<28} {:<12} PERMISSIONS", "NAME", "ASSIGNED AS", "BASE");
                for role in &roles {
                    let permissions = role["permissions"]
                        .as_array()
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|item| item.as_str())
                                .collect::<Vec<_>>()
                                .join(",")
                        })
                        .unwrap_or_default();
                    println!(
                        "{:<24} {:<28} {:<12} {}",
                        role["name"].as_str().unwrap_or("-"),
                        role["role"].as_str().unwrap_or("-"),
                        role["base_role"].as_str().unwrap_or("-"),
                        permissions
                    );
                }
            }
        }
        Command::RoleCreate {
            organization,
            name,
            base_role,
            permissions,
        } => {
            let mut body = serde_json::json!({ "name": name, "base_role": base_role });
            if !permissions.is_empty() {
                body["permissions"] = serde_json::json!(permissions);
            }
            let role: serde_json::Value = client
                .post(&format!("/organizations/{organization}/roles"), &body)
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&role)?);
            } else {
                println!(
                    "role {} created as {} (base {})",
                    role["name"].as_str().unwrap_or("-"),
                    role["role"].as_str().unwrap_or("-"),
                    role["base_role"].as_str().unwrap_or("-")
                );
            }
        }
        Command::RoleUpdate {
            organization,
            role,
            permissions,
        } => {
            let updated: serde_json::Value = client
                .patch(
                    &format!("/organizations/{organization}/roles/{role}"),
                    &serde_json::json!({ "permissions": permissions }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&updated)?);
            } else {
                println!("updated {}", updated["role"].as_str().unwrap_or(&role));
            }
        }
        Command::RoleDelete { organization, role } => {
            client
                .delete(&format!("/organizations/{organization}/roles/{role}"))
                .await?;
            println!("role {role} deleted");
        }
        Command::Members { organization } => {
            let members: Vec<serde_json::Value> = client.get(&format!("/organizations/{organization}/members")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&members)?);
            } else {
                let rows = members
                    .iter()
                    .map(|member| {
                        vec![
                            member["id"].to_string(),
                            member["user"]["email"].as_str().unwrap_or("-").to_string(),
                            member["role"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["ID", "EMAIL", "ROLE"], &rows);
            }
        }
        Command::Invite {
            organization,
            email,
            role,
        } => {
            let invitation: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/invitations"),
                    &serde_json::json!({ "email": email, "role": role }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&invitation)?);
            } else {
                println!(
                    "invited {} as {}: {}",
                    invitation["email"].as_str().unwrap_or("-"),
                    invitation["role"].as_str().unwrap_or("-"),
                    invitation["url"].as_str().unwrap_or("-")
                );
            }
        }
        Command::Invitations { organization } => {
            let invitations: Vec<serde_json::Value> = client
                .get(&format!("/organizations/{organization}/invitations"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&invitations)?);
            } else {
                let rows = invitations
                    .iter()
                    .map(|invitation| {
                        vec![
                            invitation["id"].to_string(),
                            invitation["email"].as_str().unwrap_or("-").to_string(),
                            invitation["role"].as_str().unwrap_or("-").to_string(),
                            invitation["expires_at"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["ID", "EMAIL", "ROLE", "EXPIRES"], &rows);
            }
        }
        Command::InvitationResend {
            organization,
            invitation,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/invitations/{invitation}/resend"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "resent invitation to {}: {}",
                    result["email"].as_str().unwrap_or("-"),
                    result["url"].as_str().unwrap_or("-")
                );
            }
        }
        Command::InvitationRevoke {
            organization,
            invitation,
        } => {
            client
                .delete(&format!("/organizations/{organization}/invitations/{invitation}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "revoked": invitation }));
            } else {
                println!("revoked invitation {invitation}");
            }
        }
        Command::AuditSubscriptions { organization } => {
            let subscriptions: Vec<serde_json::Value> = client
                .get(&format!("/organizations/{organization}/audit-subscriptions"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&subscriptions)?);
            } else {
                let rows = subscriptions
                    .iter()
                    .map(|subscription| {
                        vec![
                            subscription["id"].to_string(),
                            subscription["url"].as_str().unwrap_or("-").to_string(),
                            subscription["actions"].as_str().unwrap_or("*").to_string(),
                            if subscription["active"].as_bool().unwrap_or(false) {
                                "active".to_string()
                            } else {
                                "paused".to_string()
                            },
                            if subscription["has_secret"].as_bool().unwrap_or(false) {
                                "signed".to_string()
                            } else {
                                "-".to_string()
                            },
                            subscription["last_delivered_at"]
                                .as_str()
                                .unwrap_or("never")
                                .to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["ID", "URL", "ACTIONS", "STATE", "SECRET", "LAST DELIVERY"], &rows);
            }
        }
        Command::AuditSubscriptionCreate {
            organization,
            url,
            actions,
            actors,
            clients,
            secret,
        } => {
            let mut body = serde_json::json!({ "url": url, "actions": actions, "actors": actors, "clients": clients });
            if let Some(secret) = secret {
                body["secret"] = serde_json::Value::String(secret);
            }
            let subscription: serde_json::Value = client
                .post(&format!("/organizations/{organization}/audit-subscriptions"), &body)
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&subscription)?);
            } else {
                println!(
                    "created audit webhook {} ({}), actions {}",
                    subscription["id"],
                    subscription["url"].as_str().unwrap_or("-"),
                    subscription["actions"].as_str().unwrap_or("*")
                );
            }
        }
        Command::AuditSubscriptionUpdate {
            organization,
            subscription,
            url,
            actions,
            actors,
            clients,
            secret,
            inactive,
            active,
        } => {
            let mut body = serde_json::Map::new();
            if let Some(url) = url {
                body.insert("url".to_string(), serde_json::Value::String(url));
            }
            if let Some(actions) = actions {
                body.insert("actions".to_string(), serde_json::Value::String(actions));
            }
            if let Some(actors) = actors {
                body.insert("actors".to_string(), serde_json::Value::String(actors));
            }
            if let Some(clients) = clients {
                body.insert("clients".to_string(), serde_json::Value::String(clients));
            }
            if let Some(secret) = secret {
                body.insert("secret".to_string(), serde_json::Value::String(secret));
            }
            if inactive {
                body.insert("active".to_string(), serde_json::Value::Bool(false));
            } else if active {
                body.insert("active".to_string(), serde_json::Value::Bool(true));
            }
            if body.is_empty() {
                anyhow::bail!("pass --url, --actions, --actors, --clients, --secret, --active, or --inactive");
            }

            let updated: serde_json::Value = client
                .patch(
                    &format!("/organizations/{organization}/audit-subscriptions/{subscription}"),
                    &serde_json::Value::Object(body),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&updated)?);
            } else {
                println!(
                    "audit webhook {subscription} is now {} with actions {}",
                    if updated["active"].as_bool().unwrap_or(false) {
                        "active"
                    } else {
                        "paused"
                    },
                    updated["actions"].as_str().unwrap_or("*")
                );
            }
        }
        Command::AuditSubscriptionDelete {
            organization,
            subscription,
        } => {
            client
                .delete(&format!(
                    "/organizations/{organization}/audit-subscriptions/{subscription}"
                ))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": subscription }));
            } else {
                println!("deleted audit webhook {subscription} from {organization}");
            }
        }
        Command::AuditSubscriptionDeliveries {
            organization,
            subscription,
            limit,
        } => {
            let deliveries: Vec<serde_json::Value> = client
                .get(&format!(
                    "/organizations/{organization}/audit-subscriptions/{subscription}/deliveries?limit={limit}"
                ))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&deliveries)?);
            } else {
                let rows = deliveries
                    .iter()
                    .map(|delivery| {
                        vec![
                            delivery["created_at"].as_str().unwrap_or("-").to_string(),
                            delivery["event"].as_str().unwrap_or("-").to_string(),
                            delivery["events"].as_i64().unwrap_or(0).to_string(),
                            delivery["status"]
                                .as_i64()
                                .map(|status| status.to_string())
                                .unwrap_or_else(|| "-".to_string()),
                            delivery["error"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["WHEN", "RESULT", "EVENTS", "STATUS", "ERROR"], &rows);
            }
        }
        Command::AuditSubscriptionTest {
            organization,
            subscription,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/audit-subscriptions/{subscription}/test"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "sent test event to audit webhook {subscription} (HTTP {})",
                    result["status"].as_u64().unwrap_or(0)
                );
            }
        }
        Command::AuditSubscriptionDispatch {
            organization,
            subscription,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/audit-subscriptions/{subscription}/dispatch"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "delivered {} audit event(s) for subscription {subscription}",
                    result["delivered"].as_u64().unwrap_or(0)
                );
            }
        }
        Command::AuditSubscriptionRedeliver {
            organization,
            subscription,
            event_id,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/audit-subscriptions/{subscription}/redeliver"),
                    &serde_json::json!({ "event_id": event_id }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "redelivered event {} ({}) — HTTP {}",
                    result["event_id"].as_i64().unwrap_or(0),
                    result["action"].as_str().unwrap_or("-"),
                    result["status"].as_u64().unwrap_or(0)
                );
            }
        }
        Command::MemberAdd {
            organization,
            user,
            role,
        } => {
            let member: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/members"),
                    &serde_json::json!({ "user": user, "role": role }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&member)?);
            } else {
                println!(
                    "added {} as {} to {organization}",
                    member["user"]["email"].as_str().unwrap_or("-"),
                    member["role"].as_str().unwrap_or("-")
                );
            }
        }
        Command::MemberRole {
            organization,
            membership,
            role,
        } => {
            let member: serde_json::Value = client
                .patch(
                    &format!("/organizations/{organization}/members/{membership}"),
                    &serde_json::json!({ "role": role }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&member)?);
            } else {
                println!(
                    "membership {membership} is now {}",
                    member["role"].as_str().unwrap_or("-")
                );
            }
        }
        Command::MemberRemove {
            organization,
            membership,
        } => {
            client
                .delete(&format!("/organizations/{organization}/members/{membership}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "removed": membership }));
            } else {
                println!("removed membership {membership} from {organization}");
            }
        }
        Command::Clusters => {
            let payload: serde_json::Value = client.get("/clusters").await?;
            let clusters = payload["data"].as_array().cloned().unwrap_or_default();

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&clusters)?);
            } else if clusters.is_empty() {
                println!("no clusters registered");
            } else {
                println!(
                    "{:<20} {:<32} {:<20} {:<28} CREATED",
                    "NAME", "API", "NAMESPACE", "GATEWAY"
                );
                for cluster in clusters {
                    println!(
                        "{:<20} {:<32} {:<20} {:<28} {}",
                        cluster["name"].as_str().unwrap_or("-"),
                        cluster["apiUrl"].as_str().unwrap_or("-"),
                        cluster["namespace"].as_str().unwrap_or("-"),
                        cluster["gatewayUrl"].as_str().unwrap_or("-"),
                        cluster["createdAt"].as_str().unwrap_or("-"),
                    );
                }
            }
        }
        Command::ClusterAdd {
            name,
            api_url,
            namespace,
            gateway_url,
            edge_namespace,
            kubeconfig,
        } => {
            let contents = std::fs::read_to_string(&kubeconfig)
                .map_err(|error| std::io::Error::other(format!("read {kubeconfig}: {error}")))?;
            let cluster: serde_json::Value = client
                .post(
                    "/clusters",
                    &serde_json::json!({
                        "name": name,
                        "api_url": api_url,
                        "namespace": namespace,
                        "gateway_url": gateway_url,
                        "edge_namespace": edge_namespace,
                        "kubeconfig": contents,
                    }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&cluster)?);
            } else {
                println!("cluster {name} registered (namespace {namespace})");
            }
        }
        Command::ClusterRemove { name } => {
            client.delete(&format!("/clusters/{name}")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "removed": name }));
            } else {
                println!("cluster {name} removed");
            }
        }
        Command::ClusterHealth { name } => {
            let health: serde_json::Value = client.get(&format!("/clusters/{name}/health")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&health)?);
            } else {
                let gateway = match health["gatewayReady"].as_bool() {
                    Some(true) => format!("up ({}ms)", health["gatewayLatencyMs"].as_u64().unwrap_or(0)),
                    Some(false) => "down".to_string(),
                    None => "-".to_string(),
                };
                println!(
                    "{} ready={} version={} namespace={} gateway={}",
                    name,
                    health["ready"],
                    health["version"].as_str().unwrap_or("-"),
                    health["namespace"].as_str().unwrap_or("-"),
                    gateway,
                );
            }
        }
        Command::Tokens => {
            let tokens: Vec<serde_json::Value> = client.get("/tokens").await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&tokens)?);
            } else {
                let rows = tokens
                    .iter()
                    .map(|token| {
                        vec![
                            token["id"].to_string(),
                            token["name"].as_str().unwrap_or("-").to_string(),
                            token["scopes"].as_str().unwrap_or("-").to_string(),
                            token["actor"].as_str().unwrap_or("human").to_string(),
                            match token["budget_requests"].as_i64() {
                                Some(limit) => format!("{}/{}", token["budget_used"].as_i64().unwrap_or(0), limit),
                                None => "-".to_string(),
                            },
                            token["last_used_ip"].as_str().unwrap_or("-").to_string(),
                            format!(
                                "{} / {}",
                                token["requests_24h"].as_i64().unwrap_or(0),
                                token["requests_30d"].as_i64().unwrap_or(0)
                            ),
                            token["expires_at"].as_str().unwrap_or("-").to_string(),
                            format!(
                                "{}/{}",
                                token["rate_limit_used"].as_i64().unwrap_or(0),
                                token["rate_limit_per_minute"].as_i64().unwrap_or(0)
                            ),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(
                    &[
                        "ID", "NAME", "SCOPES", "ACTOR", "BUDGET", "LAST IP", "24H/30D", "EXPIRES", "RATE",
                    ],
                    &rows,
                );
            }
        }
        Command::TokenCreate {
            name,
            scopes,
            organization,
            application,
            user,
            expires_in_days,
            actor,
            budget,
            require_approval,
            allowed_clients,
            allowed_ips,
            rate_limit,
        } => {
            let scopes = scopes.map(|scopes| {
                scopes
                    .split(',')
                    .map(str::trim)
                    .filter(|scope| !scope.is_empty())
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            });
            let result: serde_json::Value = client
                .post(
                    "/tokens",
                    &serde_json::json!({
                        "name": name,
                        "scopes": scopes,
                        "organization": organization,
                        "application": application,
                        "user": user,
                        "expires_in_days": expires_in_days,
                        "actor": actor,
                        "budget_requests": budget,
                        "require_approval": require_approval,
                        "allowed_clients": allowed_clients,
                        "allowed_ips": allowed_ips,
                        "rate_limit_override": rate_limit,
                    }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("token: {}", result["token"].as_str().unwrap_or("?"));
                println!(
                    "id={} actor={} budget={} approvals={} application={} expires={}",
                    result["id"],
                    result["actor"].as_str().unwrap_or("human"),
                    result["budget_requests"]
                        .as_i64()
                        .map(|budget| budget.to_string())
                        .unwrap_or_else(|| "unlimited".to_string()),
                    if result["require_approval"].as_bool().unwrap_or(false) {
                        "required"
                    } else {
                        "confirm"
                    },
                    result["application"].as_str().unwrap_or("-"),
                    result["expires_at"].as_str().unwrap_or("never")
                );
            }
        }
        Command::TokenUpdate {
            token,
            name,
            scopes,
            budget,
            clear_budget,
            require_approval,
            no_require_approval,
            allowed_clients,
            allowed_ips,
            rate_limit,
            expires_in_days,
        } => {
            let mut body = serde_json::json!({});
            if let Some(name) = name {
                body["name"] = serde_json::json!(name);
            }
            if let Some(scopes) = scopes {
                let scopes = scopes
                    .split(',')
                    .map(str::trim)
                    .filter(|scope| !scope.is_empty())
                    .map(ToString::to_string)
                    .collect::<Vec<_>>();
                body["scopes"] = serde_json::json!(scopes);
            }
            if let Some(budget) = budget {
                body["budget_requests"] = serde_json::json!(budget);
            } else if clear_budget {
                body["budget_requests"] = serde_json::Value::Null;
            }
            if require_approval {
                body["require_approval"] = serde_json::json!(true);
            } else if no_require_approval {
                body["require_approval"] = serde_json::json!(false);
            }
            if let Some(clients) = allowed_clients {
                body["allowed_clients"] = if clients.trim().is_empty() {
                    serde_json::Value::Null
                } else {
                    serde_json::json!(clients)
                };
            }
            if let Some(ips) = allowed_ips {
                body["allowed_ips"] = if ips.trim().is_empty() {
                    serde_json::Value::Null
                } else {
                    serde_json::json!(ips)
                };
            }
            if let Some(limit) = rate_limit {
                body["rate_limit_override"] = serde_json::json!(limit);
            }
            if let Some(days) = expires_in_days {
                body["expires_in_days"] = if days == 0 {
                    serde_json::Value::Null
                } else {
                    serde_json::json!(days)
                };
            }
            let result: serde_json::Value = client.patch(&format!("/tokens/{token}"), &body).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "token {token} updated: scopes={} budget={} approvals={} clients={} rate={} expires={}",
                    result["scopes"].as_str().unwrap_or("-"),
                    result["budget_requests"]
                        .as_i64()
                        .map(|budget| budget.to_string())
                        .unwrap_or_else(|| "unlimited".to_string()),
                    if result["require_approval"].as_bool().unwrap_or(false) {
                        "required"
                    } else {
                        "confirm"
                    },
                    result["allowed_clients"].as_str().unwrap_or("any"),
                    result["rate_limit_override"].as_i64().unwrap_or(0),
                    result["expires_at"].as_str().unwrap_or("never"),
                );
            }
        }
        Command::TokenDelete { token } => {
            client.delete(&format!("/tokens/{token}")).await?;
            println!("token {token} deleted");
        }
        Command::TokenRotate { token } => {
            let response: serde_json::Value = client
                .post(&format!("/tokens/{token}/rotate"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!("token {} rotated: {}", token, response["token"].as_str().unwrap_or("?"));
                if let Some(expires) = response["previous_expires_at"].as_str() {
                    println!("the previous token keeps working until {expires}");
                }
                println!("export STRATUS_TOKEN=<token>");
            }
        }
        Command::Ship {
            name,
            slug,
            region,
            organization,
            repository,
            branch,
            environment,
            host,
            image,
            env,
            cluster,
            runtime,
            no_wait,
            idempotency_key,
        } => {
            let name = name.unwrap_or_else(|| {
                std::env::current_dir()
                    .ok()
                    .and_then(|path| path.file_name().map(|name| name.to_string_lossy().to_string()))
                    .unwrap_or_else(|| "app".to_string())
            });
            let slug = slug.unwrap_or_else(|| slugify(&name));

            let applications: Vec<Application> = client.get("/applications").await?;
            let application = match applications.into_iter().find(|app| app.slug == slug) {
                Some(application) => {
                    println!("application {} (existing)", application.slug);
                    application
                }
                None => {
                    let application: Application = client
                        .post_with_key(
                            "/applications",
                            &CreateApplication {
                                organization_id: organization,
                                name,
                                slug,
                                region,
                                repository,
                                branch: branch.clone(),
                                cluster: cluster.clone(),
                                runtime: runtime.clone(),
                            },
                            idempotency_key.as_deref(),
                        )
                        .await?;
                    println!("application {} (created)", application.slug);
                    application
                }
            };

            let environments: Vec<Environment> = client
                .get(&format!("/applications/{}/environments", application.slug))
                .await?;
            let environment = match environments.into_iter().find(|candidate| candidate.slug == environment) {
                Some(environment) => {
                    println!("environment {} (existing)", environment.slug);
                    environment
                }
                None => {
                    let created: Environment = client
                        .post(
                            &format!("/applications/{}/environments", application.slug),
                            &CreateEnvironment {
                                name: title_case(&environment),
                                slug: environment.clone(),
                                branch: branch.clone(),
                                host,
                                image: image.clone(),
                                resources: None,
                                scheduler: None,
                                scheduler_command: None,
                                deploy_command: None,
                                post_deploy_command: None,
                                awake_start_utc: None,
                                awake_end_utc: None,
                                health_path: None,
                                health_initial_delay_seconds: None,
                                health_period_seconds: None,
                                cpu_request: None,
                                cpu_limit: None,
                                memory_request: None,
                                memory_limit: None,
                                env: parse_env(&env)?,
                                secrets: None,
                            },
                        )
                        .await?;
                    println!("environment {} (created)", created.slug);
                    created
                }
            };

            if let Some(image) = image {
                let response: DeployResponse = client
                    .post(
                        &format!("/environments/{}/deploy", environment.slug),
                        &DeployRequest {
                            image: Some(image),
                            commit: None,
                        },
                    )
                    .await?;
                println!("deployment {} {}", response.deployment_id, response.status);
                for warning in &response.warnings {
                    println!("warning: {warning}");
                }

                if !no_wait {
                    follow_deployment(&client, &environment.slug, response.deployment_id, cli.json).await?;
                }
            } else {
                println!(
                    "no --image given; deploy later with `stratus deploy {}`",
                    environment.slug
                );
            }
        }
        Command::Deploy {
            environment,
            image,
            commit,
            no_wait,
            idempotency_key,
        } => {
            let environment = match environment.or_else(|| config.env.clone()) {
                Some(environment) => environment,
                None => anyhow::bail!("pass <environment> or set `env = <slug>` in .stratus"),
            };
            let response: DeployResponse = client
                .post_with_key(
                    &format!("/environments/{environment}/deploy"),
                    &DeployRequest { image, commit },
                    idempotency_key.as_deref(),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!("deployment {} {}", response.deployment_id, response.status);
                for warning in &response.warnings {
                    println!("warning: {warning}");
                }
            }

            if response.status == "awaiting_approval" {
                if !cli.json {
                    match response.approval_id {
                        Some(approval) => println!(
                            "a human must approve request {approval}; the deployment starts after that. Use `stratus approval-show {approval}` for the signed link.",
                        ),
                        None => println!("a human must approve this deployment; it starts after that."),
                    }
                }
                return Ok(());
            }

            if no_wait {
                return Ok(());
            }

            follow_deployment(&client, &environment, response.deployment_id, cli.json).await?;
        }
        Command::Rollback {
            environment,
            release,
            no_wait,
        } => {
            let response: DeployResponse = client
                .post(
                    &format!("/environments/{environment}/rollback"),
                    &serde_json::json!({ "release": release }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!("deployment {} {}", response.deployment_id, response.status);
            }

            if no_wait {
                return Ok(());
            }

            follow_deployment(&client, &environment, response.deployment_id, cli.json).await?;
        }
        Command::Releases { environment } => {
            let releases: Vec<Release> = client.get(&format!("/environments/{environment}/releases")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&releases)?);
            } else {
                let rows = releases
                    .iter()
                    .map(|release| {
                        vec![
                            release.id.to_string(),
                            release.image.clone().unwrap_or_else(|| "-".to_string()),
                            release.digest.clone().unwrap_or_else(|| "-".to_string()),
                            release.commit_sha.clone(),
                            release.created_at.clone(),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["ID", "IMAGE", "DIGEST", "COMMIT", "CREATED"], &rows);
            }
        }
        Command::DeploymentsPrune {
            older_than_days,
            dry_run,
        } => {
            let mut body = serde_json::json!({ "dry_run": dry_run });
            if let Some(days) = older_than_days {
                body["older_than_days"] = serde_json::json!(days);
            }
            let result: serde_json::Value = client.post("/deployments/prune", &body).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{} matched, {} deleted, {} latest kept{}",
                    result["matched"],
                    result["deleted"],
                    result["kept_latest"],
                    if dry_run { " (dry run)" } else { "" }
                );
            }
        }
        Command::EnvClone {
            environment,
            name,
            slug,
            host,
            copy_secrets,
        } => {
            let cloned: Environment = client
                .post(
                    &format!("/environments/{environment}/clone"),
                    &serde_json::json!({ "name": name, "slug": slug, "host": host, "copy_secrets": copy_secrets }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&cloned)?);
            } else {
                println!("environment {} cloned to {}", environment, cloned.slug);
            }
        }
        Command::EnvExport { environment, output } => {
            let bytes = client
                .get_bytes(&format!("/environments/{environment}/variables/export"))
                .await?;
            std::fs::write(&output, &bytes)?;

            if cli.json {
                println!(
                    "{}",
                    serde_json::json!({ "environment": environment, "output": output, "bytes": bytes.len() })
                );
            } else {
                println!("wrote {} ({} bytes)", output, bytes.len());
            }
        }
        Command::EnvImport { environment, file } => {
            let content = std::fs::read_to_string(&file)?;

            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/variables/import"),
                    &serde_json::json!({ "content": content }),
                )
                .await?;

            let count = result["variables"].as_object().map(|map| map.len()).unwrap_or(0);
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("imported into {environment} ({count} variables total)");
            }
        }
        Command::Protect {
            environment,
            username,
            password,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/protection"),
                    &serde_json::json!({ "username": username, "password": password }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{environment} now requires HTTP Basic auth as {username}");
            }
        }
        Command::Unprotect { environment } => {
            client
                .delete(&format!("/environments/{environment}/protection"))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "protected": false }));
            } else {
                println!("{environment} is no longer protected");
            }
        }
        Command::RegistrySet {
            environment,
            server,
            username,
            password,
        } => {
            let result: serde_json::Value = client
                .put(
                    &format!("/environments/{environment}/registry"),
                    &serde_json::json!({ "server": server, "username": username, "password": password }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{environment} now pulls its image from {server}");
            }
        }
        Command::RegistryEcr {
            environment,
            region,
            server,
            access_key_id,
            secret_access_key,
            session_token,
        } => {
            let mut body = serde_json::json!({
                "region": region,
                "server": server,
                "access_key_id": access_key_id,
                "secret_access_key": secret_access_key,
            });
            if let Some(token) = session_token {
                body["session_token"] = serde_json::json!(token);
            }

            let result: serde_json::Value = client
                .put(&format!("/environments/{environment}/registry/ecr"), &body)
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let expires = result["expires_at"].as_i64().unwrap_or_default();
                println!("{environment} now pulls from {server} with a temporary ECR token (expires {expires})");
            }
        }
        Command::RegistryPrune {
            application,
            keep,
            apply,
        } => {
            let result: serde_json::Value = client
                .post(
                    "/registry/prune",
                    &serde_json::json!({
                        "application": application,
                        "keep": keep,
                        "dry_run": !apply,
                    }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let apps = result["applications"].as_array().cloned().unwrap_or_default();
                let deleted: usize = apps
                    .iter()
                    .map(|app| app["deleted"].as_array().map(Vec::len).unwrap_or(0))
                    .sum();
                let verb = if apply { "deleted" } else { "would delete" };

                println!("{verb} {deleted} tag(s) across {} application(s)", apps.len());
                for app in apps {
                    let tags = app["deleted"]
                        .as_array()
                        .map(|tags| {
                            tags.iter()
                                .filter_map(|tag| tag.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    if !tags.is_empty() {
                        println!("  {}: {tags}", app["application"].as_str().unwrap_or("?"));
                    }
                }
            }
        }
        Command::RegistryClear { environment } => {
            client.delete(&format!("/environments/{environment}/registry")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "registry": false }));
            } else {
                println!("{environment} no longer uses registry credentials");
            }
        }
        Command::Restart { environment } => {
            let result: serde_json::Value = client
                .post(&format!("/environments/{environment}/restart"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("restarting {environment}");
            }
        }
        Command::OrgSecrets { organization } => {
            let result: serde_json::Value = client.get(&format!("/organizations/{organization}/secrets")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let keys = result["keys"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|key| key.as_str())
                    .collect::<Vec<_>>();
                if keys.is_empty() {
                    println!("{organization}: no organization secrets");
                } else {
                    for key in keys {
                        println!("{key}");
                    }
                }
            }
        }
        Command::OrgSecretSet {
            organization,
            key,
            value,
        } => {
            let mut secrets = serde_json::Map::new();
            secrets.insert(key.clone(), serde_json::json!(value));
            let result: serde_json::Value = client
                .put(
                    &format!("/organizations/{organization}/secrets"),
                    &serde_json::json!({ "secrets": secrets }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{organization}: {key} set");
            }
        }
        Command::OrgSecretDelete { organization, key } => {
            let result: serde_json::Value = client
                .delete_json(&format!("/organizations/{organization}/secrets/{key}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{organization}: {key} removed");
            }
        }
        Command::GithubStatus { organization } => {
            let result: serde_json::Value = client.get(&format!("/organizations/{organization}/github")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if result["connected"].as_bool().unwrap_or(false) {
                println!("connected as @{}", result["login"].as_str().unwrap_or("-"));
            } else {
                println!("{organization}: GitHub is not connected");
            }
        }
        Command::GithubConnect { organization, token } => {
            let result: serde_json::Value = client
                .put(
                    &format!("/organizations/{organization}/github"),
                    &serde_json::json!({ "token": token }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("connected as @{}", result["login"].as_str().unwrap_or("-"));
            }
        }
        Command::GithubDisconnect { organization } => {
            let result: serde_json::Value = client
                .delete_json(&format!("/organizations/{organization}/github"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{organization}: GitHub disconnected");
            }
        }
        Command::GithubRepos { organization } => {
            let result: serde_json::Value = client
                .get(&format!("/organizations/{organization}/github/repositories"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                for repo in result["repositories"].as_array().into_iter().flatten() {
                    println!(
                        "{}{}",
                        repo["full_name"].as_str().unwrap_or("-"),
                        if repo["private"].as_bool().unwrap_or(false) {
                            " (private)"
                        } else {
                            ""
                        }
                    );
                }
            }
        }
        Command::GithubBranches {
            organization,
            repository,
        } => {
            let result: serde_json::Value = client
                .get(&format!(
                    "/organizations/{organization}/github/branches?repository={repository}"
                ))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                for branch in result["branches"].as_array().into_iter().flatten() {
                    println!("{}", branch["name"].as_str().unwrap_or("-"));
                }
            }
        }
        Command::GithubDetect {
            organization,
            repository,
        } => {
            let result: serde_json::Value = client
                .get(&format!(
                    "/organizations/{organization}/github/detection?repository={repository}"
                ))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{}: {} ({})",
                    result["repository"].as_str().unwrap_or("-"),
                    result["framework"].as_str().unwrap_or("-"),
                    if result["supported"].as_bool().unwrap_or(false) {
                        "supported"
                    } else {
                        "unsupported"
                    }
                );
            }
        }
        Command::OpsStatus => {
            let result: serde_json::Value = client.get("/maintenance").await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::LogSinkRun { dry_run } => {
            let result: serde_json::Value = client
                .post("/maintenance/log-sink", &serde_json::json!({ "dry_run": dry_run }))
                .await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::LogSinkPrune {
            dry_run,
            older_than_days,
        } => {
            let result: serde_json::Value = client
                .post(
                    "/maintenance/log-sink/prune",
                    &serde_json::json!({ "dry_run": dry_run, "older_than_days": older_than_days }),
                )
                .await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::BuildCachePrune { dry_run } => {
            let result: serde_json::Value = client
                .post(
                    "/maintenance/build-cache/prune",
                    &serde_json::json!({ "dry_run": dry_run }),
                )
                .await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::SecretsReseal { dry_run } => {
            let result: serde_json::Value = client
                .post(
                    "/maintenance/secrets/reseal",
                    &serde_json::json!({ "dry_run": dry_run }),
                )
                .await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::GitlabStatus { organization } => {
            let result: serde_json::Value = client.get(&format!("/organizations/{organization}/gitlab")).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if result["connected"].as_bool().unwrap_or(false) {
                println!("connected as @{}", result["login"].as_str().unwrap_or("-"));
            } else {
                println!("{organization}: GitLab is not connected");
            }
        }
        Command::GitlabConnect { organization, token } => {
            let result: serde_json::Value = client
                .put(
                    &format!("/organizations/{organization}/gitlab"),
                    &serde_json::json!({ "token": token }),
                )
                .await?;
            println!("connected as @{}", result["login"].as_str().unwrap_or("-"));
        }
        Command::GitlabDisconnect { organization } => {
            let _: serde_json::Value = client
                .delete_json(&format!("/organizations/{organization}/gitlab"))
                .await?;
            println!("{organization}: GitLab disconnected");
        }
        Command::GitlabProjects { organization } => {
            let result: serde_json::Value = client
                .get(&format!("/organizations/{organization}/gitlab/projects"))
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                for project in result["projects"].as_array().into_iter().flatten() {
                    println!(
                        "{}  {}",
                        project["path_with_namespace"].as_str().unwrap_or("-"),
                        project["default_branch"].as_str().unwrap_or("-")
                    );
                }
            }
        }
        Command::GitlabBranches { organization, project } => {
            let result: serde_json::Value = client
                .get(&format!(
                    "/organizations/{organization}/gitlab/branches?project={project}"
                ))
                .await?;
            for branch in result["branches"].as_array().into_iter().flatten() {
                println!("{}", branch["name"].as_str().unwrap_or("-"));
            }
        }
        Command::BitbucketStatus { organization } => {
            let result: serde_json::Value = client.get(&format!("/organizations/{organization}/bitbucket")).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if result["connected"].as_bool().unwrap_or(false) {
                println!("connected as @{}", result["login"].as_str().unwrap_or("-"));
            } else {
                println!("{organization}: Bitbucket is not connected");
            }
        }
        Command::BitbucketConnect { organization, token } => {
            let result: serde_json::Value = client
                .put(
                    &format!("/organizations/{organization}/bitbucket"),
                    &serde_json::json!({ "token": token }),
                )
                .await?;
            println!("connected as @{}", result["login"].as_str().unwrap_or("-"));
        }
        Command::BitbucketDisconnect { organization } => {
            let _: serde_json::Value = client
                .delete_json(&format!("/organizations/{organization}/bitbucket"))
                .await?;
            println!("{organization}: Bitbucket disconnected");
        }
        Command::BitbucketRepos { organization } => {
            let result: serde_json::Value = client
                .get(&format!("/organizations/{organization}/bitbucket/repositories"))
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                for repository in result["repositories"].as_array().into_iter().flatten() {
                    println!(
                        "{}  {}",
                        repository["full_name"].as_str().unwrap_or("-"),
                        repository["default_branch"].as_str().unwrap_or("-")
                    );
                }
            }
        }
        Command::BitbucketBranches {
            organization,
            repository,
        } => {
            let result: serde_json::Value = client
                .get(&format!(
                    "/organizations/{organization}/bitbucket/branches?repository={repository}"
                ))
                .await?;
            for branch in result["branches"].as_array().into_iter().flatten() {
                println!("{}", branch["name"].as_str().unwrap_or("-"));
            }
        }
        Command::ForgePreview {
            organization,
            token,
            server,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/importers/forge/preview"),
                    &serde_json::json!({ "token": token, "server": server }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                for site in result["sites"].as_array().into_iter().flatten() {
                    println!(
                        "{}  {}  {}  env={}",
                        site["id"]
                            .as_i64()
                            .map(|id| id.to_string())
                            .unwrap_or_else(|| "-".to_string()),
                        site["name"].as_str().unwrap_or("-"),
                        site["repository"].as_str().unwrap_or("-"),
                        site["env_keys"]
                            .as_u64()
                            .map(|keys| keys.to_string())
                            .unwrap_or_else(|| "?".to_string()),
                    );
                }
            }
        }
        Command::ForgeImport {
            organization,
            token,
            server,
            site,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/importers/forge/import"),
                    &serde_json::json!({ "token": token, "server": server, "site": site }),
                )
                .await?;

            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::HerokuPreview { organization, token } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/importers/heroku/preview"),
                    &serde_json::json!({ "token": token }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                for app in result["apps"].as_array().into_iter().flatten() {
                    println!(
                        "{}  {}  env={}",
                        app["id"].as_str().unwrap_or("-"),
                        app["name"].as_str().unwrap_or("-"),
                        app["env_keys"]
                            .as_u64()
                            .map(|keys| keys.to_string())
                            .unwrap_or_else(|| "?".to_string()),
                    );
                }
            }
        }
        Command::HerokuImport {
            organization,
            token,
            app,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/importers/heroku/import"),
                    &serde_json::json!({ "token": token, "app": app }),
                )
                .await?;

            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::CloudPreview { organization, token } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/importers/laravel-cloud/preview"),
                    &serde_json::json!({ "token": token }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                for application in result["applications"].as_array().into_iter().flatten() {
                    println!(
                        "{}  {}  envs={}",
                        application["id"].as_str().unwrap_or("-"),
                        application["name"].as_str().unwrap_or("-"),
                        application["environments"]
                            .as_u64()
                            .map(|envs| envs.to_string())
                            .unwrap_or_else(|| "?".to_string()),
                    );
                }
            }
        }
        Command::CloudImport {
            organization,
            token,
            application,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/importers/laravel-cloud/import"),
                    &serde_json::json!({ "token": token, "application": application }),
                )
                .await?;

            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::SecretsPromote { environment } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/secrets/promote"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let count = result["promoted"].as_array().map(Vec::len).unwrap_or(0);
                if count == 0 {
                    println!("{environment}: no sensitive values in the spec");
                } else {
                    println!("{environment}: promoted {count} key(s); applied on the next deploy");
                }
            }
        }
        Command::Doctor { environment } => {
            let result: serde_json::Value = client.get(&format!("/environments/{environment}/doctor")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let doctor = &result["doctor"];
                if let Some(runtime) = doctor.get("runtime") {
                    let mut parts = vec![format!("runtime={}", runtime["runtime"].as_str().unwrap_or("unknown"))];
                    if let Some(version) = runtime["php_version"].as_str() {
                        parts.push(format!("php={version}"));
                    }
                    if let Some(version) = runtime["go_version"].as_str() {
                        parts.push(format!("go={version}"));
                    }
                    if let Some(server) = runtime["server"].as_str() {
                        parts.push(format!("server={server}"));
                    }
                    if let Some(workers) = runtime["octane_workers"].as_u64() {
                        let source = runtime["octane_workers_source"].as_str().unwrap_or("derived");
                        parts.push(format!("octane_workers={workers} ({source})"));
                    }
                    if let Some(schedule) = runtime["schedule_command"].as_str() {
                        parts.push(format!("schedule={schedule}"));
                    }
                    if let Some(queue) = runtime["queue_command"].as_str() {
                        parts.push(format!("queue={queue}"));
                    }
                    println!("{environment}: {}", parts.join(" | "));
                }
                for check in doctor["checks"].as_array().into_iter().flatten() {
                    println!(
                        "[{:7}] {}: {}",
                        check["severity"].as_str().unwrap_or("?"),
                        check["id"].as_str().unwrap_or("?"),
                        check["message"].as_str().unwrap_or("")
                    );
                }
                println!("{environment}: {}", doctor["status"].as_str().unwrap_or("unknown"));
            }

            if result["doctor"]["status"] == "blockers" {
                anyhow::bail!("{environment} has blocking configuration issues");
            }
        }
        Command::PurgeCache { environment, tag, path } => {
            let query = match (&tag, &path) {
                (Some(tag), _) => format!("?tag={}", url_encode(tag)),
                (None, Some(path)) => format!("?path={}", url_encode(path)),
                (None, None) => String::new(),
            };
            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/purge-cache{query}"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if let Some(tag) = &tag {
                println!("{environment}: cache purge for tag {tag} requested");
            } else if let Some(path) = &path {
                println!("{environment}: cache purge for {path} requested");
            } else {
                println!("{environment}: cache purge requested");
            }
        }
        Command::DeployHook {
            environment,
            rotate,
            revoke,
        } => {
            let result: serde_json::Value = if revoke {
                client
                    .delete(&format!("/environments/{environment}/deploy-hook"))
                    .await?;
                client.get(&format!("/environments/{environment}/deploy-hook")).await?
            } else if rotate {
                client
                    .post(
                        &format!("/environments/{environment}/deploy-hook"),
                        &serde_json::json!({}),
                    )
                    .await?
            } else {
                client.get(&format!("/environments/{environment}/deploy-hook")).await?
            };

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if result["enabled"].as_bool() == Some(true) {
                println!("{}", result["url"].as_str().unwrap_or_default());
            } else if revoke {
                println!("{environment}: deploy hook revoked");
            } else {
                println!("{environment}: no deploy hook");
            }
        }
        Command::ReverbPrune => {
            let result: serde_json::Value = client.post("/reverbs/prune", &serde_json::json!({})).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("removed {} orphaned Reverb resource(s)", result["removed"]);
            }
        }
        Command::Reverb {
            environment,
            enable,
            disable,
            host,
            replicas,
            allowed_origins,
        } => {
            let result: serde_json::Value = if disable {
                client.delete(&format!("/environments/{environment}/reverb")).await?;
                client.get(&format!("/environments/{environment}/reverb")).await?
            } else if enable {
                let mut body = serde_json::json!({});
                if let Some(host) = host {
                    body["host"] = serde_json::json!(host);
                }
                if let Some(replicas) = replicas {
                    body["replicas"] = serde_json::json!(replicas);
                }
                if let Some(origins) = allowed_origins {
                    body["allowed_origins"] = serde_json::json!(origins);
                }
                client
                    .post(&format!("/environments/{environment}/reverb"), &body)
                    .await?
            } else {
                client.get(&format!("/environments/{environment}/reverb")).await?
            };

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if result["enabled"].as_bool() == Some(true) {
                let hosts = result["hosts"]
                    .as_array()
                    .map(|hosts| {
                        hosts
                            .iter()
                            .filter_map(|host| host.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                println!(
                    "{environment}: Reverb {hosts} ready {}/{}",
                    result["ready_replicas"], result["replicas"]
                );
            } else if disable {
                println!("{environment}: managed Reverb disabled");
            } else {
                println!("{environment}: managed Reverb is not enabled");
            }
        }
        Command::EnvHealth { environment, hours } => {
            let health: serde_json::Value = client
                .get(&format!("/environments/{environment}/health-history?hours={hours}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&health)?);
            } else {
                let samples = health["samples"].as_array().map(Vec::len).unwrap_or(0);
                println!(
                    "{environment}: uptime={}% over {samples} sample(s)",
                    health["uptime_percent"]
                );
            }
        }
        Command::EnvHealthSample => {
            let result: serde_json::Value = client
                .post("/environments/health/sample", &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{} environment health sample(s) recorded", result["sampled"]);
            }
        }
        Command::SchedulerRun { environment } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/scheduler/run"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{} scheduler job {}",
                    environment,
                    result["job"].as_str().unwrap_or_default()
                );
            }
        }
        Command::Domains { environment } => {
            let domains: Vec<DomainRecord> = client.get(&format!("/environments/{environment}/domains")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&domains)?);
            } else {
                let rows = domains
                    .iter()
                    .map(|domain| vec![domain.hostname.clone(), domain.kind.clone(), domain.status.clone()])
                    .collect::<Vec<_>>();

                print_table(&["HOSTNAME", "KIND", "STATUS"], &rows);
            }
        }
        Command::DomainAdd { environment, hostname } => {
            let domain: DomainRecord = client
                .post(
                    &format!("/environments/{environment}/domains"),
                    &serde_json::json!({ "hostname": hostname }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&domain)?);
            } else {
                println!("domain {} added", domain.hostname);
            }
        }
        Command::DomainCertificate { domain } => {
            let certificate: serde_json::Value = client.get(&format!("/domains/{domain}/certificate")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&certificate)?);
            } else {
                println!(
                    "certificate {} issuer={} expires={}",
                    certificate["hostname"].as_str().unwrap_or(&domain),
                    certificate["issuer"].as_str().unwrap_or("unknown"),
                    certificate["expires_at"].as_str().unwrap_or("unknown"),
                );
            }
        }
        Command::DomainCertificateIssue { domain } => {
            let certificate: serde_json::Value = client
                .post(&format!("/domains/{domain}/certificate"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&certificate)?);
            } else {
                println!(
                    "certificate {} issued by {} (expires {})",
                    certificate["hostname"].as_str().unwrap_or(&domain),
                    certificate["issuer"].as_str().unwrap_or("unknown"),
                    certificate["expires_at"].as_str().unwrap_or("unknown"),
                );
            }
        }
        Command::DomainVerify { domain } => {
            let domain: DomainRecord = client
                .post(&format!("/domains/{domain}/verify"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&domain)?);
            } else {
                println!("domain {} status={}", domain.hostname, domain.status);
            }
        }
        Command::DomainRemove { domain } => {
            client.delete(&format!("/domains/{domain}")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": domain }));
            } else {
                println!("deleted domain {domain}");
            }
        }
        Command::Deployment { deployment } => {
            let deployment: Deployment = client.get(&format!("/deployments/{deployment}")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&deployment)?);
            } else {
                println!("deployment {}", deployment.id);
                println!("environment: {}", deployment.environment_id);
                println!("status:      {}", deployment.status);
                println!("commit:      {}", deployment.commit_sha);
                println!("image:       {}", deployment.image.as_deref().unwrap_or("-"));
                println!("digest:      {}", deployment.digest.as_deref().unwrap_or("-"));
                if let Some(reason) = deployment.failure_reason {
                    println!("failure:     {reason}");
                }
            }
        }
        Command::DeploymentLogs {
            deployment,
            grep,
            limit,
            context,
        } => {
            if let Some(grep) = grep.filter(|grep| !grep.trim().is_empty()) {
                let path = format!(
                    "/deployments/{deployment}/logs/search?q={}&limit={limit}&context={context}",
                    url_encode(grep.trim())
                );
                let result: serde_json::Value = client.get(&path).await?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&result)?);
                } else if context > 0 {
                    for (index, group) in result["groups"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .enumerate()
                    {
                        if index > 0 {
                            println!("  --");
                        }
                        for line in group["lines"].as_array().cloned().unwrap_or_default() {
                            println!(
                                "{:>5}  {}",
                                line["line"].as_i64().unwrap_or(0),
                                line["text"].as_str().unwrap_or_default()
                            );
                        }
                    }
                } else {
                    for m in result["matches"].as_array().cloned().unwrap_or_default() {
                        println!(
                            "{:>5}  {}",
                            m["line"].as_i64().unwrap_or(0),
                            m["text"].as_str().unwrap_or_default()
                        );
                    }
                    println!(
                        "{} matches in {} lines{}",
                        result["match_count"].as_i64().unwrap_or(0),
                        result["total_lines"].as_i64().unwrap_or(0),
                        if result["truncated"].as_bool().unwrap_or(false) {
                            " (truncated)"
                        } else {
                            ""
                        }
                    );
                }
            } else {
                print!("{}", client.get_text(&format!("/deployments/{deployment}/logs")).await?);
            }
        }
        Command::DeploymentsDurations { environment, days } => {
            let result: serde_json::Value = client
                .get(&format!(
                    "/environments/{environment}/deployments/durations?days={days}"
                ))
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{environment} last {days}d: {} deployment(s), avg {}s, p50 {}s, p95 {}s, max {}s",
                    result["count"].as_i64().unwrap_or(0),
                    result["average_seconds"].as_i64().unwrap_or(0),
                    result["p50_seconds"].as_i64().unwrap_or(0),
                    result["p95_seconds"].as_i64().unwrap_or(0),
                    result["max_seconds"].as_i64().unwrap_or(0)
                );
                println!(
                    "  buckets: <5s {} · <30s {} · <2m {} · <10m {} · 10m+ {}",
                    result["buckets"]["under_5s"].as_i64().unwrap_or(0),
                    result["buckets"]["under_30s"].as_i64().unwrap_or(0),
                    result["buckets"]["under_2m"].as_i64().unwrap_or(0),
                    result["buckets"]["under_10m"].as_i64().unwrap_or(0),
                    result["buckets"]["over_10m"].as_i64().unwrap_or(0)
                );
            }
        }
        Command::DeploymentsDurationsExport { environment, days } => {
            print!(
                "{}",
                client
                    .get_text(&format!(
                        "/environments/{environment}/deployments/durations/export?days={days}"
                    ))
                    .await?
            );
        }
        Command::DeployCompare { from, to } => {
            let diff: serde_json::Value = client.get(&format!("/deployments/compare?from={from}&to={to}")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&diff)?);
            } else {
                println!(
                    "{} -> {}: same_image={} same_digest={} same_commit={}",
                    from, to, diff["same_image"], diff["same_digest"], diff["same_commit"]
                );
                for side in ["from", "to"] {
                    let d = &diff[side];
                    println!(
                        "  {} image={} digest={} commit={} status={}",
                        d["id"],
                        d["image"].as_str().unwrap_or("-"),
                        d["digest"].as_str().unwrap_or("-"),
                        d["commit_sha"].as_str().unwrap_or("-"),
                        d["status"].as_str().unwrap_or("-")
                    );
                }
            }
        }
        Command::DeploymentCancel { deployment } => {
            let cancelled: Deployment = client
                .post(&format!("/deployments/{deployment}/cancel"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&cancelled)?);
            } else {
                println!("deployment {} {}", cancelled.id, cancelled.status);
            }
        }
        Command::Logs {
            environment,
            r#type,
            tail,
            grep,
            since_seconds,
            follow,
        } => {
            let environment = match environment.or_else(|| config.env.clone()) {
                Some(environment) => environment,
                None => anyhow::bail!("pass <environment> or set `env = <slug>` in .stratus"),
            };
            let mut path = format!("/environments/{environment}/logs?tail={tail}&container={type}");
            if let Some(grep) = grep {
                path.push_str(&format!("&grep={}", urlencode(&grep)));
            }
            if let Some(seconds) = since_seconds {
                path.push_str(&format!("&since_seconds={seconds}"));
            }

            if !follow {
                print!("{}", client.get_text(&path).await?);
            } else {
                follow_logs(&client, &path).await?;
            }
        }
        Command::LogsArchive { environment } => {
            let environment = match environment.or_else(|| config.env.clone()) {
                Some(environment) => environment,
                None => anyhow::bail!("pass <environment> or set `env = <slug>` in .stratus"),
            };
            let response: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/logs/archive"),
                    &serde_json::json!({}),
                )
                .await?;
            println!("{}", serde_json::to_string_pretty(&response)?);
        }
        Command::LogsArchives { environment, limit } => {
            let environment = match environment.or_else(|| config.env.clone()) {
                Some(environment) => environment,
                None => anyhow::bail!("pass <environment> or set `env = <slug>` in .stratus"),
            };
            let response: serde_json::Value = client
                .get(&format!("/environments/{environment}/logs/archive?limit={limit}"))
                .await?;
            println!("{}", serde_json::to_string_pretty(&response)?);
        }
        Command::LogsArchiveExport { environment, limit } => {
            let environment = match environment.or_else(|| config.env.clone()) {
                Some(environment) => environment,
                None => anyhow::bail!("pass <environment> or set `env = <slug>` in .stratus"),
            };
            print!(
                "{}",
                client
                    .get_text(&format!(
                        "/environments/{environment}/logs/archive/export?limit={limit}"
                    ))
                    .await?
            );
        }
        Command::LogsArchiveSearch {
            environment,
            query,
            limit,
        } => {
            let environment = match environment.or_else(|| config.env.clone()) {
                Some(environment) => environment,
                None => anyhow::bail!("pass <environment> or set `env = <slug>` in .stratus"),
            };
            let response: serde_json::Value = client
                .get(&format!(
                    "/environments/{environment}/logs/archive/search?q={}&limit={limit}",
                    urlencode(&query)
                ))
                .await?;
            println!("{}", serde_json::to_string_pretty(&response)?);
        }
        Command::LogsArchiveShow { environment, archive } => {
            let environment = match environment.or_else(|| config.env.clone()) {
                Some(environment) => environment,
                None => anyhow::bail!("pass <environment> or set `env = <slug>` in .stratus"),
            };
            let response: serde_json::Value = client
                .get(&format!("/environments/{environment}/logs/archive/{archive}"))
                .await?;
            println!("{}", serde_json::to_string_pretty(&response)?);
        }
        Command::LogsArchivePrune {
            environment,
            older_than_days,
        } => {
            let environment = match environment.or_else(|| config.env.clone()) {
                Some(environment) => environment,
                None => anyhow::bail!("pass <environment> or set `env = <slug>` in .stratus"),
            };
            let response: serde_json::Value = client
                .delete_json(&format!(
                    "/environments/{environment}/logs/archive?older_than_days={older_than_days}"
                ))
                .await?;
            println!("{}", serde_json::to_string_pretty(&response)?);
        }
        Command::AppUpdate {
            application,
            repository,
            branch,
            notifications_url,
            notifications_email,
            webhook_secret,
            clear_webhook_secret,
            approval_webhook_url,
            approval_webhook_secret,
            clear_approval_webhook_secret,
            organization,
            root_directory,
            framework,
            build_commands,
            traffic_alert_5xx,
            wake_alert_ms,
            preview_database_branch,
            buildkit_addr,
            cluster,
            runtime,
        } => {
            let notifications_secret = if clear_webhook_secret {
                Some(String::new())
            } else {
                webhook_secret
            };
            let approval_webhook_secret = if clear_approval_webhook_secret {
                Some(String::new())
            } else {
                approval_webhook_secret
            };
            let application: Application = client
                .patch(
                    &format!("/applications/{application}"),
                    &UpdateApplication {
                        repository,
                        branch,
                        notifications_url,
                        notifications_email,
                        notifications_secret,
                        approval_webhook_url,
                        approval_webhook_secret,
                        organization,
                        root_directory,
                        framework,
                        build_commands,
                        traffic_alert_5xx,
                        wake_alert_ms,
                        preview_database_branch,
                        buildkit_addr,
                        cluster,
                        runtime,
                    },
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&application)?);
            } else {
                println!(
                    "application {} updated; notifications={}",
                    application.slug,
                    application.notifications_url.as_deref().unwrap_or("-"),
                );
            }
        }
        Command::AppMembers { application } => {
            let members: serde_json::Value = client.get(&format!("/applications/{application}/members")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&members)?);
            } else {
                for member in members.as_array().cloned().unwrap_or_default() {
                    println!(
                        "member {} user={} role={}",
                        member["id"], member["user_id"], member["role"]
                    );
                }
            }
        }
        Command::AppMemberAdd {
            application,
            user,
            role,
        } => {
            let member: serde_json::Value = client
                .post(
                    &format!("/applications/{application}/members"),
                    &serde_json::json!({ "user": user, "role": role }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&member)?);
            } else {
                println!("application {application} member {user} set to {role}");
            }
        }
        Command::AppMemberRemove { application, member } => {
            client
                .delete(&format!("/applications/{application}/members/{member}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "removed": member }));
            } else {
                println!("removed application {application} member {member}");
            }
        }
        Command::AppRouteAlertTest { application } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/applications/{application}/route-alerts/test"),
                    &serde_json::json!({}),
                )
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("route alert test sent for {application}: {result}");
            }
        }
        Command::AppDuplicate {
            application,
            name,
            slug,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/applications/{application}/duplicate"),
                    &serde_json::json!({ "name": name, "slug": slug }),
                )
                .await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::AppOverview { application } => {
            let overview: serde_json::Value = client.get(&format!("/applications/{application}/overview")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&overview)?);
            } else {
                println!(
                    "application {} environments={} previews={} deployments={} succeeded={} failed={}",
                    application,
                    overview["environments"].as_array().map(Vec::len).unwrap_or(0),
                    overview["previews"],
                    overview["deployments"]["total"],
                    overview["deployments"]["succeeded"],
                    overview["deployments"]["failed"],
                );
                println!(
                    "resources databases={} caches={} queues={}",
                    overview["resources"]["databases"],
                    overview["resources"]["caches"],
                    overview["resources"]["queues"],
                );
            }
        }
        Command::Notifications {
            application,
            limit,
            offset,
            status,
            event,
            days,
        } => {
            let path = format!(
                "/applications/{application}/notifications{}",
                notification_query(limit, offset, status.as_deref(), event.as_deref(), days)
            );
            let deliveries: Vec<serde_json::Value> = client.get(&path).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&deliveries)?);
            } else {
                let rows = deliveries
                    .iter()
                    .map(|delivery| {
                        vec![
                            delivery["event"].as_str().unwrap_or("-").to_string(),
                            delivery["status"].as_str().unwrap_or("-").to_string(),
                            delivery["attempts"].to_string(),
                            delivery["response_code"].to_string(),
                            delivery["created_at"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["EVENT", "STATUS", "ATTEMPTS", "CODE", "CREATED"], &rows);
            }
        }
        Command::AppImport {
            organization_id,
            file,
            slug,
            name,
            prefix,
            confirm,
            dry_run,
        } => {
            let manifest: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
            let path = if dry_run {
                "/applications/import/preview"
            } else {
                "/applications/import"
            };
            let result: serde_json::Value = client
                .post(
                    path,
                    &serde_json::json!({
                        "organization_id": organization_id,
                        "manifest": manifest,
                        "slug": slug,
                        "name": name,
                        "prefix": prefix,
                        "confirm": confirm,
                    }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if dry_run {
                println!(
                    "creatable: {} · application {} exists={} · {} environment(s) · {} reverb(s) · conflicts: {}",
                    result["creatable"],
                    result["application"]["slug"].as_str().unwrap_or("?"),
                    result["application"]["exists"],
                    result["environments"].as_array().map(Vec::len).unwrap_or(0),
                    result["reverbs"].as_array().map(Vec::len).unwrap_or(0),
                    result["conflicts"]
                        .as_array()
                        .map(|conflicts| conflicts
                            .iter()
                            .filter_map(serde_json::Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", "))
                        .unwrap_or_default()
                );
            } else {
                let resources = result["resources"]
                    .as_object()
                    .map(|resources| resources.values().filter_map(serde_json::Value::as_u64).sum::<u64>())
                    .unwrap_or(0);
                println!(
                    "imported {} with {} paused environment(s), {} resource(s), {} bucket(s), {} domain(s), {} reverb(s); skipped {} domain/bucket conflict(s)",
                    result["application"]["slug"].as_str().unwrap_or("?"),
                    result["environments"].as_array().map(Vec::len).unwrap_or(0),
                    resources,
                    result["buckets"].as_u64().unwrap_or(0),
                    result["domains"].as_u64().unwrap_or(0),
                    result["reverbs"].as_u64().unwrap_or(0),
                    result["skipped"]["domains"].as_u64().unwrap_or(0)
                        + result["skipped"]["buckets"].as_u64().unwrap_or(0),
                );
                if result["pending_bucket_credentials"].as_u64().unwrap_or(0) > 0 {
                    println!(
                        "{} imported bucket(s) need credentials: set them on the bucket page or with bucket-update",
                        result["pending_bucket_credentials"]
                    );
                }
            }
        }
        Command::AppExport {
            application,
            include_secrets,
            output,
        } => {
            let suffix = if include_secrets { "?include_secrets=true" } else { "" };
            let manifest: serde_json::Value = client
                .get(&format!("/applications/{application}/export{suffix}"))
                .await?;
            let text = serde_json::to_string_pretty(&manifest)?;

            if let Some(path) = output {
                std::fs::write(&path, format!("{text}\n"))?;
                println!("wrote {path}");
            } else if cli.json {
                println!("{text}");
            } else {
                println!(
                    "exported {} environments and {} databases",
                    manifest["environments"].as_array().map(Vec::len).unwrap_or(0),
                    manifest["resources"]["databases"].as_array().map(Vec::len).unwrap_or(0)
                );
                println!("{text}");
            }
        }
        Command::AppDelete { application, confirm } => {
            if !confirm {
                anyhow::bail!("deleting an application is destructive; pass --confirm");
            }

            client.delete(&format!("/applications/{application}")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": application }));
            } else {
                println!("deleted application {application}");
            }
        }
        Command::MetricsPrune {
            older_than_days,
            confirm,
        } => {
            let result: serde_json::Value = client
                .post(
                    "/metrics/prune",
                    &serde_json::json!({ "older_than_days": older_than_days, "dry_run": !confirm }),
                )
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if confirm {
                println!(
                    "deleted {} sample(s) older than {older_than_days}d: {}",
                    result["deleted"].as_i64().unwrap_or(0),
                    result["tables"]
                );
            } else {
                println!(
                    "dry run: {} sample(s) older than {older_than_days}d: {}",
                    result["matched"].as_i64().unwrap_or(0),
                    result["tables"]
                );
            }
        }
        Command::Metrics => {
            print!("{}", client.get_text("/metrics").await?);
        }
        Command::Events { environment, limit } => {
            let events: serde_json::Value = client
                .get(&format!("/environments/{environment}/events?limit={limit}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&events)?);
            } else {
                for event in events.as_array().cloned().unwrap_or_default() {
                    println!(
                        "{} {} {}",
                        event["type"].as_str().unwrap_or("?"),
                        event["reason"].as_str().unwrap_or("?"),
                        event["message"].as_str().unwrap_or(""),
                    );
                }
            }
        }
        Command::Usage { days, organization } => {
            let mut path = format!("/usage?days={days}");
            if let Some(organization) = organization {
                path.push_str(&format!("&organization={organization}"));
            }
            let report: serde_json::Value = client.get(&path).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                for total in report["totals"].as_array().cloned().unwrap_or_default() {
                    println!(
                        "{} {} {}",
                        total["kind"].as_str().unwrap_or("?"),
                        total["quantity"].as_f64().unwrap_or(0.0),
                        total["unit"].as_str().unwrap_or(""),
                    );
                }
                println!(
                    "{} usage bucket(s); resource cost {:.2} USD",
                    report["records"],
                    report["cost_micros"].as_i64().unwrap_or(0) as f64 / 1_000_000.0,
                );
            }
        }
        Command::ResourceGrants { kind, name } => {
            let grants: serde_json::Value = client.get(&format!("/resources/{kind}/{name}/grants")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&grants)?);
            } else {
                for grant in grants.as_array().cloned().unwrap_or_default() {
                    println!("grant {} user={} role={}", grant["id"], grant["user_id"], grant["role"]);
                }
            }
        }
        Command::ResourceGrantAdd { kind, name, user, role } => {
            let grant: serde_json::Value = client
                .post(
                    &format!("/resources/{kind}/{name}/grants"),
                    &serde_json::json!({ "user": user, "role": role }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&grant)?);
            } else {
                println!("{kind} {name} grant for {user} set to {role}");
            }
        }
        Command::ResourceGrantRemove { kind, name, grant } => {
            client
                .delete(&format!("/resources/{kind}/{name}/grants/{grant}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "removed": grant }));
            } else {
                println!("removed {kind} {name} grant {grant}");
            }
        }
        Command::UsageExport {
            days,
            organization,
            output,
        } => {
            let mut path = format!("/usage/export?days={days}");
            if let Some(organization) = organization {
                path.push_str(&format!("&organization={organization}"));
            }
            let body = client.get_text(&path).await?;
            match output {
                Some(file) => {
                    std::fs::write(&file, body).map_err(|error| anyhow::anyhow!("writing {file}: {error}"))?;
                    println!("wrote {file}");
                }
                None => print!("{body}"),
            }
        }
        Command::UsageApi {
            days,
            organization,
            application,
            environment,
            actor,
        } => {
            let mut path = format!("/usage/api?days={days}");
            if let Some(organization) = organization {
                path.push_str(&format!("&organization={organization}"));
            }
            if let Some(application) = application {
                path.push_str(&format!("&application={application}"));
            }
            if let Some(environment) = environment {
                path.push_str(&format!("&environment={environment}"));
            }
            if let Some(actor) = actor {
                path.push_str(&format!("&actor={actor}"));
            }
            let report: serde_json::Value = client.get(&path).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "{} request(s) from {} token(s) over {} day(s)",
                    report["requests"].as_i64().unwrap_or(0),
                    report["tokens_used"].as_i64().unwrap_or(0),
                    report["days"].as_i64().unwrap_or(0),
                );
                for token in report["tokens"].as_array().cloned().unwrap_or_default() {
                    let clients = token["clients"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .map(|client| {
                            format!(
                                "{} ({})",
                                client["client"].as_str().unwrap_or("?"),
                                client["requests"].as_i64().unwrap_or(0)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    println!(
                        "  {:<24} {:<6} {:>8} requests {:>6.1}%  {:.2} USD  via {}",
                        token["token_name"].as_str().unwrap_or("?"),
                        token["actor"].as_str().unwrap_or("?"),
                        token["requests"].as_i64().unwrap_or(0),
                        token["share"].as_f64().unwrap_or(0.0) * 100.0,
                        token["cost_micros"].as_i64().unwrap_or(0) as f64 / 1_000_000.0,
                        clients,
                    );
                }
                if report["price_micros_per_1k_requests"].as_i64().unwrap_or(0) == 0 {
                    println!("(no per-request price configured; costs are zero)");
                }
            }
        }
        Command::UsageEnvironments {
            days,
            organization,
            application,
            environment,
            output,
        } => {
            let mut query = format!("days={days}");
            if let Some(organization) = organization {
                query.push_str(&format!("&organization={organization}"));
            }
            if let Some(application) = application {
                query.push_str(&format!("&application={application}"));
            }
            if let Some(environment) = environment {
                query.push_str(&format!("&environment={environment}"));
            }
            if let Some(file) = output {
                let body = client.get_text(&format!("/usage/environments/export?{query}")).await?;
                std::fs::write(&file, body).map_err(|error| anyhow::anyhow!("writing {file}: {error}"))?;
                println!("wrote {file}");
            } else {
                let report: serde_json::Value = client.get(&format!("/usage/environments?{query}")).await?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    println!(
                        "{} replica-seconds, {} request(s) ({} unattributed) over {} day(s)",
                        report["compute_replica_seconds"].as_f64().unwrap_or(0.0),
                        report["api_requests"].as_i64().unwrap_or(0),
                        report["unattributed_api_requests"].as_i64().unwrap_or(0),
                        report["days"].as_i64().unwrap_or(0),
                    );
                    for row in report["environments"].as_array().cloned().unwrap_or_default() {
                        println!(
                            "  {:<24} {:<16} {:>12.0} replica-s {:>8} requests {:>6.1}%",
                            row["environment"].as_str().unwrap_or("?"),
                            row["application"].as_str().unwrap_or("?"),
                            row["compute_replica_seconds"].as_f64().unwrap_or(0.0),
                            row["api_requests"].as_i64().unwrap_or(0),
                            row["requests_share"].as_f64().unwrap_or(0.0) * 100.0,
                        );
                    }
                    if let Some(boundary) = report["api_request_boundary"].as_str() {
                        println!("boundary: {boundary}");
                    }
                }
            }
        }
        Command::UsageApiSeries {
            days,
            organization,
            token,
            client: client_filter,
            application,
            environment,
            actor,
            output,
        } => {
            let mut path = format!("/usage/api/series?days={days}");
            if let Some(application) = &application {
                path.push_str(&format!("&application={application}"));
            }
            if let Some(environment) = &environment {
                path.push_str(&format!("&environment={environment}"));
            }
            if let Some(actor) = &actor {
                path.push_str(&format!("&actor={actor}"));
            }
            if let Some(organization) = organization {
                path.push_str(&format!("&organization={organization}"));
            }
            if let Some(token) = token {
                path.push_str(&format!("&token={token}"));
            }
            if let Some(client) = &client_filter {
                path.push_str(&format!("&client={}", url_encode(client)));
            }
            let points: serde_json::Value = client.get(&path).await?;

            if let Some(file) = output {
                let mut csv = String::from("date,requests\n");
                for point in points.as_array().cloned().unwrap_or_default() {
                    let day = point["period_start"].as_str().unwrap_or("?").get(..10).unwrap_or("?");
                    csv.push_str(&format!("{},{}\n", day, point["requests"].as_i64().unwrap_or(0)));
                }
                std::fs::write(&file, csv).map_err(|error| anyhow::anyhow!("writing {file}: {error}"))?;
                println!("wrote {file}");
            } else if cli.json {
                println!("{}", serde_json::to_string_pretty(&points)?);
            } else {
                for point in points.as_array().cloned().unwrap_or_default() {
                    let day = point["period_start"].as_str().unwrap_or("?").get(..10).unwrap_or("?");
                    println!("{} {:>8}", day, point["requests"].as_i64().unwrap_or(0));
                }
            }
        }
        Command::UsageApiSpikes {
            organization,
            application,
            environment,
            actor,
            output,
        } => {
            let mut path = "/usage/api/spikes".to_string();
            let mut query = Vec::new();
            if let Some(organization) = organization {
                query.push(format!("organization={organization}"));
            }
            if let Some(application) = application {
                query.push(format!("application={application}"));
            }
            if let Some(environment) = environment {
                query.push(format!("environment={environment}"));
            }
            if let Some(actor) = actor {
                query.push(format!("actor={actor}"));
            }
            if !query.is_empty() {
                path.push('?');
                path.push_str(&query.join("&"));
            }
            let spikes: serde_json::Value = client.get(&path).await?;

            if let Some(file) = output {
                let mut csv = String::from("token_id,token,actor,organization_id,requests_24h,baseline_daily,factor\n");
                for spike in spikes.as_array().cloned().unwrap_or_default() {
                    csv.push_str(&format!(
                        "{},{},{},{},{},{:.2},{:.2}\n",
                        spike["token_id"].as_i64().unwrap_or(0),
                        spike["token_name"].as_str().unwrap_or("?"),
                        spike["actor"].as_str().unwrap_or("?"),
                        spike["organization_id"]
                            .as_i64()
                            .map(|id| id.to_string())
                            .unwrap_or_default(),
                        spike["requests_24h"].as_i64().unwrap_or(0),
                        spike["baseline_daily"].as_f64().unwrap_or(0.0),
                        spike["factor"].as_f64().unwrap_or(0.0),
                    ));
                }
                std::fs::write(&file, csv).map_err(|error| anyhow::anyhow!("writing {file}: {error}"))?;
                println!("wrote {file}");
            } else if cli.json {
                println!("{}", serde_json::to_string_pretty(&spikes)?);
            } else if spikes.as_array().is_none_or(Vec::is_empty) {
                println!("no usage spikes");
            } else {
                for spike in spikes.as_array().cloned().unwrap_or_default() {
                    println!(
                        "  {:<24} {:<6} {:>6} requests/24h  {:.1}x baseline ({:.1}/day)",
                        spike["token_name"].as_str().unwrap_or("?"),
                        spike["actor"].as_str().unwrap_or("?"),
                        spike["requests_24h"].as_i64().unwrap_or(0),
                        spike["factor"].as_f64().unwrap_or(0.0),
                        spike["baseline_daily"].as_f64().unwrap_or(0.0),
                    );
                }
            }
        }
        Command::UsageApiExport {
            days,
            organization,
            output,
        } => {
            let mut path = format!("/usage/api/export?days={days}");
            if let Some(organization) = organization {
                path.push_str(&format!("&organization={organization}"));
            }
            let body = client.get_text(&path).await?;
            match output {
                Some(file) => {
                    std::fs::write(&file, body).map_err(|error| anyhow::anyhow!("writing {file}: {error}"))?;
                    println!("wrote {file}");
                }
                None => print!("{body}"),
            }
        }
        Command::Fleet { days, organization } => {
            let mut query = format!("days={days}");
            if let Some(organization) = &organization {
                query.push_str(&format!("&organization={organization}"));
            }
            let report: serde_json::Value = client.get(&format!("/usage/api?{query}")).await?;
            let approvals: serde_json::Value = client.get("/approvals?status=pending&limit=200").await?;
            let spikes: serde_json::Value = client.get("/usage/api/spikes").await?;
            let tokens: serde_json::Value = client.get("/tokens").await?;

            let requests = report["requests"].as_i64().unwrap_or(0);
            let agent_requests = report["tokens"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter(|token| token["actor"].as_str() == Some("agent"))
                .map(|token| token["requests"].as_i64().unwrap_or(0))
                .sum::<i64>();
            let top_client = report["clients"]
                .as_array()
                .and_then(|clients| clients.first())
                .and_then(|client| client["client"].as_str())
                .unwrap_or("none");
            let pending = approvals.as_array().map(Vec::len).unwrap_or(0);
            let spike_count = spikes.as_array().map(Vec::len).unwrap_or(0);
            let expiring = tokens
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter(|token| token["days_remaining"].as_i64().is_some_and(|days| days <= 7))
                .count();
            let token_count = report["tokens_used"].as_i64().unwrap_or(0);

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "days": days,
                        "requests": requests,
                        "agent_requests": agent_requests,
                        "human_requests": (requests - agent_requests).max(0),
                        "tokens_used": token_count,
                        "top_client": top_client,
                        "pending_approvals": pending,
                        "spikes": spike_count,
                        "expiring_tokens": expiring,
                    }))?
                );
            } else {
                println!("Fleet ({} day(s))", days);
                println!(
                    "  requests: {requests}  agent: {agent_requests}  human: {}",
                    (requests - agent_requests).max(0)
                );
                println!("  tokens used: {token_count}  top client: {top_client}");
                println!("  pending approvals: {pending}  spikes: {spike_count}  expiring tokens: {expiring}");
            }
        }
        Command::NotificationDeliveries {
            limit,
            status,
            application,
            event,
        } => {
            let mut path = format!("/notifications?limit={limit}");
            if let Some(status) = &status {
                path.push_str(&format!("&status={status}"));
            }
            if let Some(application) = &application {
                path.push_str(&format!("&application={application}"));
            }
            if let Some(event) = &event {
                path.push_str(&format!("&event={}", url_encode(event)));
            }
            let rows: Vec<serde_json::Value> = client.get(&path).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&rows)?);
            } else {
                let table = rows
                    .iter()
                    .map(|row| {
                        vec![
                            row["id"].to_string(),
                            row["application"].as_str().unwrap_or("-").to_string(),
                            row["event"].as_str().unwrap_or("-").to_string(),
                            row["status"].as_str().unwrap_or("-").to_string(),
                            row["attempts"].to_string(),
                            row["response_code"].to_string(),
                            row["created_at"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(
                    &["ID", "APPLICATION", "EVENT", "STATUS", "ATTEMPTS", "CODE", "CREATED"],
                    &table,
                );
            }
        }
        Command::Audit {
            limit,
            action,
            subject_type,
            subject_id,
            actor,
            ip,
            client: client_filter,
            user_agent,
            before_id,
            days,
        } => {
            let mut path = format!("/audit-logs?limit={limit}");
            if let Some(ip) = ip {
                path.push_str(&format!("&ip={ip}"));
            }
            if let Some(client) = &client_filter {
                path.push_str(&format!("&client={}", url_encode(client)));
            }
            if let Some(user_agent) = user_agent {
                path.push_str(&format!("&user_agent={}", url_encode(&user_agent)));
            }
            for (key, value) in [
                ("action", action),
                ("subject_type", subject_type),
                ("subject_id", subject_id),
                ("actor", actor),
            ] {
                if let Some(value) = value {
                    path.push_str(&format!("&{key}={}", url_encode(&value)));
                }
            }
            if let Some(before_id) = before_id {
                path.push_str(&format!("&before_id={before_id}"));
            }
            if let Some(days) = days {
                path.push_str(&format!("&days={days}"));
            }

            let events: Vec<AuditEvent> = client.get(&path).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&events)?);
            } else {
                let rows = events
                    .iter()
                    .map(|event| {
                        vec![
                            event.id.to_string(),
                            event.actor.clone(),
                            event.action.clone(),
                            format!("{}:{}", event.subject_type, event.subject_id),
                            event.created_at.clone(),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["ID", "ACTOR", "ACTION", "SUBJECT", "CREATED"], &rows);
            }
        }
        Command::AuditExport { output, limit, days } => {
            let mut path = format!("/audit-logs/export?limit={limit}");
            if let Some(days) = days {
                path.push_str(&format!("&days={days}"));
            }
            let bytes = client.get_bytes(&path).await?;
            std::fs::write(&output, &bytes)?;

            if cli.json {
                println!("{}", serde_json::json!({ "output": output, "bytes": bytes.len() }));
            } else {
                println!("wrote {} ({} bytes)", output, bytes.len());
            }
        }
        Command::ResourceActivity { kind, name, output } => {
            let path = match kind.as_str() {
                "database" => format!("/databases/{name}/activity.csv"),
                "cache" => format!("/caches/{name}/activity.csv"),
                "queue" => format!("/queues/{name}/activity.csv"),
                "bucket" => format!("/buckets/{name}/activity.csv"),
                "environment" => format!("/environments/{name}/activity.csv"),
                "host" => format!("/routes/{name}/activity.csv"),
                _ => anyhow::bail!("kind must be database, cache, queue, bucket, environment, or host"),
            };
            let body = client.get_text(&path).await?;

            match output {
                Some(file) => {
                    std::fs::write(&file, &body).map_err(|error| anyhow::anyhow!("writing {file}: {error}"))?;
                    if cli.json {
                        println!("{}", serde_json::json!({ "output": file, "bytes": body.len() }));
                    } else {
                        println!("wrote {file} ({} bytes)", body.len());
                    }
                }
                None => print!("{body}"),
            }
        }
        Command::OrgActivity { organization, output } => {
            let body = client
                .get_text(&format!("/organizations/{organization}/activity.csv"))
                .await?;

            match output {
                Some(file) => {
                    std::fs::write(&file, &body).map_err(|error| anyhow::anyhow!("writing {file}: {error}"))?;
                    if cli.json {
                        println!("{}", serde_json::json!({ "output": file, "bytes": body.len() }));
                    } else {
                        println!("wrote {file} ({} bytes)", body.len());
                    }
                }
                None => print!("{body}"),
            }
        }
        Command::AuditCheckpoint => {
            let response: serde_json::Value = client.post("/audit-logs/checkpoint", &serde_json::json!({})).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else if response["created"].as_bool() == Some(true) {
                println!(
                    "checkpoint {} covers rows {}-{} ({} rows)",
                    response["id"], response["from_id"], response["up_to_id"], response["rows"]
                );
            } else {
                println!("no new audit events to checkpoint");
            }
        }
        Command::AuditVerify => {
            let response: serde_json::Value = client.get("/audit-logs/verify").await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else if response["ok"].as_bool() == Some(true) {
                println!(
                    "audit checkpoint {} verified ({} rows, {} uncheckpointed)",
                    response["checkpoint_id"], response["actual_rows"], response["uncheckpointed"]
                );
            } else {
                println!(
                    "audit checkpoint failed: {} (expected {} rows, found {})",
                    response["reason"], response["expected_rows"], response["actual_rows"]
                );
            }
        }
        Command::AuditPrune { older_than_days, apply } => {
            let response: serde_json::Value = client
                .post(
                    "/audit-logs/prune",
                    &serde_json::json!({
                        "older_than_days": older_than_days,
                        "dry_run": !apply,
                    }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else if apply {
                println!("deleted {} audit event(s)", response["deleted"]);
            } else {
                println!(
                    "{} audit event(s) older than {} day(s) would be deleted",
                    response["matched"], older_than_days
                );
            }
        }
        Command::Orgs { limit, offset } => {
            let path = format!("/organizations{}", page_query(limit, offset));
            let organizations: Vec<Organization> = client.get(&path).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&organizations)?);
            } else {
                let rows = organizations
                    .iter()
                    .map(|organization| {
                        vec![
                            organization.id.to_string(),
                            organization.name.clone(),
                            organization.slug.clone(),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["ID", "NAME", "SLUG"], &rows);
            }
        }
        Command::OrgCreate {
            name,
            slug,
            max_applications,
            max_environments,
            max_databases,
            max_caches,
            max_queues,
            max_previews,
            api_ip_allowlist,
            api_budget,
            retention_tier,
            audit_retention_days,
            usage_retention_days,
        } => {
            let organization: Organization = client
                .post(
                    "/organizations",
                    &StoreOrganization {
                        name,
                        slug,
                        max_applications,
                        max_environments,
                        max_databases,
                        max_caches,
                        max_queues,
                        max_previews,
                        api_ip_allowlist,
                        api_request_budget: api_budget,
                        retention_tier,
                        audit_retention_days,
                        usage_retention_days,
                    },
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&organization)?);
            } else {
                println!("organization {} created ({})", organization.slug, organization.name);
            }
        }
        Command::OrgOverview { organization } => {
            let overview: serde_json::Value = client.get(&format!("/organizations/{organization}/overview")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&overview)?);
            } else {
                let totals = &overview["totals"];
                println!(
                    "organization {} applications={} environments={} previews={} deployments={}",
                    organization,
                    totals["applications"],
                    totals["environments"],
                    totals["previews"],
                    totals["deployments"],
                );
                println!(
                    "resources databases={} caches={} queues={}",
                    totals["databases"], totals["caches"], totals["queues"],
                );
            }
        }
        Command::OrgUpdate {
            organization,
            name,
            slug,
            max_applications,
            max_environments,
            max_databases,
            max_caches,
            max_queues,
            max_previews,
            max_compute_seconds,
            max_database_gib_seconds,
            max_cache_mib_seconds,
            max_queue_worker_seconds,
            notification_url,
            notification_email,
            usage_alert_threshold,
            audit_retention_days,
            retention_tier,
            usage_retention_days,
            api_ip_allowlist,
            api_budget,
            webhook_secret,
        } => {
            let organization: Organization = client
                .patch(
                    &format!("/organizations/{organization}"),
                    &UpdateOrganization {
                        name,
                        slug,
                        max_applications,
                        max_environments,
                        max_databases,
                        max_caches,
                        max_queues,
                        max_previews,
                        max_compute_seconds,
                        max_database_gib_seconds,
                        max_cache_mib_seconds,
                        max_queue_worker_seconds,
                        notification_url,
                        notification_email,
                        usage_alert_threshold,
                        audit_retention_days,
                        retention_tier,
                        usage_retention_days,
                        api_ip_allowlist,
                        api_request_budget: api_budget,
                        webhook_secret,
                    },
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&organization)?);
            } else {
                println!("organization {} updated", organization.slug);
            }
        }
        Command::OrgWebhookTest { organization } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/organizations/{organization}/webhook-test"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "delivered={} status={} attempts={} delivery_id={}",
                    result["delivered"].as_bool().unwrap_or(false),
                    result["status"]
                        .as_i64()
                        .map(|status| status.to_string())
                        .unwrap_or_else(|| "-".into()),
                    result["attempts"].as_i64().unwrap_or(0),
                    result["delivery_id"]
                        .as_i64()
                        .map(|id| id.to_string())
                        .unwrap_or_else(|| "-".into()),
                );
            }
        }
        Command::OrgDelete {
            organization,
            confirm,
            force,
        } => {
            if !confirm {
                anyhow::bail!("deleting an organization is destructive; pass --confirm");
            }

            let path = if force {
                format!("/organizations/{organization}?force=true")
            } else {
                format!("/organizations/{organization}")
            };
            client.delete(&path).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": organization }));
            } else {
                println!("deleted organization {organization}");
            }
        }
        Command::Apps { limit, offset } => {
            let path = format!("/applications{}", page_query(limit, offset));
            let applications: Vec<Application> = client.get(&path).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&applications)?);
            } else {
                let rows = applications
                    .iter()
                    .map(|application| {
                        vec![
                            application.id.to_string(),
                            application.name.clone(),
                            application.slug.clone(),
                            application.runtime.clone(),
                            application.region.clone(),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["ID", "NAME", "SLUG", "RUNTIME", "REGION"], &rows);
            }
        }
        Command::EnvMembers { environment } => {
            let members: serde_json::Value = client.get(&format!("/environments/{environment}/members")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&members)?);
            } else {
                for member in members.as_array().cloned().unwrap_or_default() {
                    println!(
                        "member {} user={} role={}",
                        member["id"], member["user_id"], member["role"]
                    );
                }
            }
        }
        Command::EnvMemberAdd {
            environment,
            user,
            role,
        } => {
            let member: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/members"),
                    &serde_json::json!({ "user": user, "role": role }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&member)?);
            } else {
                println!("environment {environment} member {user} set to {role}");
            }
        }
        Command::EnvMemberRemove { environment, member } => {
            client
                .delete(&format!("/environments/{environment}/members/{member}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "removed": member }));
            } else {
                println!("removed environment {environment} member {member}");
            }
        }
        Command::Envs {
            application,
            limit,
            offset,
        } => {
            let path = format!("/applications/{application}/environments{}", page_query(limit, offset));
            let environments: Vec<Environment> = client.get(&path).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&environments)?);
            } else {
                let rows = environments
                    .iter()
                    .map(|environment| {
                        vec![
                            environment.id.to_string(),
                            environment.name.clone(),
                            environment.slug.clone(),
                            environment.branch.clone(),
                            environment.status.clone(),
                            environment.staged().to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["ID", "NAME", "SLUG", "BRANCH", "STATUS", "STAGED"], &rows);
            }
        }
        Command::EnvCreate {
            application,
            name,
            slug,
            branch,
            host,
            image,
            resources,
            scheduler,
            scheduler_command,
            deploy_command,
            post_deploy_command,
            awake_start_utc,
            awake_end_utc,
            health_path,
            health_initial_delay_seconds,
            health_period_seconds,
            cpu_request,
            cpu_limit,
            memory_request,
            memory_limit,
            env,
            secrets,
        } => {
            let environment: Environment = client
                .post(
                    &format!("/applications/{application}/environments"),
                    &CreateEnvironment {
                        name,
                        slug,
                        branch,
                        host,
                        image,
                        resources: (!resources.is_empty()).then_some(resources),
                        scheduler: scheduler.then_some(true),
                        scheduler_command: scheduler_command
                            .map(|command| command.split_whitespace().map(ToString::to_string).collect()),
                        deploy_command,
                        post_deploy_command,
                        awake_start_utc,
                        awake_end_utc,
                        health_path,
                        health_initial_delay_seconds,
                        health_period_seconds,
                        cpu_request,
                        cpu_limit,
                        memory_request,
                        memory_limit,
                        env: parse_env(&env)?,
                        secrets: parse_env(&secrets)?,
                    },
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&environment)?);
            } else {
                println!(
                    "environment {} {} branch={}",
                    environment.id, environment.slug, environment.branch
                );
            }
        }
        Command::EnvDelete { environment } => {
            client.delete(&format!("/environments/{environment}")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": environment }));
            } else {
                println!("deleted environment {environment}");
            }
        }
        Command::EnvStatus { environment } => {
            let status: serde_json::Value = client.get(&format!("/environments/{environment}/status")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                let deployment = &status["deployment"];
                println!(
                    "environment {} ready={} deployment={}/{} scale_to_zero={}",
                    environment,
                    status["ready"],
                    deployment["ready_replicas"],
                    deployment["desired"],
                    status["replicas"]["scale_to_zero"],
                );
                println!("  scheduled wakes: {}", scheduled_wakes_summary(&status));

                if let Some(resources) = status["resources"].as_array() {
                    for resource in resources {
                        println!(
                            "  {} {} ready={}",
                            resource["kind"].as_str().unwrap_or("-"),
                            resource["name"].as_str().unwrap_or("-"),
                            resource["ready"],
                        );
                    }
                }
            }
        }
        Command::EnvPods { environment } => {
            let pods: Vec<serde_json::Value> = client.get(&format!("/environments/{environment}/pods")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&pods)?);
            } else {
                let rows = pods
                    .iter()
                    .map(|pod| {
                        vec![
                            pod["name"].as_str().unwrap_or("-").to_string(),
                            pod["phase"].as_str().unwrap_or("-").to_string(),
                            pod["ready"].to_string(),
                            pod["restarts"].to_string(),
                            pod["node"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["NAME", "PHASE", "READY", "RESTARTS", "NODE"], &rows);
            }
        }
        Command::McpConfig {
            client: client_kind,
            url,
            profile,
        } => {
            if let Some(profile) = profile.as_deref()
                && !matches!(profile, "read" | "deploy" | "admin")
            {
                anyhow::bail!("unknown profile `{profile}`; expected read, deploy, or admin");
            }
            let mcp_url = url
                .or_else(|| {
                    std::env::var("STRATUS_MCP_URL")
                        .ok()
                        .filter(|url| !url.trim().is_empty())
                })
                .unwrap_or_else(|| format!("{}/mcp", client.base));
            println!("{}", mcp_snippet(&client_kind, &mcp_url, profile.as_deref())?);
        }
        Command::Approvals {
            status,
            kind,
            application,
            limit,
        } => {
            let mut path = format!("/approvals?limit={limit}");
            if let Some(status) = &status {
                path.push_str(&format!("&status={status}"));
            }
            if let Some(kind) = &kind {
                path.push_str(&format!("&kind={kind}"));
            }
            if let Some(application) = &application {
                path.push_str(&format!("&application={application}"));
            }
            let approvals: Vec<serde_json::Value> = client.get(&path).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&approvals)?);
            } else {
                let rows = approvals
                    .iter()
                    .map(|approval| {
                        vec![
                            approval["id"].to_string(),
                            approval["subject"].as_str().unwrap_or("-").to_string(),
                            approval["status"].as_str().unwrap_or("-").to_string(),
                            approval["digest"].as_str().unwrap_or("-").to_string(),
                            approval["expires_at"].as_str().unwrap_or("-").to_string(),
                            approval["requested_by"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["ID", "SUBJECT", "STATUS", "DIGEST", "EXPIRES", "BY"], &rows);
            }
        }
        Command::ApprovalShow { approval } => {
            let detail: serde_json::Value = client.get(&format!("/approvals/{approval}")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&detail)?);
            } else {
                let approval = &detail["approval"];
                println!(
                    "#{} {} {}",
                    approval["id"],
                    approval["subject"].as_str().unwrap_or("-"),
                    approval["status"].as_str().unwrap_or("-")
                );
                println!("summary: {}", approval["summary"].as_str().unwrap_or("-"));
                println!("digest: {}", approval["digest"].as_str().unwrap_or("-"));
                println!("expires: {}", approval["expires_at"].as_str().unwrap_or("-"));
                println!("link: {}", detail["link"].as_str().unwrap_or("-"));
            }
        }
        Command::ApprovalDecide {
            approval,
            decision,
            note,
        } => {
            let detail: serde_json::Value = client.get(&format!("/approvals/{approval}")).await?;
            let deployment = detail["approval"]["deployment_id"].as_i64();
            let kind = detail["approval"]["kind"].as_str().unwrap_or("deployment");
            let result: serde_json::Value = match decision.as_str() {
                "approve" | "reject" => match (kind, deployment) {
                    ("deployment", Some(deployment)) => {
                        client
                            .post(&format!("/deployments/{deployment}/{decision}"), &serde_json::json!({}))
                            .await?
                    }
                    _ => {
                        client
                            .post(&format!("/approvals/{approval}/{decision}"), &serde_json::json!({}))
                            .await?
                    }
                },
                "amend" | "ask" => {
                    let note = note.ok_or_else(|| anyhow::anyhow!("`{decision}` needs --note"))?;
                    client
                        .post(
                            &format!("/approvals/{approval}/{decision}"),
                            &serde_json::json!({ "note": note }),
                        )
                        .await?
                }
                other => anyhow::bail!("unknown decision `{other}`"),
            };

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("approval {approval}: {}", result["status"].as_str().unwrap_or("done"));
            }
        }
        Command::ApprovalBulk { ids, decision, note } => {
            let ids = ids
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| {
                    value
                        .parse::<i64>()
                        .map_err(|_| anyhow::anyhow!("invalid approval id `{value}`"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            if ids.is_empty() {
                anyhow::bail!("pass at least one approval id");
            }
            let result: serde_json::Value = client
                .post(
                    "/approvals/bulk",
                    &serde_json::json!({ "ids": ids, "decision": decision, "note": note }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{}: {} decided, {} skipped",
                    result["decision"].as_str().unwrap_or("?"),
                    result["decided"].as_array().map(Vec::len).unwrap_or(0),
                    result["skipped"].as_array().map(Vec::len).unwrap_or(0),
                );
                for skipped in result["skipped"].as_array().cloned().unwrap_or_default() {
                    println!(
                        "  skipped #{}: {}",
                        skipped["id"],
                        skipped["reason"].as_str().unwrap_or("?")
                    );
                }
            }
        }
        Command::DeployApprove { deployment } => {
            let result: serde_json::Value = client
                .post(&format!("/deployments/{deployment}/approve"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("approved deployment {deployment}");
            }
        }
        Command::DeployReject { deployment } => {
            let result: serde_json::Value = client
                .post(&format!("/deployments/{deployment}/reject"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("rejected deployment {deployment}");
            }
        }
        Command::EnvLock { environment } => {
            let result: serde_json::Value = client
                .post(&format!("/environments/{environment}/lock"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("locked deploys for {environment}");
            }
        }
        Command::EnvUnlock { environment } => {
            let result: serde_json::Value = client
                .post(&format!("/environments/{environment}/unlock"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("unlocked deploys for {environment}");
            }
        }
        Command::EnvPause { environment } => {
            let result: serde_json::Value = client
                .post(&format!("/environments/{environment}/pause"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("paused {environment}");
            }
        }
        Command::EnvResume { environment } => {
            let result: serde_json::Value = client
                .post(&format!("/environments/{environment}/resume"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("resumed {environment}");
            }
        }
        Command::EnvMaintenance { environment } => {
            let status: serde_json::Value = client.get(&format!("/environments/{environment}/maintenance")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                println!(
                    "maintenance enabled={} message={}",
                    status["enabled"],
                    status["message"].as_str().unwrap_or("-")
                );
            }
        }
        Command::EnvMaintenanceOn { environment, message } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/maintenance"),
                    &serde_json::json!({ "message": message }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("maintenance enabled for {environment}");
            }
        }
        Command::EnvMaintenanceOff { environment } => {
            client
                .delete(&format!("/environments/{environment}/maintenance"))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "disabled": environment }));
            } else {
                println!("maintenance disabled for {environment}");
            }
        }
        Command::EnvCanary { environment } => {
            let status: serde_json::Value = client.get(&format!("/environments/{environment}/canary")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                println!(
                    "canary active={} image={} ready={}",
                    status["canary"]["active"],
                    status["canary"]["image"].as_str().unwrap_or("-"),
                    status["ready"]
                );
            }
        }
        Command::EnvCanaryStart {
            environment,
            image,
            replicas,
            weight,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/canary"),
                    &serde_json::json!({ "image": image, "replicas": replicas, "weight": weight }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("canary started for {environment}: {image}");
            }
        }
        Command::EnvCanaryPromote { environment } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/canary/promote"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("promoted canary to {environment}");
            }
        }
        Command::EnvCanaryAbort { environment } => {
            client.delete(&format!("/environments/{environment}/canary")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "aborted": environment }));
            } else {
                println!("aborted canary for {environment}");
            }
        }
        Command::EnvRun { environment, command } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/commands"),
                    &serde_json::json!({ "command": command }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("command {} queued ({})", result["name"], command);
            }
        }
        Command::EnvCommands { environment } => {
            let commands: Vec<serde_json::Value> = client.get(&format!("/environments/{environment}/commands")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&commands)?);
            } else {
                let rows = commands
                    .iter()
                    .map(|command| {
                        vec![
                            command["name"].as_str().unwrap_or("-").to_string(),
                            command["command"].as_str().unwrap_or("-").to_string(),
                            command["status"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["JOB", "COMMAND", "STATUS"], &rows);
            }
        }
        Command::EnvCommandLogs { environment, name } => {
            print!(
                "{}",
                client
                    .get_text(&format!("/environments/{environment}/commands/{name}/logs"))
                    .await?
            );
        }
        Command::EnvCommandDelete { environment, name } => {
            client
                .delete(&format!("/environments/{environment}/commands/{name}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": name }));
            } else {
                println!("deleted command {name}");
            }
        }
        Command::EnvMetrics { environment } => {
            let metrics: serde_json::Value = client.get(&format!("/environments/{environment}/metrics")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&metrics)?);
            } else {
                println!(
                    "environment {} pods={}/{} restarts={} replicas={}/{} latest_deployment={}",
                    environment,
                    metrics["pods"]["ready"],
                    metrics["pods"]["total"],
                    metrics["pods"]["restarts"],
                    metrics["deployment"]["ready_replicas"],
                    metrics["deployment"]["desired"],
                    metrics["latest_deployment"]["id"],
                );
            }
        }
        Command::EnvVars { environment, reveal } => {
            let environment = match environment.or_else(|| config.env.clone()) {
                Some(environment) => environment,
                None => anyhow::bail!("pass <environment> or set `env = <slug>` in .stratus"),
            };
            let query = if reveal { "?reveal=true" } else { "" };
            let response: EnvironmentVariables = client
                .get(&format!("/environments/{environment}/variables{query}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                let rows = response
                    .variables
                    .iter()
                    .map(|(key, value)| vec![key.clone(), value.clone()])
                    .collect::<Vec<_>>();

                print_table(&["KEY", "VALUE"], &rows);
            }
        }
        Command::EnvVarsDiff { environment, with } => {
            let result: serde_json::Value = client
                .get(&format!(
                    "/environments/{environment}/variables/diff?with={}",
                    url_encode(&with)
                ))
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{environment} vs {with}: {} difference(s), {} identical",
                    result["differences"].as_i64().unwrap_or(0),
                    result["same_count"].as_i64().unwrap_or(0)
                );
                for (field, title) in [
                    ("only_left", format!("only in {environment}")),
                    ("only_right", format!("only in {with}")),
                ] {
                    let entries = result[field].as_array().cloned().unwrap_or_default();
                    if !entries.is_empty() {
                        println!("{title}:");
                        for entry in entries {
                            println!(
                                "  {}={}",
                                entry["key"].as_str().unwrap_or("-"),
                                entry["value"].as_str().unwrap_or("")
                            );
                        }
                    }
                }
                let changed = result["changed"].as_array().cloned().unwrap_or_default();
                if !changed.is_empty() {
                    println!("changed:");
                    for change in changed {
                        println!(
                            "  {}: {} -> {}",
                            change["key"].as_str().unwrap_or("-"),
                            change["left"].as_str().unwrap_or(""),
                            change["right"].as_str().unwrap_or("")
                        );
                    }
                }
                let secrets = &result["secrets"];
                for (field, title) in [
                    ("only_left", format!("secret keys only in {environment}")),
                    ("only_right", format!("secret keys only in {with}")),
                ] {
                    let keys = secrets[field].as_array().cloned().unwrap_or_default();
                    if !keys.is_empty() {
                        println!("{title}:");
                        for key in keys {
                            println!("  {}", key.as_str().unwrap_or("-"));
                        }
                    }
                }
                println!("shared secret keys: {}", secrets["same_count"].as_i64().unwrap_or(0));
            }
        }
        Command::EnvSet { environment, variables } => {
            let variables = parse_env(&variables)?.unwrap_or_default();
            let response: EnvironmentVariables = client
                .put(
                    &format!("/environments/{environment}/variables"),
                    &serde_json::json!({ "variables": variables }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!(
                    "environment {} now has {} variable(s)",
                    response.environment,
                    response.variables.len()
                );
            }
        }
        Command::EnvUnset { environment, key } => {
            client
                .delete(&format!("/environments/{environment}/variables/{key}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "environment": environment, "removed": key }));
            } else {
                println!("removed {key} from {environment}");
            }
        }
        Command::EnvSecrets { environment } => {
            let response: EnvironmentSecrets = client.get(&format!("/environments/{environment}/secrets")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                let rows = response.keys.iter().map(|key| vec![key.clone()]).collect::<Vec<_>>();
                print_table(&["KEY"], &rows);
            }
        }
        Command::EnvSecretSet { environment, secrets } => {
            let secrets = parse_env(&secrets)?.unwrap_or_default();
            let response: EnvironmentSecrets = client
                .put(
                    &format!("/environments/{environment}/secrets"),
                    &serde_json::json!({ "secrets": secrets }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!(
                    "environment {} now has {} secret(s); pods are restarting",
                    response.environment,
                    response.keys.len()
                );
            }
        }
        Command::EnvSecretUnset { environment, key } => {
            client
                .delete(&format!("/environments/{environment}/secrets/{key}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "environment": environment, "removed": key }));
            } else {
                println!("removed secret {key} from {environment}");
            }
        }
        Command::EnvUpdate {
            environment,
            branch,
            image,
            require_image_digest,
            host,
            replicas,
            scale_to_zero,
            sleep_timeout_seconds,
            min_replicas,
            max_replicas,
            cpu_target,
            no_autoscaling,
            resources,
            scheduler,
            scheduler_command,
            deploy_command,
            post_deploy_command,
            scheduled_replicas,
            schedule_start_utc,
            schedule_end_utc,
            require_approval,
            security_headers,
            allowed_cidrs,
            blocked_paths,
            max_body_bytes,
            rate_limit_per_second,
            rate_limit_burst,
            force_https,
            awake_start_utc,
            awake_end_utc,
            health_path,
            health_initial_delay_seconds,
            health_period_seconds,
            cpu_request,
            cpu_limit,
            memory_request,
            memory_limit,
            env,
            secrets,
        } => {
            let variables = parse_env(&env)?;
            let updated: Environment = client
                .patch(
                    &format!("/environments/{environment}"),
                    &UpdateEnvironment {
                        branch,
                        image,
                        require_image_digest,
                        host,
                        replicas,
                        scale_to_zero,
                        sleep_timeout_seconds,
                        min_replicas,
                        max_replicas,
                        target_cpu_percent: cpu_target,
                        autoscaling: no_autoscaling.then_some(false),
                        resources: (!resources.is_empty()).then_some(resources),
                        scheduler,
                        scheduler_command: scheduler_command
                            .map(|command| command.split_whitespace().map(ToString::to_string).collect()),
                        deploy_command,
                        post_deploy_command,
                        scheduled_replicas,
                        schedule_start_utc,
                        schedule_end_utc,
                        require_approval,
                        security_headers,
                        rate_limit_per_second,
                        rate_limit_burst,
                        force_https,
                        max_body_bytes,
                        blocked_paths: blocked_paths.map(|paths| {
                            paths
                                .split(',')
                                .map(str::trim)
                                .filter(|path| !path.is_empty())
                                .map(ToString::to_string)
                                .collect()
                        }),
                        allowed_cidrs: allowed_cidrs.map(|cidrs| {
                            cidrs
                                .split(',')
                                .map(str::trim)
                                .filter(|cidr| !cidr.is_empty())
                                .map(ToString::to_string)
                                .collect()
                        }),
                        awake_start_utc,
                        awake_end_utc,
                        health_path,
                        health_initial_delay_seconds,
                        health_period_seconds,
                        cpu_request,
                        cpu_limit,
                        memory_request,
                        memory_limit,
                        secrets: parse_env(&secrets)?,
                    },
                )
                .await?;

            if let Some(variables) = variables {
                let _: EnvironmentVariables = client
                    .put(
                        &format!("/environments/{environment}/variables"),
                        &serde_json::json!({ "variables": variables }),
                    )
                    .await?;
            }

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&updated)?);
            } else {
                println!("environment {} {} branch={}", updated.id, updated.slug, updated.branch);
            }
        }
        Command::Databases {
            application,
            limit,
            offset,
        } => {
            let query = page_query(limit, offset);
            let databases: Vec<Resource> = client
                .get(&format!("/applications/{application}/databases{query}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&databases)?);
            } else {
                let rows = databases
                    .iter()
                    .map(|database| {
                        vec![
                            database.name.clone(),
                            text(&database.spec, "engine"),
                            text(&database.spec, "version"),
                            text(&database.spec, "storageGb"),
                            ready(&database.status),
                            endpoint(&database.status),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["NAME", "ENGINE", "VERSION", "STORAGE", "READY", "ENDPOINT"], &rows);
            }
        }
        Command::DatabaseCreate {
            application,
            name,
            engine,
            version,
            storage_gb,
            extensions,
            backup_schedule,
            sleep_after_seconds,
            pool_size,
            read_replicas,
            external,
            url,
            provider,
            idempotency_key,
        } => {
            let version = version.unwrap_or_else(|| {
                if engine.eq_ignore_ascii_case("mysql") {
                    "8.4".to_string()
                } else {
                    "17".to_string()
                }
            });
            let database: Resource = client
                .post_with_key(
                    &format!("/applications/{application}/databases"),
                    &CreateDatabase {
                        name,
                        engine,
                        version,
                        storage_gb,
                        extensions,
                        backup_schedule,
                        sleep_after_seconds,
                        pool_size,
                        read_replicas,
                        external,
                        url,
                        provider,
                    },
                    idempotency_key.as_deref(),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&database)?);
            } else {
                println!("database {} created", database.name);
            }
        }
        Command::Database { database } => {
            let resource: Resource = client.get(&format!("/databases/{database}")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&resource)?);
            } else {
                println!(
                    "database {} engine={} version={} ready={} endpoint={}",
                    resource.name,
                    text(&resource.spec, "engine"),
                    text(&resource.spec, "version"),
                    ready(&resource.status),
                    endpoint(&resource.status),
                );
            }
        }
        Command::DatabaseDelete { database } => {
            client.delete(&format!("/databases/{database}")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": database }));
            } else {
                println!("deleted database {database}");
            }
        }
        Command::DatabaseRestart { database } => {
            let result: serde_json::Value = client
                .post(&format!("/databases/{database}/restart"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("restarted {database}");
            }
        }
        Command::DatabasePromoteReplica {
            database,
            replica,
            confirm,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/databases/{database}/promote-replica"),
                    &serde_json::json!({ "replica": replica, "confirm": confirm }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if result["status"]["promotionPhase"].is_string() {
                println!(
                    "promoting replica {replica} of {database}: {}",
                    result["status"]["promotionPhase"].as_str().unwrap_or_default()
                );
            } else {
                println!("promoted replica {replica} of {database}");
            }
        }
        Command::DatabasePause { database } => {
            let resource: Resource = client
                .post(&format!("/databases/{database}/pause"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&resource)?);
            } else {
                println!("database {database} paused");
            }
        }
        Command::DatabaseResume { database } => {
            let resource: Resource = client
                .post(&format!("/databases/{database}/resume"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&resource)?);
            } else {
                println!("database {database} resumed");
            }
        }
        Command::DatabaseUpdate {
            database,
            storage_gb,
            extensions,
            retention,
            backup_schedule,
            sleep_after_seconds,
            pool_size,
            read_replicas,
        } => {
            let mut body = serde_json::json!({});
            if let Some(storage_gb) = storage_gb {
                body["storage_gb"] = serde_json::json!(storage_gb);
            }
            if !extensions.is_empty() {
                body["extensions"] = serde_json::json!(extensions);
            }
            if let Some(retention) = retention {
                body["retention"] = serde_json::json!(retention);
            }
            if let Some(backup_schedule) = backup_schedule {
                body["backup_schedule"] = serde_json::json!(backup_schedule);
            }
            if let Some(sleep_after_seconds) = sleep_after_seconds {
                body["sleep_after_seconds"] = serde_json::json!(sleep_after_seconds);
            }
            if let Some(pool_size) = pool_size {
                body["pool_size"] = serde_json::json!(pool_size);
            }
            if let Some(read_replicas) = read_replicas {
                body["read_replicas"] = serde_json::json!(read_replicas);
            }

            let updated: Resource = client.patch(&format!("/databases/{database}"), &body).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&updated)?);
            } else {
                println!(
                    "database {} updated: storage={} retention={}",
                    updated.name,
                    text(&updated.spec, "storageGb"),
                    text(&updated.spec, "retention"),
                );
            }
        }
        Command::UsageDigest => {
            let result: serde_json::Value = client.post("/usage/digest", &serde_json::json!({})).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{} usage digest(s) sent", result["sent"]);
            }
        }
        Command::NotificationTest { application } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/applications/{application}/notifications/test"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("test notification sent for {application}");
            }
        }
        Command::NotificationRetry { delivery } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/notification-deliveries/{delivery}/retry"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("retried delivery {delivery} as {}", result["delivery"]);
            }
        }
        Command::UsageAlerts => {
            let result: serde_json::Value = client.post("/usage/alerts", &serde_json::json!({})).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{} usage alert(s) sent", result["sent"]);
            }
        }
        Command::BackupsAlert => {
            let result: serde_json::Value = client.post("/backups/alert", &serde_json::json!({})).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{} backup alert(s) sent", result["sent"]);
            }
        }
        Command::DatabaseStats { database } => {
            let stats: serde_json::Value = client.get(&format!("/databases/{database}/stats")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&stats)?);
            } else {
                println!(
                    "database {database}: size={} bytes connections={} tables={} cache_hit={}% replicas={}",
                    stats["size_bytes"],
                    stats["connections"],
                    stats["tables"],
                    stats["cache_hit_percent"],
                    stats["replicas"]
                );
            }
        }
        Command::DatabaseTerminate { database, pid, confirm } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/databases/{database}/activity/{pid}/terminate"),
                    &serde_json::json!({ "confirm": confirm }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("terminated backend {pid} on {database}");
            }
        }
        Command::DatabaseSlowQueriesReset { database, confirm } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/databases/{database}/slow-queries/reset"),
                    &serde_json::json!({ "confirm": confirm }),
                )
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("reset slow-query stats for {database}");
            }
        }
        Command::DatabaseSlowQueries { database, limit } => {
            let result: serde_json::Value = client
                .get(&format!("/databases/{database}/slow-queries?limit={limit}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if !result["available"].as_bool().unwrap_or(false) {
                println!(
                    "slow queries unavailable: {}",
                    result["error"].as_str().unwrap_or("pg_stat_statements is not loaded")
                );
            } else {
                for row in result["queries"].as_array().cloned().unwrap_or_default() {
                    println!(
                        "{:>8.1} ms  {:>6} calls  {:>8.2} ms mean  {}",
                        row["total_ms"].as_f64().unwrap_or(0.0),
                        row["calls"].as_i64().unwrap_or(0),
                        row["mean_ms"].as_f64().unwrap_or(0.0),
                        row["query"]
                            .as_str()
                            .unwrap_or_default()
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                    );
                }
            }
        }
        Command::DatabaseTables { database } => {
            let tables: Vec<serde_json::Value> = client.get(&format!("/databases/{database}/tables")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&tables)?);
            } else {
                let rows = tables
                    .iter()
                    .map(|table| {
                        vec![
                            format!(
                                "{}.{}",
                                table["schema"].as_str().unwrap_or("public"),
                                table["table"].as_str().unwrap_or("-")
                            ),
                            table["rows"].to_string(),
                            table["size"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["TABLE", "ROWS", "SIZE"], &rows);
            }
        }
        Command::DatabaseParameters { database } => {
            let result: serde_json::Value = client.get(&format!("/databases/{database}/parameters")).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let rows = result["parameters"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|parameter| {
                        vec![
                            parameter["name"].as_str().unwrap_or("-").to_string(),
                            format!(
                                "{}{}",
                                parameter["setting"].as_str().unwrap_or("-"),
                                parameter["unit"]
                                    .as_str()
                                    .map(|unit| format!(" {unit}"))
                                    .unwrap_or_default()
                            ),
                            parameter["source"].as_str().unwrap_or("-").to_string(),
                            if parameter["pending_restart"].as_bool().unwrap_or(false) {
                                "restart pending".to_string()
                            } else if parameter["requires_restart"].as_bool().unwrap_or(false) {
                                "restart required".to_string()
                            } else {
                                "reload".to_string()
                            },
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["SETTING", "VALUE", "SOURCE", "APPLY"], &rows);
            }
        }
        Command::DatabaseParameterSet { database, name, value } => {
            let result: serde_json::Value = client
                .put(
                    &format!("/databases/{database}/parameters/{name}"),
                    &serde_json::json!({ "value": value }),
                )
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("set {name} = {value} on {database}");
            }
        }
        Command::DatabaseParameterHistory { database } => {
            let result: serde_json::Value = client.get(&format!("/databases/{database}/parameters/history")).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let rows = result["changes"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|change| {
                        vec![
                            change["created_at"].as_str().unwrap_or("-").to_string(),
                            change["actor"].as_str().unwrap_or("-").to_string(),
                            format!(
                                "{} = {}",
                                change["metadata"]["parameter"].as_str().unwrap_or("-"),
                                change["metadata"]["value"].as_str().unwrap_or("-")
                            ),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["WHEN", "ACTOR", "CHANGE"], &rows);
            }
        }
        Command::DatabaseActivity { database } => {
            let rows: Vec<serde_json::Value> = client.get(&format!("/databases/{database}/activity")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&rows)?);
            } else {
                let rows = rows
                    .iter()
                    .map(|row| {
                        vec![
                            row["client"].as_str().unwrap_or("-").to_string(),
                            row["state"].as_str().unwrap_or("-").to_string(),
                            row["wait_event"].as_str().unwrap_or("-").to_string(),
                            row["seconds"].to_string(),
                            row["query"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["CLIENT", "STATE", "WAIT", "SECONDS", "QUERY"], &rows);
            }
        }
        Command::DatabaseExtensions { database } => {
            let rows: Vec<serde_json::Value> = client.get(&format!("/databases/{database}/extensions")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&rows)?);
            } else {
                let rows = rows
                    .iter()
                    .map(|row| {
                        vec![
                            row["name"].as_str().unwrap_or("-").to_string(),
                            row["version"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["EXTENSION", "VERSION"], &rows);
            }
        }
        Command::DatabaseMaintenance {
            database,
            operation,
            table,
        } => {
            let mut body = serde_json::json!({ "operation": operation });
            if let Some(table) = table {
                body["table"] = serde_json::json!(table);
            }
            let result: serde_json::Value = client
                .post(&format!("/databases/{database}/maintenance"), &body)
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{} {} {}",
                    result["operation"].as_str().unwrap_or_default(),
                    result["database"].as_str().unwrap_or_default(),
                    result["table"].as_str().unwrap_or("(all tables)")
                );
            }
        }
        Command::CacheRestart { cache } => {
            let result: serde_json::Value = client
                .post(&format!("/caches/{cache}/restart"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("restarted {cache}");
            }
        }
        Command::CacheStats { cache } => {
            let stats: serde_json::Value = client.get(&format!("/caches/{cache}/stats")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&stats)?);
            } else {
                println!(
                    "cache {cache}: memory={} keys={} clients={} hits={} misses={}",
                    stats["memory_human"].as_str().unwrap_or("-"),
                    stats["keys"],
                    stats["connected_clients"],
                    stats["keyspace_hits"],
                    stats["keyspace_misses"]
                );
            }
        }
        Command::CacheKeys { cache, pattern, limit } => {
            let result: serde_json::Value = client
                .get(&format!(
                    "/caches/{cache}/keys?pattern={}&limit={limit}",
                    url_encode(&pattern)
                ))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let rows = result["keys"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|entry| {
                        vec![
                            entry["key"].as_str().unwrap_or("-").to_string(),
                            entry["type"].as_str().unwrap_or("-").to_string(),
                            entry["ttl_seconds"].to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["KEY", "TYPE", "TTL"], &rows);
            }
        }
        Command::CacheKeyGet { cache, key } => {
            let result: serde_json::Value = client
                .get(&format!("/caches/{cache}/keys/value?key={}", url_encode(&key)))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{} type={} ttl={} exists={}",
                    key,
                    result["type"].as_str().unwrap_or("-"),
                    result["ttl_seconds"],
                    result["exists"]
                );
                println!("{}", result["value"].as_str().unwrap_or_default());
            }
        }
        Command::CacheHistory { cache, hours } => {
            let history: serde_json::Value = client.get(&format!("/caches/{cache}/history?hours={hours}")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&history)?);
            } else {
                println!(
                    "{cache}: {} sample(s)",
                    history["samples"].as_array().map(Vec::len).unwrap_or(0)
                );
                for sample in history["samples"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .rev()
                    .take(3)
                {
                    println!(
                        "{} keys={} memory={} bytes clients={}",
                        sample["sampled_at"].as_str().unwrap_or("-"),
                        sample["keys"],
                        sample["memory_bytes"],
                        sample["connected_clients"]
                    );
                }
            }
        }
        Command::CacheSample => {
            let result: serde_json::Value = client.post("/caches/history/sample", &serde_json::json!({})).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{} cache stat sample(s) recorded", result["sampled"]);
            }
        }
        Command::CacheKeyDelete { cache, key } => {
            client
                .delete(&format!("/caches/{cache}/keys?key={}", url_encode(&key)))
                .await?;

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "cache": cache,
                        "key": key,
                        "deleted": true,
                    }))?
                );
            } else {
                println!("{key} deleted");
            }
        }
        Command::CacheDeletePattern {
            cache,
            pattern,
            limit,
            confirm,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/caches/{cache}/keys/delete-pattern"),
                    &serde_json::json!({ "pattern": pattern, "limit": limit, "confirm": confirm }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "deleted {} key(s) matching {} (more remaining: {})",
                    result["deleted"],
                    result["pattern"].as_str().unwrap_or_default(),
                    result["more"]
                );
            }
        }
        Command::CacheAutoUpsize { cache, dry_run } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/caches/{cache}/auto-upsize"),
                    &serde_json::json!({ "dry_run": dry_run }),
                )
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if result["upsize"].as_bool().unwrap_or(false) {
                println!(
                    "{}: {} MB → {} MB ({}% used, {} samples){}",
                    result["cache"].as_str().unwrap_or("-"),
                    result["current_mb"].as_u64().unwrap_or(0),
                    result["target_mb"].as_u64().unwrap_or(0),
                    result["used_percent"].as_i64().unwrap_or(0),
                    result["samples"].as_u64().unwrap_or(0),
                    if dry_run { " [dry run]" } else { "" }
                );
            } else {
                println!(
                    "{}: no upsize ({} MB, {}% used, {} samples)",
                    result["cache"].as_str().unwrap_or("-"),
                    result["current_mb"].as_u64().unwrap_or(0),
                    result["used_percent"].as_i64().unwrap_or(0),
                    result["samples"].as_u64().unwrap_or(0)
                );
            }
        }
        Command::CacheFlush { cache } => {
            let result: serde_json::Value = client
                .post(&format!("/caches/{cache}/flush"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("flushed {cache}");
            }
        }
        Command::DatabaseUsers { database } => {
            let users: Vec<serde_json::Value> = client.get(&format!("/databases/{database}/users")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&users)?);
            } else {
                let rows = users
                    .iter()
                    .map(|user| {
                        vec![
                            user["name"].as_str().unwrap_or("-").to_string(),
                            user["privileges"].as_str().unwrap_or("-").to_string(),
                            user["url"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["NAME", "PRIVILEGES", "URL"], &rows);
            }
        }
        Command::DatabaseUserCreate {
            database,
            name,
            privileges,
        } => {
            let user: serde_json::Value = client
                .post(
                    &format!("/databases/{database}/users"),
                    &serde_json::json!({ "name": name, "privileges": privileges }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&user)?);
            } else {
                println!(
                    "created {} ({}) for {database}: {}",
                    user["name"].as_str().unwrap_or("-"),
                    user["privileges"].as_str().unwrap_or("-"),
                    user["url"].as_str().unwrap_or("-")
                );
            }
        }
        Command::DatabaseUserRotate { database, user } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/databases/{database}/users/{user}/rotate"),
                    &serde_json::json!({}),
                )
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{}", result["url"].as_str().unwrap_or(""));
            }
        }
        Command::DatabaseUserDelete { database, user } => {
            client.delete(&format!("/databases/{database}/users/{user}")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": user }));
            } else {
                println!("dropped {user} from {database}");
            }
        }
        Command::DatabaseBackupCleanup { database } => {
            let response: serde_json::Value = client
                .post(
                    &format!("/databases/{database}/backups/cleanup"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!("deleted {} backup(s) for {database}", response["deleted"]);
            }
        }
        Command::DatabaseBackupSchedule { database } => {
            let schedule: serde_json::Value = client.get(&format!("/databases/{database}/backups/schedule")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&schedule)?);
            } else {
                println!(
                    "database {} backup schedule={} suspended={} last_run={}",
                    database,
                    schedule["schedule"].as_str().unwrap_or("-"),
                    schedule["suspended"],
                    schedule["last_schedule_time"].as_str().unwrap_or("-"),
                );
            }
        }
        Command::DatabaseBackup { database } => {
            let response: serde_json::Value = client
                .post(&format!("/databases/{database}/backups"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!("backup {} started", response["backup"].as_str().unwrap_or("?"));
            }
        }
        Command::DatabaseBackups { database } => {
            let backups: Vec<Backup> = client.get(&format!("/databases/{database}/backups")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&backups)?);
            } else {
                let rows = backups
                    .iter()
                    .map(|backup| {
                        vec![
                            backup.name.clone(),
                            backup.status.clone(),
                            backup.started_at.clone().unwrap_or_else(|| "-".to_string()),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["NAME", "STATUS", "STARTED"], &rows);
            }
        }
        Command::DatabaseBackupVerify { database, backup } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/databases/{database}/backups/{backup}/verify"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "backup {backup} verified: {} table(s)",
                    result["tables"].as_i64().unwrap_or(0)
                );
            }
        }
        Command::DatabaseRestoreTime { database, to, target } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/databases/{database}/restore-to-time"),
                    &serde_json::json!({ "to_time": to, "target": target }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "restoring {database} to {to} as {}",
                    result["target"].as_str().unwrap_or("?")
                );
            }
        }
        Command::DatabaseBackupDownload {
            database,
            backup,
            output,
        } => {
            let bytes = client
                .get_bytes(&format!("/databases/{database}/backups/{backup}/download"))
                .await?;
            std::fs::write(&output, &bytes)?;

            if cli.json {
                println!(
                    "{}",
                    serde_json::json!({ "backup": backup, "output": output, "bytes": bytes.len() })
                );
            } else {
                println!("downloaded {backup} to {output} ({} bytes)", bytes.len());
            }
        }
        Command::DatabaseBackupUpload {
            database,
            backup,
            bucket,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/databases/{database}/backups/{backup}/upload"),
                    &serde_json::json!({ "bucket": bucket }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("uploaded {} to {} at {}", backup, bucket, result["key"]);
            }
        }
        Command::DatabaseBackupDelete { database, backup } => {
            client
                .delete(&format!("/databases/{database}/backups/{backup}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": backup }));
            } else {
                println!("deleted backup {backup}");
            }
        }
        Command::DatabaseRestore {
            database,
            backup,
            target,
            confirm,
        } => {
            if !confirm {
                anyhow::bail!("restore is destructive; pass --confirm");
            }

            let response: serde_json::Value = client
                .post(
                    &format!("/databases/{database}/backups/{backup}/restore"),
                    &serde_json::json!({ "confirm": true, "target": target }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!("restore {} started", response["restore"].as_str().unwrap_or("?"));
            }
        }
        Command::DatabaseCloneBackup {
            database,
            backup,
            name,
            storage_gb,
            confirm,
        } => {
            let response: serde_json::Value = client
                .post(
                    &format!("/databases/{database}/backups/{backup}/clone"),
                    &serde_json::json!({
                        "name": name,
                        "storage_gb": storage_gb,
                        "confirm": confirm,
                    }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!(
                    "clone {} started from {} ({})",
                    response["clone"].as_str().unwrap_or("?"),
                    backup,
                    response["restore"].as_str().unwrap_or("?")
                );
            }
        }
        Command::Buckets { application } => {
            let buckets: serde_json::Value = client.get(&format!("/applications/{application}/buckets")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&buckets)?);
            } else {
                for bucket in buckets.as_array().cloned().unwrap_or_default() {
                    println!(
                        "{} {} {}",
                        bucket["name"].as_str().unwrap_or("?"),
                        bucket["endpoint"].as_str().unwrap_or(""),
                        bucket["bucket_name"].as_str().unwrap_or(""),
                    );
                }
            }
        }
        Command::BucketCreate {
            application,
            name,
            endpoint,
            bucket_name,
            region,
            access_key_id,
            secret_access_key,
            path_style,
            idempotency_key,
        } => {
            let bucket: serde_json::Value = client
                .post_with_key(
                    &format!("/applications/{application}/buckets"),
                    &serde_json::json!({
                        "name": name,
                        "endpoint": endpoint,
                        "bucket_name": bucket_name,
                        "region": region,
                        "access_key_id": access_key_id,
                        "secret_access_key": secret_access_key,
                        "path_style": path_style,
                    }),
                    idempotency_key.as_deref(),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&bucket)?);
            } else {
                println!("bucket {name} attached");
            }
        }
        Command::BucketDelete { bucket } => {
            client.delete(&format!("/buckets/{bucket}")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": bucket }));
            } else {
                println!("deleted bucket {bucket}");
            }
        }
        Command::BucketObjects {
            bucket,
            prefix,
            continuation,
            limit,
        } => {
            let mut params = Vec::new();
            if let Some(prefix) = prefix.as_deref() {
                params.push(format!("prefix={}", url_encode(prefix)));
            }
            if let Some(continuation) = continuation.as_deref() {
                params.push(format!("continuation_token={}", url_encode(continuation)));
            }
            if let Some(limit) = limit {
                params.push(format!("limit={limit}"));
            }
            let query = if params.is_empty() {
                String::new()
            } else {
                format!("?{}", params.join("&"))
            };
            let listing: serde_json::Value = client.get(&format!("/buckets/{bucket}/objects{query}")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&listing)?);
            } else {
                let rows = listing["objects"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|object| {
                        vec![
                            object["key"].as_str().unwrap_or("-").to_string(),
                            object["size"].to_string(),
                            object["last_modified"].as_str().unwrap_or("-").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["KEY", "SIZE", "MODIFIED"], &rows);
                if let Some(next) = listing["next_token"].as_str() {
                    println!("next: {next}");
                }
            }
        }
        Command::BucketPut {
            bucket,
            key,
            content,
            content_type,
        } => {
            let result: serde_json::Value = client
                .put(
                    &format!("/buckets/{bucket}/objects"),
                    &serde_json::json!({ "key": key, "content": content, "content_type": content_type }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("uploaded {key} to {bucket}");
            }
        }
        Command::BucketObjectDelete { bucket, key } => {
            client
                .delete(&format!("/buckets/{bucket}/objects?key={}", url_encode(&key)))
                .await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": key }));
            } else {
                println!("deleted {key} from {bucket}");
            }
        }
        Command::BucketPutFile { bucket, key, file } => {
            let bytes = std::fs::read(&file).with_context(|| format!("read {file}"))?;
            let content_type = match file.rsplit('.').next() {
                Some("json") => "application/json",
                Some("png") => "image/png",
                Some("jpg") | Some("jpeg") => "image/jpeg",
                Some("gif") => "image/gif",
                Some("pdf") => "application/pdf",
                Some("txt") => "text/plain",
                _ => "application/octet-stream",
            };
            let result: serde_json::Value = client
                .put_bytes(
                    &format!("/buckets/{bucket}/objects/raw?key={}", url_encode(&key)),
                    bytes,
                    content_type,
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("uploaded {} ({} bytes) to {bucket}", key, result["size"]);
            }
        }
        Command::BucketObjectGet { bucket, key, output } => {
            let bytes = client
                .get_bytes(&format!("/buckets/{bucket}/objects/download?key={}", url_encode(&key)))
                .await?;

            match output {
                Some(path) => {
                    std::fs::write(&path, &bytes)?;
                    println!("wrote {} bytes to {path}", bytes.len());
                }
                None => print!("{}", String::from_utf8_lossy(&bytes)),
            }
        }
        Command::BucketUpdate {
            bucket,
            endpoint,
            region,
            bucket_name,
            path_style,
            access_key_id,
            secret_access_key,
        } => {
            let result: serde_json::Value = client
                .patch(
                    &format!("/buckets/{bucket}"),
                    &serde_json::json!({
                        "endpoint": endpoint,
                        "region": region,
                        "bucket_name": bucket_name,
                        "path_style": path_style,
                        "access_key_id": access_key_id,
                        "secret_access_key": secret_access_key,
                    }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "updated {} endpoint={} bucket={} region={}",
                    result["name"].as_str().unwrap_or(&bucket),
                    result["endpoint"].as_str().unwrap_or("-"),
                    result["bucket_name"].as_str().unwrap_or("-"),
                    result["region"].as_str().unwrap_or("-")
                );
            }
        }
        Command::BucketDeletePrefix {
            bucket,
            prefix,
            confirm,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/buckets/{bucket}/objects/delete-prefix"),
                    &serde_json::json!({ "prefix": prefix, "confirm": confirm }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "deleted {} object(s) under {}",
                    result["deleted"],
                    result["prefix"].as_str().unwrap_or_default()
                );
            }
        }
        Command::BucketPresign { bucket, key, expires } => {
            let result: serde_json::Value = client
                .get(&format!(
                    "/buckets/{bucket}/objects/presign?key={}&expires={expires}",
                    url_encode(&key)
                ))
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{}", result["url"].as_str().unwrap_or(""));
            }
        }
        Command::BucketPresignUpload {
            bucket,
            key,
            expires,
            content_type,
        } => {
            let mut path = format!(
                "/buckets/{bucket}/objects/presign-upload?key={}&expires={expires}",
                url_encode(&key)
            );
            if let Some(content_type) = content_type.filter(|value| !value.trim().is_empty()) {
                path.push_str(&format!("&content_type={}", url_encode(content_type.trim())));
            }
            let result: serde_json::Value = client.get(&path).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{}", result["url"].as_str().unwrap_or(""));
            }
        }
        Command::BucketObjectCopy {
            bucket,
            from,
            to,
            move_source,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/buckets/{bucket}/objects/copy"),
                    &serde_json::json!({ "from": from, "to": to, "move_source": move_source }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{} {} -> {} ({} bytes)",
                    if move_source { "moved" } else { "copied" },
                    result["from"].as_str().unwrap_or_default(),
                    result["to"].as_str().unwrap_or_default(),
                    result["bytes"]
                );
            }
        }
        Command::BucketObjectPreview { bucket, key } => {
            let result: serde_json::Value = client
                .get(&format!("/buckets/{bucket}/objects/preview?key={}", url_encode(&key)))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                if result["truncated"].as_bool().unwrap_or(false) {
                    println!("-- truncated preview of {} --", result["key"].as_str().unwrap_or(&key));
                }
                print!("{}", result["text"].as_str().unwrap_or_default());
            }
        }
        Command::Caches {
            application,
            limit,
            offset,
        } => {
            let query = page_query(limit, offset);
            let caches: Vec<Resource> = client
                .get(&format!("/applications/{application}/caches{query}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&caches)?);
            } else {
                let rows = caches
                    .iter()
                    .map(|cache| {
                        vec![
                            cache.name.clone(),
                            text(&cache.spec, "sizeMb"),
                            text(&cache.spec, "evictionPolicy"),
                            ready(&cache.status),
                            endpoint(&cache.status),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["NAME", "SIZE_MB", "EVICTION", "READY", "ENDPOINT"], &rows);
            }
        }
        Command::CacheCreate {
            application,
            name,
            size_mb,
            eviction_policy,
            sleep_after_seconds,
            external,
            url,
            provider,
            idempotency_key,
        } => {
            let cache: Resource = client
                .post_with_key(
                    &format!("/applications/{application}/caches"),
                    &CreateCache {
                        name,
                        size_mb,
                        eviction_policy,
                        sleep_after_seconds,
                        external,
                        url,
                        provider,
                    },
                    idempotency_key.as_deref(),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&cache)?);
            } else {
                println!("cache {} created", cache.name);
            }
        }
        Command::Cache { cache } => {
            let resource: Resource = client.get(&format!("/caches/{cache}")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&resource)?);
            } else {
                println!(
                    "cache {} size={}MB policy={} ready={} endpoint={}",
                    resource.name,
                    text(&resource.spec, "sizeMb"),
                    text(&resource.spec, "evictionPolicy"),
                    ready(&resource.status),
                    endpoint(&resource.status),
                );
            }
        }
        Command::ResourcePreview {
            application,
            kind,
            name,
            skip,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/applications/{application}/resources/{kind}/{name}/preview"),
                    &serde_json::json!({ "preview": !skip }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{kind}/{name} {} previews",
                    if skip { "skipped in" } else { "attached to" }
                );
            }
        }
        Command::CacheDelete { cache } => {
            client.delete(&format!("/caches/{cache}")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": cache }));
            } else {
                println!("deleted cache {cache}");
            }
        }
        Command::CachePause { cache } => {
            let resource: Resource = client
                .post(&format!("/caches/{cache}/pause"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&resource)?);
            } else {
                println!("cache {cache} paused");
            }
        }
        Command::CacheResume { cache } => {
            let resource: Resource = client
                .post(&format!("/caches/{cache}/resume"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&resource)?);
            } else {
                println!("cache {cache} resumed");
            }
        }
        Command::CacheUpdate {
            cache,
            size_mb,
            eviction_policy,
            sleep_after_seconds,
        } => {
            let mut body = serde_json::json!({});
            if let Some(size_mb) = size_mb {
                body["size_mb"] = serde_json::json!(size_mb);
            }
            if let Some(eviction_policy) = eviction_policy {
                body["eviction_policy"] = serde_json::json!(eviction_policy);
            }
            if let Some(sleep_after_seconds) = sleep_after_seconds {
                body["sleep_after_seconds"] = serde_json::json!(sleep_after_seconds);
            }

            let updated: Resource = client.patch(&format!("/caches/{cache}"), &body).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&updated)?);
            } else {
                println!(
                    "cache {} updated: size={}MB policy={}",
                    updated.name,
                    text(&updated.spec, "sizeMb"),
                    text(&updated.spec, "evictionPolicy"),
                );
            }
        }
        Command::Queues {
            application,
            limit,
            offset,
        } => {
            let query = page_query(limit, offset);
            let queues: Vec<Resource> = client
                .get(&format!("/applications/{application}/queues{query}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&queues)?);
            } else {
                let rows = queues
                    .iter()
                    .map(|queue| {
                        vec![
                            queue.name.clone(),
                            text(&queue.spec, "environment"),
                            text(&queue.spec, "name"),
                            text(&queue.spec, "maxWorkers"),
                            text(&queue.status, "readyReplicas"),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["NAME", "ENVIRONMENT", "QUEUE", "WORKERS", "READY"], &rows);
            }
        }
        Command::QueueCreate {
            application,
            name,
            environment,
            queue_name,
            max_workers,
            min_workers,
            alert_depth,
            fifo,
            keep_awake,
            command,
            backend,
            queue_url,
            region,
            endpoint,
            access_key_id,
            secret_access_key,
            idempotency_key,
        } => {
            let queue: Resource = client
                .post_with_key(
                    &format!("/applications/{application}/queues"),
                    &CreateQueue {
                        name,
                        environment,
                        queue_name,
                        max_workers,
                        min_workers,
                        alert_depth,
                        fifo,
                        keep_awake,
                        command: command.split_whitespace().map(ToString::to_string).collect(),
                        backend,
                        queue_url,
                        region,
                        endpoint,
                        access_key_id,
                        secret_access_key,
                    },
                    idempotency_key.as_deref(),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&queue)?);
            } else {
                println!("queue {} created", queue.name);
            }
        }
        Command::Queue { queue } => {
            let resource: Resource = client.get(&format!("/queues/{queue}")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&resource)?);
            } else {
                println!(
                    "queue {} workers={} ready={}",
                    resource.name,
                    text(&resource.spec, "maxWorkers"),
                    ready(&resource.status),
                );
            }
        }
        Command::QueueDepth { queue } => {
            let depth: serde_json::Value = client.get(&format!("/queues/{queue}/depth")).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&depth)?);
            } else {
                println!("queue {} depth={}", queue, depth["depth"]);
            }
        }
        Command::QueuePause { queue } => {
            let resource: Resource = client
                .post(&format!("/queues/{queue}/pause"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&resource)?);
            } else {
                println!("queue {} paused", resource.name);
            }
        }
        Command::QueueResume { queue } => {
            let resource: Resource = client
                .post(&format!("/queues/{queue}/resume"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&resource)?);
            } else {
                println!("queue {} resumed", resource.name);
            }
        }
        Command::QueueScaleHint { queue } => {
            let hint: serde_json::Value = client.get(&format!("/queues/{queue}/scale-hint")).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&hint)?);
            } else {
                println!(
                    "{queue}: depth {} → {} worker(s) (current {}, min {}, max {}) · {}",
                    hint["depth"].as_i64().unwrap_or(0),
                    hint["suggested_workers"].as_i64().unwrap_or(0),
                    hint["current_workers"].as_i64().unwrap_or(0),
                    hint["min_workers"].as_i64().unwrap_or(0),
                    hint["max_workers"].as_i64().unwrap_or(0),
                    hint["action"].as_str().unwrap_or("steady")
                );
                if let (Some(average), Some(peak)) =
                    (hint["average_depth_24h"].as_i64(), hint["peak_depth_24h"].as_i64())
                {
                    println!("  24h average {average}, peak {peak}");
                }
                if let Some(drain) = hint["drain_per_minute"].as_f64() {
                    let eta = hint["eta_minutes"]
                        .as_f64()
                        .map(|minutes| format!("{minutes:.0}m"))
                        .unwrap_or_else(|| "-".to_string());
                    println!("  draining ~{drain}/min, ETA {eta}");
                }
            }
        }
        Command::QueueHistoryExport { queue, hours } => {
            print!(
                "{}",
                client
                    .get_text(&format!("/queues/{queue}/history/export?hours={hours}"))
                    .await?
            );
        }
        Command::QueueHistory { queue, hours } => {
            #[derive(serde::Deserialize)]
            struct Sample {
                depth: i64,
                sampled_at: String,
            }

            let samples: Vec<Sample> = client.get(&format!("/queues/{queue}/history?hours={hours}")).await?;

            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &samples
                            .iter()
                            .map(|sample| serde_json::json!({
                                "depth": sample.depth,
                                "sampled_at": sample.sampled_at,
                            }))
                            .collect::<Vec<_>>()
                    )?
                );
            } else {
                let rows = samples
                    .iter()
                    .map(|sample| vec![sample.sampled_at.clone(), sample.depth.to_string()])
                    .collect::<Vec<_>>();
                print_table(&["SAMPLED AT", "DEPTH"], &rows);
            }
        }
        Command::QueueSample => {
            let result: serde_json::Value = client.post("/queues/history/sample", &serde_json::json!({})).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{} queue depth sample(s) recorded", result["sampled"]);
            }
        }
        Command::QueuesAlertsStates => {
            let result: serde_json::Value = client.get("/queues/alerts/states").await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let rows = result["states"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|state| {
                        vec![
                            state["queue"].as_str().unwrap_or("-").to_string(),
                            state["alerted_at"].as_str().unwrap_or("never").to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                print_table(&["QUEUE", "LAST ALERT"], &rows);
            }
        }
        Command::QueueAlertStateClear { queue, confirm } => {
            let result: serde_json::Value = client
                .delete_json(&format!(
                    "/queues/alerts/states/{}?confirm={confirm}",
                    url_encode(&queue)
                ))
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "cleared {} alert window(s) for {queue}",
                    result["deleted"].as_i64().unwrap_or(0)
                );
            }
        }
        Command::QueueAlertStatesClearAll { confirm } => {
            let result: serde_json::Value = client
                .delete_json(&format!("/queues/alerts/states?confirm={confirm}"))
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "cleared {} queue alert window(s)",
                    result["deleted"].as_i64().unwrap_or(0)
                );
            }
        }
        Command::QueueAlerts => {
            let result: serde_json::Value = client.post("/queues/alerts", &serde_json::json!({})).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("{} queue alert(s) sent", result["sent"]);
            }
        }
        Command::QueuePurge { queue, confirm } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/queues/{queue}/purge"),
                    &serde_json::json!({ "confirm": confirm }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("purged {} pending job(s) from {queue}", result["purged"]);
            }
        }
        Command::QueueDelete { queue } => {
            client.delete(&format!("/queues/{queue}")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": queue }));
            } else {
                println!("deleted queue {queue}");
            }
        }
        Command::FailedJobs { environment, limit } => {
            let result: serde_json::Value = client
                .get(&format!("/environments/{environment}/failed-jobs?limit={limit}"))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if !result["available"].as_bool().unwrap_or(false) {
                println!(
                    "failed jobs unavailable: {}",
                    result["error"].as_str().unwrap_or("no failed_jobs table")
                );
            } else {
                println!("{} failed job(s)", result["total"]);
                for job in result["jobs"].as_array().cloned().unwrap_or_default() {
                    println!(
                        "#{} {} {} {}",
                        job["id"],
                        job["queue"].as_str().unwrap_or("default"),
                        job["failed_at"].as_str().unwrap_or("-"),
                        job["exception"]
                            .as_str()
                            .unwrap_or_default()
                            .lines()
                            .next()
                            .unwrap_or_default()
                    );
                }
            }
        }
        Command::FailedJobRetry { environment, job } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/failed-jobs/{job}/retry"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "retried failed job {job} on {}",
                    result["queue"].as_str().unwrap_or("default")
                );
            }
        }
        Command::FailedJobsRetryAll {
            environment,
            limit,
            confirm,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/failed-jobs/retry-all"),
                    &serde_json::json!({ "limit": limit, "confirm": confirm }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "retried {} failed job(s), {} failed",
                    result["retried"], result["failed"]
                );
            }
        }
        Command::FailedJobsPurge {
            environment,
            limit,
            confirm,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/failed-jobs/purge"),
                    &serde_json::json!({ "limit": limit, "confirm": confirm }),
                )
                .await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("purged {} failed job(s)", result["deleted"]);
            }
        }
        Command::FailedJobForget {
            environment,
            job,
            confirm,
        } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/environments/{environment}/failed-jobs/{job}/forget"),
                    &serde_json::json!({ "confirm": confirm }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!("forgot failed job {job}");
            }
        }
        Command::QueueAutoscale { dry_run } => {
            let result: serde_json::Value = client
                .post("/queues/autoscale", &serde_json::json!({ "dry_run": dry_run }))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                for change in result["changes"].as_array().cloned().unwrap_or_default() {
                    println!(
                        "{} depth={} workers={} -> {}",
                        change["queue"].as_str().unwrap_or("-"),
                        change["depth"],
                        change["workers"],
                        change["desired"],
                    );
                }
                println!(
                    "{} queue(s) {}",
                    result["changes"].as_array().map(Vec::len).unwrap_or(0),
                    if dry_run { "would change" } else { "changed" }
                );
            }
        }
        Command::QueueUpdate {
            queue,
            max_workers,
            min_workers,
            alert_depth,
            queue_name,
            fifo,
            keep_awake,
            command,
        } => {
            let mut body = serde_json::json!({});
            if let Some(max_workers) = max_workers {
                body["max_workers"] = serde_json::json!(max_workers);
            }
            if let Some(min_workers) = min_workers {
                body["min_workers"] = serde_json::json!(min_workers);
            }
            if let Some(alert_depth) = alert_depth {
                body["alert_depth"] = serde_json::json!(alert_depth);
            }
            if let Some(queue_name) = queue_name {
                body["queue_name"] = serde_json::json!(queue_name);
            }
            if let Some(fifo) = fifo {
                body["fifo"] = serde_json::json!(fifo);
            }
            if let Some(keep_awake) = keep_awake {
                body["keep_awake"] = serde_json::json!(keep_awake);
            }
            if let Some(command) = command {
                body["command"] =
                    serde_json::json!(command.split_whitespace().map(ToString::to_string).collect::<Vec<_>>());
            }

            let updated: Resource = client.patch(&format!("/queues/{queue}"), &body).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&updated)?);
            } else {
                println!(
                    "queue {} updated: workers={} keep_awake={}",
                    updated.name,
                    text(&updated.spec, "maxWorkers"),
                    text(&updated.spec, "keepAwake"),
                );
            }
        }
        Command::PreviewsPrune {
            older_than_days,
            application,
            pull_request,
            apply,
        } => {
            let response: serde_json::Value = client
                .post(
                    "/previews/prune",
                    &serde_json::json!({
                        "older_than_days": older_than_days,
                        "application": application,
                        "pull_request": pull_request,
                        "dry_run": !apply,
                    }),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!(
                    "{} preview(s) {} older than {} day(s)",
                    response["pruned"],
                    if apply { "deleted" } else { "would be deleted" },
                    older_than_days,
                );
                if let Some(previews) = response["previews"].as_array() {
                    for preview in previews {
                        println!(
                            "  {} PR #{} {}",
                            preview["application"].as_str().unwrap_or("-"),
                            preview["pull_request"],
                            preview["host"].as_str().unwrap_or("-"),
                        );
                    }
                }
            }
        }
        Command::DeploymentRetry { deployment, no_wait } => {
            let response: DeployResponse = client
                .post(&format!("/deployments/{deployment}/retry"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!("deployment {} {}", response.deployment_id, response.status);
            }

            if no_wait {
                return Ok(());
            }

            if let Some(environment) = response.environment {
                follow_deployment(&client, &environment, response.deployment_id, cli.json).await?;
            }
        }
        Command::PreviewsSetup { application } => {
            let result: serde_json::Value = client
                .post(
                    &format!("/applications/{application}/previews/webhook"),
                    &serde_json::json!({}),
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                println!(
                    "{}: GitHub webhook {} {} ({})",
                    application,
                    result["id"].as_i64().unwrap_or(0),
                    result["action"].as_str().unwrap_or("-"),
                    result["url"].as_str().unwrap_or("-"),
                );
            }
        }
        Command::Previews {
            application,
            limit,
            offset,
        } => {
            let path = format!("/applications/{application}/previews{}", page_query(limit, offset));
            let previews: Vec<Preview> = client.get(&path).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&previews)?);
            } else {
                let rows = previews
                    .iter()
                    .map(|preview| {
                        vec![
                            preview.id.to_string(),
                            preview.pull_request.to_string(),
                            preview.branch.clone(),
                            preview.host.clone(),
                            preview.status.clone(),
                        ]
                    })
                    .collect::<Vec<_>>();

                print_table(&["ID", "PR", "BRANCH", "HOST", "STATUS"], &rows);
            }
        }
        Command::PreviewCreate {
            application,
            pull_request,
            branch,
            host,
            image,
            base_environment,
            database_branch,
            env,
        } => {
            let environment = parse_env(&env)?;

            let preview: Preview = client
                .post(
                    &format!("/applications/{application}/previews"),
                    &CreatePreview {
                        pull_request,
                        branch,
                        host,
                        image,
                        environment: base_environment,
                        database_branch,
                        env: environment,
                    },
                )
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&preview)?);
            } else {
                println!(
                    "preview {} pr={} host={} status={}",
                    preview.id, preview.pull_request, preview.host, preview.status
                );
            }
        }
        Command::PreviewDelete { preview } => {
            client.delete(&format!("/previews/{preview}")).await?;

            if cli.json {
                println!("{}", serde_json::json!({ "deleted": preview }));
            } else {
                println!("deleted preview {preview}");
            }
        }
        Command::PreviewRefresh { preview } => {
            let response: serde_json::Value = client
                .post(&format!("/previews/{preview}/database/refresh"), &serde_json::json!({}))
                .await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&response)?);
            } else {
                println!(
                    "preview {} refreshed database {} (was {})",
                    preview, response["database"], response["previous"]
                );
            }
        }
        Command::PreviewUpdate {
            preview,
            branch,
            host,
            image,
            environment,
            replicas,
            scale_to_zero,
            sleep_timeout_seconds,
            env,
        } => {
            let mut body = serde_json::json!({});

            for (key, value) in [
                ("branch", branch),
                ("host", host),
                ("image", image),
                ("environment", environment),
            ] {
                if let Some(value) = value {
                    body[key] = serde_json::json!(value);
                }
            }
            if let Some(replicas) = replicas {
                body["replicas"] = serde_json::json!(replicas);
            }
            if let Some(scale_to_zero) = scale_to_zero {
                body["scale_to_zero"] = serde_json::json!(scale_to_zero);
            }
            if let Some(sleep_timeout_seconds) = sleep_timeout_seconds {
                body["sleep_timeout_seconds"] = serde_json::json!(sleep_timeout_seconds);
            }
            if let Some(env) = parse_env(&env)? {
                body["env"] = serde_json::json!(env);
            }

            let updated: Preview = client.patch(&format!("/previews/{preview}"), &body).await?;

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&updated)?);
            } else {
                println!(
                    "preview {} PR #{} branch={} host={}",
                    updated.id, updated.pull_request, updated.branch, updated.host
                );
            }
        }
    }

    Ok(())
}

async fn follow_deployment(client: &Client, environment: &str, deployment_id: i64, json: bool) -> anyhow::Result<()> {
    let path = format!("/environments/{environment}/deployments");

    for _ in 0..300 {
        let deployments: Vec<Deployment> = client.get(&path).await?;

        if let Some(deployment) = deployments.into_iter().find(|item| item.id == deployment_id) {
            if !json {
                println!("deployment {deployment_id}: {}", deployment.status);
            }

            if is_terminal(&deployment.status) {
                if json {
                    println!("{}", serde_json::to_string_pretty(&deployment)?);
                } else if let Some(reason) = deployment.failure_reason {
                    println!("failed: {reason}");
                }

                return Ok(());
            }
        }

        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    bail!("deployment {deployment_id} did not finish within 10 minutes")
}

async fn follow_logs(client: &Client, path: &str) -> anyhow::Result<()> {
    let mut previous = String::new();

    loop {
        let current = client.get_text(path).await?;

        if current.starts_with(&previous) {
            print!("{}", &current[previous.len()..]);
        } else {
            print!("{current}");
        }

        previous = current;
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

fn slugify(input: &str) -> String {
    let mut output = String::new();
    let mut dash = false;

    for character in input.chars() {
        if character.is_ascii_alphanumeric() {
            output.push(character.to_ascii_lowercase());
            dash = false;
        } else if !dash {
            output.push('-');
            dash = true;
        }
    }

    output.trim_matches('-').to_string()
}

fn title_case(input: &str) -> String {
    let mut characters = input.chars();
    match characters.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), characters.as_str()),
        None => String::new(),
    }
}

fn text(value: &serde_json::Value, key: &str) -> String {
    match value.get(key) {
        Some(serde_json::Value::String(value)) => value.clone(),
        Some(value) => value.to_string(),
        None => "-".to_string(),
    }
}

fn ready(status: &serde_json::Value) -> String {
    status
        .get("ready")
        .and_then(serde_json::Value::as_bool)
        .map(|ready| if ready { "yes" } else { "no" })
        .unwrap_or("-")
        .to_string()
}

fn endpoint(status: &serde_json::Value) -> String {
    let host = status.get("host").and_then(serde_json::Value::as_str).unwrap_or("-");
    let port = status
        .get("port")
        .and_then(serde_json::Value::as_i64)
        .map(|port| port.to_string())
        .unwrap_or_else(|| "-".to_string());

    format!("{host}:{port}")
}

fn page_query(limit: Option<u32>, offset: Option<u64>) -> String {
    match (limit, offset) {
        (None, None) => String::new(),
        (limit, offset) => format!("?limit={}&offset={}", limit.unwrap_or(100), offset.unwrap_or(0)),
    }
}

fn notification_query(
    limit: Option<u32>,
    offset: Option<u64>,
    status: Option<&str>,
    event: Option<&str>,
    days: Option<u32>,
) -> String {
    let mut parts = Vec::new();

    if limit.is_some() || offset.is_some() {
        parts.push(format!("limit={}&offset={}", limit.unwrap_or(100), offset.unwrap_or(0)));
    }
    if let Some(status) = status.filter(|status| !status.is_empty()) {
        parts.push(format!("status={}", url_encode(status)));
    }
    if let Some(event) = event.filter(|event| !event.is_empty()) {
        parts.push(format!("event={}", url_encode(event)));
    }
    if let Some(days) = days {
        parts.push(format!("days={days}"));
    }

    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

fn url_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

fn parse_env(entries: &[String]) -> anyhow::Result<Option<std::collections::BTreeMap<String, String>>> {
    let parsed = entries
        .iter()
        .map(|entry| {
            entry
                .split_once('=')
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .ok_or_else(|| anyhow::anyhow!("--env must be KEY=VALUE, got {entry}"))
        })
        .collect::<anyhow::Result<std::collections::BTreeMap<_, _>>>()?;

    Ok((!parsed.is_empty()).then_some(parsed))
}

fn is_terminal(status: &str) -> bool {
    matches!(
        status,
        "succeeded"
            | "build_failed"
            | "deploy_failed"
            | "health_failed"
            | "post_deploy_failed"
            | "cancelled"
            | "superseded"
    )
}

fn print_table(headers: &[&str], rows: &[Vec<String>]) {
    let mut widths = headers.iter().map(|header| header.len()).collect::<Vec<_>>();

    for row in rows {
        for (index, value) in row.iter().enumerate() {
            if index < widths.len() {
                widths[index] = widths[index].max(value.len());
            }
        }
    }

    print_row(headers, &widths);
    for row in rows {
        print_row(row, &widths);
    }
}

fn print_row<T: AsRef<str>>(cells: &[T], widths: &[usize]) {
    let line = cells
        .iter()
        .enumerate()
        .map(|(index, cell)| format!("{:width$}", cell.as_ref(), width = widths[index]))
        .collect::<Vec<_>>()
        .join("  ");

    println!("{}", line.trim_end());
}

fn urlencode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn scheduled_wakes_summary(status: &serde_json::Value) -> String {
    let times = status["schedule_wake_times"]
        .as_array()
        .map(|times| times.iter().filter_map(serde_json::Value::as_str).collect::<Vec<_>>())
        .unwrap_or_default();
    if times.is_empty() {
        "none".to_string()
    } else {
        match status["schedule_next_wake_at"].as_str() {
            Some(next) => format!("{} ({}) — next {}", times.len(), times.join(", "), next),
            None => format!("{} ({})", times.len(), times.join(", ")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_captured_scheduled_wakes() {
        let status = serde_json::json!({
            "schedule_wake_times": ["0 3 * * *", "*/15 * * * *"],
            "schedule_wake_count": 2,
            "schedule_next_wake_at": "2026-12-17T02:15:00Z",
        });
        assert_eq!(
            scheduled_wakes_summary(&status),
            "2 (0 3 * * *, */15 * * * *) — next 2026-12-17T02:15:00Z"
        );
        assert_eq!(
            scheduled_wakes_summary(&serde_json::json!({
                "schedule_wake_times": ["0 3 * * *"],
                "schedule_wake_count": 1,
                "schedule_next_wake_at": null,
            })),
            "1 (0 3 * * *)"
        );
        assert_eq!(scheduled_wakes_summary(&serde_json::json!({})), "none");
    }

    #[test]
    fn counts_staged_settings() {
        let environment = Environment {
            id: 1,
            name: "Staging".to_string(),
            slug: "staging".to_string(),
            branch: "main".to_string(),
            status: "active".to_string(),
            settings: Some(
                serde_json::json!({ "pending": { "env": { "A": "1", "B": null }, "healthPeriodSeconds": 7 } })
                    .to_string(),
            ),
        };
        assert_eq!(environment.staged(), 3);

        let clean = Environment {
            settings: Some("{}".to_string()),
            ..environment
        };
        assert_eq!(clean.staged(), 0);
    }

    #[test]
    fn renders_mcp_client_snippets() {
        let json = mcp_snippet("json", "https://cloud.example.com/mcp", Some("deploy")).unwrap();
        assert!(json.contains("\"url\": \"https://cloud.example.com/mcp\""));
        assert!(json.contains("STRATUS_MCP_PROFILE=deploy"));
        assert!(json.contains("Bearer <token>"));

        let claude = mcp_snippet("claude", "https://cloud.example.com/mcp", None).unwrap();
        assert!(claude.contains("claude mcp add --transport http stratus"));

        let cursor = mcp_snippet("cursor", "https://cloud.example.com/mcp", None).unwrap();
        assert!(cursor.contains("\"mcpServers\""));

        let opencode = mcp_snippet("opencode", "https://cloud.example.com/mcp", None).unwrap();
        assert!(opencode.contains("\"type\": \"remote\""));

        assert!(mcp_snippet("robot", "https://cloud.example.com/mcp", None).is_err());
    }

    #[test]
    fn parses_repo_config() {
        let config =
            RepoConfig::parse("# defaults\n\nenv = staging\napi_url = \"http://127.0.0.1:9000\"\nignored = x\n");

        assert_eq!(config.env.as_deref(), Some("staging"));
        assert_eq!(config.api_url.as_deref(), Some("http://127.0.0.1:9000"));
    }

    #[test]
    fn terminal_states_are_recognized() {
        assert!(is_terminal("succeeded"));
        assert!(is_terminal("build_failed"));
        assert!(!is_terminal("building"));
        assert!(!is_terminal("live"));
    }

    #[test]
    fn api_paths_are_built_from_the_base_url() {
        let client = Client::new("http://127.0.0.1:8000/", None, false, None);
        assert_eq!(client.api("/applications"), "http://127.0.0.1:8000/api/applications");
    }
}
