use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::services::access::{self, Permission};
use crate::services::usage;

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

pub async fn page(Query(query): Query<UsageQuery>) -> laravel::Result<Page> {
    let report = match report(&query).await {
        Ok(report) => report,
        Err(response) => {
            return Err(laravel::abort_with(response.status(), "usage report unavailable"));
        }
    };
    let current = current(&query).await.unwrap_or_default();

    Ok(inertia::render(
        "Usage",
        props! { report => report, current => current, days => query.days },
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
