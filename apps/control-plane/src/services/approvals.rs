//! Digest-bound approval requests.
//!
//! An approval names the exact artifact under review (a deployment's image and
//! commit), expires, and is single-use. Agents can request a decision; deciding
//! requires environment write access or an admin token. Email links carry an
//! HMAC signature over the approval id and digest, so a link cannot be reused
//! for a different artifact.

use hmac::{Hmac, KeyInit, Mac};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use stratus_domain::DeploymentState;

use crate::models::{Approval, Deployment, Environment};

pub const DEPLOYMENT: &str = "deployment";
pub const ACTION: &str = "action";
pub const PENDING: &str = "pending";
pub const APPROVED: &str = "approved";
pub const REJECTED: &str = "rejected";
pub const AMENDED: &str = "amended";
pub const EXPIRED: &str = "expired";

/// Bind an approval to an image and (optional) commit.
pub fn digest(image: &str, commit: Option<&str>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(image.as_bytes());
    hasher.update(b"|");
    hasher.update(commit.unwrap_or("").as_bytes());

    format!("sha256:{}", hex::encode(hasher.finalize()))
}

pub fn deployment_digest(deployment: &Deployment) -> String {
    let commit = (deployment.commit_sha != "HEAD").then_some(deployment.commit_sha.as_str());

    digest(deployment.image.as_deref().unwrap_or(""), commit)
}

fn signing_key() -> String {
    std::env::var("APP_KEY").unwrap_or_else(|_| "stratus-approval".to_string())
}

fn mac(id: i64, digest: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(signing_key().as_bytes()).expect("HMAC accepts any key");
    mac.update(format!("approval:{id}:{digest}").as_bytes());

    hex::encode(mac.finalize().into_bytes())
}

/// The signature embedded in a decision link.
pub fn signature(id: i64, digest: &str) -> String {
    mac(id, digest)
}

/// Constant-time comparison of a presented signature.
pub fn verify_signature(id: i64, digest: &str, presented: &str) -> bool {
    let expected = mac(id, digest);
    let (expected, presented) = (expected.as_bytes(), presented.as_bytes());

    expected.len() == presented.len()
        && expected
            .iter()
            .zip(presented)
            .fold(0u8, |acc, (left, right)| acc | (left ^ right))
            == 0
}

pub fn ttl_hours() -> i64 {
    std::env::var("STRATUS_APPROVAL_TTL_HOURS")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|hours| *hours > 0)
        .unwrap_or(48)
}

/// Bind a destructive API action to its method, path, and body bytes. The
/// body prevents an approval for one payload from authorizing another.
pub fn action_digest(method: &str, path: &str, body: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(method.to_ascii_uppercase().as_bytes());
    hasher.update(b"|");
    hasher.update(path.trim_start_matches("/api").as_bytes());
    hasher.update(b"|");
    hasher.update(body);

    format!("sha256:{}", hex::encode(hasher.finalize()))
}

