use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{Application, Domain};
use crate::services::access;
use crate::services::certificates;
use crate::services::resources::ResourceTarget;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

async fn visible_applications() -> Result<Vec<Application>, String> {
    let allowed = access::member_organization_ids()
        .await
        .map_err(|error| error.to_string())?;
    Application::query()
        .order_by(Application::slug.asc())
        .get()
        .await
        .map_err(|error| error.to_string())
        .map(|applications| {
            applications
                .into_iter()
                .filter(|application| {
                    allowed
                        .as_ref()
                        .is_none_or(|allowed| allowed.contains(&application.organization_id))
                })
                .collect()
        })
}

/// Every gateway host mapped to its application and environment.
async fn rows() -> Result<Vec<Value>, String> {
    let applications = visible_applications().await?;
    let target = ResourceTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let mut environments = target.list_all("Environment", "environments").await?;
    environments.sort_by(|left, right| {
        left.pointer("/spec/application")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .cmp(
                right
                    .pointer("/spec/application")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            )
    });

    let mut rows = Vec::new();
    for environment in environments {
        let application = environment
            .pointer("/spec/application")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !applications.iter().any(|visible| visible.slug == application) {
            continue;
        }

        let host_list = environment
            .pointer("/spec/hosts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let ready = environment
            .pointer("/status/readyReplicas")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let paused = environment
            .pointer("/spec/paused")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let scale_to_zero = environment
            .pointer("/spec/scaleToZero")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        for host in host_list {
            let Some(host) = host.as_str() else {
                continue;
            };
            let certificate = certificates::show(host).await.ok().flatten();
            let tls = certificates::summary(host, certificate.as_ref());
            let domain_status = Domain::query()
                .filter(Domain::hostname.eq(host.to_string()))
                .first()
                .await
                .ok()
                .flatten()
                .map(|domain| domain.status);

            rows.push(json!({
                "host": host,
                "application": application,
                "environment": environment.get("name").and_then(Value::as_str).unwrap_or_default(),
                "paused": paused,
                "scale_to_zero": scale_to_zero,
                "ready_replicas": ready,
                "tls": tls,
                "domain_status": domain_status,
            }));
        }
    }

    rows.sort_by(|left, right| {
        left.get("host")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .cmp(right.get("host").and_then(Value::as_str).unwrap_or_default())
    });

    Ok(rows)
}

#[laravel::query]
pub struct RouteQuery {
    application: Option<String>,
    /// `active`, `paused`, or `scale_to_zero`.
    state: Option<String>,
    /// `ok`, `due`, `expired`, or `missing`.
    tls: Option<String>,
}

async fn filtered(query: &RouteQuery) -> Result<Vec<Value>, String> {
    let rows = rows().await?;

    Ok(rows
        .into_iter()
        .filter(|row| {
            query
                .application
                .as_deref()
                .filter(|application| !application.is_empty())
                .is_none_or(|application| row["application"].as_str() == Some(application))
        })
        .filter(|row| {
            query
                .state
                .as_deref()
                .filter(|state| !state.is_empty())
                .is_none_or(|state| {
                    let row_state = if row["paused"].as_bool().unwrap_or(false) {
                        "paused"
                    } else if row["scale_to_zero"].as_bool().unwrap_or(false) {
                        "scale_to_zero"
                    } else {
                        "active"
                    };
                    row_state == state
                })
        })
        .filter(|row| {
            query
                .tls
                .as_deref()
                .filter(|tls| !tls.is_empty())
                .is_none_or(|tls| row["tls"]["state"].as_str() == Some(tls))
        })
        .collect())
}

pub async fn index_json(Query(query): Query<RouteQuery>) -> Response {
    match filtered(&query).await {
        Ok(rows) => Json(json!({ "routes": rows })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Issue or renew a certificate for a host in the route table.
pub async fn issue_certificate(Params(host): Params<String>) -> Response {
    let target = match ResourceTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let environments = match target.list_all("Environment", "environments").await {
        Ok(environments) => environments,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let Some(environment) = environments.into_iter().find(|environment| {
        environment
            .pointer("/spec/hosts")
            .and_then(Value::as_array)
            .is_some_and(|hosts| hosts.iter().any(|value| value.as_str() == Some(host.as_str())))
    }) else {
        return (StatusCode::NOT_FOUND, "no environment serves this host").into_response();
    };
    let slug = environment
        .pointer("/spec/application")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let application = match Application::query()
        .filter(Application::slug.eq(slug.to_string()))
        .first()
        .await
    {
        Ok(Some(application)) => application,
        Ok(None) => return (StatusCode::NOT_FOUND, "application not found").into_response(),
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    if let Err(response) = access::require_application(&application, access::Access::Write).await {
        return response;
    }

    match certificates::issue(&host).await {
        Ok(certificate) => {
            crate::services::audit::record(
                "route.certificate_issued",
                "host",
                &host,
                serde_json::json!({ "application": application.slug }),
            )
            .await;

            Json(certificates::summary(&host, Some(&certificate))).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn issue_certificate_web(Params(host): Params<String>) -> Response {
    let response = issue_certificate(Params(host)).await;

    if response.status().is_success() {
        Redirect::to("/routes").into_response()
    } else {
        response
    }
}

pub async fn page(Query(query): Query<RouteQuery>) -> Response {
    match filtered(&query).await {
        Ok(rows) => inertia::render(
            "Routes/Index",
            props! { routes => rows, application => query.application, state => query.state, tls => query.tls },
        )
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}
