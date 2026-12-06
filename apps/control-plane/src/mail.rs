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