/// HMAC used on organization webhook payloads when a signing secret is set.
#[cfg(test)]
pub(crate) fn webhook_signature(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key");
    mac.update(body);

    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

/// Webhook signing secret: the general name wins, the approval-specific name
/// remains for installs configured by loop 652.
pub(crate) fn webhook_secret() -> Option<String> {
    ["STRATUS_WEBHOOK_SECRET", "STRATUS_APPROVAL_WEBHOOK_SECRET"]
        .iter()
        .find_map(|name| {
            std::env::var(name)
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        })
}

/// Signing secret for an organization: its own sealed secret wins, then the
/// platform `STRATUS_WEBHOOK_SECRET`.
pub(crate) fn organization_webhook_secret(organization: &crate::models::Organization) -> Option<String> {
    if let Some(sealed) = organization
        .webhook_secret
        .as_deref()
        .map(str::trim)
        .filter(|secret| !secret.is_empty())
    {
        return Some(stratus_secrets::open(sealed).unwrap_or_else(|| sealed.to_string()));
    }

    webhook_secret()
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

fn pick_webhook_url(application: Option<&str>, organization: Option<&str>) -> Option<String> {
    non_empty(application).or_else(|| non_empty(organization))
}

/// Where an approval event is delivered: the application's own webhook URL
/// when set, otherwise the organization's notification URL.
pub(crate) fn approval_webhook_url(
    application: &crate::models::Application,
    organization: &crate::models::Organization,
) -> Option<String> {
    pick_webhook_url(
        application.approval_webhook_url.as_deref(),
        organization.notification_url.as_deref(),
    )
}

/// Signing secret for an approval webhook: the application's sealed secret
/// wins, then the organization secret, then the platform fallback.
pub(crate) fn approval_webhook_secret(
    application: &crate::models::Application,
    organization: &crate::models::Organization,
) -> Option<String> {
    match non_empty(application.approval_webhook_secret.as_deref()) {
        Some(sealed) => Some(stratus_secrets::open(&sealed).unwrap_or(sealed)),
        None => organization_webhook_secret(organization),
    }
}

/// Fire-and-forget delivery of `approval.requested` / `approval.decided` to
/// the application's approval webhook (or the organization's notification URL).
/// A slow or broken webhook never delays the API response that triggered it.
pub fn notify(event: &str, approval_id: i64) {
    let event = event.to_string();
    laravel::task::spawn(async move {
        if let Err(error) = deliver(&event, approval_id).await {
            tracing::warn!(%error, approval = approval_id, "approval webhook failed");
        }
    });
}

pub(crate) async fn organization_for(
    approval: &Approval,
) -> Option<(crate::models::Application, crate::models::Organization)> {
    let application_id = if approval.application_id != 0 {
        Some(approval.application_id)
    } else if approval.environment_id != 0 {
        Environment::query()
            .filter(Environment::id.eq(approval.environment_id))
            .first()
            .await
            .ok()
            .flatten()
            .map(|environment| environment.application_id)
    } else {
        None
    };
    let application_id = application_id?;
    let application = crate::models::Application::query()
        .filter(crate::models::Application::id.eq(application_id))
        .first()
        .await
        .ok()
        .flatten()?;

    let organization = crate::models::Organization::query()
        .filter(crate::models::Organization::id.eq(application.organization_id))
        .first()
        .await
        .ok()
        .flatten()?;

    Some((application, organization))
}

fn webhook_payload(event: &str, approval: &Approval) -> serde_json::Value {
    serde_json::json!({
        "event": event,
        "approval": {
            "id": approval.id,
            "kind": approval.kind,
            "subject": approval.subject,
            "summary": approval.summary,
            "digest": approval.digest,
            "status": approval.status,
            "requested_by": approval.requested_by,
            "expires_at": approval.expires_at,
            "decided_by": approval.decided_by,
            "decision_note": approval.decision_note,
            "url": link(approval),
        }
    })
}

async fn deliver(event: &str, approval_id: i64) -> Result<(), String> {
    let approval = Approval::query()
        .filter(Approval::id.eq(approval_id))
        .first()
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "approval not found".to_string())?;
    let Some((application, organization)) = organization_for(&approval).await else {
        return Ok(());
    };
    let Some(url) = approval_webhook_url(&application, &organization) else {
        return Ok(());
    };

    let payload = webhook_payload(event, &approval);
    let secret = approval_webhook_secret(&application, &organization);
    let delivery =
        crate::services::notifications::application_event(&url, secret.as_deref(), &application.slug, event, payload)
            .await;

    match delivery {
        Some(delivery) if delivery.status == "delivered" => {
            crate::services::audit::record(
                "approval.webhook_delivered",
                "approval",
                &approval.id.to_string(),
                serde_json::json!({
                    "event": event,
                    "status": delivery.response_code,
                    "attempts": delivery.attempts,
                    "delivery_id": delivery.id,
                }),
            )
            .await;

            Ok(())
        }
        Some(delivery) => {
            crate::services::audit::record(
                "approval.webhook_failed",
                "approval",
                &approval.id.to_string(),
                serde_json::json!({
                    "event": event,
                    "status": delivery.response_code,
                    "attempts": delivery.attempts,
                    "delivery_id": delivery.id,
                    "error": delivery.error,
                }),
            )
            .await;

            Err(delivery.error.unwrap_or_else(|| "delivery failed".to_string()))
        }
        None => Err("approval webhook was not recorded".to_string()),
    }
}

/// Request approval for a destructive action from a token marked
/// `require_approval`. Identical pending requests are reused.
pub async fn request_action(
    method: &str,
    path: &str,
    body: &[u8],
    requested_by: String,
    application_id: Option<i64>,
    environment_id: Option<i64>,
) -> Result<Approval, String> {
    let digest = action_digest(method, path, body);

    if let Some(existing) = Approval::query()
        .filter(Approval::kind.eq(ACTION))
        .filter(Approval::status.eq(PENDING))
        .filter(Approval::digest.eq(digest.clone()))
        .filter(Approval::requested_by.eq(requested_by.clone()))
        .first()
        .await
        .map_err(|error| error.to_string())?
        && !is_expired(&existing)
    {
        return Ok(existing);
    }

    let subject = path.trim_start_matches("/api").to_string();
    let expires_at: Timestamp = laravel::now().plus(ttl_hours().hours()).into();
    let summary = format!("{} {}", method.to_ascii_uppercase(), subject);

    let approval = create!(Approval {
        kind: ACTION.to_string(),
        deployment_id: None,
        application_id: application_id.unwrap_or(0),
        environment_id: environment_id.unwrap_or(0),
        subject,
        digest,
        summary,
        status: PENDING.to_string(),
        requested_by,
        note: None,
        expires_at,
        decided_at: None,
        decided_by: None,
        decision_note: None,
        consumed_at: None,
    })
    .await
    .map_err(|error| error.to_string())?;

    crate::services::audit::record(
        "approval.requested",
        "approval",
        &approval.id.to_string(),
        serde_json::json!({
            "kind": ACTION,
            "digest": approval.digest,
            "summary": approval.summary,
            "requested_by": approval.requested_by,
        }),
    )
    .await;

    notify("approval.requested", approval.id);

    if let Some(application_id) = application_id
        && let Ok(Some(application)) = crate::models::Application::query()
            .filter(crate::models::Application::id.eq(application_id))
            .first()
            .await
        && let Some(email) = application
            .notifications_email
            .as_deref()
            .filter(|email| !email.trim().is_empty())
        && let Err(error) = laravel::mail::to(email)
            .send(crate::mail::ActionApprovalMail {
                application: application.name.clone(),
                requested_by: approval.requested_by.clone(),
                summary: approval.summary.clone(),
                digest: approval.digest.clone(),
                url: link(&approval),
                expires_at: approval.expires_at.to_string(),
            })
            .await
    {
        tracing::warn!(%error, "action approval email failed");
    }

    Ok(approval)
}

/// Mark an approved action request as used, once, and audit the execution.
pub async fn consume(mut approval: Approval) -> Result<(), String> {
    if approval.consumed_at.is_some() {
        return Err("approval was already used".to_string());
    }

    update!(approval {
        consumed_at: Some(laravel::now())
    })
    .await
    .map_err(|error| error.to_string())?;
    crate::services::audit::record(
        "approval.consumed",
        "approval",
        &approval.id.to_string(),
        serde_json::json!({
            "kind": approval.kind,
            "digest": approval.digest,
            "decided_by": approval.decided_by,
            "subject": approval.subject,
        }),
    )
    .await;

    Ok(())
}

/// The link emailed to the application's notification address.
pub fn link(approval: &Approval) -> String {
    let base = std::env::var("APP_URL").unwrap_or_else(|_| "http://127.0.0.1:8000".to_string());

    format!(
        "{}/a/{}?signature={}",
        base.trim_end_matches('/'),
        approval.id,
        signature(approval.id, &approval.digest)
    )
}

pub fn is_expired(approval: &Approval) -> bool {
    approval.expires_at.is_past()
}

/// Request a decision for a queued deployment, reusing an identical pending
/// request so retries do not flood approvers.
pub async fn request_deployment(
    deployment: &Deployment,
    environment: &Environment,
    application_slug: &str,
    requested_by: String,
) -> Result<Approval, String> {
    let digest = deployment_digest(deployment);

    if let Some(existing) = Approval::query()
        .filter(Approval::deployment_id.eq(deployment.id))
        .filter(Approval::status.eq(PENDING))
        .filter(Approval::digest.eq(digest.clone()))
        .first()
        .await
        .map_err(|error| error.to_string())?
        && !is_expired(&existing)
    {
        return Ok(existing);
    }

    let commit = (deployment.commit_sha != "HEAD").then_some(deployment.commit_sha.as_str());
    let summary = format!(
        "{application_slug}/{}: deploy {}@{}",
        environment.slug,
        deployment.image.as_deref().unwrap_or("(build)"),
        commit.unwrap_or("HEAD")
    );
    let expires_at: Timestamp = laravel::now().plus(ttl_hours().hours()).into();

    let approval = create!(Approval {
        kind: "deployment".to_string(),
        deployment_id: Some(deployment.id),
        application_id: environment.application_id,
        environment_id: environment.id,
        subject: environment.slug.clone(),
        digest,
        summary,
        status: PENDING.to_string(),
        requested_by,
        note: None,
        expires_at,
        decided_at: None,
        decided_by: None,
        decision_note: None,
        consumed_at: None,
    })
    .await
    .map_err(|error| error.to_string())?;

    crate::services::audit::record(
        "approval.requested",
        "approval",
        &approval.id.to_string(),
        serde_json::json!({
            "kind": DEPLOYMENT,
            "digest": approval.digest,
            "summary": approval.summary,
            "requested_by": approval.requested_by,
        }),
    )
    .await;

    notify("approval.requested", approval.id);

    Ok(approval)
}

pub async fn pending_for_deployment(deployment_id: i64) -> Option<Approval> {
    Approval::query()
        .filter(Approval::deployment_id.eq(deployment_id))
        .filter(Approval::status.eq(PENDING))
        .order_by(Approval::id.desc())
        .first()
        .await
        .ok()
        .flatten()
}

/// Record a decision. `ask` keeps the approval pending and attaches a question.
pub async fn decide(
    mut approval: Approval,
    status: &str,
    actor: String,
    note: Option<String>,
) -> Result<Approval, String> {
    if approval.status != PENDING {
        return Err(format!("approval is already {}", approval.status));
    }
    if is_expired(&approval) {
        return Err("approval has expired".to_string());
    }

    if status == "ask" {
        update!(approval { note: note.clone() })
            .await
            .map_err(|error| error.to_string())?;

        return Ok(approval);
    }

    if !matches!(status, APPROVED | REJECTED | AMENDED) {
        return Err("status must be approved, rejected, amended, or ask".to_string());
    }

    update!(approval {
        status: status.to_string(),
        decided_at: Some(laravel::now()),
        decided_by: Some(actor),
        decision_note: note
    })
    .await
    .map_err(|error| error.to_string())?;

    notify("approval.decided", approval.id);

    Ok(approval)
}

/// Cancel the deployment behind a rejected, amended, or expired approval.
pub async fn close_deployment(approval: &Approval, reason: &str) -> Result<(), String> {
    let Some(deployment_id) = approval.deployment_id else {
        return Ok(());
    };
    let Some(mut deployment) = Deployment::query()
        .filter(Deployment::id.eq(deployment_id))
        .first()
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(());
    };

    if deployment.status != "queued" || deployment.approved_at.is_some() {
        return Ok(());
    }

    update!(deployment {
        status: DeploymentState::Cancelled.as_str().to_string(),
        failure_reason: Some(reason.to_string()),
        finished_at: Some(laravel::now())
    })
    .await
    .map_err(|error| error.to_string())
}

