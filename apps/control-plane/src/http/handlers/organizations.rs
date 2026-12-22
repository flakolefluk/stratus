use std::collections::BTreeMap;

use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::Sometimes;

use crate::http::handlers::pagination::PageQuery;
use crate::models::{Application, Deployment, Environment, Organization, Preview};
use crate::services::applications;
use crate::services::resources::ResourceTarget;
use crate::services::secrets::{self, EnvironmentSecrets};

/// Webhook destinations must be absolute HTTP(S) URLs; everything else is a
/// typo or an unsupported transport.
pub(crate) fn valid_webhook_url(url: &str) -> bool {
    let url = url.trim();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or("");

    !rest.is_empty() && !rest.starts_with('/') && !rest.contains(char::is_whitespace)
}

#[laravel::input]
#[validate(anyone)]
pub struct OrganizationSecrets {
    secrets: BTreeMap<String, String>,
}

#[derive(serde::Deserialize)]
pub struct KeyParams {
    key: String,
}

fn org_secret_response(organization: &Organization, keys: Vec<String>) -> Response {
    Json(serde_json::json!({
        "organization": organization.slug,
        "keys": keys,
    }))
    .into_response()
}

/// Shared variable names every environment in the organization receives.
pub async fn index_secrets(organization: Organization) -> Response {
    if let Err(response) = crate::services::access::authorize_permission(
        organization.id,
        crate::services::access::Permission::SecretsManage,
    )
    .await
    {
        return response;
    }

    let store = match EnvironmentSecrets::connect(namespace()).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let name = secrets::org_secret_name(&organization.slug);

    match store.keys_named(&name).await {
        Ok(keys) => org_secret_response(&organization, keys),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn update_secrets(organization: Organization, Valid(form): Valid<OrganizationSecrets>) -> Response {
    if let Err(response) = crate::services::access::authorize_permission(
        organization.id,
        crate::services::access::Permission::SecretsManage,
    )
    .await
    {
        return response;
    }

    if let Some((key, reason)) = form
        .secrets
        .keys()
        .find_map(|key| crate::services::environments::invalid_variable_key(key).map(|reason| (key, reason)))
    {
        return (StatusCode::UNPROCESSABLE_ENTITY, format!("`{key}`: {reason}")).into_response();
    }

    let store = match EnvironmentSecrets::connect(namespace()).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let name = secrets::org_secret_name(&organization.slug);

    if let Err(error) = store.apply_named(&name, &form.secrets).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }
    if let Err(error) = secrets::replicate_org_secret(&organization).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    crate::services::audit::record(
        "organization.secrets_updated",
        "organization",
        &organization.slug,
        serde_json::json!({ "keys": form.secrets.keys().collect::<Vec<_>>() }),
    )
    .await;

    match store.keys_named(&name).await {
        Ok(keys) => org_secret_response(&organization, keys),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn destroy_secret(organization: Organization, Params(params): Params<KeyParams>) -> Response {
    if let Err(response) = crate::services::access::authorize_permission(
        organization.id,
        crate::services::access::Permission::SecretsManage,
    )
    .await
    {
        return response;
    }

    if let Some(reason) = crate::services::environments::invalid_variable_key(&params.key) {
        return (StatusCode::UNPROCESSABLE_ENTITY, reason).into_response();
    }

    let store = match EnvironmentSecrets::connect(namespace()).await {
        Ok(store) => store,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let name = secrets::org_secret_name(&organization.slug);

    if let Err(error) = store.remove_named(&name, &params.key).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }
    if let Err(error) = secrets::replicate_org_secret(&organization).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    crate::services::audit::record(
        "organization.secret_removed",
        "organization",
        &organization.slug,
        serde_json::json!({ "key": params.key }),
    )
    .await;

    match store.keys_named(&name).await {
        Ok(keys) => org_secret_response(&organization, keys),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct StoreOrganization {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, max_length(120))]
    slug: String,
    #[validate(min_value(0))]
    max_applications: Option<i32>,
    #[validate(min_value(0))]
    max_environments: Option<i32>,
    #[validate(min_value(0))]
    max_databases: Option<i32>,
    #[validate(min_value(0))]
    max_caches: Option<i32>,
    #[validate(min_value(0))]
    max_queues: Option<i32>,
    #[validate(min_value(0))]
    max_previews: Option<i32>,
    #[validate(min_value(0))]
    max_compute_seconds: Option<i64>,
    #[validate(min_value(0))]
    max_database_gib_seconds: Option<i64>,
    #[validate(min_value(0))]
    max_cache_mib_seconds: Option<i64>,
    #[validate(min_value(0))]
    max_queue_worker_seconds: Option<i64>,
    #[validate(max_length(2048))]
    notification_url: Option<String>,
    #[validate(max_length(255))]
    notification_email: Option<String>,
    #[validate(min_value(0), max_value(100))]
    usage_alert_threshold: Option<i32>,
    #[validate(max_length(63))]
    export_bucket: Option<String>,
    /// Named retention tier (`standard`, `extended`, or `compliance`).
    #[validate(max_length(32))]
    retention_tier: Option<String>,
    #[validate(min_value(1))]
    audit_retention_days: Option<i32>,
    #[validate(min_value(1))]
    usage_retention_days: Option<i32>,
    #[validate(max_length(4096))]
    api_ip_allowlist: Option<String>,
    /// API requests allowed per rolling 30-day window; omit for unlimited.
    #[validate(min_value(1))]
    api_request_budget: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateOrganization {
    #[validate(max_length(255))]
    name: Option<String>,
    #[validate(max_length(120))]
    slug: Option<String>,
    max_applications: Sometimes<Option<i32>>,
    max_environments: Sometimes<Option<i32>>,
    max_databases: Sometimes<Option<i32>>,
    max_caches: Sometimes<Option<i32>>,
    max_queues: Sometimes<Option<i32>>,
    max_previews: Sometimes<Option<i32>>,
    max_compute_seconds: Sometimes<Option<i64>>,
    max_database_gib_seconds: Sometimes<Option<i64>>,
    max_cache_mib_seconds: Sometimes<Option<i64>>,
    max_queue_worker_seconds: Sometimes<Option<i64>>,
    #[validate(max_length(2048))]
    notification_url: Sometimes<Option<String>>,
    #[validate(max_length(255))]
    notification_email: Sometimes<Option<String>>,
    /// HMAC secret for this organization's webhooks; empty clears it.
    #[validate(max_length(255))]
    webhook_secret: Sometimes<Option<String>>,
    #[validate(min_value(0), max_value(100))]
    usage_alert_threshold: Sometimes<i32>,
    #[validate(max_length(63))]
    export_bucket: Sometimes<Option<String>>,
    audit_retention_days: Sometimes<Option<i32>>,
    #[validate(max_length(32))]
    retention_tier: Sometimes<Option<String>>,
    usage_retention_days: Sometimes<Option<i32>>,
    #[validate(max_length(4096))]
    api_ip_allowlist: Sometimes<Option<String>>,
    /// API requests allowed per rolling 30-day window; null clears the limit.
    #[validate(min_value(1))]
    api_request_budget: Sometimes<Option<i64>>,
}

/// Send a sample event to the organization webhook and report the result.
pub async fn webhook_test(organization: Organization) -> Response {
    if let Err(response) = crate::services::access::authorize_permission(
        organization.id,
        crate::services::access::Permission::OrganizationManage,
    )
    .await
    {
        return response;
    }
    let Some(url) = organization
        .notification_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    else {
        return (StatusCode::UNPROCESSABLE_ENTITY, "set notification_url first").into_response();
    };

    let payload = serde_json::json!({
        "event": "organization.test",
        "organization": { "id": organization.id, "slug": organization.slug },
        "message": "Stratus webhook test",
    });
    let delivery = crate::services::notifications::application_event(
        url,
        crate::services::approvals::organization_webhook_secret(&organization).as_deref(),
        &organization.slug,
        "organization.test",
        payload,
    )
    .await;

    let result = match delivery {
        Some(delivery) => serde_json::json!({
            "delivered": delivery.status == "delivered",
            "status": delivery.response_code,
            "attempts": delivery.attempts,
            "delivery_id": delivery.id,
            "error": delivery.error,
        }),
        None => serde_json::json!({ "delivered": false, "error": "delivery was not recorded" }),
    };
    crate::services::audit::record(
        "organization.webhook_test",
        "organization",
        &organization.slug,
        result.clone(),
    )
    .await;

    Json(result).into_response()
}

/// Download the caller's visible organizations as CSV./// Download the caller's visible organizations as CSV.
pub async fn export_organizations() -> Response {
    let allowed = match crate::services::access::member_organization_ids().await {
        Ok(allowed) => allowed,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let organizations = match Organization::query().order_by(Organization::name.asc()).get().await {
        Ok(organizations) => organizations,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut csv = String::from("name,slug,audit_retention_days,created_at\n");
    for organization in organizations {
        if let Some(allowed) = &allowed
            && !allowed.contains(&organization.id)
        {
            continue;
        }
        csv.push_str(&format!(
            "{},{},{},{}\n",
            crate::services::exports::csv_field(&organization.name),
            crate::services::exports::csv_field(&organization.slug),
            organization
                .audit_retention_days
                .map(|days| days.to_string())
                .unwrap_or_default(),
            crate::services::exports::csv_field(&organization.created_at.to_string()),
        ));
    }

    crate::services::exports::csv_download(csv, "organizations.csv")
}

pub async fn index_json(Query(page): Query<PageQuery>) -> laravel::Result<Json<Vec<Organization>>> {
    let allowed = crate::services::access::member_organization_ids()
        .await
        .map_err(|error| laravel::abort_with(StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    let organizations = Organization::query()
        .order_by(Organization::name.asc())
        .limit(page.limit())
        .offset(page.offset())
        .get()
        .await?;
    let organizations = organizations
        .into_iter()
        .filter(|organization| {
            allowed
                .as_ref()
                .is_none_or(|allowed| allowed.contains(&organization.id))
        })
        .collect::<Vec<_>>();

    Ok(Json(organizations))
}

pub async fn show_json(organization: Organization) -> Response {
    if let Err(response) = crate::services::access::require_membership(organization.id).await {
        return response;
    }
    Json(organization).into_response()
}

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

pub async fn overview(organization: Organization, Query(page): Query<PageQuery>) -> Response {
    if let Err(response) = crate::services::access::require_membership(organization.id).await {
        return response;
    }
    let applications = match Application::query()
        .filter(Application::organization_id.eq(organization.id))
        .order_by(Application::name.asc())
        .limit(page.limit())
        .offset(page.offset())
        .get()
        .await
    {
        Ok(applications) => applications,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut application_ids = Vec::new();
    let mut application_summaries = Vec::new();
    let mut environments_total = 0;
    let mut previews_total = 0;
    let mut environment_ids = Vec::new();

    for application in &applications {
        let environments = match Environment::query()
            .filter(Environment::application_id.eq(application.id))
            .get()
            .await
        {
            Ok(environments) => environments,
            Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        };
        let previews = match Preview::query()
            .filter(Preview::application_id.eq(application.id))
            .count()
            .await
        {
            Ok(previews) => previews,
            Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        };

        environments_total += environments.len();
        previews_total += previews;
        environment_ids.extend(environments.iter().map(|environment| environment.id));
        application_ids.push(application.id);
        application_summaries.push(serde_json::json!({
            "slug": application.slug,
            "name": application.name,
            "environments": environments.len(),
            "previews": previews,
        }));
    }

    let deployments = match Deployment::query().get().await {
        Ok(deployments) => deployments
            .into_iter()
            .filter(|deployment| environment_ids.contains(&deployment.environment_id))
            .collect::<Vec<_>>(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let (mut databases, mut caches, mut queues) = (0, 0, 0);

    if let Ok(resources) = ResourceTarget::connect(namespace()).await {
        for application in &applications {
            databases += resources
                .list("Database", "databases", &application.slug)
                .await
                .map(|items| items.len())
                .unwrap_or(0);
            caches += resources
                .list("Cache", "caches", &application.slug)
                .await
                .map(|items| items.len())
                .unwrap_or(0);
            queues += resources
                .list("Queue", "queues", &application.slug)
                .await
                .map(|items| items.len())
                .unwrap_or(0);
        }
    }

    let usage = crate::services::quotas::usage_summary(organization.id)
        .await
        .unwrap_or_default();

    Json(serde_json::json!({
        "usage": usage,
        "organization": {
            "slug": organization.slug,
            "name": organization.name,
        },
        "applications": application_summaries,
        "totals": {
            "applications": application_ids.len(),
            "environments": environments_total,
            "previews": previews_total,
            "deployments": deployments.len(),
            "databases": databases,
            "caches": caches,
            "queues": queues,
        },
    }))
    .into_response()
}

pub async fn store(Valid(form): Valid<StoreOrganization>) -> Response {
    let conflict = Organization::query()
        .filter(Organization::slug.eq(form.slug.clone()))
        .first()
        .await;

    match conflict {
        Ok(Some(_)) => return (StatusCode::CONFLICT, "organization slug is already used").into_response(),
        Ok(None) => {}
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }

    if let Some(url) = form.notification_url.as_deref()
        && !valid_webhook_url(url)
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "notification_url must be an http(s) URL",
        )
            .into_response();
    }
    let retention_tier = match form
        .retention_tier
        .as_deref()
        .map(str::trim)
        .filter(|tier| !tier.is_empty())
    {
        Some(tier) if crate::services::retention::valid_tier(tier) => Some(tier.to_ascii_lowercase()),
        Some(tier) => {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("unknown retention tier `{tier}`; use standard, extended, or compliance"),
            )
                .into_response();
        }
        None => None,
    };
    if let Some(days) = form.audit_retention_days
        && (days < 1 || days > crate::services::retention::platform_audit_max_days() as i32)
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            format!(
                "audit retention must be 1-{} days",
                crate::services::retention::platform_audit_max_days()
            ),
        )
            .into_response();
    }
    if let Some(days) = form.usage_retention_days
        && (days < 1 || days > crate::services::retention::platform_usage_max_days() as i32)
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            format!(
                "usage retention must be 1-{} days",
                crate::services::retention::platform_usage_max_days()
            ),
        )
            .into_response();
    }

    match create!(Organization {
        name: form.name,
        slug: form.slug,
        max_applications: form.max_applications,
        max_environments: form.max_environments,
        max_databases: form.max_databases,
        max_caches: form.max_caches,
        max_queues: form.max_queues,
        max_previews: form.max_previews,
        max_compute_seconds: form.max_compute_seconds,
        max_database_gib_seconds: form.max_database_gib_seconds,
        max_cache_mib_seconds: form.max_cache_mib_seconds,
        max_queue_worker_seconds: form.max_queue_worker_seconds,
        notification_url: form.notification_url,
        notification_email: form.notification_email,
        usage_alert_threshold: form.usage_alert_threshold.unwrap_or(80),
        export_bucket: form
            .export_bucket
            .map(|bucket| bucket.trim().to_string())
            .filter(|bucket| !bucket.is_empty()),
        retention_tier,
        audit_retention_days: form.audit_retention_days,
        usage_retention_days: form.usage_retention_days,
        api_ip_allowlist: form
            .api_ip_allowlist
            .map(|list| list.trim().to_string())
            .filter(|list| !list.is_empty()),
        api_request_budget: form.api_request_budget,
        api_requests_used: Some(0),
        api_requests_window_started_at: None,
        api_requests_alerted_at: None,
    })
    .await
    {
        Ok(organization) => Json(organization).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

pub async fn update(mut organization: Organization, Valid(form): Valid<UpdateOrganization>) -> Response {
    if let Err(response) = crate::services::access::authorize_permission(
        organization.id,
        crate::services::access::Permission::OrganizationManage,
    )
    .await
    {
        return response;
    }
    if let Some(name) = form.name
        && let Err(error) = update!(organization { name: name }).await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    if let Some(slug) = form.slug {
        let conflict = Organization::query()
            .filter(Organization::slug.eq(slug.clone()))
            .filter(Organization::id.ne(organization.id))
            .first()
            .await;

        match conflict {
            Ok(Some(_)) => return (StatusCode::CONFLICT, "organization slug is already used").into_response(),
            Ok(None) => {}
            Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        }

        if let Err(error) = update!(organization { slug: slug }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    macro_rules! set_limit {
        ($field:ident, $value:expr) => {
            if let Sometimes::Present(limit) = $value {
                if let Err(error) = update!(organization { $field: limit }).await {
                    return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
                }
            }
        };
    }

    set_limit!(max_applications, form.max_applications);
    set_limit!(max_environments, form.max_environments);
    set_limit!(max_databases, form.max_databases);
    set_limit!(max_caches, form.max_caches);
    set_limit!(max_queues, form.max_queues);
    set_limit!(max_previews, form.max_previews);
    set_limit!(max_compute_seconds, form.max_compute_seconds);
    set_limit!(max_database_gib_seconds, form.max_database_gib_seconds);
    set_limit!(max_cache_mib_seconds, form.max_cache_mib_seconds);
    set_limit!(max_queue_worker_seconds, form.max_queue_worker_seconds);
    if let Sometimes::Present(Some(days)) = &form.audit_retention_days
        && (*days < 1 || *days > crate::services::retention::platform_audit_max_days() as i32)
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            format!(
                "audit retention must be 1-{} days",
                crate::services::retention::platform_audit_max_days()
            ),
        )
            .into_response();
    }
    if let Sometimes::Present(Some(days)) = &form.usage_retention_days
        && (*days < 1 || *days > crate::services::retention::platform_usage_max_days() as i32)
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            format!(
                "usage retention must be 1-{} days",
                crate::services::retention::platform_usage_max_days()
            ),
        )
            .into_response();
    }
    if let Sometimes::Present(tier) = &form.retention_tier {
        let normalized = match tier.as_deref().map(str::trim).filter(|tier| !tier.is_empty()) {
            Some(tier) if crate::services::retention::valid_tier(tier) => Some(tier.to_ascii_lowercase()),
            Some(tier) => {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!("unknown retention tier `{tier}`; use standard, extended, or compliance"),
                )
                    .into_response();
            }
            None => None,
        };
        if let Err(error) = update!(organization {
            retention_tier: normalized
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }
    set_limit!(audit_retention_days, form.audit_retention_days);
    set_limit!(usage_retention_days, form.usage_retention_days);

    if let Sometimes::Present(limit) = form.api_request_budget {
        // A new limit starts a fresh window so an exhausted budget can recover.
        if let Err(error) = update!(organization {
            api_request_budget: limit,
            api_requests_used: Some(0),
            api_requests_window_started_at: None,
            api_requests_alerted_at: None
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(list) = form.api_ip_allowlist {
        let list = list.map(|list| list.trim().to_string()).filter(|list| !list.is_empty());
        if let Some(invalid) = list.as_deref().and_then(crate::services::ip_allowlist::invalid_entry) {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("{invalid} is not an IP address or CIDR block"),
            )
                .into_response();
        }
        if let Err(error) = update!(organization { api_ip_allowlist: list }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(url) = form.notification_url {
        let url = url.map(|url| url.trim().to_string()).filter(|url| !url.is_empty());
        if let Some(url) = url.as_deref()
            && !valid_webhook_url(url)
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                "notification_url must be an http(s) URL",
            )
                .into_response();
        }
        if let Err(error) = update!(organization { notification_url: url }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(secret) = form.webhook_secret {
        let secret = secret
            .map(|secret| secret.trim().to_string())
            .filter(|secret| !secret.is_empty())
            .map(|secret| stratus_secrets::seal(&secret));
        if let Err(error) = update!(organization { webhook_secret: secret }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
        crate::services::audit::record(
            "organization.webhook_secret_updated",
            "organization",
            &organization.slug,
            serde_json::json!({ "set": organization.webhook_secret.is_some() }),
        )
        .await;
    }

    if let Sometimes::Present(email) = form.notification_email {
        let email = email
            .map(|email| email.trim().to_string())
            .filter(|email| !email.is_empty());
        if let Err(error) = update!(organization {
            notification_email: email
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(threshold) = form.usage_alert_threshold {
        let threshold = threshold.clamp(0, 100);
        if let Err(error) = update!(organization {
            usage_alert_threshold: threshold
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    if let Sometimes::Present(bucket) = form.export_bucket {
        let bucket = bucket
            .map(|bucket| bucket.trim().to_string())
            .filter(|bucket| !bucket.is_empty());
        if let Err(error) = update!(organization { export_bucket: bucket }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    }

    Json(organization).into_response()
}

#[laravel::query]
pub struct DeleteOrganization {
    #[default = false]
    force: bool,
}

pub async fn destroy(organization: Organization, Query(query): Query<DeleteOrganization>) -> Response {
    if let Err(response) =
        crate::services::access::authorize(organization.id, crate::services::access::Role::Owner).await
    {
        return response;
    }

    let applications = match Application::query()
        .filter(Application::organization_id.eq(organization.id))
        .get()
        .await
    {
        Ok(applications) => applications,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    if !applications.is_empty() && !query.force {
        return (
            StatusCode::CONFLICT,
            format!(
                "organization still has {} application(s); pass force=true to delete them",
                applications.len()
            ),
        )
            .into_response();
    }

    let cascaded_applications = applications.len();
    for application in applications {
        if let Err(error) = applications::delete_cascade(application).await {
            return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
        }
    }

    if let Ok(store) = EnvironmentSecrets::connect(namespace()).await {
        let name = secrets::org_secret_name(&organization.slug);
        let _ = store.delete_named(&name).await;
    }

    let slug = organization.slug.clone();
    match organization.delete().await {
        Ok(()) => {
            crate::services::audit::record(
                "organization.deleted",
                "organization",
                &slug,
                serde_json::json!({
                    "force": query.force,
                    "cascaded_applications": cascaded_applications,
                }),
            )
            .await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}
