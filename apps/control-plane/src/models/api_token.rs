use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct ApiToken {
    pub id: i64,
    pub name: String,
    pub token_hash: String,
    /// The hash replaced by the most recent rotation; honored until
    /// `previous_expires_at` so running agents survive a rotation.
    pub previous_token_hash: Option<String>,
    pub previous_expires_at: Option<Timestamp>,
    pub scopes: String,
    /// Who the credential acts for: `human` (default) or `agent`. Agent
    /// principals answer to the destructive-effect confirmation gate.
    pub actor: String,
    pub last_used_at: Option<Timestamp>,
    /// Client address of the most recent authenticated call.
    pub last_used_ip: Option<String>,
    /// Self-reported client (e.g. `stratus-mcp/1.0.0`) of the last call.
    pub last_used_client: Option<String>,
    /// Comma-separated client names or prefixes (`stratus-cli/*`); `None`
    /// accepts every client, including calls without a client header.
    pub allowed_clients: Option<String>,
    /// Comma-separated IP addresses/CIDRs allowed to use the token; `None`
    /// accepts every address.
    pub allowed_ips: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub user_id: Option<i64>,
    /// When set, the token can only touch this organization.
    pub organization_id: Option<i64>,
    /// When set, the token can only touch this application's resources.
    pub application_id: Option<i64>,
    /// When set, the token can only touch this environment.
    pub environment_id: Option<i64>,
    /// Start of the current per-minute rate-limit window.
    pub window_started_at: Option<i64>,
    /// Requests already spent in the current window.
    pub window_count: Option<i32>,
    /// Per-token requests per minute; `None` uses the platform default.
    pub rate_limit_per_minute: Option<i64>,
    /// Lifetime request budget; `None` means unlimited.
    pub budget_requests: Option<i64>,
    /// Requests spent against the lifetime budget.
    pub budget_used: Option<i64>,
    /// Destructive actions need an approved request instead of `confirm`.
    pub require_approval: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
