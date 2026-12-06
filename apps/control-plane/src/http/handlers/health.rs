use laravel::prelude::*;
use serde_json::json;

use crate::models::Organization;

/// Authenticated health check that also proves the database is reachable.
pub async fn health() -> Response {
    match Organization::query().count().await {
        Ok(organizations) => Json(json!({
            "status": "ok",
            "database": true,
            "organizations": organizations,
            "version": env!("CARGO_PKG_VERSION"),
        }))
        .into_response(),
        Err(error) => (
            StatusCode::SERVICE_UNAVAILABLE,
            json!({ "status": "degraded", "database": false, "error": error.to_string() }).to_string(),
        )
            .into_response(),
    }
}
