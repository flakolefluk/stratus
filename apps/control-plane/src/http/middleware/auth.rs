use axum::http::StatusCode;
use laravel::http::{Json, Next, Request, Response, middleware};
use laravel::model::update;
use laravel::time::Dates;
use serde_json::json;

use crate::models::{ApiToken, Organization, User};
use crate::services::tokens;

fn client_address(request: &Request) -> Option<String> {
    request
        .headers()
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            request
                .headers()
                .get("x-real-ip")
                .and_then(|value| value.to_str().ok())
                .map(ToString::to_string)
        })
}

fn client_name(request: &Request) -> Option<String> {
    request
        .header("x-stratus-client")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            value
                .chars()
                .filter(|character| character.is_ascii_graphic() || *character == ' ')
                .take(100)
                .collect::<String>()
        })
        .filter(|value| !value.is_empty())
}

fn user_agent(request: &Request) -> Option<String> {
    request
        .headers()
        .get("user-agent")
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string)
}

/// The only body field the effect gate reads: endpoints that support their own
/// preview declare `dry_run` in the input.
#[laravel::input]
struct EffectGate {
    dry_run: Option<bool>,
}

fn truthy_flag(request: &Request, name: &str) -> bool {
    request
        .header(name)
        .is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

/// Load an approved action request and check it still matches this request.
async fn approved_action(request: &Request, id: i64) -> laravel::Result<Result<crate::models::Approval, Response>> {
    let Some(approval) = crate::models::Approval::query()
        .filter(crate::models::Approval::id.eq(id))
        .filter(crate::models::Approval::kind.eq(crate::services::approvals::ACTION))
        .first()
        .await?
    else {
        return Ok(Err(invalid_approval("approval not found", "approval_invalid")));
    };

    if approval.consumed_at.is_some() {
        return Ok(Err(invalid_approval("approval was already used", "approval_consumed")));
    }
    if approval.status == crate::services::approvals::EXPIRED || crate::services::approvals::is_expired(&approval) {
        return Ok(Err(invalid_approval("approval has expired", "approval_expired")));
    }
    if approval.status != crate::services::approvals::APPROVED {
        return Ok(Err(invalid_approval(
            "approval is not approved",
            "approval_not_approved",
        )));
    }
    let body = request.content().map(|bytes| bytes.as_ref()).unwrap_or(&[]);
    let expected = crate::services::approvals::action_digest(request.method().as_str(), request.path(), body);
    if approval.digest != expected {
        return Ok(Err(invalid_approval(
            "approval does not match this request",
            "approval_mismatch",
        )));
    }

    Ok(Ok(approval))
}

fn invalid_approval(message: &str, code: &str) -> Response {
    Response::new(Json(json!({ "error": message, "code": code }))).with_status(StatusCode::CONFLICT)
}

/// A server-generated plan for a destructive request: returned as `200` for a
/// preview, or as `428` when an agent has not confirmed.
fn effect_plan(status: StatusCode, request: &Request) -> Response {
    let mut plan = crate::services::effects::plan(request.method().as_str(), request.path());
    if status.is_success() {
        plan["message"] = "Dry run: nothing was executed. Re-run with `X-Stratus-Confirm: true` to execute.".into();
    }

    Response::new(Json(plan)).with_status(status)
}

/// Require a bearer token when `STRATUS_AUTH_REQUIRED=true`.
///
/// Webhooks authenticate with their own signatures, and the first token may be
/// created while the token table is empty.
#[middleware]
pub async fn require_api_token(mut request: Request, next: Next) -> laravel::Result<Response> {
    let ip = client_address(&request);
    let user_agent = user_agent(&request);
    let client = client_name(&request);
    let required = std::env::var("STRATUS_AUTH_REQUIRED")
        .ok()
        .is_some_and(|value| value == "true" || value == "1");

    if !required || request.path().starts_with("/api/webhooks/") {
        return Ok(next.run(request).await);
    }

    if request.path() == "/api/tokens" && request.method().as_str() == "POST" {
        let existing = ApiToken::query().get().await?;
        if existing.is_empty() {
            return Ok(next.run(request).await);
        }
    }

    let Some(plaintext) = request.bearer_token() else {
        return Err(laravel::abort_with(StatusCode::UNAUTHORIZED, "missing bearer token"));
    };
    let hash = tokens::hash(plaintext);

    let mut token = match ApiToken::query()
        .filter(ApiToken::token_hash.eq(hash.clone()))
        .first()
        .await?
    {
        Some(token) => token,
        None => match ApiToken::query()
            .filter(ApiToken::previous_token_hash.eq(hash))
            .first()
            .await?
        {
            Some(token) if tokens::previous_still_valid(token.previous_expires_at.as_ref()) => token,
            _ => {
                return Err(laravel::abort_with(StatusCode::UNAUTHORIZED, "invalid bearer token"));
            }
        },
    };

    if token.expires_at.as_ref().is_some_and(|expires_at| expires_at.is_past()) {
        return Err(laravel::abort_with(StatusCode::UNAUTHORIZED, "token has expired"));
    }

    if let Some(organization_id) = token.organization_id
        && let Some(organization) = crate::models::Organization::query()
            .filter(crate::models::Organization::id.eq(organization_id))
            .first()
            .await?
        && !crate::services::ip_allowlist::allows(
            organization.api_ip_allowlist.as_deref().unwrap_or(""),
            ip.as_deref().unwrap_or(""),
        )
    {
        return Err(laravel::abort_with(
            StatusCode::FORBIDDEN,
            "this organization does not allow API access from this address",
        ));
    }

    let allowed_ips = token.allowed_ips.as_deref().map(str::trim).unwrap_or("");
    if !allowed_ips.is_empty() && !crate::services::ip_allowlist::allows(allowed_ips, ip.as_deref().unwrap_or("")) {
        let token_name = token.name.clone();
        crate::services::audit::with_actor(token_name, async {
            crate::services::audit::record(
                "token.ip_rejected",
                "api_token",
                &token.id.to_string(),
                serde_json::json!({ "ip": ip, "path": request.path() }),
            )
            .await;
        })
        .await;

        return Ok(Response::new(Json(json!({
            "error": "this token does not allow calls from this address",
            "code": "token_ip_not_allowed",
        })))
        .with_status(StatusCode::FORBIDDEN));
    }

    if !tokens::client_allowed(token.allowed_clients.as_deref(), client.as_deref()) {
        let token_name = token.name.clone();
        crate::services::audit::with_actor(token_name, async {
            crate::services::audit::record(
                "token.client_rejected",
                "api_token",
                &token.id.to_string(),
                serde_json::json!({
                    "client": client.as_deref().unwrap_or("none"),
                    "allowed_clients": token.allowed_clients,
                    "path": request.path(),
                }),
            )
            .await;
        })
        .await;

        return Ok(Response::new(Json(json!({
            "error": "this token does not allow the calling client",
            "code": "client_not_allowed",
            "allowed_clients": token.allowed_clients,
        })))
        .with_status(StatusCode::FORBIDDEN));
    }

    let required = tokens::required_capability(request.method().as_str(), request.path());
    if !tokens::has_scope(&token.scopes, required.as_str()) {
        return Ok(Response::new(Json(json!({
            "error": format!("token is missing the `{}` capability", required.as_str()),
            "code": "insufficient_scope",
            "required": required.as_str(),
            "granted": tokens::capability(&token.scopes).as_str(),
        })))
        .with_status(StatusCode::FORBIDDEN));
    }

    let budget_used = token.budget_used.unwrap_or(0);
    if tokens::budget_exhausted(token.budget_requests, token.budget_used) {
        let limit = token.budget_requests.unwrap_or(0);
        let mut response = Response::new(Json(json!({
            "error": "token request budget exhausted",
            "code": "budget_exhausted",
            "budget_requests": limit,
            "budget_used": budget_used,
        })))
        .with_status(StatusCode::TOO_MANY_REQUESTS);
        if let Ok(value) = limit.to_string().parse() {
            response.headers_mut().insert("x-stratus-budget-limit", value);
        }
        response
            .headers_mut()
            .insert("x-stratus-budget-remaining", "0".parse().expect("valid header"));

        return Ok(response);
    }

    // Organization-wide API budget, rolling 30 days. Only organization-scoped
    // tokens count; platform credentials are not capped here.
    if let Some(organization_id) = token.organization_id
        && let Some(mut organization) = Organization::query()
            .filter(Organization::id.eq(organization_id))
            .first()
            .await?
        && let Some(limit) = organization.api_request_budget
    {
        let now: laravel::time::Timestamp = laravel::now().into();
        let (used, started) =
            if crate::services::budgets::window_expired(organization.api_requests_window_started_at.as_ref(), &now) {
                (0, Some(now))
            } else {
                (
                    organization.api_requests_used.unwrap_or(0),
                    organization.api_requests_window_started_at,
                )
            };

        if used >= limit {
            let mut response = Response::new(Json(json!({
                "error": "organization request budget exhausted",
                "code": "organization_budget_exhausted",
                "budget_requests": limit,
                "budget_used": used,
                "resets_at": crate::services::budgets::resets_at(started.as_ref()),
            })))
            .with_status(StatusCode::TOO_MANY_REQUESTS);
            if let Ok(value) = limit.to_string().parse() {
                response.headers_mut().insert("x-stratus-org-budget-limit", value);
            }
            response
                .headers_mut()
                .insert("x-stratus-org-budget-remaining", "0".parse().expect("valid header"));

            return Ok(response);
        }

        let _ = update!(organization {
            api_requests_used: Some(used + 1),
            api_requests_window_started_at: started
        })
        .await;
        crate::services::budgets::maybe_alert_api_budget(organization, used + 1, limit);
    }

    let used_at = laravel::now();
    let limit = crate::services::api_rate_limit::effective_limit(token.rate_limit_per_minute);
    let slot = (limit > 0).then(|| {
        crate::services::api_rate_limit::take_slot(
            crate::services::api_rate_limit::unix_now(),
            token.window_started_at,
            token.window_count,
            limit,
        )
    });

    if let Some((start, count, Some(retry_after))) = slot {
        let _ = update!(token {
            window_started_at: Some(start),
            window_count: Some(count)
        })
        .await;

        let mut response = Response::new((StatusCode::TOO_MANY_REQUESTS, "api rate limit exceeded"));
        let headers = response.headers_mut();
        for (name, value) in [
            ("x-ratelimit-limit", limit),
            ("x-ratelimit-remaining", 0),
            ("retry-after", retry_after),
        ] {
            if let Ok(value) = value.to_string().parse() {
                headers.insert(name, value);
            }
        }

        return Ok(response);
    }

    if let Some((start, count, None)) = slot {
        let _ = update!(token {
            last_used_at: Some(used_at),
            last_used_ip: ip.clone(),
            last_used_client: client.clone(),
            window_started_at: Some(start),
            window_count: Some(count),
            budget_used: Some(budget_used + 1)
        })
        .await;
    } else {
        let _ = update!(token {
            last_used_at: Some(used_at),
            last_used_ip: ip.clone(),
            last_used_client: client.clone(),
            budget_used: Some(budget_used + 1)
        })
        .await;
    }

    // Approvals are a human decision. An agent token cannot approve the
    // request it created, even when it holds the admin scope.
    if token.actor == "agent" && tokens::is_decision_path(request.path()) {
        let token_name = token.name.clone();
        crate::services::audit::with_actor(token_name, async {
            crate::services::audit::record(
                "token.decision_blocked",
                "api_token",
                &token.id.to_string(),
                serde_json::json!({ "path": request.path() }),
            )
            .await;
        })
        .await;

        return Ok(Response::new(Json(json!({
            "error": "agent tokens cannot decide approvals; a human must decide",
            "code": "agent_cannot_decide",
        })))
        .with_status(StatusCode::FORBIDDEN));
    }

    // Attribute the admitted request to this token and self-reported client.
    crate::services::api_usage::record(&token, client.as_deref()).await;

    // Destructive-effect gate. Agents must confirm or hold an approved action
    // request; any bearer token may ask for a server-generated preview.
    // Endpoints with their own `dry_run` input plan in the handler instead, so
    // their preview is the accurate one.
    if crate::services::effects::classify(request.method().as_str(), request.path())
        == crate::services::effects::Effect::Destructive
    {
        let confirmed = truthy_flag(&request, "x-stratus-confirm");
        let preview = truthy_flag(&request, "x-stratus-dry-run");
        let agent = token.actor == "agent";

        // Confirmation never bypasses `require_approval`: such a token always
        // needs an approved action request, even if it sends the confirm flag.
        if !confirmed || (agent && token.require_approval) {
            let method = request.method().as_str().to_ascii_uppercase();
            let native_preview = if preview || agent {
                if matches!(method.as_str(), "POST" | "PUT" | "PATCH") {
                    request.load_input().await?;
                    request.parse::<EffectGate>()?.dry_run.unwrap_or(false)
                } else {
                    false
                }
            } else {
                false
            };

            if preview && !native_preview {
                return Ok(effect_plan(StatusCode::OK, &request));
            }

            if agent && !native_preview {
                if token.require_approval {
                    // The digest binds the body, so buffer it first. `load_input`
                    // is idempotent and the handler can still parse it later.
                    let has_payload = request
                        .headers()
                        .get("content-length")
                        .and_then(|value| value.to_str().ok())
                        .is_some_and(|length| length != "0")
                        || request.headers().contains_key("content-type");
                    if has_payload {
                        request.load_input().await?;
                    }
                    if let Some(id) = request
                        .header("x-stratus-approval")
                        .and_then(|value| value.trim().parse::<i64>().ok())
                    {
                        match approved_action(&request, id).await? {
                            Ok(approval) => {
                                let token_name = token.name.clone();
                                crate::services::audit::with_actor(token_name, async {
                                    crate::services::approvals::consume(approval)
                                        .await
                                        .map_err(|error| laravel::abort_with(StatusCode::CONFLICT, error))
                                })
                                .await?;
                            }
                            Err(response) => return Ok(response),
                        }
                    } else {
                        // The audit actor is scoped after this gate, so name the
                        // credential here.
                        let requested_by = match token.user_id {
                            Some(id) => User::query()
                                .filter(User::id.eq(id))
                                .first()
                                .await?
                                .map(|user| user.email)
                                .unwrap_or_else(|| token.name.clone()),
                            None => token.name.clone(),
                        };
                        let body = request.content().map(|bytes| bytes.as_ref()).unwrap_or(&[]);
                        let approval = crate::services::approvals::request_action(
                            request.method().as_str(),
                            request.path(),
                            body,
                            requested_by,
                            token.application_id,
                            token.environment_id,
                        )
                        .await
                        .map_err(|error| laravel::abort_with(StatusCode::INTERNAL_SERVER_ERROR, error))?;

                        return Ok(Response::new(Json(json!({
                            "status": "approval_required",
                            "code": "approval_required",
                            "approval_id": approval.id,
                            "digest": approval.digest,
                            "summary": approval.summary,
                            "expires_at": approval.expires_at,
                            "message": "A human must approve this action. Retry the same request with `X-Stratus-Approval: <approval_id>` after it is approved.",
                        })))
                        .with_status(StatusCode::ACCEPTED));
                    }
                } else {
                    return Ok(effect_plan(StatusCode::PRECONDITION_REQUIRED, &request));
                }
            }
        }
    }

    let user = match token.user_id {
        Some(id) => User::query().filter(User::id.eq(id)).first().await?,
        None => None,
    };
    let actor = user
        .as_ref()
        .map(|user| user.email.clone())
        .unwrap_or_else(|| token.name.clone());

    let actor_kind = token.actor.clone();
    let mut response = crate::services::access::with_token_scope(
        token.organization_id,
        token.application_id,
        token.environment_id,
        crate::services::effects::with_actor(actor_kind, async {
            crate::services::audit::with_request_context(ip, user_agent, client, async {
                crate::services::access::with_user(user, async {
                    crate::services::audit::with_actor(actor, next.run(request)).await
                })
                .await
            })
            .await
        }),
    )
    .await;

    let headers = response.headers_mut();
    if let Some((_, count, None)) = slot {
        for (name, value) in [
            ("x-ratelimit-limit", limit),
            ("x-ratelimit-remaining", (limit - i64::from(count)).max(0)),
        ] {
            if let Ok(value) = value.to_string().parse() {
                headers.insert(name, value);
            }
        }
    }
    if let (Some(budget), Some(remaining)) = (
        token.budget_requests,
        tokens::budget_remaining(token.budget_requests, Some(budget_used + 1)),
    ) {
        if let Ok(value) = budget.to_string().parse() {
            headers.insert("x-stratus-budget-limit", value);
        }
        if let Ok(value) = remaining.to_string().parse() {
            headers.insert("x-stratus-budget-remaining", value);
        }
    }

    Ok(response)
}
