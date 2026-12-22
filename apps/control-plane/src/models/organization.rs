use laravel::model::{HasMany, model};
use laravel::time::Timestamp;

use crate::models::Application;

#[model(route_key = "slug")]
pub struct Organization {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub max_applications: Option<i32>,
    pub max_environments: Option<i32>,
    pub max_databases: Option<i32>,
    pub max_caches: Option<i32>,
    pub max_queues: Option<i32>,
    pub max_previews: Option<i32>,
    /// Rolling 30-day usage caps; `None` is unlimited.
    pub max_compute_seconds: Option<i64>,
    pub max_database_gib_seconds: Option<i64>,
    pub max_cache_mib_seconds: Option<i64>,
    pub max_queue_worker_seconds: Option<i64>,
    /// Webhook for usage threshold alerts.
    pub notification_url: Option<String>,
    /// Email for usage threshold alerts.
    pub notification_email: Option<String>,
    /// Sealed HMAC secret for this organization's webhooks.
    #[serde(skip)]
    pub webhook_secret: Option<String>,
    /// Percent of a quota that triggers an alert (default 80).
    pub usage_alert_threshold: i32,
    /// Bucket CR that receives this organization's daily usage CSV.
    pub export_bucket: Option<String>,
    /// Organization-specific audit retention; must not exceed the platform maximum.
    pub audit_retention_days: Option<i32>,
    /// Named retention tier (`standard`, `extended`, or `compliance`).
    pub retention_tier: Option<String>,
    /// Organization-specific usage retention; must not exceed the platform maximum.
    pub usage_retention_days: Option<i32>,
    /// Comma-separated IPv4/IPv6 addresses and CIDR blocks allowed to call the
    /// API with this organization's tokens; empty allows every address.
    pub api_ip_allowlist: Option<String>,
    /// API requests allowed per rolling 30-day window across this
    /// organization's tokens; `None` is unlimited.
    pub api_request_budget: Option<i64>,
    /// Requests spent in the current window.
    pub api_requests_used: Option<i64>,
    /// Start of the current 30-day window.
    pub api_requests_window_started_at: Option<Timestamp>,
    /// Last time the organization was warned about this window's budget.
    pub api_requests_alerted_at: Option<Timestamp>,
    /// GitHub OAuth/PAT token; sealed at rest and never serialized.
    #[serde(skip)]
    pub github_token: Option<String>,
    /// Login of the connected GitHub account.
    pub github_login: Option<String>,
    /// GitLab personal-access token; sealed at rest and never serialized.
    #[serde(skip)]
    pub gitlab_token: Option<String>,
    /// Username of the connected GitLab account.
    pub gitlab_login: Option<String>,
    /// Bitbucket access token; sealed at rest and never serialized.
    #[serde(skip)]
    pub bitbucket_token: Option<String>,
    /// Username of the connected Bitbucket account.
    pub bitbucket_login: Option<String>,
    pub usage_alerted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub applications: HasMany<Application>,
}
