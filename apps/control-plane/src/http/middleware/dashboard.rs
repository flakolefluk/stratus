use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;

use crate::http::handlers::auth;
use crate::models::User;
use crate::services::access;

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

/// Require a dashboard session when `STRATUS_DASHBOARD_PASSWORD` is set.
#[middleware]
pub async fn require_dashboard_session(session: Session, request: Request, next: Next) -> laravel::Result<Response> {
    let ip = client_address(&request);
    let user_agent = user_agent(&request);

    let client = Some("stratus-dashboard".to_string());
    crate::services::audit::with_request_context(ip, user_agent, client, handle(session, request, next)).await
}

async fn handle(session: Session, request: Request, next: Next) -> laravel::Result<Response> {
    if auth::password().is_none() || auth::is_authenticated(&session) {
        if let Some(user_id) = auth::current_user_id(&session) {
            let user = User::query().filter(User::id.eq(user_id)).first().await?;

            if let Some(user) = user {
                let version = session.get::<i64>(auth::SESSION_VERSION_KEY).unwrap_or(0);
                if version != user.session_version {
                    session.invalidate().ok();
                    return Ok(Redirect::to("/login").into_response());
                }
                let actor = user.email.clone();

                return Ok(access::with_user(Some(user), async {
                    crate::services::audit::with_actor(actor, next.run(request)).await
                })
                .await);
            }

            session.invalidate().ok();
            return Ok(Redirect::to("/login").into_response());
        }

        let actor = if auth::is_authenticated(&session) {
            "dashboard"
        } else {
            "api"
        };

        return Ok(crate::services::audit::with_actor(actor.to_string(), next.run(request)).await);
    }

    Ok(Redirect::to("/login").into_response())
}
