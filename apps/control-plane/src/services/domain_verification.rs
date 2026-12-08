use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::models::Domain;

/// Re-check pending custom domains and mark the ones that now resolve.
pub async fn verify_pending() -> Result<usize, String> {
    let domains = Domain::query()
        .filter(Domain::status.eq("pending"))
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let mut verified = 0;

    for mut domain in domains {
        let resolved = tokio::net::lookup_host((domain.hostname.as_str(), 80))
            .await
            .map(|mut addresses| addresses.next().is_some())
            .unwrap_or(false);
        if !resolved {
            continue;
        }

        update!(domain {
            status: "verified".to_string()
        })
        .await
        .map_err(|error| error.to_string())?;
        crate::services::audit::record(
            "domain.verified",
            "domain",
            &domain.hostname,
            json!({ "environment_id": domain.environment_id, "automatic": true }),
        )
        .await;
        verified += 1;
    }

    Ok(verified)
}
