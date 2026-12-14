use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::models::{Environment, Organization};

#[model(route_key = "slug")]
pub struct Application {
    pub id: i64,
    pub organization_id: i64,
    pub name: String,
    pub slug: String,
    pub region: String,
    pub repository: Option<String>,
    pub branch: String,
    pub root_directory: Option<String>,
    pub framework: Option<String>,
    pub runtime: String,
    pub notifications_url: Option<String>,
    /// Optional deployment notification email.
    pub notifications_email: Option<String>,
    /// Optional Slack incoming-webhook URL for deployment notifications.
    pub notifications_slack_url: Option<String>,
    /// Optional HTTP endpoint that receives container log lines.
    pub log_drain_url: Option<String>,
    /// Optional HMAC secret for notification webhooks; never serialized.
    #[serde(skip)]
    pub notifications_secret: Option<String>,
    /// Optional webhook URL for approval events; falls back to the
    /// organization's notification URL.
    pub approval_webhook_url: Option<String>,
    /// Sealed HMAC secret for the approval webhook; falls back to the
    /// organization's secret. Never serialized.
    #[serde(skip)]
    pub approval_webhook_secret: Option<String>,
    /// Client-supplied application creation idempotency key.
    #[serde(skip)]
    pub idempotency_key: Option<String>,
    /// Newline-separated build commands; falls back to the runtime spec.
    pub build_commands: Option<String>,
    /// Branch the base environment's database for every new preview.
    pub preview_database_branch: bool,
    /// Optional registered cluster name; empty deploys to the local cluster.
    pub cluster: Option<String>,
    /// Optional remote BuildKit address for this application's builds.
    pub buildkit_addr: Option<String>,
    /// Alert when a host records at least this many 5xx responses (0/null = env default).
    pub traffic_alert_5xx: Option<i32>,
    /// Alert when a host wake takes at least this many milliseconds (0/null = env default).
    pub wake_alert_ms: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
    #[has_many]
    pub environments: HasMany<Environment>,
}

impl Application {
    /// Build commands as a list, when the application configures them.
    pub fn build_command_list(&self) -> Option<Vec<String>> {
        self.build_commands.as_deref().map(|text| {
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(ToString::to_string)
                .collect()
        })
    }
}
