//! Registry image retention endpoints.

use laravel::prelude::*;

use crate::services::access;
use crate::services::registry;

#[laravel::input]
#[validate(anyone)]
pub struct PruneRequest {
    /// Deployments per environment whose image survives (default 10).
    keep: Option<usize>,
    /// Restrict the prune to one application slug.
    application: Option<String>,
    /// Report only; defaults to true so a stray call cannot delete images.
    dry_run: Option<bool>,
}

/// Delete old image tags. Dry-run unless `dry_run` is explicitly false.
pub async fn prune(Valid(form): Valid<PruneRequest>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    let keep = form.keep.unwrap_or_else(registry::retention);
    let apply = !form.dry_run.unwrap_or(true);

    match registry::prune(form.application.as_deref(), keep, apply).await {
        Ok(report) => Json(report).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}
