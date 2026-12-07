//! Deployment summaries and equality flags shared by the API and dashboard.

use serde_json::{Value, json};

use crate::models::Deployment;

pub fn summary(deployment: &Deployment) -> Value {
    json!({
        "id": deployment.id,
        "status": deployment.status,
        "commit_sha": deployment.commit_sha,
        "image": deployment.image,
        "digest": deployment.digest,
        "triggered_by": deployment.triggered_by,
        "started_at": deployment.started_at,
        "finished_at": deployment.finished_at,
        "created_at": deployment.created_at,
    })
}

pub fn comparison(from: &Deployment, to: &Deployment) -> Value {
    json!({
        "from": summary(from),
        "to": summary(to),
        "same_image": from.image == to.image,
        "same_digest": from.digest == to.digest,
        "same_commit": from.commit_sha == to.commit_sha,
        "same_environment": from.environment_id == to.environment_id,
    })
}
