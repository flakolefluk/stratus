use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::services::access::{self, Permission};
use crate::services::{api_usage, usage};

#[laravel::query]
pub struct UsageQuery {
    #[default = 7]
    #[validate(min_value(1), max_value(365))]
    days: u32,
    #[validate(max_length(120))]
    organization: Option<String>,
    #[validate(max_length(255))]
    application: Option<String>,
    #[validate(max_length(255))]
    environment: Option<String>,
    #[validate(max_length(16))]
    actor: Option<String>,
}

/// Resolve the organization filter and the organizations this principal may
/// read billing data for. `None` means every organization.
async fn scope(query_organization: Option<&String>) -> Result<(Option<i64>, Option<Vec<i64>>), Response> {
    let allowed = access::permitted_organization_ids(Permission::BillingRead)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;
    let organization_id = match query_organization {
        Some(slug) => {
            let organization = usage::organization_for(slug)
                .await
                .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error).into_response())?
                .ok_or_else(|| (StatusCode::NOT_FOUND, "organization not found").into_response())?;
            if let Some(allowed) = &allowed
                && !allowed.contains(&organization.id)
            {
                return Err((
                    StatusCode::FORBIDDEN,
                    "requires the billing:read permission in this organization",
                )
                    .into_response());
            }
            Some(organization.id)
        }
        None => None,
    };

    Ok((organization_id, allowed))
}

async fn visible_organizations(allowed: Option<&Vec<i64>>) -> Result<Vec<serde_json::Value>, Response> {
    let organizations = crate::models::Organization::query()
        .order_by(crate::models::Organization::name.asc())
        .get()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;

    Ok(organizations
        .into_iter()
        .filter(|organization| allowed.is_none_or(|ids| ids.contains(&organization.id)))
        .map(|organization| serde_json::json!({ "slug": organization.slug, "name": organization.name }))
        .collect())
}

async fn resolve_application(slug: Option<&String>) -> Result<Option<i64>, Response> {
    let Some(slug) = slug.map(|slug| slug.trim()).filter(|slug| !slug.is_empty()) else {
        return Ok(None);
    };
    let application = crate::models::Application::query()
        .filter(crate::models::Application::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "application not found").into_response())?;

    Ok(Some(application.id))
}

async fn resolve_environment(slug: Option<&String>) -> Result<Option<i64>, Response> {
    let Some(slug) = slug.map(|slug| slug.trim()).filter(|slug| !slug.is_empty()) else {
        return Ok(None);
    };
    let environment = crate::models::Environment::query()
        .filter(crate::models::Environment::slug.eq(slug.to_string()))
        .first()
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "environment not found").into_response())?;

    Ok(Some(environment.id))
}

fn actor_filter(query: &str) -> Option<String> {
    let actor = query.trim().to_ascii_lowercase();
    matches!(actor.as_str(), "human" | "agent").then_some(actor)
}

async fn report(query: &UsageQuery) -> Result<usage::UsageReport, Response> {
    let (organization_id, allowed) = scope(query.organization.as_ref()).await?;

    usage::report(query.days, organization_id, allowed)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())
}

async fn current(query: &UsageQuery) -> Result<Vec<usage::CurrentUsage>, Response> {
    let (organization_id, allowed) = scope(query.organization.as_ref()).await?;

    let mut records = usage::current()
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?;
    records.retain(|record| {
        organization_id.is_none_or(|id| record.organization_id == id)
            && allowed.as_ref().is_none_or(|ids| ids.contains(&record.organization_id))
    });

    Ok(records)
}

pub async fn index(Query(query): Query<UsageQuery>) -> Response {
    match report(&query).await {
        Ok(report) => Json(report).into_response(),
        Err(response) => response,
    }
}

pub async fn live(Query(query): Query<UsageQuery>) -> Response {
    match current(&query).await {
        Ok(current) => Json(current).into_response(),
        Err(response) => response,
    }
}

