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

async fn environment_of(approval: &Approval) -> Option<Environment> {
    Environment::find_or_fail(approval.environment_id).await.ok()
}

fn matches(approval: &Approval, query: &ApprovalQuery) -> bool {
    let status = query.status.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let subject = query
        .subject
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    status.is_none_or(|status| approval.status == status) && subject.is_none_or(|subject| approval.subject == subject)
}

pub async fn index_json(Query(query): Query<ApprovalQuery>) -> laravel::Result<Json<Vec<Approval>>> {
    let approvals = Approval::query().order_by(Approval::id.desc()).get().await?;
    let mut visible = Vec::new();

    for approval in approvals {
        if !matches(&approval, &query) {
            continue;
        }
        let Some(environment) = environment_of(&approval).await else {
            continue;
        };
        if access::require_environment(&environment, Access::View).await.is_ok() {
            visible.push(approval);
        }
    }

    Ok(Json(visible))
}

pub async fn show_json(approval: Approval) -> Response {
    let Some(environment) = environment_of(&approval).await else {
        return (StatusCode::NOT_FOUND, "environment not found").into_response();
    };
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    Json(json!({
        "approval": approval,
        "signature": service::signature(approval.id, &approval.digest),
        "link": service::link(&approval),
    }))
    .into_response()
}

async fn decide(approval: Approval, status: &str, note: Option<String>) -> Response {
    let Some(environment) = environment_of(&approval).await else {
        return (StatusCode::NOT_FOUND, "environment not found").into_response();
    };
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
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
    let environment = environment_of(approval).await?;
    if access::require_environment(&environment, Access::View).await.is_err() {
        return None;
    }
    let application = crate::models::Application::find_or_fail(environment.application_id)
        .await
        .ok();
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
        "environment": environment.slug,
        "application": application.map(|application| application.slug),
        "deployment": deployment,
        "verified": verified,
        "signature": service::signature(approval.id, &approval.digest),
        "expired": service::is_expired(approval),
    }))
}

pub async fn show_page(approval: Approval, Query(query): Query<LinkQuery>) -> Response {
    match page_props(&approval, query.signature.as_deref()).await {
        Some(props) => laravel::inertia::render("Approvals/Show", props).into_response(),
        None => (StatusCode::NOT_FOUND, "approval not found").into_response(),
    }
}

pub async fn index_page() -> laravel::Result<laravel::inertia::Page> {
    let approvals = Approval::query().order_by(Approval::id.desc()).get().await?;
    let mut rows = Vec::new();

    for approval in approvals {
        let Some(environment) = environment_of(&approval).await else {
            continue;
        };
        if access::require_environment(&environment, Access::View).await.is_err() {
            continue;
        }
        rows.push(json!({
            "id": approval.id,
            "subject": approval.subject,
            "summary": approval.summary,
            "status": approval.status,
            "digest": approval.digest,
            "expires_at": approval.expires_at,
            "expired": service::is_expired(&approval),
            "requested_by": approval.requested_by,
        }));
    }

    Ok(laravel::inertia::render(
        "Approvals/Index",
        laravel::inertia::props! { approvals => rows },
    ))
}

async fn web_decide(approval: Approval, status: &str, note: Option<String>) -> Response {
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
