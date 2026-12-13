use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

use crate::models::{Application, AuditLog, Deployment, Environment};

fn reminder_hours() -> i64 {
    std::env::var("STRATUS_APPROVAL_REMINDER_HOURS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|hours| *hours > 0)
        .unwrap_or(12)
}

/// Email the application's alert address about deployments still waiting for
/// approval, at most once a day per deployment.
pub async fn send_reminders() -> Result<usize, String> {
    let cutoff: Timestamp = laravel::now().minus(reminder_hours().hours()).into();
    let deployments = Deployment::query()
        .filter(Deployment::status.eq("queued"))
        .filter(Deployment::created_at.lt(cutoff))
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let mut sent = 0;

    for deployment in deployments {
        if deployment.approved_at.is_some() || recently_reminded(deployment.id).await? {
            continue;
        }
        let Ok(environment) = Environment::find_or_fail(deployment.environment_id).await else {
            continue;
        };
        let Ok(application) = Application::find_or_fail(environment.application_id).await else {
            continue;
        };
        let Some(email) = application
            .notifications_email
            .as_deref()
            .filter(|email| !email.trim().is_empty())
        else {
            continue;
        };

        let (url, summary, digest, expires_at) =
            match crate::services::approvals::pending_for_deployment(deployment.id).await {
                Some(approval) => (
                    crate::services::approvals::link(&approval),
                    approval.summary.clone(),
                    approval.digest.clone(),
                    approval.expires_at.to_string(),
                ),
                None => {
                    let base = std::env::var("APP_URL").unwrap_or_else(|_| "http://127.0.0.1:8000".to_string());
                    (
                        format!(
                            "{}/environments/{}/deployments",
                            base.trim_end_matches('/'),
                            environment.slug
                        ),
                        "deployment awaiting approval".to_string(),
                        crate::services::approvals::deployment_digest(&deployment),
                        "no deadline".to_string(),
                    )
                }
            };
        match laravel::mail::to(email)
            .send(crate::mail::ApprovalMail {
                application: application.name.clone(),
                environment: environment.slug.clone(),
                deployment_id: deployment.id,
                url,
                summary,
                digest,
                expires_at,
            })
            .await
        {
            Ok(_) => {
                crate::services::audit::record(
                    "deployment.approval_reminder",
                    "deployment",
                    &deployment.id.to_string(),
                    json!({ "application": application.slug, "environment": environment.slug }),
                )
                .await;
                sent += 1;
            }
            Err(error) => tracing::warn!(%error, deployment = deployment.id, "approval reminder email failed"),
        }
    }

    Ok(sent)
}

async fn recently_reminded(deployment_id: i64) -> Result<bool, String> {
    let cutoff: Timestamp = laravel::now().minus(24.hours()).into();

    Ok(AuditLog::query()
        .filter(AuditLog::action.eq("deployment.approval_reminder"))
        .filter(AuditLog::subject_id.eq(deployment_id.to_string()))
        .filter(AuditLog::created_at.gt(cutoff))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .is_some())
}
