use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::{Approval, AuditLog};

fn reminder_hours() -> i64 {
    std::env::var("STRATUS_APPROVAL_REMINDER_HOURS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|hours| *hours > 0)
        .unwrap_or(12)
}

/// Remind humans about approvals that have waited longer than the reminder
/// window, over webhook and email, at most once a day per approval.
pub async fn send_reminders() -> Result<usize, String> {
    let cutoff: Timestamp = laravel::now().minus(reminder_hours().hours()).into();
    let approvals = Approval::query()
        .filter(Approval::status.eq(crate::services::approvals::PENDING))
        .filter(Approval::created_at.lt(cutoff))
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let mut sent = 0;

    for approval in approvals {
        if crate::services::approvals::is_expired(&approval) || recently_reminded(approval.id).await? {
            continue;
        }
        let Some((application, organization)) = crate::services::approvals::organization_for(&approval).await else {
            continue;
        };

        let link = crate::services::approvals::link(&approval);
        let payload = json!({
            "event": "approval.reminder",
            "approval": {
                "id": approval.id,
                "kind": approval.kind,
                "subject": approval.subject,
                "summary": approval.summary,
                "digest": approval.digest,
                "requested_by": approval.requested_by,
                "expires_at": approval.expires_at,
                "url": link,
            }
        });
        let mut channels = Vec::new();
        let mut delivery_id = None;

        if let Some(url) = crate::services::approvals::approval_webhook_url(&application, &organization) {
            let secret = crate::services::approvals::approval_webhook_secret(&application, &organization);
            if let Some(delivery) = crate::services::notifications::application_event(
                &url,
                secret.as_deref(),
                &application.slug,
                "approval.reminder",
                payload,
            )
            .await
                && delivery.status == "delivered"
            {
                channels.push("webhook");
                delivery_id = Some(delivery.id);
            }
        }

        let email = application
            .notifications_email
            .clone()
            .or_else(|| organization.notification_email.clone())
            .filter(|email| !email.trim().is_empty());
        if let Some(email) = email
            && laravel::mail::to(&email)
                .send(crate::mail::ApprovalMail {
                    application: application.name.clone(),
                    environment: approval.subject.clone(),
                    deployment_id: approval.deployment_id.unwrap_or(0),
                    url: link,
                    summary: approval.summary.clone(),
                    digest: approval.digest.clone(),
                    expires_at: approval.expires_at.to_string(),
                })
                .await
                .is_ok()
        {
            channels.push("email");
        }

        if channels.is_empty() {
            continue;
        }
        crate::services::audit::record(
            "approval.reminder",
            "approval",
            &approval.id.to_string(),
            json!({
                "channels": channels,
                "delivery_id": delivery_id,
                "application": application.slug,
                "organization": organization.slug,
            }),
        )
        .await;
        sent += 1;
    }

    Ok(sent)
}

async fn recently_reminded(approval_id: i64) -> Result<bool, String> {
    let cutoff: Timestamp = laravel::now().minus(24.hours()).into();

    Ok(AuditLog::query()
        .filter(AuditLog::action.eq("approval.reminder"))
        .filter(AuditLog::subject_id.eq(approval_id.to_string()))
        .filter(AuditLog::created_at.gt(cutoff))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .is_some())
}