/// Download the usage report as CSV.
pub async fn export(Query(query): Query<UsageQuery>) -> Response {
    let report = match report(&query).await {
        Ok(report) => report,
        Err(response) => return response,
    };

    let mut csv = String::from("application,kind,unit,quantity,daily_average,monthly_forecast\n");
    for application in &report.applications {
        for total in &application.totals {
            csv.push_str(&format!(
                "{},{},{},{},{},{}\n",
                application.application,
                total.kind,
                total.unit,
                total.quantity,
                total.daily_average,
                total.monthly_forecast
            ));
        }
    }
    for total in &report.totals {
        csv.push_str(&format!(
            "__total__,{},{},{},{},{}\n",
            total.kind, total.unit, total.quantity, total.daily_average, total.monthly_forecast
        ));
    }

    let mut response = csv.into_response();
    let headers = response.headers_mut();
    headers.insert("content-type", "text/csv; charset=utf-8".parse().expect("valid header"));
    headers.insert(
        "content-disposition",
        format!("attachment; filename=\"usage-{}-days.csv\"", report.days)
            .parse()
            .expect("valid header"),
    );

    response
}

#[laravel::query]
pub struct EnvironmentUsageQuery {
    #[default = 30]
    #[validate(min_value(1), max_value(365))]
    days: u32,
    #[validate(max_length(120))]
    organization: Option<String>,
    #[validate(max_length(255))]
    application: Option<String>,
    #[validate(max_length(255))]
    environment: Option<String>,
}

async fn environment_report(query: &EnvironmentUsageQuery) -> Result<usage::EnvironmentUsageReport, Response> {
    let (organization_id, allowed) = scope(query.organization.as_ref()).await?;
    let application_id = resolve_application(query.application.as_ref()).await?;
    let environment_id = resolve_environment(query.environment.as_ref()).await?;

    usage::environment_report(query.days, organization_id, allowed, application_id, environment_id)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())
}

/// Compute (replica-seconds) and API requests attributed per environment.
pub async fn environment_index(Query(query): Query<EnvironmentUsageQuery>) -> Response {
    match environment_report(&query).await {
        Ok(report) => Json(report).into_response(),
        Err(response) => response,
    }
}

/// Download the per-environment compute/API usage report as CSV.
pub async fn environment_export(Query(query): Query<EnvironmentUsageQuery>) -> Response {
    match environment_report(&query).await {
        Ok(report) => csv_download(
            usage::environment_usage_csv(&report),
            format!("environment-usage-{}-days.csv", report.days),
        ),
        Err(response) => response,
    }
}

#[laravel::query]
pub struct ApiUsageQuery {
    #[default = 30]
    #[validate(min_value(1), max_value(365))]
    days: u32,
    #[validate(max_length(120))]
    organization: Option<String>,
    #[validate(max_length(255))]
    application: Option<String>,
    #[validate(max_length(255))]
    environment: Option<String>,
    #[validate(max_length(16))]
    actor: Option<String>,
}

async fn api_report(query: &ApiUsageQuery) -> Result<api_usage::ApiUsageReport, Response> {
    let (organization_id, allowed) = scope(query.organization.as_ref()).await?;
    let application_id = resolve_application(query.application.as_ref()).await?;
    let environment_id = resolve_environment(query.environment.as_ref()).await?;
    let actor = query.actor.as_deref().and_then(actor_filter);

    api_usage::report(
        query.days,
        organization_id,
        allowed,
        application_id,
        environment_id,
        actor.as_deref(),
    )
    .await
    .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())
}

/// API request attribution per token and client.
pub async fn api_index(Query(query): Query<ApiUsageQuery>) -> Response {
    match api_report(&query).await {
        Ok(report) => Json(report).into_response(),
        Err(response) => response,
    }
}