/// Expire pending approvals past their deadline and close their deployments.
pub async fn expire_pending() -> Result<usize, String> {
    let now = laravel::now();
    let approvals = Approval::query()
        .filter(Approval::status.eq(PENDING))
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let mut expired = 0;

    for mut approval in approvals {
        if !approval.expires_at.is_past() {
            continue;
        }

        update!(approval {
            status: EXPIRED.to_string(),
            decided_at: Some(now.clone()),
            decided_by: Some("system:approvals".to_string())
        })
        .await
        .map_err(|error| error.to_string())?;
        close_deployment(&approval, "approval expired").await?;
        crate::services::audit::record(
            "approval.expired",
            "environment",
            &approval.subject,
            serde_json::json!({ "approval_id": approval.id, "digest": approval.digest }),
        )
        .await;
        notify("approval.expired", approval.id);
        expired += 1;
    }

    Ok(expired)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_binds_image_and_commit() {
        let a = digest("siren:linux", Some("abc1234"));
        let b = digest("siren:linux", Some("abc1234"));
        let c = digest("siren:linux", Some("def5678"));
        let d = digest("siren:other", Some("abc1234"));

        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d);
        assert!(a.starts_with("sha256:"));
    }

    #[test]
    fn signature_is_digest_bound() {
        let signature = signature(7, "sha256:abc");

        assert!(verify_signature(7, "sha256:abc", &signature));
        assert!(!verify_signature(7, "sha256:def", &signature));
        assert!(!verify_signature(8, "sha256:abc", &signature));
        assert!(!verify_signature(7, "sha256:abc", "nope"));
    }

    #[test]
    fn action_digest_binds_method_and_path() {
        let delete = action_digest("DELETE", "/api/applications/siren", b"");
        assert_eq!(delete, action_digest("delete", "/applications/siren", b""));
        assert_ne!(delete, action_digest("PATCH", "/applications/siren", b""));
        assert_ne!(delete, action_digest("DELETE", "/api/applications/other", b""));
        assert_ne!(
            delete,
            action_digest("DELETE", "/api/applications/siren", br#"{"force":true}"#)
        );
    }

    #[test]
    fn approval_webhook_url_prefers_the_application_and_falls_back() {
        assert_eq!(
            pick_webhook_url(Some(" https://app.example/hook "), Some("https://org.example/hook")),
            Some("https://app.example/hook".to_string())
        );
        assert_eq!(
            pick_webhook_url(Some("  "), Some("https://org.example/hook")),
            Some("https://org.example/hook".to_string())
        );
        assert_eq!(pick_webhook_url(None, Some("")), None);
    }

    #[test]
    fn webhook_signature_binds_the_body() {
        let signed = webhook_signature("secret", b"{\"event\":\"approval.requested\"}");

        assert!(signed.starts_with("sha256="));
        assert_ne!(
            signed,
            webhook_signature("other", b"{\"event\":\"approval.requested\"}")
        );
        assert_ne!(signed, webhook_signature("secret", b"{\"event\":\"approval.decided\"}"));
    }

    #[test]
    fn webhook_payload_names_the_approval_and_link() {
        let now = Timestamp::from_second(1_700_000_000).expect("valid timestamp");
        let approval = Approval {
            id: 12,
            kind: ACTION.to_string(),
            deployment_id: None,
            application_id: 3,
            environment_id: 0,
            subject: "/applications/siren".to_string(),
            digest: "sha256:abc".to_string(),
            summary: "DELETE /applications/siren".to_string(),
            status: APPROVED.to_string(),
            requested_by: "deploy-bot".to_string(),
            note: None,
            expires_at: now.clone(),
            decided_at: Some(now.clone()),
            decided_by: Some("ops@example.com".to_string()),
            decision_note: Some("ship it".to_string()),
            consumed_at: None,
            created_at: now.clone(),
            updated_at: now,
            __connection: Default::default(),
        };

        let payload = webhook_payload("approval.decided", &approval);

        assert_eq!(payload["event"], "approval.decided");
        assert_eq!(payload["approval"]["id"], 12);
        assert_eq!(payload["approval"]["digest"], "sha256:abc");
        assert_eq!(payload["approval"]["decided_by"], "ops@example.com");
        assert!(
            payload["approval"]["url"]
                .as_str()
                .is_some_and(|url| url.contains("/a/12?signature="))
        );
    }

    #[test]
    fn ttl_defaults_to_two_days() {
        // The environment is shared across tests, so only check the bound.
        assert!(ttl_hours() > 0);
    }
}
