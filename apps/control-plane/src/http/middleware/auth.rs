use axum::http::StatusCode;
use laravel::http::{Next, Request, Response, middleware};
use laravel::model::update;
use laravel::time::Dates;

use crate::models::{ApiToken, User};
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

fn user_agent(request: &Request) -> Option<String> {
    request
        .headers()
        .get("user-agent")
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string)
}

/// Require a bearer token when `STRATUS_AUTH_REQUIRED=true`.
///
/// Webhooks authenticate with their own signatures, and the first token may be
/// created while the token table is empty.
#[middleware]
pub async fn require_api_token(request: Request, next: Next) -> laravel::Result<Response> {
    let ip = client_address(&request);
    let user_agent = user_agent(&request);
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

    let Some(mut token) = ApiToken::query().filter(ApiToken::token_hash.eq(hash)).first().await? else {
        return Err(laravel::abort_with(StatusCode::UNAUTHORIZED, "invalid bearer token"));
    };

    if token.expires_at.as_ref().is_some_and(|expires_at| expires_at.is_past()) {
        return Err(laravel::abort_with(StatusCode::UNAUTHORIZED, "token has expired"));
    }

    let scope = if request.path().starts_with("/api/tokens") {
        "write"
    } else {
        match request.method().as_str() {
            "GET" | "HEAD" | "OPTIONS" => "read",
            _ => "write",
        }
    };

    if !tokens::has_scope(&token.scopes, scope) {
        return Err(laravel::abort_with(
            StatusCode::FORBIDDEN,
            format!("token is missing the `{scope}` scope"),
        ));
    }

    let used_at = laravel::now();
    let _ = update!(token {
        last_used_at: Some(used_at),
        last_used_ip: ip.clone()
    })
    .await;

    let user = match token.user_id {
        Some(id) => User::query().filter(User::id.eq(id)).first().await?,
        None => None,
    };
    let actor = user
        .as_ref()
        .map(|user| user.email.clone())
        .unwrap_or_else(|| token.name.clone());

    Ok(crate::services::access::with_token_scope(
        token.organization_id,
        token.application_id,
        token.environment_id,
        crate::services::audit::with_request_context(ip, user_agent, async {
            crate::services::access::with_user(user, async {
                crate::services::audit::with_actor(actor, next.run(request)).await
            })
            .await
        }),
    )
    .await)
}
