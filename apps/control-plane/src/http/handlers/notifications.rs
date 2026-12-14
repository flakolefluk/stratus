//! Cross-application notification delivery inspection.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::models::{Application, NotificationDelivery};
use crate::services::access;

#[laravel::query]
pub struct DeliveryQuery {
    #[default = 50]
    #[validate(min_value(1), max_value(500))]
    limit: u32,
    #[validate(max_length(64))]
    status: Option<String>,
    #[validate(max_length(255))]
    application: Option<String>,
    #[validate(max_length(255))]
    event: Option<String>,
}

#[laravel::query]
pub struct DeliveryPageQuery {
    #[default = 50]
    #[validate(min_value(1), max_value(500))]
    limit: u32,
    #[default = 0]
    #[validate(min_value(0), max_value(1_000_000))]
    offset: u32,
    #[validate(max_length(64))]
    status: Option<String>,
    #[validate(max_length(255))]
    application: Option<String>,
    #[validate(max_length(255))]
    event: Option<String>,
    #[validate(min_value(0), max_value(3650))]
    days: Option<u32>,
}

/// Recent webhook deliveries across applications (platform admin only).
pub async fn index_json(Query(query): Query<DeliveryQuery>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    let mut deliveries = NotificationDelivery::query().order_by(NotificationDelivery::id.desc());
    if let Some(status) = query.status.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        deliveries = deliveries.filter(NotificationDelivery::status.eq(status.to_string()));
    }
    if let Some(application) = query
        .application
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        deliveries = deliveries.filter(NotificationDelivery::application.eq(application.to_string()));
    }
    if let Some(event) = query.event.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        deliveries = match event.strip_suffix('*') {
            Some(prefix) => deliveries.filter(NotificationDelivery::event.like(format!("{prefix}%"))),
            None => deliveries.filter(NotificationDelivery::event.eq(event.to_string())),
        };
    }

    match deliveries.limit(query.limit as u64).get().await {
        Ok(rows) => Json(rows).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

/// Dashboard view of deliveries across every application, with retry forms.
pub async fn page(Query(query): Query<DeliveryPageQuery>) -> laravel::Result<Page> {
    if let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }

    let mut deliveries = NotificationDelivery::query()
        .order_by(NotificationDelivery::id.desc())
        .limit(u64::from(query.limit))
        .offset(u64::from(query.offset));
    let mut total = NotificationDelivery::query();

    if let Some(status) = query.status.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        deliveries = deliveries.filter(NotificationDelivery::status.eq(status.to_string()));
        total = total.filter(NotificationDelivery::status.eq(status.to_string()));
    }
    if let Some(application) = query
        .application
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        deliveries = deliveries.filter(NotificationDelivery::application.eq(application.to_string()));
        total = total.filter(NotificationDelivery::application.eq(application.to_string()));
    }
    if let Some(event) = query.event.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        match event.strip_suffix('*') {
            Some(prefix) => {
                deliveries = deliveries.filter(NotificationDelivery::event.like(format!("{prefix}%")));
                total = total.filter(NotificationDelivery::event.like(format!("{prefix}%")));
            }
            None => {
                deliveries = deliveries.filter(NotificationDelivery::event.eq(event.to_string()));
                total = total.filter(NotificationDelivery::event.eq(event.to_string()));
            }
        }
    }
    if let Some(days) = query.days.filter(|days| *days > 0) {
        let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(days).days()).into();
        deliveries = deliveries.filter(NotificationDelivery::created_at.ge(cutoff));
        total = total.filter(NotificationDelivery::created_at.ge(cutoff));
    }

    let deliveries = deliveries.get().await?;
    let total = total.count().await?;
    let applications = Application::query()
        .order_by(Application::name.asc())
        .get()
        .await?
        .into_iter()
        .map(|application| serde_json::json!({ "slug": application.slug, "name": application.name }))
        .collect::<Vec<_>>();

    Ok(inertia::render(
        "Notifications/Index",
        props! {
            deliveries => deliveries,
            total => total,
            limit => query.limit,
            offset => query.offset,
            status => query.status,
            application => query.application,
            event => query.event,
            days => query.days,
            applications => applications
        },
    ))
}
