use laravel::inertia::{self, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{Application, Domain};
use crate::services::access;
use crate::services::certificates;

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
    let gateways = crate::models::Cluster::query()
        .get()
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter_map(|cluster| cluster.gateway_url.map(|url| (cluster.name, url)))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut environments = Vec::new();
    for scope in crate::services::clusters::candidate_scopes().await? {
        let cluster = scope.cluster.clone();
        for mut environment in scope.resources().list_all("Environment", "environments").await? {
            if let Some(object) = environment.as_object_mut() {
                object.insert("_cluster".to_string(), json!(cluster));
            }
            environments.push(environment);
        }
    }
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

    let traffic = crate::services::route_traffic::current().await;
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

            let cluster = environment.get("_cluster").and_then(Value::as_str);
            rows.push(json!({
                "host": host,
                "application": application,
                "environment": environment.get("name").and_then(Value::as_str).unwrap_or_default(),
                "cluster": cluster,
                "gateway_url": cluster.and_then(|name| gateways.get(name)).cloned(),
                "paused": paused,
                "scale_to_zero": scale_to_zero,
                "ready_replicas": ready,
                "tls": tls,
                "domain_status": domain_status,
                "requests": traffic.get(host).map(|traffic| traffic.requests).unwrap_or(0),
                "last_request_at": traffic.get(host).and_then(|traffic| traffic.last_request_at.clone()),
                "wake_ms": traffic.get(host).and_then(|traffic| traffic.wake_ms),
                "errors_5xx": traffic.get(host).map(|traffic| traffic.errors_5xx).unwrap_or(0),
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
    /// Show this host's audit timeline.
    host: Option<String>,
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
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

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

/// Download every routed host's certificate state as CSV.
pub async fn export_certificates() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }
    let routes = match rows().await {
        Ok(routes) => routes,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let mut csv = String::from("host,issuer,expires_at,days_remaining,state\n");
    for route in routes {
        let Some(host) = route["host"].as_str() else {
            continue;
        };
        let certificate = crate::services::certificates::show(host).await.ok().flatten();
        let summary = crate::services::certificates::summary(host, certificate.as_ref());
        csv.push_str(&format!(
            "{},{},{},{},{}\n",
            crate::services::exports::csv_field(host),
            crate::services::exports::csv_field(summary["issuer"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(summary["expires_at"].as_str().unwrap_or_default()),
            summary["days_remaining"]
                .as_i64()
                .map(|days| days.to_string())
                .unwrap_or_default(),
            crate::services::exports::csv_field(summary["state"].as_str().unwrap_or_default()),
        ));
    }

    crate::services::exports::csv_download(csv, "certificates.csv")
}

/// Download the route table matching the current filters as CSV.
pub async fn export(mut query: Query<RouteQuery>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }
    query.page = 1;
    query.per_page = 200;
    let (routes, _) = match filtered(&query).await {
        Ok(result) => result,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let mut csv = String::from(
        "host,application,environment,cluster,gateway_url,paused,scale_to_zero,ready_replicas,tls,domain_status,requests,errors_5xx,last_request_at\n",
    );
    for route in routes {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            crate::services::exports::csv_field(route["host"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(route["application"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(route["environment"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(route["cluster"].as_str().unwrap_or_default()),
            crate::services::exports::csv_field(route["gateway_url"].as_str().unwrap_or_default()),
            route["paused"].as_bool().unwrap_or(false),
            route["scale_to_zero"].as_bool().unwrap_or(false),
            route["ready_replicas"].as_i64().unwrap_or(0),
            crate::services::exports::csv_field(route["tls"].get("state").and_then(Value::as_str).unwrap_or("missing")),
            crate::services::exports::csv_field(route["domain_status"].as_str().unwrap_or_default()),
            route["requests"].as_u64().unwrap_or(0),
            route["errors_5xx"].as_u64().unwrap_or(0),
            crate::services::exports::csv_field(route["last_request_at"].as_str().unwrap_or_default()),
        ));
    }

    crate::services::exports::csv_download(csv, "routes.csv")
}

/// Resolve the application that owns the environment serving `host`, after
/// requiring write access. Shared by certificate issue and removal.
async fn host_application(host: &str) -> Result<Application, Response> {
    let scopes = crate::services::clusters::candidate_scopes()
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?;
    let mut found = None;
    for scope in scopes {
        let environments = scope
            .resources()
            .list_all("Environment", "environments")
            .await
            .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?;
        if let Some(environment) = environments.into_iter().find(|environment| {
            environment
                .pointer("/spec/hosts")
                .and_then(Value::as_array)
                .is_some_and(|hosts| hosts.iter().any(|value| value.as_str() == Some(host)))
        }) {
            found = Some(environment);
            break;
        }
    }
    let Some(environment) = found else {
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
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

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
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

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

#[laravel::query]
pub struct WakeQuery {
    #[default = 24]
    #[validate(min_value(1), max_value(168))]
    hours: u32,
}

/// Recent scale-to-zero wakes recorded in the traffic samples.
pub async fn wakes(Query(query): Query<WakeQuery>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    let hosts = match visible_hosts().await {
        Ok(hosts) => hosts,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let wakes = crate::services::route_traffic::wakes(query.hours)
        .await
        .into_iter()
        .filter(|row| hosts.contains(&row.host))
        .map(|row| {
            json!({
                "host": row.host,
                "wake_ms": row.wake_ms,
                "sampled_at": row.sampled_at,
            })
        })
        .collect::<Vec<_>>();

    Json(json!({ "hours": query.hours, "wakes": wakes })).into_response()
}

#[laravel::query]
pub struct TrafficExportQuery {
    #[default = 24]
    #[validate(min_value(1), max_value(168))]
    hours: u32,
    host: Option<String>,
}

async fn visible_hosts() -> Result<Vec<String>, String> {
    let applications = visible_applications().await?;
    let mut environments = Vec::new();
    for scope in crate::services::clusters::candidate_scopes().await? {
        environments.extend(scope.resources().list_all("Environment", "environments").await?);
    }
    let mut hosts = Vec::new();

    for environment in environments {
        let application = environment
            .pointer("/spec/application")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !applications.iter().any(|visible| visible.slug == application) {
            continue;
        }
        if let Some(list) = environment.pointer("/spec/hosts").and_then(Value::as_array) {
            hosts.extend(list.iter().filter_map(Value::as_str).map(str::to_string));
        }
    }

    hosts.sort();
    hosts.dedup();

    Ok(hosts)
}

/// Download the sampled gateway traffic as CSV.
pub async fn traffic_export(Query(query): Query<TrafficExportQuery>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    let hosts = match visible_hosts().await {
        Ok(hosts) => hosts,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let host_filter = query.host.as_deref().map(str::trim).filter(|host| !host.is_empty());
    let rows = crate::services::route_traffic::rows(query.hours).await;

    let mut csv = String::from("host,sampled_at,requests,wake_ms\n");
    for row in rows {
        if !hosts.contains(&row.host) {
            continue;
        }
        if let Some(host) = host_filter
            && row.host != host
        {
            continue;
        }
        csv.push_str(&format!(
            "{},{},{},{}\n",
            row.host,
            row.sampled_at,
            row.requests,
            row.wake_ms.map(|value| value.to_string()).unwrap_or_default()
        ));
    }

    let mut response = csv.into_response();
    let headers = response.headers_mut();
    headers.insert("content-type", "text/csv; charset=utf-8".parse().expect("valid header"));
    headers.insert(
        "content-disposition",
        "attachment; filename=\"route-traffic.csv\""
            .parse()
            .expect("valid header"),
    );

    response
}

/// Current alert dedupe windows, newest first.
pub async fn alert_states() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    let states = crate::models::RouteAlertState::query()
        .order_by(crate::models::RouteAlertState::alerted_at.desc())
        .limit(100)
        .get()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|state| {
            json!({
                "host": state.host,
                "kind": state.kind,
                "last_value": state.last_value,
                "alerted_at": state.alerted_at,
            })
        })
        .collect::<Vec<_>>();

    Json(json!({ "states": states })).into_response()
}

#[laravel::query]
pub struct AlertHistoryQuery {
    #[default = 20]
    #[validate(min_value(1), max_value(100))]
    limit: u32,
}

#[laravel::query]
pub struct ClearAlertStateQuery {
    kind: Option<String>,
    confirm: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ClearAlertStateForm {
    #[validate(max_length(64))]
    kind: Option<String>,
}

async fn clear_states(host: &str, kind: Option<&str>) -> Result<u64, Response> {
    let mut query =
        crate::models::RouteAlertState::query().filter(crate::models::RouteAlertState::host.eq(host.to_string()));
    if let Some(kind) = kind.map(str::trim).filter(|kind| !kind.is_empty()) {
        query = query.filter(crate::models::RouteAlertState::kind.eq(kind.to_string()));
    }

    let deleted = query
        .delete()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;

    crate::services::audit::record(
        "route.alert_state_cleared",
        "host",
        host,
        json!({ "kind": kind, "deleted": deleted }),
    )
    .await;

    Ok(deleted)
}

/// Clear every alert dedupe window (admin).
pub async fn clear_all_alert_states(Query(query): Query<ClearAlertStateQuery>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }
    if !query.confirm.unwrap_or(false) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm is required").into_response();
    }

    match crate::models::RouteAlertState::query().delete().await {
        Ok(deleted) => {
            crate::services::audit::record(
                "route.alert_states_cleared",
                "routes",
                "alerts",
                json!({ "deleted": deleted }),
            )
            .await;

            Json(json!({ "deleted": deleted })).into_response()
        }
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

pub async fn clear_all_alert_states_web() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::models::RouteAlertState::query().delete().await {
        Ok(deleted) => {
            crate::services::audit::record(
                "route.alert_states_cleared",
                "routes",
                "alerts",
                json!({ "deleted": deleted }),
            )
            .await;

            Redirect::to("/routes").into_response()
        }
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

/// Clear alert dedupe windows for a host (all kinds, or one kind).
pub async fn clear_alert_state(Params(host): Params<String>, Query(query): Query<ClearAlertStateQuery>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }
    if !query.confirm.unwrap_or(false) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm is required").into_response();
    }

    match clear_states(&host, query.kind.as_deref()).await {
        Ok(deleted) => Json(json!({ "host": host, "deleted": deleted })).into_response(),
        Err(response) => response,
    }
}

/// Clear from the dashboard, then return to the route table.
pub async fn clear_alert_state_web(Params(host): Params<String>, Valid(form): Valid<ClearAlertStateForm>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match clear_states(&host, form.kind.as_deref()).await {
        Ok(_) => Redirect::to("/routes").into_response(),
        Err(response) => response,
    }
}

/// Recent route alert deliveries and failures from the audit trail.
/// Audit actions shown in the route alert history, newest first.
pub const ALERT_HISTORY_ACTIONS: &[&str] = &[
    "route.alert_sent",
    "route.alert_failed",
    "route.alert_state_cleared",
    "route.alert_states_cleared",
];

pub async fn alerts_history(Query(query): Query<AlertHistoryQuery>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    let alerts = crate::services::audit::recent_actions(ALERT_HISTORY_ACTIONS, query.limit as u64).await;

    Json(json!({ "alerts": alerts })).into_response()
}

/// Deliver gateway threshold alerts now.
pub async fn alerts() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::services::route_alerts::send_alerts().await {
        Ok(sent) => {
            crate::services::audit::record("route.alerts_sent", "routes", "alerts", json!({ "sent": sent })).await;

            Json(json!({ "sent": sent })).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Record a traffic sample for every routed host now.
pub async fn sample() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::services::route_traffic::sample().await {
        Ok(sampled) => Json(json!({ "sampled": sampled })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Download one host's audit timeline as CSV.
pub async fn host_activity_csv(Params(host): Params<String>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    let csv = crate::services::audit::subject_csv("host", &host, 500).await;
    crate::services::exports::csv_download(csv, &format!("{host}-activity.csv"))
}

pub async fn page(Query(query): Query<RouteQuery>) -> Response {
    let selected_host = query
        .host
        .as_deref()
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(ToString::to_string);
    let host_activity = match selected_host.as_deref() {
        Some(host) => crate::services::audit::subject_history("host", host, 20).await,
        None => Vec::new(),
    };

    match filtered(&query).await {
        Ok((routes, total)) => {
            let hosts = routes
                .iter()
                .filter_map(|route| route["host"].as_str().map(str::to_string))
                .collect::<Vec<_>>();
            let traffic_history = crate::services::route_traffic::history(&hosts, 24).await;
            let alerts = crate::services::audit::recent_actions(ALERT_HISTORY_ACTIONS, 10).await;
            let can_clear_alerts = crate::services::access::require_platform_admin().await.is_ok();
            let alert_states = crate::models::RouteAlertState::query()
                .order_by(crate::models::RouteAlertState::alerted_at.desc())
                .limit(20)
                .get()
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|state| {
                    json!({
                        "host": state.host,
                        "kind": state.kind,
                        "last_value": state.last_value,
                        "alerted_at": state.alerted_at,
                    })
                })
                .collect::<Vec<_>>();
            let wakes = crate::services::route_traffic::wakes(24)
                .await
                .into_iter()
                .filter(|row| hosts.contains(&row.host))
                .take(10)
                .map(|row| {
                    json!({
                        "host": row.host,
                        "wake_ms": row.wake_ms,
                        "sampled_at": row.sampled_at,
                    })
                })
                .collect::<Vec<_>>();

            inertia::render(
                "Routes/Index",
                props! {
                    routes => routes,
                    total => total,
                    page => query.page,
                    per_page => query.per_page,
                    pages => total.div_ceil(query.per_page as usize),
                    application => query.application,
                    state => query.state,
                    tls => query.tls,
                    traffic_history => traffic_history,
                    wakes => wakes,
                    alerts => alerts,
                    alert_states => alert_states,
                    can_clear_alerts => can_clear_alerts,
                    selected_host => selected_host,
                    host_activity => host_activity
                },
            )
            .into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}
