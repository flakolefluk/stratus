use std::collections::BTreeMap;

use laravel::prelude::*;

use crate::models::{Application, Deployment, Environment, Preview};

pub async fn index() -> Response {
    let applications = match Application::query().get().await {
        Ok(applications) => applications.len(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let environments = match Environment::query().get().await {
        Ok(environments) => environments.len(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let previews = match Preview::query().get().await {
        Ok(previews) => previews.len(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let deployments = match Deployment::query().get().await {
        Ok(deployments) => deployments,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut statuses: BTreeMap<String, usize> = BTreeMap::new();
    for deployment in &deployments {
        *statuses.entry(deployment.status.clone()).or_insert(0) += 1;
    }

    let mut body = String::new();
    body.push_str("# HELP stratus_applications Number of applications\n");
    body.push_str("# TYPE stratus_applications gauge\n");
    body.push_str(&format!("stratus_applications {applications}\n"));
    body.push_str("# HELP stratus_environments Number of environments\n");
    body.push_str("# TYPE stratus_environments gauge\n");
    body.push_str(&format!("stratus_environments {environments}\n"));
    body.push_str("# HELP stratus_previews Number of previews\n");
    body.push_str("# TYPE stratus_previews gauge\n");
    body.push_str(&format!("stratus_previews {previews}\n"));
    body.push_str("# HELP stratus_deployments Number of deployments by status\n");
    body.push_str("# TYPE stratus_deployments gauge\n");
    for (status, count) in statuses {
        body.push_str(&format!("stratus_deployments{{status=\"{status}\"}} {count}\n"));
    }

    (StatusCode::OK, body).into_response()
}
