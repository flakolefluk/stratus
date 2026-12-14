//! Cross-application notification delivery inspection.

use laravel::prelude::*;

use crate::models::NotificationDelivery;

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

/// Recent webhook deliveries across applications (platform admin only).
pub async fn index_json(Query(query): Query<DeliveryQuery>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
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
