use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;

use crate::http::handlers::auth;
use crate::models::User;
use crate::services::access;

/// Require a dashboard session when `STRATUS_DASHBOARD_PASSWORD` is set.
#[middleware]
pub async fn require_dashboard_session(session: Session, request: Request, next: Next) -> laravel::Result<Response> {
    if auth::password().is_none() || auth::is_authenticated(&session) {
        if let Some(user_id) = auth::current_user_id(&session) {
            let user = User::query().filter(User::id.eq(user_id)).first().await?;

            if let Some(user) = user {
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