#[laravel::query]
pub struct ApiSeriesQuery {
    #[default = 30]
    #[validate(min_value(1), max_value(365))]
    days: u32,
    #[validate(max_length(120))]
    organization: Option<String>,
    token: Option<i64>,
    #[validate(max_length(100))]
    client: Option<String>,
    #[validate(max_length(255))]
    application: Option<String>,
    #[validate(max_length(255))]
    environment: Option<String>,
    #[validate(max_length(16))]
    actor: Option<String>,
}

/// Daily request buckets for charts and sparklines.
pub async fn api_series(Query(query): Query<ApiSeriesQuery>) -> Response {
    let (organization_id, allowed) = match scope(query.organization.as_ref()).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let application_id = match resolve_application(query.application.as_ref()).await {
        Ok(application_id) => application_id,
        Err(response) => return response,
    };
    let environment_id = match resolve_environment(query.environment.as_ref()).await {
        Ok(environment_id) => environment_id,
        Err(response) => return response,
    };
    let actor = query.actor.as_deref().and_then(actor_filter);

    match api_usage::series(
        query.days,
        organization_id,
        allowed,
        query.token,
        query.client.as_deref(),
        application_id,
        environment_id,
        actor.as_deref(),
    )
    .await
    {
        Ok(points) => Json(points).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Tokens whose last 24 hours dwarf their prior week.
pub async fn api_spikes(Query(query): Query<ApiUsageQuery>) -> Response {
    let (organization_id, allowed) = match scope(query.organization.as_ref()).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };

    let application_id = match resolve_application(query.application.as_ref()).await {
        Ok(application_id) => application_id,
        Err(response) => return response,
    };
    let environment_id = match resolve_environment(query.environment.as_ref()).await {
        Ok(environment_id) => environment_id,
        Err(response) => return response,
    };
    let mut token_ids = match application_id {
        Some(application_id) => match api_usage::token_ids_for_application(application_id).await {
            Ok(ids) => Some(ids),
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        },
        None => None,
    };
    if let Some(environment_id) = environment_id {
        let environment_tokens = match api_usage::token_ids_for_environment(environment_id).await {
            Ok(ids) => ids,
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        };
        token_ids = Some(match token_ids {
            Some(existing) => existing
                .into_iter()
                .filter(|id| environment_tokens.contains(id))
                .collect(),
            None => environment_tokens,
        });
    }
    let actor = query.actor.as_deref().and_then(actor_filter);

    match api_usage::spikes().await {
        Ok(mut spikes) => {
            spikes.retain(|spike| {
                organization_id.is_none_or(|id| spike.organization_id == Some(id))
                    && allowed
                        .as_ref()
                        .is_none_or(|ids| spike.organization_id.is_some_and(|id| ids.contains(&id)))
                    && token_ids.as_ref().is_none_or(|ids| ids.contains(&spike.token_id))
                    && actor.as_deref().is_none_or(|actor| spike.actor == actor)
            });
            Json(spikes).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Download the daily API series as CSV.
pub async fn api_series_export(Query(query): Query<ApiSeriesQuery>) -> Response {
    let (organization_id, allowed) = match scope(query.organization.as_ref()).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let application_id = match resolve_application(query.application.as_ref()).await {
        Ok(application_id) => application_id,
        Err(response) => return response,
    };
    let environment_id = match resolve_environment(query.environment.as_ref()).await {
        Ok(environment_id) => environment_id,
        Err(response) => return response,
    };
    let actor = query.actor.as_deref().and_then(actor_filter);
    let points = match api_usage::series(
        query.days,
        organization_id,
        allowed,
        query.token,
        query.client.as_deref(),
        application_id,
        environment_id,
        actor.as_deref(),
    )
    .await
    {
        Ok(points) => points,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    let mut csv = String::from("date,requests\n");
    for point in &points {
        csv.push_str(&format!(
            "{},{}\n",
            &point.period_start.to_string()[..10],
            point.requests
        ));
    }
    csv_download(csv, format!("api-usage-series-{}-days.csv", query.days))
}

/// Download the current spikes as CSV.
pub async fn api_spikes_export(Query(query): Query<ApiUsageQuery>) -> Response {
    let (organization_id, allowed) = match scope(query.organization.as_ref()).await {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let spikes = match api_usage::spikes().await {
        Ok(spikes) => spikes,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let application_id = match resolve_application(query.application.as_ref()).await {
        Ok(application_id) => application_id,
        Err(response) => return response,
    };
    let environment_id = match resolve_environment(query.environment.as_ref()).await {
        Ok(environment_id) => environment_id,
        Err(response) => return response,
    };
    let mut token_ids = match application_id {
        Some(application_id) => match api_usage::token_ids_for_application(application_id).await {
            Ok(ids) => Some(ids),
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        },
        None => None,
    };
    if let Some(environment_id) = environment_id {
        let environment_tokens = match api_usage::token_ids_for_environment(environment_id).await {
            Ok(ids) => ids,
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        };
        token_ids = Some(match token_ids {
            Some(existing) => existing
                .into_iter()
                .filter(|id| environment_tokens.contains(id))
                .collect(),
            None => environment_tokens,
        });
    }
    let actor = query.actor.as_deref().and_then(actor_filter);
    let mut csv = String::from("token_id,token,actor,organization_id,requests_24h,baseline_daily,factor\n");
    for spike in spikes.into_iter().filter(|spike| {
        organization_id.is_none_or(|id| spike.organization_id == Some(id))
            && allowed
                .as_ref()
                .is_none_or(|ids| spike.organization_id.is_some_and(|id| ids.contains(&id)))
            && token_ids.as_ref().is_none_or(|ids| ids.contains(&spike.token_id))
            && actor.as_deref().is_none_or(|actor| spike.actor == actor)
    }) {
        csv.push_str(&format!(
            "{},{},{},{},{},{:.2},{:.2}\n",
            spike.token_id,
            crate::services::exports::csv_field(&spike.token_name),
            spike.actor,
            spike.organization_id.map(|id| id.to_string()).unwrap_or_default(),
            spike.requests_24h,
            spike.baseline_daily,
            spike.factor
        ));
    }
    csv_download(csv, "api-usage-spikes.csv".to_string())
}

fn csv_download(body: String, filename: String) -> Response {
    let mut response = body.into_response();
    let headers = response.headers_mut();
    headers.insert("content-type", "text/csv; charset=utf-8".parse().expect("valid header"));
    headers.insert(
        "content-disposition",
        format!("attachment; filename=\"{filename}\"")
            .parse()
            .expect("valid header"),
    );

    response
}

/// Download the per-token/client API usage report as CSV./// Download the per-token/client API usage report as CSV.
pub async fn api_export(Query(query): Query<ApiUsageQuery>) -> Response {
    let report = match api_report(&query).await {
        Ok(report) => report,
        Err(response) => return response,
    };

    let mut csv = String::from("token_id,token,actor,client,requests,share,cost_micros\n");
    for token in &report.tokens {
        for client in &token.clients {
            csv.push_str(&format!(
                "{},{},{},{},{},{:.4},{}\n",
                token.token_id,
                token.token_name,
                token.actor,
                client.client,
                client.requests,
                client.share,
                client.cost_micros
            ));
        }
    }
    csv.push_str(&format!(
        "__total__,,,,{},{:.4},{}\n",
        report.requests, 1.0, report.cost_micros
    ));

    let mut response = csv.into_response();
    let headers = response.headers_mut();
    headers.insert("content-type", "text/csv; charset=utf-8".parse().expect("valid header"));
    headers.insert(
        "content-disposition",
        format!("attachment; filename=\"api-usage-{}-days.csv\"", report.days)
            .parse()
            .expect("valid header"),
    );

    response
}

pub async fn page(Query(query): Query<UsageQuery>) -> laravel::Result<Page> {
    let report = match report(&query).await {
        Ok(report) => report,
        Err(response) => {
            return Err(laravel::abort_with(response.status(), "usage report unavailable"));
        }
    };
    let current = current(&query).await.unwrap_or_default();
    let (organization_id, allowed) = match scope(query.organization.as_ref()).await {
        Ok(scope) => scope,
        Err(response) => {
            return Err(laravel::abort_with(response.status(), "usage report unavailable"));
        }
    };
    let organizations = visible_organizations(allowed.as_ref()).await.unwrap_or_default();
    let application_id = match resolve_application(query.application.as_ref()).await {
        Ok(application_id) => application_id,
        Err(response) => {
            return Err(laravel::abort_with(response.status(), "usage report unavailable"));
        }
    };
    let visible_application_ids = crate::models::Application::query()
        .get()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|application| {
            organization_id.is_none_or(|id| application.organization_id == id)
                && allowed
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&application.organization_id))
        })
        .map(|application| application.id)
        .collect::<std::collections::BTreeSet<_>>();
    let environments = crate::models::Environment::query()
        .order_by(crate::models::Environment::slug.asc())
        .get()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|environment| {
            visible_application_ids.contains(&environment.application_id)
                && application_id.is_none_or(|id| environment.application_id == id)
        })
        .map(|environment| serde_json::json!({ "slug": environment.slug, "name": environment.name }))
        .collect::<Vec<_>>();
    let environment_id = match resolve_environment(query.environment.as_ref()).await {
        Ok(environment_id) => environment_id,
        Err(response) => {
            return Err(laravel::abort_with(response.status(), "usage report unavailable"));
        }
    };
    let actor = query.actor.as_deref().and_then(actor_filter);
    let applications = crate::models::Application::query()
        .order_by(crate::models::Application::name.asc())
        .get()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|application| {
            organization_id.is_none_or(|id| application.organization_id == id)
                && allowed
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&application.organization_id))
        })
        .map(|application| serde_json::json!({ "slug": application.slug, "name": application.name }))
        .collect::<Vec<_>>();
    let series = api_usage::series(
        query.days,
        organization_id,
        allowed.clone(),
        None,
        None,
        application_id,
        environment_id,
        actor.as_deref(),
    )
    .await
    .unwrap_or_default();
    let api = api_usage::report(
        query.days,
        organization_id,
        allowed.clone(),
        application_id,
        environment_id,
        actor.as_deref(),
    )
    .await
    .unwrap_or(api_usage::ApiUsageReport {
        days: query.days,
        requests: 0,
        tokens_used: 0,
        price_micros_per_1k_requests: api_usage::price_micros_per_1k_requests(),
        cost_micros: 0,
        tokens: Vec::new(),
        clients: Vec::new(),
    });
    let environment_usage =
        usage::environment_report(query.days, organization_id, allowed, application_id, environment_id)
            .await
            .unwrap_or_else(|_| usage::empty_environment_report(query.days));

    Ok(inertia::render(
        "Usage",
        props! {
            report => report,
            current => current,
            api => api,
            environment_usage => environment_usage,
            series => series,
            organizations => organizations,
            organization => query.organization,
            applications => applications,
            application => query.application,
            environments => environments,
            environment => query.environment,
            actor => query.actor,
            days => query.days
        },
    ))
}

pub async fn alerts() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::services::usage::send_alerts().await {
        Ok(sent) => {
            crate::services::audit::record(
                "usage.alerts_sent",
                "usage",
                "alerts",
                serde_json::json!({ "sent": sent }),
            )
            .await;

            Json(serde_json::json!({ "sent": sent })).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn digest() -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::services::usage::send_digests().await {
        Ok(sent) => {
            crate::services::audit::record(
                "usage.digest_sent",
                "usage",
                "digest",
                serde_json::json!({ "sent": sent }),
            )
            .await;

            Json(serde_json::json!({ "sent": sent })).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}
