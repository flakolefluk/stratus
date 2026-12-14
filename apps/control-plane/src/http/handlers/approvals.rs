//! Digest-bound approval requests: listing, questions, amendments, and pages.

use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::deploy;
use crate::models::{Approval, Environment};
use crate::services::access::{self, Access};
use crate::services::approvals as service;
use crate::services::audit;

#[laravel::query]
pub struct ApprovalQuery {
    status: Option<String>,
    subject: Option<String>,
    /// `deployment` or `action`.
    kind: Option<String>,
    /// Application slug.
    application: Option<String>,
    #[default = 50]
    #[validate(min_value(1), max_value(200))]
    limit: u32,
    #[default = 0]
    #[validate(min_value(0), max_value(1_000_000))]
    offset: u32,
}

#[laravel::query]
pub struct LinkQuery {
    signature: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct DecisionForm {
    #[validate(max_length(2000))]
    note: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct BulkDecision {
    /// Pending approvals to decide in one call.
    ids: Vec<i64>,
    /// `approve` or `reject`.
    decision: String,
    #[validate(max_length(2000))]
    note: Option<String>,
}

/// Decide several approvals with one request. Every id is checked
/// independently; denied or already-decided rows are reported as skipped and
/// do not abort the rest.
async fn bulk(ids: Vec<i64>, decision: &str, note: Option<String>) -> serde_json::Value {
    let status = match decision {
        "approve" => service::APPROVED,
        "reject" => service::REJECTED,
        _ => "",
    };
    if status.is_empty() {
        return json!({
            "error": "decision must be approve or reject",
            "code": "invalid_decision",
        });
    }

    let mut decided = Vec::new();
    let mut skipped = Vec::new();
    for id in ids {
        let Some(approval) = Approval::query()
            .filter(Approval::id.eq(id))
            .first()
            .await
            .ok()
            .flatten()
        else {
            skipped.push(json!({ "id": id, "reason": "not found" }));
            continue;
        };
        if !can_decide(&approval).await {
            skipped.push(json!({ "id": id, "reason": "not allowed" }));
            continue;
        }

        let outcome = if approval.kind == service::DEPLOYMENT {
            let Some(deployment_id) = approval.deployment_id else {
                skipped.push(json!({ "id": id, "reason": "no deployment" }));
                continue;
            };
            let response = if status == service::APPROVED {
                deploy::approve(Params(deployment_id.to_string())).await
            } else {
                deploy::reject(Params(deployment_id.to_string())).await
            };
            if response.status().is_success() {
                Ok(())
            } else {
                Err(format!("deployment decision failed ({})", response.status().as_u16()))
            }
        } else {
            decide(approval, status, note.clone())
                .await
                .status()
                .is_success()
                .then_some(())
                .ok_or_else(|| "approval is not pending or has expired".to_string())
        };

        match outcome {
            Ok(()) => decided.push(id),
            Err(reason) => skipped.push(json!({ "id": id, "reason": reason })),
        }
    }

    json!({
        "decision": decision,
        "decided": decided,
        "skipped": skipped,
    })
}

/// JSON API for bulk decisions, used by agents and the dashboard.
pub async fn bulk_json(Valid(form): Valid<BulkDecision>) -> Response {
    let result = bulk(form.ids, &form.decision, form.note).await;
    if result.get("error").is_some() {
        return (StatusCode::UNPROCESSABLE_ENTITY, Json(result)).into_response();
    }

    Json(result).into_response()
}

/// Dashboard bulk decisions; the page reloads after the redirect.
pub async fn bulk_web(Valid(form): Valid<BulkDecision>) -> Response {
    bulk(form.ids, &form.decision, form.note).await;
    Redirect::to("/approvals").into_response()
}

#[laravel::input]
#[validate(anyone)]
pub struct SignedDecision {
    signature: String,
    #[validate(max_length(2000))]
    note: Option<String>,
}

fn signature_valid(approval: &Approval, signature: &str) -> bool {
    service::verify_signature(approval.id, &approval.digest, signature.trim())
}

fn signed_denied() -> Response {
    (StatusCode::FORBIDDEN, "the approval link is missing or invalid").into_response()
}

async fn environment_of(approval: &Approval) -> Option<Environment> {
    if approval.environment_id == 0 {
        return None;
    }

    Environment::find_or_fail(approval.environment_id).await.ok()
}

/// Count pending approvals the current principal may view.
pub async fn pending_count() -> usize {
    let approvals = Approval::query()
        .filter(Approval::status.eq(service::PENDING))
        .get()
        .await
        .unwrap_or_default();
    let mut count = 0;
    for approval in approvals {
        if can_view(&approval).await {
            count += 1;
        }
    }

    count
}

/// Read access for an approval: scoped resources use environment access;
/// action requests without an environment need a platform admin.
async fn can_view(approval: &Approval) -> bool {
    match environment_of(approval).await {
        Some(environment) => access::require_environment(&environment, Access::View).await.is_ok(),
        None => access::require_platform_admin().await.is_ok(),
    }
}

async fn can_decide(approval: &Approval) -> bool {
    match environment_of(approval).await {
        Some(environment) => access::require_environment(&environment, Access::Write).await.is_ok(),
        None => access::require_platform_admin().await.is_ok(),
    }
}

fn matches(approval: &Approval, query: &ApprovalQuery, application_id: Option<i64>) -> bool {
    let status = query.status.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let subject = query
        .subject
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let kind = query.kind.as_deref().map(str::trim).filter(|value| !value.is_empty());

    status.is_none_or(|status| approval.status == status)
        && subject.is_none_or(|subject| approval.subject == subject)
        && kind.is_none_or(|kind| approval.kind == kind)
        && application_id.is_none_or(|application_id| approval.application_id == application_id)
}

/// `None` = no filter, `Some(Some(id))` = filter, `Some(None)` = unknown slug
/// (matches nothing).
async fn application_filter(slug: Option<&String>) -> laravel::Result<Option<Option<i64>>> {
    let Some(slug) = slug.map(|slug| slug.trim()).filter(|slug| !slug.is_empty()) else {
        return Ok(None);
    };
    let application = crate::models::Application::query()
        .filter(crate::models::Application::slug.eq(slug.to_string()))
        .first()
        .await?;

    Ok(Some(application.map(|application| application.id)))
}

/// Every approval this principal may view, newest first.
async fn visible_approvals() -> laravel::Result<Vec<Approval>> {
    let approvals = Approval::query().order_by(Approval::id.desc()).get().await?;
    let mut visible = Vec::new();
    for approval in approvals {
        if can_view(&approval).await {
            visible.push(approval);
        }
    }

    Ok(visible)
}

fn page_slice<T>(items: Vec<T>, query: &ApprovalQuery) -> Vec<T> {
    items
        .into_iter()
        .skip(query.offset as usize)
        .take(query.limit as usize)
        .collect()
}

pub async fn index_json(Query(query): Query<ApprovalQuery>) -> laravel::Result<Json<Vec<Approval>>> {
    let visible = visible_approvals().await?;
    let application_filter = application_filter(query.application.as_ref()).await?;
    let visible = match application_filter {
        Some(None) => Vec::new(),
        _ => visible,
    };
    let filtered = visible
        .into_iter()
        .filter(|approval| matches(approval, &query, application_filter.flatten()))
        .collect();

    Ok(Json(page_slice(filtered, &query)))
}

pub async fn show_json(approval: Approval) -> Response {
    if !can_view(&approval).await {
        return (StatusCode::NOT_FOUND, "approval not found").into_response();
    }

    Json(json!({
        "approval": approval,
        "signature": service::signature(approval.id, &approval.digest),
        "link": service::link(&approval),
    }))
    .into_response()
}

async fn decide(approval: Approval, status: &str, note: Option<String>) -> Response {
    if !can_decide(&approval).await {
        return (StatusCode::FORBIDDEN, "you cannot decide this approval").into_response();
    }

    let decided = match service::decide(approval, status, audit::actor(), note.clone()).await {
        Ok(decided) => decided,
        Err(error) => return (StatusCode::CONFLICT, error).into_response(),
    };

    if status == service::AMENDED {
        let reason = format!("amended: {}", note.unwrap_or_else(|| "changes requested".to_string()));
        let _ = service::close_deployment(&decided, &reason).await;
    }

    audit::record(
        "approval.decided",
        "environment",
        &decided.subject,
        json!({
            "approval_id": decided.id,
            "status": status,
            "digest": decided.digest,
            "deployment_id": decided.deployment_id,
        }),
    )
    .await;

    Json(home(&decided)).into_response()
}

fn home(approval: &Approval) -> serde_json::Value {
    json!({
        "id": approval.id,
        "status": approval.status,
        "digest": approval.digest,
        "deployment_id": approval.deployment_id,
        "expires_at": approval.expires_at,
        "decided_at": approval.decided_at,
        "decided_by": approval.decided_by,
        "decision_note": approval.decision_note,
    })
}

/// A decision page reachable from a signed email link without a dashboard
/// session. The HMAC signature over the id and digest is the capability.
pub async fn public_page(approval: Approval, Query(query): Query<LinkQuery>) -> Response {
    let Some(signature) = query
        .signature
        .as_deref()
        .filter(|signature| !signature.trim().is_empty())
    else {
        return signed_denied();
    };
    if !signature_valid(&approval, signature) {
        return signed_denied();
    }
    let Some(mut props) = page_props(&approval, Some(signature)).await else {
        return (StatusCode::NOT_FOUND, "approval not found").into_response();
    };
    props["action_base"] = json!(format!("/a/{}", approval.id));

    laravel::inertia::render("Approvals/Show", props).into_response()
}

async fn public_decide(approval: Approval, form: SignedDecision, status: &str) -> Response {
    if !signature_valid(&approval, &form.signature) {
        return signed_denied();
    }
    let id = approval.id;
    let signature = form.signature.clone();
    // Links are used without a session, so name the channel in the decision.
    let response = audit::with_actor("approval-link".to_string(), web_decide(approval, status, form.note)).await;
    if response.status().is_redirection() {
        return Redirect::to(format!("/a/{id}?signature={signature}")).into_response();
    }

    response
}

pub async fn public_approve(approval: Approval, Valid(form): Valid<SignedDecision>) -> Response {
    public_decide(approval, form, service::APPROVED).await
}

pub async fn public_reject(approval: Approval, Valid(form): Valid<SignedDecision>) -> Response {
    public_decide(approval, form, service::REJECTED).await
}

pub async fn public_amend(approval: Approval, Valid(form): Valid<SignedDecision>) -> Response {
    public_decide(approval, form, service::AMENDED).await
}

pub async fn public_ask(approval: Approval, Valid(form): Valid<SignedDecision>) -> Response {
    public_decide(approval, form, "ask").await
}

pub async fn approve(approval: Approval) -> Response {
    decision(approval, service::APPROVED).await
}

pub async fn reject(approval: Approval) -> Response {
    decision(approval, service::REJECTED).await
}

async fn decision(approval: Approval, status: &str) -> Response {
    if approval.kind != service::DEPLOYMENT {
        return decide(approval, status, None).await;
    }
    let deployment = approval.deployment_id;
    match (status, deployment) {
        (service::APPROVED, Some(deployment)) => deploy::approve(Params(deployment.to_string())).await,
        (_, Some(deployment)) => deploy::reject(Params(deployment.to_string())).await,
        _ => (StatusCode::CONFLICT, "approval has no deployment").into_response(),
    }
}

pub async fn amend(approval: Approval, Valid(form): Valid<DecisionForm>) -> Response {
    let note = form.note.as_deref().map(str::trim).filter(|note| !note.is_empty());
    if note.is_none() {
        return (StatusCode::UNPROCESSABLE_ENTITY, "an amendment needs a note").into_response();
    }

    decide(approval, service::AMENDED, note.map(ToString::to_string)).await
}

pub async fn ask(approval: Approval, Valid(form): Valid<DecisionForm>) -> Response {
    let note = form.note.as_deref().map(str::trim).filter(|note| !note.is_empty());
    if note.is_none() {
        return (StatusCode::UNPROCESSABLE_ENTITY, "a question needs a note").into_response();
    }

    decide(approval, "ask", note.map(ToString::to_string)).await
}

async fn page_props(approval: &Approval, signature: Option<&str>) -> Option<serde_json::Value> {
    if !can_view(approval).await {
        return None;
    }
    let environment = environment_of(approval).await;
    let application = match &environment {
        Some(environment) => crate::models::Application::find_or_fail(environment.application_id)
            .await
            .ok(),
        None => None,
    };
    let deployment = match approval.deployment_id {
        Some(id) => crate::models::Deployment::query()
            .filter(crate::models::Deployment::id.eq(id))
            .first()
            .await
            .ok()
            .flatten(),
        None => None,
    };
    let verified =
        signature.is_some_and(|signature| service::verify_signature(approval.id, &approval.digest, signature.trim()));

    Some(json!({
        "approval": approval,
        "environment": environment.as_ref().map(|environment| environment.slug.clone()),
        "application": application.map(|application| application.slug),
        "deployment": deployment,
        "verified": verified,
        "signature": service::signature(approval.id, &approval.digest),
        "action_base": format!("/approvals/{}", approval.id),
        "expired": service::is_expired(approval),
    }))
}

pub async fn show_page(approval: Approval, Query(query): Query<LinkQuery>) -> Response {
    match page_props(&approval, query.signature.as_deref()).await {
        Some(props) => laravel::inertia::render("Approvals/Show", props).into_response(),
        None => (StatusCode::NOT_FOUND, "approval not found").into_response(),
    }
}

pub async fn index_page(Query(query): Query<ApprovalQuery>) -> laravel::Result<laravel::inertia::Page> {
    let visible = visible_approvals().await?;
    let mut counts = std::collections::BTreeMap::new();
    counts.insert("all".to_string(), visible.len() as i64);
    for approval in &visible {
        *counts.entry(approval.status.clone()).or_insert(0) += 1;
    }

    let application_filter = application_filter(query.application.as_ref()).await?;
    let visible = match application_filter {
        Some(None) => Vec::new(),
        _ => visible,
    };
    let filtered = visible
        .into_iter()
        .filter(|approval| matches(approval, &query, application_filter.flatten()));
    let mut applications = Vec::new();
    for application in crate::models::Application::query()
        .order_by(crate::models::Application::name.asc())
        .get()
        .await?
    {
        if access::can_view_application(&application).await.unwrap_or(false) {
            applications.push(json!({ "slug": application.slug, "name": application.name }));
        }
    }
    let rows = page_slice(filtered.collect(), &query)
        .into_iter()
        .map(|approval| {
            json!({
                "id": approval.id,
                "subject": approval.subject,
                "summary": approval.summary,
                "status": approval.status,
                "kind": approval.kind,
                "digest": approval.digest,
                "expires_at": approval.expires_at,
                "expired": service::is_expired(&approval),
                "requested_by": approval.requested_by,
            })
        })
        .collect::<Vec<_>>();

    Ok(laravel::inertia::render(
        "Approvals/Index",
        laravel::inertia::props! {
            approvals => rows,
            counts => counts,
            applications => applications,
            status => query.status,
            kind => query.kind,
            application => query.application,
            limit => query.limit,
            offset => query.offset
        },
    ))
}

async fn web_decide(approval: Approval, status: &str, note: Option<String>) -> Response {
    if approval.kind == service::ACTION {
        let response = decide(approval, status, note).await;
        return if response.status().is_success() {
            Redirect::to("/approvals").into_response()
        } else {
            response
        };
    }

    if matches!(status, service::APPROVED | service::REJECTED) {
        let Some(deployment_id) = approval.deployment_id else {
            return (StatusCode::CONFLICT, "approval has no deployment").into_response();
        };
        let response = match status {
            service::APPROVED => deploy::approve(Params(deployment_id.to_string())).await,
            _ => deploy::reject(Params(deployment_id.to_string())).await,
        };
        return if response.status().is_success() {
            Redirect::to("/approvals").into_response()
        } else {
            response
        };
    }

    let response = decide(approval, status, note).await;
    if response.status().is_success() {
        Redirect::to("/approvals").into_response()
    } else {
        response
    }
}

pub async fn approve_web(approval: Approval) -> Response {
    web_decide(approval, service::APPROVED, None).await
}

pub async fn reject_web(approval: Approval) -> Response {
    web_decide(approval, service::REJECTED, None).await
}

pub async fn amend_web(approval: Approval, Valid(form): Valid<DecisionForm>) -> Response {
    let note = form.note.as_deref().map(str::trim).filter(|note| !note.is_empty());

    web_decide(approval, service::AMENDED, note.map(ToString::to_string)).await
}

pub async fn ask_web(approval: Approval, Valid(form): Valid<DecisionForm>) -> Response {
    let note = form.note.as_deref().map(str::trim).filter(|note| !note.is_empty());

    web_decide(approval, "ask", note.map(ToString::to_string)).await
}
