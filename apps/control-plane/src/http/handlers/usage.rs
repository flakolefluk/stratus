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
}

async fn report(query: &UsageQuery) -> Result<usage::UsageReport, Response> {
    let allowed = access::permitted_organization_ids(Permission::BillingRead)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;

    let organization_id = match &query.organization {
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

    usage::report(query.days, organization_id, allowed)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())
}

async fn current(query: &UsageQuery) -> Result<Vec<usage::CurrentUsage>, Response> {
    let allowed = access::permitted_organization_ids(Permission::BillingRead)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;
    let organization_id = match &query.organization {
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
pub struct ApiUsageQuery {
    #[default = 30]
    #[validate(min_value(1), max_value(365))]
    days: u32,
    #[validate(max_length(120))]
    organization: Option<String>,
}

async fn api_report(query: &ApiUsageQuery) -> Result<api_usage::ApiUsageReport, Response> {
    let allowed = access::permitted_organization_ids(Permission::BillingRead)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;

    let organization_id = match &query.organization {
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

    api_usage::report(query.days, organization_id, allowed)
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

/// Tokens whose last 24 hours dwarf their prior week.
pub async fn api_spikes(Query(query): Query<ApiUsageQuery>) -> Response {
    let allowed = match access::permitted_organization_ids(Permission::BillingRead).await {
        Ok(allowed) => allowed,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let organization_id = match &query.organization {
        Some(slug) => {
            let organization = match usage::organization_for(slug).await {
                Ok(Some(organization)) => organization,
                Ok(None) => return (StatusCode::NOT_FOUND, "organization not found").into_response(),
                Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error).into_response(),
            };
            if let Some(allowed) = &allowed
                && !allowed.contains(&organization.id)
            {
                return (
                    StatusCode::FORBIDDEN,
                    "requires the billing:read permission in this organization",
                )
                    .into_response();
            }
            Some(organization.id)
        }
        None => None,
    };

    match api_usage::spikes().await {
        Ok(mut spikes) => {
            spikes.retain(|spike| {
                organization_id.is_none_or(|id| spike.organization_id == Some(id))
                    && allowed
                        .as_ref()
                        .is_none_or(|ids| spike.organization_id.is_some_and(|id| ids.contains(&id)))
            });
            Json(spikes).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Download the per-token/client API usage report as CSV.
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
    let api = api_usage::report(query.days, None, None)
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

    Ok(inertia::render(
        "Usage",
        props! { report => report, current => current, api => api, days => query.days },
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
