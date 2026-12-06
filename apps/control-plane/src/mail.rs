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
