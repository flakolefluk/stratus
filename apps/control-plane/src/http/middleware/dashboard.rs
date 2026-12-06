use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;

use crate::http::handlers::auth;

/// Require a dashboard session when `STRATUS_DASHBOARD_PASSWORD` is set.
#[middleware]
pub async fn require_dashboard_session(session: Session, request: Request, next: Next) -> laravel::Result<Response> {
    if auth::password().is_none() || auth::is_authenticated(&session) {
        let actor = if auth::is_authenticated(&session) {
            "dashboard"
        } else {
            "api"
        };

        return Ok(crate::services::audit::with_actor(actor.to_string(), next.run(request)).await);
    }

    Ok(Redirect::to("/login").into_response())
}
