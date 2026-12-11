//! Global search across applications, environments, and managed resources.

use std::collections::{HashMap, HashSet};

use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{Application, Bucket, Domain, Environment};
use crate::services::access;
use crate::services::resources::ResourceTarget;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

#[laravel::query]
pub struct SearchQuery {
    #[validate(max_length(255))]
    q: Option<String>,
}

pub async fn results(query: &str) -> Result<Value, String> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(json!({
            "query": "",
            "applications": [],
            "environments": [],
            "resources": [],
            "buckets": [],
            "domains": [],
            "total": 0,
        }));
    }

    // Search must respect application grants, not just organization membership:
    // restricted members and app-scoped members should not discover other apps.
    let mut applications = Vec::new();
    for application in Application::query()
        .order_by(Application::slug.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?
    {
        if access::can_view_application(&application)
            .await
            .map_err(|error| error.to_string())?
        {
            applications.push(application);
        }
    }
    let visible_ids = applications
        .iter()
        .map(|application| application.id)
        .collect::<HashSet<_>>();
    let visible_slugs = applications
        .iter()
        .map(|application| application.slug.clone())
        .collect::<HashSet<_>>();
    let matches = |value: &str| value.to_lowercase().contains(&needle);

    let application_slugs: HashMap<i64, String> = applications
        .iter()
        .map(|application| (application.id, application.slug.clone()))
        .collect();

    let applications = applications
        .iter()
        .filter(|application| matches(&application.name) || matches(&application.slug))
        .take(20)
        .map(|application| {
            json!({
                "name": application.name,
                "slug": application.slug,
                "region": application.region,
                "runtime": application.runtime,
            })
        })
        .collect::<Vec<_>>();

    let environments = Environment::query()
        .order_by(Environment::slug.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|environment| visible_ids.contains(&environment.application_id))
        .collect::<Vec<_>>();
    let mut environment_names: HashMap<i64, String> = HashMap::new();
    for environment in &environments {
        environment_names.insert(environment.id, environment.slug.clone());
    }
    let environments = environments
        .iter()
        .filter(|environment| matches(&environment.name) || matches(&environment.slug))
        .take(20)
        .map(|environment| {
            json!({
                "name": environment.name,
                "slug": environment.slug,
                "status": environment.status,
                "branch": environment.branch,
            })
        })
        .collect::<Vec<_>>();

    let mut resources = Vec::new();
    if !visible_slugs.is_empty() {
        let target = ResourceTarget::connect(namespace())
            .await
            .map_err(|error| error.to_string())?;
        for (kind, plural) in [("Database", "databases"), ("Cache", "caches"), ("Queue", "queues")] {
            for resource in target.list_all(kind, plural).await? {
                let name = resource.get("name").and_then(Value::as_str).unwrap_or_default();
                let application = resource
                    .pointer("/spec/application")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !visible_slugs.contains(application) || !matches(name) {
                    continue;
                }
                resources.push(json!({
                    "kind": kind.to_ascii_lowercase(),
                    "name": name,
                    "application": application,
                    "environment": resource.pointer("/spec/environment").and_then(Value::as_str),
                }));
                if resources.len() >= 20 {
                    break;
                }
            }
            if resources.len() >= 20 {
                break;
            }
        }
    }

    let buckets = Bucket::query()
        .order_by(Bucket::name.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|bucket| visible_ids.contains(&bucket.application_id) && matches(&bucket.name))
        .take(20)
        .map(|bucket| {
            json!({
                "name": bucket.name,
                "application": application_slugs.get(&bucket.application_id),
                "endpoint": bucket.endpoint,
            })
        })
        .collect::<Vec<_>>();

    let domains = Domain::query()
        .order_by(Domain::hostname.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|domain| environment_names.contains_key(&domain.environment_id) && matches(&domain.hostname))
        .take(20)
        .map(|domain| {
            json!({
                "hostname": domain.hostname,
                "kind": domain.kind,
                "status": domain.status,
                "environment": environment_names.get(&domain.environment_id),
            })
        })
        .collect::<Vec<_>>();

    let total = applications.len() + environments.len() + resources.len() + buckets.len() + domains.len();

    Ok(json!({
        "query": needle,
        "applications": applications,
        "environments": environments,
        "resources": resources,
        "buckets": buckets,
        "domains": domains,
        "total": total,
    }))
}

pub async fn index_json(Query(query): Query<SearchQuery>) -> Response {
    match results(query.q.as_deref().unwrap_or_default()).await {
        Ok(results) => Json(results).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn page(Query(query): Query<SearchQuery>) -> Response {
    match results(query.q.as_deref().unwrap_or_default()).await {
        Ok(results) => inertia::render("Search/Index", props! { results => results, q => query.q }).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}
