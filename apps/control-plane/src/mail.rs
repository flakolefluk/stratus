//! Transactional mailables.

use laravel::mail::Mailable;

/// Invitation email with the one-time accept link.
#[derive(Mailable)]
#[mail(subject = "You're invited to {organization}", view = "mail.invitation")]
pub struct InvitationMail {
    pub email: String,
    pub organization: String,
    pub role: String,
    pub url: String,
}

/// Environment readiness alert.
#[derive(Mailable)]
#[mail(
    subject = "{environment}: environment is unhealthy",
    view = "mail.environment-health"
)]
pub struct EnvironmentHealthMail {
    pub application: String,
    pub environment: String,
    pub samples: usize,
}

/// Certificate nearing expiry alert.
#[derive(Mailable)]
#[mail(subject = "Certificate expiring: {host}", view = "mail.certificate-expiry")]
pub struct CertificateExpiryMail {
    pub application: String,
    pub host: String,
    pub days_remaining: i64,
    pub expires_at: String,
}

/// API token nearing expiry alert.
#[derive(Mailable)]
#[mail(subject = "API token expiring: {token}", view = "mail.token-expiry")]
pub struct TokenExpiryMail {
    pub name: String,
    pub token: String,
    pub days: i64,
    pub expires_at: String,
}

/// Custom domain verified alert.
#[derive(Mailable)]
#[mail(subject = "Domain verified: {hostname}", view = "mail.domain-verified")]
pub struct DomainVerifiedMail {
    pub application: String,
    pub environment: String,
    pub hostname: String,
}

/// Custom domain still pending alert.
#[derive(Mailable)]
#[mail(subject = "Domain still pending: {hostname}", view = "mail.domain-pending")]
pub struct DomainPendingMail {
    pub application: String,
    pub environment: String,
    pub hostname: String,
    pub days: i64,
}

/// Dashboard two-step verification code.
#[derive(Mailable)]
#[mail(subject = "Your Stratus verification code", view = "mail.login-code")]
pub struct LoginCodeMail {
    pub name: String,
    pub code: String,
    pub expires_minutes: i64,
}

/// Self-service password reset link.
#[derive(Mailable)]
#[mail(subject = "Reset your Stratus password", view = "mail.password-reset")]
pub struct PasswordResetMail {
    pub name: String,
    pub url: String,
    pub expires_minutes: i64,
}

/// Deployment outcome email.
#[derive(Mailable)]
#[mail(subject = "{application}: deployment {status}", view = "mail.deployment")]
pub struct DeploymentMail {
    pub application: String,
    pub environment: String,
    pub status: String,
    pub image: Option<String>,
    pub reason: Option<String>,
}

/// Usage threshold alert email.
#[derive(Mailable)]
#[mail(subject = "Usage alert: {organization}", view = "mail.usage-alert")]
pub struct UsageAlertMail {
    pub organization: String,
    pub threshold: i32,
    pub alerts: Vec<serde_json::Value>,
}

/// Deployment awaiting approval.
#[derive(Mailable)]
#[mail(
    subject = "{application}: deployment #{deployment_id} needs approval",
    view = "mail.approval"
)]
pub struct ApprovalMail {
    pub application: String,
    pub environment: String,
    pub deployment_id: i64,
    pub url: String,
    /// One-line description of the exact artifact under review.
    pub summary: String,
    /// `sha256:` digest the decision is bound to.
    pub digest: String,
    /// Deadline for the decision.
    pub expires_at: String,
}

/// Destructive action awaiting a human decision.
#[derive(Mailable)]
#[mail(subject = "{application}: action needs approval", view = "mail.action-approval")]
pub struct ActionApprovalMail {
    pub application: String,
    pub requested_by: String,
    pub summary: String,
    pub digest: String,
    pub url: String,
    pub expires_at: String,
}

/// Periodic usage digest.
#[derive(Mailable)]
#[mail(subject = "{organization}: usage digest", view = "mail.usage-digest")]
pub struct UsageDigestMail {
    pub organization: String,
    pub totals: Vec<serde_json::Value>,
}

/// Test notification triggered from the application settings.
#[derive(Mailable)]
#[mail(subject = "{application}: notification test", view = "mail.notification-test")]
pub struct NotificationTestMail {
    pub application: String,
    pub webhook: Option<String>,
}

/// Queue backlog depth alert.
#[derive(Mailable)]
#[mail(subject = "Queue alert: {organization}", view = "mail.queue-alert")]
pub struct QueueAlertMail {
    pub organization: String,
    pub queue: String,
    pub environment: String,
    pub depth: usize,
    pub threshold: usize,
}

/// Gateway traffic threshold alert.
#[derive(Mailable)]
#[mail(subject = "Route alert: {host}", view = "mail.route-alert")]
pub struct RouteAlertMail {
    pub host: String,
    pub application: String,
    pub kind: String,
    pub value: i64,
    pub threshold: i64,
}

/// Failed or stale database backup alert.
#[derive(Mailable)]
#[mail(subject = "Backup alert: {organization}", view = "mail.backup-alert")]
pub struct BackupAlertMail {
    pub organization: String,
    pub alerts: Vec<serde_json::Value>,
}
