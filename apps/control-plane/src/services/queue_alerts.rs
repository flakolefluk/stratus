//! Backlog depth alerts for queue workers.

use std::collections::HashMap;

use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::Value;

use crate::models::{Application, Organization, QueueAlertState};
use crate::services::audit;
use crate::services::autoscale;
use crate::services::environments::EnvironmentTarget;

/// Email/webhook organizations whose queues exceed their alert depth.
pub async fn send_alerts() -> Result<usize, String> {
    let applications = Application::query().get().await.map_err(|error| error.to_string())?;
    let organizations = Organization::query().get().await.map_err(|error| error.to_string())?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|error| error.to_string())?;
    let cutoff: laravel::time::Timestamp = laravel::now().minus(24.hours()).into();
    let mut sent = 0;

    for scope in crate::services::clusters::candidate_scopes().await? {
        sent += send_scope(&scope, &applications, &organizations, &client, cutoff).await?;
    }

    Ok(sent)
}

async fn send_scope(
    scope: &crate::services::clusters::ResourceScope,
    applications: &[Application],
    organizations: &[Organization],
    client: &reqwest::Client,
    cutoff: laravel::time::Timestamp,
) -> Result<usize, String> {
    let target = scope.resources();
    let environments = EnvironmentTarget::with_client(scope.client.clone(), scope.namespace.clone());
    let queues = target.list_all("Queue", "queues").await?;
    let mut specs: HashMap<String, Value> = HashMap::new();
    let mut sent = 0;

    for queue in &queues {
        let name = queue["name"].as_str().unwrap_or_default();
        let spec = &queue["spec"];
        let threshold = spec["alertDepth"].as_u64().unwrap_or(0) as usize;
        if threshold == 0 {
            continue;
        }

        let environment = spec["environment"].as_str().unwrap_or_default().to_string();

        if !specs.contains_key(&environment) {
            let spec = environments.spec(&environment).await.unwrap_or(Value::Null);
            specs.insert(environment.clone(), spec);
        }

        let Ok(depth) = autoscale::queue_depth(scope, name, spec, &specs[&environment], &environment).await else {
            continue;
        };
        if depth < threshold {
            continue;
        }

        let Some(application_slug) = spec["application"].as_str() else {
            continue;
        };
        let Some(application) = applications.iter().find(|app| app.slug == application_slug) else {
            continue;
        };
        let Some(organization) = organizations
            .iter()
            .find(|organization| organization.id == application.organization_id)
        else {
            continue;
        };
        let webhook = organization.notification_url.clone();
        let email = organization.notification_email.clone();
        if webhook.is_none() && email.is_none() {
            continue;
        }

        let state = QueueAlertState::query()
            .filter(QueueAlertState::queue.eq(name))
            .first()
            .await
            .map_err(|error| error.to_string())?;
        if state
            .as_ref()
            .and_then(|state| state.alerted_at)
            .is_some_and(|alerted| alerted > cutoff)
        {
            continue;
        }

        let payload = serde_json::json!({
            "event": "queue.depth",
            "application": application_slug,
            "queue": name,
            "environment": environment,
            "depth": depth,
            "threshold": threshold,
            "organization": { "id": organization.id, "slug": organization.slug },
        });
        let mut delivered = false;

        if let Some(url) = webhook {
            match client
                .post(&url)
                .header("content-type", "application/json")
                .body(payload.to_string())
                .send()
                .await
            {
                Ok(response) if response.status().is_success() => delivered = true,
                Ok(response) => {
                    audit::record(
                        "queue.alert_failed",
                        "queue",
                        name,
                        serde_json::json!({ "status": response.status().as_u16(), "channel": "webhook" }),
                    )
                    .await;
                }
                Err(error) => {
                    audit::record(
                        "queue.alert_failed",
                        "queue",
                        name,
                        serde_json::json!({ "error": error.to_string(), "channel": "webhook" }),
                    )
                    .await;
                }
            }
        }

        if let Some(email) = email {
            match laravel::mail::to(&email)
                .send(crate::mail::QueueAlertMail {
                    organization: organization.name.clone(),
                    queue: name.to_string(),
                    environment: environment.clone(),
                    depth,
                    threshold,
                })
                .await
            {
                Ok(_) => delivered = true,
                Err(error) => {
                    audit::record(
                        "queue.alert_failed",
                        "queue",
                        name,
                        serde_json::json!({ "error": error.to_string(), "channel": "email" }),
                    )
                    .await;
                }
            }
        }

        if delivered {
            match state {
                Some(mut state) => {
                    update!(state {
                        alerted_at: Some(laravel::now())
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                }
                None => {
                    create!(QueueAlertState {
                        queue: name.to_string(),
                        alerted_at: Some(laravel::now()),
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                }
            }
            audit::record(
                "queue.alert_sent",
                "queue",
                name,
                serde_json::json!({
                    "depth": depth,
                    "threshold": threshold,
                    "environment": environment,
                }),
            )
            .await;
            sent += 1;
        }
    }

    Ok(sent)
}
