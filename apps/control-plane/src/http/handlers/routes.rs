use std::collections::HashMap;

use kube::Client;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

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

#[derive(Default)]
struct HostTraffic {
    requests: u64,
    last_request_at: Option<String>,
    wake_ms: Option<u64>,
}

/// Per-host request counts, last-request timestamps, and wake latency from the
/// gateway's Prometheus endpoint, read through the Kubernetes service proxy.
async fn gateway_traffic() -> HashMap<String, HostTraffic> {
    let service = std::env::var("STRATUS_GATEWAY_SERVICE").unwrap_or_else(|_| "stratus-gateway".to_string());
    let port = std::env::var("STRATUS_GATEWAY_METRICS_PORT").unwrap_or_else(|_| "9090".to_string());
    let path = format!(
        "/api/v1/namespaces/{}/services/{service}:{port}/proxy/metrics",
        namespace()
    );
    let Ok(client) = Client::try_default().await else {
        return HashMap::new();
    };
    let Ok(request) = http::Request::builder().uri(path).body(Vec::new()) else {
        return HashMap::new();
    };
    let Ok(text) = client.request_text(request).await else {
        return HashMap::new();
    };

    let mut traffic: HashMap<String, HostTraffic> = HashMap::new();
    for line in text.lines() {
        let Some((metric, value)) = line.rsplit_once(' ') else {
            continue;
        };
        let Some(host) = metric_label(metric, "host") else {
            continue;
        };
        let Ok(value) = value.parse::<u64>() else {
            continue;
        };
        let entry = traffic.entry(host.to_string()).or_default();
        if metric.starts_with("stratus_gateway_host_requests_total") {
            entry.requests = value;
        } else if metric.starts_with("stratus_gateway_host_last_request_seconds") {
            entry.last_request_at = OffsetDateTime::from_unix_timestamp(value as i64)
                .ok()
                .and_then(|time| time.format(&Rfc3339).ok());
        } else if metric.starts_with("stratus_gateway_last_wake_milliseconds") && value > 0 {
            entry.wake_ms = Some(value);
        }
    }

    traffic
}

fn metric_label<'a>(metric: &'a str, label: &str) -> Option<&'a str> {
    let prefix = format!("{label}=\"");
    let start = metric.find(&prefix)? + prefix.len();
    let rest = &metric[start..];
    let end = rest.find('"')?;

    Some(&rest[..end])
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

    let traffic = gateway_traffic().await;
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
                "requests": traffic.get(host).map(|traffic| traffic.requests).unwrap_or(0),
                "last_request_at": traffic.get(host).and_then(|traffic| traffic.last_request_at.clone()),
                "wake_ms": traffic.get(host).and_then(|traffic| traffic.wake_ms),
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
    #[default = 1]
    #[validate(min_value(1))]
    page: u32,
    #[default = 50]
    #[validate(min_value(1), max_value(200))]
    per_page: u32,
    application: Option<String>,
    /// `active`, `paused`, or `scale_to_zero`.
    state: Option<String>,
    /// `ok`, `due`, `expired`, or `missing`.
    tls: Option<String>,
}

async fn filtered(query: &RouteQuery) -> Result<(Vec<Value>, usize), String> {
    let rows = rows().await?;

    let filtered: Vec<Value> = rows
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
        .collect();

    let total = filtered.len();
    let start = (query.page as usize - 1) * query.per_page as usize;
    let page = filtered.into_iter().skip(start).take(query.per_page as usize).collect();

    Ok((page, total))
}

pub async fn index_json(Query(query): Query<RouteQuery>) -> Response {
    match filtered(&query).await {
        Ok((routes, total)) => Json(json!({
            "routes": routes,
            "total": total,
            "page": query.page,
            "per_page": query.per_page,
            "pages": total.div_ceil(query.per_page as usize),
        }))
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Resolve the application that owns the environment serving `host`, after
/// requiring write access. Shared by certificate issue and removal.
async fn host_application(host: &str) -> Result<Application, Response> {
    let target = ResourceTarget::connect(namespace())
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response())?;
    let environments = target
        .list_all("Environment", "environments")
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?;
    let Some(environment) = environments.into_iter().find(|environment| {
        environment
            .pointer("/spec/hosts")
            .and_then(Value::as_array)
            .is_some_and(|hosts| hosts.iter().any(|value| value.as_str() == Some(host)))
    }) else {
        return Err((StatusCode::NOT_FOUND, "no environment serves this host").into_response());
    };
    let slug = environment
        .pointer("/spec/application")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let application = Application::query()
        .filter(Application::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response())?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "application not found").into_response())?;
    access::require_application(&application, access::Access::Write).await?;

    Ok(application)
}

/// Issue or renew a certificate for a host in the route table.
pub async fn issue_certificate(Params(host): Params<String>) -> Response {
    let application = match host_application(&host).await {
        Ok(application) => application,
        Err(response) => return response,
    };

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

/// Remove a host's certificate without deleting its domain or route. Built-in
/// hosts stay on plain HTTP until a certificate is issued again; custom domains
/// are reissued by the scheduled renewal if the domain still exists.
pub async fn remove_certificate(Params(host): Params<String>) -> Response {
    let application = match host_application(&host).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    if !matches!(certificates::show(&host).await, Ok(Some(_))) {
        return (StatusCode::NOT_FOUND, "no certificate stored for this host").into_response();
    }

    match certificates::remove(&host).await {
        Ok(()) => {
            crate::services::audit::record(
                "route.certificate_removed",
                "host",
                &host,
                serde_json::json!({ "application": application.slug }),
            )
            .await;

            Json(certificates::summary(&host, None)).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn remove_certificate_web(Params(host): Params<String>) -> Response {
    let response = remove_certificate(Params(host)).await;

    if response.status().is_success() {
        Redirect::to("/routes").into_response()
    } else {
        response
    }
}

pub async fn page(Query(query): Query<RouteQuery>) -> Response {
    match filtered(&query).await {
        Ok((routes, total)) => inertia::render(
            "Routes/Index",
            props! {
                routes => routes,
                total => total,
                page => query.page,
                per_page => query.per_page,
                pages => total.div_ceil(query.per_page as usize),
                application => query.application,
                state => query.state,
                tls => query.tls
            },
        )
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}
