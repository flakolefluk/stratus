use laravel::model::model;
use laravel::time::Timestamp;

/// A decision request bound to a specific artifact digest.
///
/// Agents and humans can *request*; a human decides. Each approval names the
/// exact thing under review (today: a deployment's image + commit), expires,
/// and is single-use.
#[model]
pub struct Approval {
    pub id: i64,
    pub kind: String,
    /// Deployment under review, when `kind = deployment`.
    pub deployment_id: Option<i64>,
    pub application_id: i64,
    pub environment_id: i64,
    /// Human-readable subject, e.g. `siren/staging`.
    pub subject: String,
    /// `sha256:...` of what was approved; an amended artifact changes it.
    pub digest: String,
    /// One-line description shown in the dashboard and email.
    pub summary: String,
    /// `pending`, `approved`, `rejected`, `amended`, or `expired`.
    pub status: String,
    /// Actor that requested the decision (agent token, user, or system).
    pub requested_by: String,
    /// Requester note (or the latest question).
    pub note: Option<String>,
    pub expires_at: Timestamp,
    pub decided_at: Option<Timestamp>,
    pub decided_by: Option<String>,
    pub decision_note: Option<String>,
    /// Set when an approved action request is used; each approval runs once.
    pub consumed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
