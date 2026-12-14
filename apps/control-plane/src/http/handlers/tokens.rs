use std::collections::BTreeMap;

use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use crate::models::{ApiToken, ApiUsageRecord, Organization, User};
use crate::services::access;
use crate::services::{audit, tokens};

#[laravel::input]
#[validate(anyone)]
pub struct CreateToken {
    #[validate(required, max_length(100))]
    name: String,
    scopes: Option<Vec<String>>,
    #[validate(min_value(0), max_value(3650))]
    expires_in_days: Option<u32>,
    /// Bind the token to a user by id or email.
    #[validate(max_length(255))]
    user: Option<String>,
    /// Restrict the token to one application (slug).
    #[validate(max_length(255))]
    application: Option<String>,
    /// Restrict the token to one environment (slug).
    #[validate(max_length(255))]
    environment: Option<String>,
    /// Restrict the token to one organization (slug).
    #[validate(max_length(255))]
    organization: Option<String>,
    /// Who the credential acts for: `human` (default) or `agent`. Agent tokens
    /// must confirm destructive requests.
    actor: Option<String>,
    /// Lifetime request budget. Omit for unlimited.
    #[validate(min_value(1), max_value(100_000_000))]
    budget_requests: Option<i64>,
    /// Destructive actions need an approved request instead of `confirm`.
    require_approval: Option<bool>,
    /// Comma-separated clients allowed to use the token (`stratus-cli/*`).
    #[validate(max_length(255))]
    allowed_clients: Option<String>,
    /// Comma-separated IP addresses/CIDRs allowed to use the token.
    #[validate(max_length(512))]
    allowed_ips: Option<String>,
    /// Per-token requests per minute; omit for the platform default.
    #[validate(min_value(1), max_value(1_000_000))]
    rate_limit_override: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateToken {
    #[validate(max_length(100))]
    name: Option<String>,
    scopes: Option<Vec<String>>,
    #[validate(min_value(1), max_value(100_000_000))]
    budget_requests: Sometimes<Option<i64>>,
    require_approval: Option<bool>,
    #[validate(max_length(255))]
    allowed_clients: Sometimes<Option<String>>,
    #[validate(max_length(512))]
    allowed_ips: Sometimes<Option<String>>,
    #[validate(min_value(1), max_value(1_000_000))]
    rate_limit_override: Sometimes<Option<i64>>,
    #[validate(min_value(0), max_value(3650))]
    expires_in_days: Sometimes<Option<u32>>,
}

/// Change a token's policy without rotating its secret. Actor and scope
/// bindings are deliberately immutable: mint a new token for those.
pub async fn update(mut token: ApiToken, Valid(form): Valid<UpdateToken>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    let mut changed: Vec<&str> = Vec::new();
    if let Some(name) = form
        .name
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
    {
        if let Err(error) = update!(token { name }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
        changed.push("name");
    }
    if let Some(scopes) = form.scopes {
        let scopes = match tokens::normalize_scopes(&scopes) {
            Ok(scopes) => scopes,
            Err(error) => return (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
        };
        if let Err(error) = update!(token { scopes }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
        changed.push("scopes");
    }
    if let Sometimes::Present(budget) = form.budget_requests {
        if let Err(error) = update!(token {
            budget_requests: budget,
            budget_used: Some(0)
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
        changed.push("budget_requests");
    }
    if let Some(require_approval) = form.require_approval {
        if let Err(error) = update!(token { require_approval }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
        changed.push("require_approval");
    }
    if let Sometimes::Present(allowed_clients) = form.allowed_clients {
        let allowed_clients = allowed_clients
            .map(|clients| clients.trim().to_string())
            .filter(|clients| !clients.is_empty());
        if let Err(error) = update!(token { allowed_clients }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
        changed.push("allowed_clients");
    }
    if let Sometimes::Present(ips) = form.allowed_ips {
        let ips = ips.map(|ips| ips.trim().to_string()).filter(|ips| !ips.is_empty());
        if let Some(ips) = ips.as_deref()
            && let Some(invalid) = crate::services::ip_allowlist::invalid_entry(ips)
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("{invalid} is not an IP address or CIDR block"),
            )
                .into_response();
        }
        if let Err(error) = update!(token { allowed_ips: ips }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
        changed.push("allowed_ips");
    }
    if let Sometimes::Present(rate_limit) = form.rate_limit_override {
        if let Err(error) = update!(token {
            rate_limit_per_minute: rate_limit
        })
        .await
        {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
        changed.push("rate_limit_override");
    }
    if let Sometimes::Present(days) = form.expires_in_days {
        let expires_at: Option<laravel::time::Timestamp> =
            days.map(|days| laravel::now().plus(i64::from(days).days()).into());
        if let Err(error) = update!(token { expires_at }).await {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
        changed.push("expires_at");
    }

    audit::record(
        "token.updated",
        "api_token",
        &token.id.to_string(),
        json!({ "changed": changed, "scopes": token.scopes }),
    )
    .await;

    Json(json!({
        "id": token.id,
        "name": token.name,
        "scopes": token.scopes,
        "actor": token.actor,
        "budget_requests": token.budget_requests,
        "budget_used": token.budget_used.unwrap_or(0),
        "require_approval": token.require_approval,
        "allowed_clients": token.allowed_clients,
        "allowed_ips": token.allowed_ips,
        "rate_limit_override": token.rate_limit_per_minute,
        "expires_at": token.expires_at,
        "changed": changed,
    }))
    .into_response()
}

async fn issue_token(form: CreateToken) -> laravel::Result<Value> {
    // An agent cannot mint a human credential for itself: that would let it
    // step around the destructive gate it is meant to answer to.
    let actor = if crate::services::effects::actor_is_agent() {
        "agent".to_string()
    } else {
        match form.actor.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
            None => "human".to_string(),
            Some(value) => match value.to_ascii_lowercase().as_str() {
                "human" => "human".to_string(),
                "agent" => "agent".to_string(),
                _ => {
                    return Err(laravel::abort_with(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "actor must be `human` or `agent`",
                    ));
                }
            },
        }
    };
    let scopes = tokens::normalize_scopes(&form.scopes.unwrap_or_default())
        .map_err(|error| laravel::abort_with(StatusCode::UNPROCESSABLE_ENTITY, error))?;
    let expires_at = form
        .expires_in_days
        .map(|days| laravel::now().plus(i64::from(days).days()));
    let user_id = match &form.user {
        Some(reference) => match crate::http::handlers::users::resolve_user(reference).await? {
            Some(user) => Some(user.id),
            None => {
                return Err(laravel::abort_with(StatusCode::UNPROCESSABLE_ENTITY, "unknown user"));
            }
        },
        None => None,
    };
    let environment = match form
        .environment
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(slug) => match crate::models::Environment::query()
            .filter(crate::models::Environment::slug.eq(slug.to_string()))
            .first()
            .await?
        {
            Some(environment) => Some(environment),
            None => {
                return Err(laravel::abort_with(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "unknown environment",
                ));
            }
        },
        None => None,
    };
    let organization = match form
        .organization
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(slug) => match Organization::query()
            .filter(Organization::slug.eq(slug.to_string()))
            .first()
            .await?
        {
            Some(organization) => Some(organization),
            None => {
                return Err(laravel::abort_with(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "unknown organization",
                ));
            }
        },
        None => None,
    };
    let application_id = match form
        .application
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(slug) => match crate::models::Application::query()
            .filter(crate::models::Application::slug.eq(slug.to_string()))
            .first()
            .await?
        {
            Some(application) => Some(application.id),
            None => {
                return Err(laravel::abort_with(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "unknown application",
                ));
            }
        },
        None => environment.as_ref().map(|environment| environment.application_id),
    };
    if let (Some(application), Some(environment)) = (application_id, environment.as_ref())
        && application != environment.application_id
    {
        return Err(laravel::abort_with(
            StatusCode::UNPROCESSABLE_ENTITY,
            "environment belongs to another application",
        ));
    }
    let scoped_application = match application_id {
        Some(id) => crate::models::Application::find_or_fail(id).await.ok(),
        None => None,
    };
    let organization_id = match &organization {
        Some(organization) => {
            if let Some(application) = &scoped_application
                && application.organization_id != organization.id
            {
                return Err(laravel::abort_with(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "application belongs to another organization",
                ));
            }
            Some(organization.id)
        }
        None => scoped_application
            .as_ref()
            .map(|application| application.organization_id),
    };
    if let Some(organization) = &organization
        && access::authorize_permission(organization.id, access::Permission::TokensManage)
            .await
            .is_err()
    {
        return Err(laravel::abort_with(
            StatusCode::FORBIDDEN,
            "requires the tokens:manage permission in that organization",
        ));
    }
    if let Some(application) = &scoped_application
        && access::require_application(application, access::Access::Manage)
            .await
            .is_err()
    {
        return Err(laravel::abort_with(
            StatusCode::FORBIDDEN,
            "requires manage access to that application",
        ));
    }
    if let Some(environment) = &environment
        && access::require_environment(environment, access::Access::Manage)
            .await
            .is_err()
    {
        return Err(laravel::abort_with(
            StatusCode::FORBIDDEN,
            "requires manage access to that environment",
        ));
    }

    let environment_id = environment.as_ref().map(|environment| environment.id);
    let (plaintext, token_hash) = tokens::generate();
    let token = create!(ApiToken {
        name: form.name,
        token_hash,
        scopes: scopes.clone(),
        actor: actor.clone(),
        budget_requests: form.budget_requests,
        budget_used: Some(0),
        require_approval: form.require_approval.unwrap_or(false),
        allowed_clients: form
            .allowed_clients
            .map(|clients| clients.trim().to_string())
            .filter(|clients| !clients.is_empty()),
        allowed_ips: form
            .allowed_ips
            .map(|ips| ips.trim().to_string())
            .filter(|ips| !ips.is_empty()),
        rate_limit_per_minute: form.rate_limit_override,
        last_used_at: None,
        last_used_ip: None,
        expires_at,
        user_id,
        organization_id,
        application_id,
        environment_id,
    })
    .await?;

    audit::record(
        "token.created",
        "api_token",
        &token.id.to_string(),
        json!({
            "name": token.name,
            "scopes": scopes,
            "actor": actor,
            "budget_requests": token.budget_requests,
            "require_approval": token.require_approval,
            "allowed_clients": token.allowed_clients,
            "allowed_ips": token.allowed_ips,
            "rate_limit_override": token.rate_limit_per_minute,
            "expires_at": token.expires_at,
            "application": form.application,
            "environment": form.environment,
            "organization": form.organization,
        }),
    )
    .await;

    Ok(json!({
        "id": token.id,
        "name": token.name,
        "scopes": scopes,
        "actor": actor,
        "budget_requests": token.budget_requests,
        "require_approval": token.require_approval,
        "allowed_clients": token.allowed_clients,
        "allowed_ips": token.allowed_ips,
        "rate_limit_override": token.rate_limit_per_minute,
        "expires_at": token.expires_at,
        "application": form.application,
        "environment": form.environment,
        "organization": form.organization,
        "token": plaintext,
    }))
}

pub async fn store(Valid(form): Valid<CreateToken>) -> laravel::Result<Json<Value>> {
    // An unscoped token is a platform credential; scoped tokens are checked
    // against the target organization, application, or environment instead.
    let scoped = form.organization.is_some() || form.application.is_some() || form.environment.is_some();
    if !scoped && let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }
    Ok(Json(issue_token(form).await?))
}

pub async fn index_json() -> laravel::Result<Json<Vec<Value>>> {
    if let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }
    let tokens = ApiToken::query().order_by(ApiToken::id.desc()).get().await?;
    let organizations = Organization::query().get().await?;
    let applications = crate::models::Application::query().get().await?;
    let environments = crate::models::Environment::query().get().await?;
    let (requests_day, requests_month) = usage_windows().await;

    Ok(Json(
        tokens
            .into_iter()
            .map(|token| {
                let idle_days = days_since_used(&token);
                let organization = token.organization_id.and_then(|id| {
                    organizations
                        .iter()
                        .find(|organization| organization.id == id)
                        .map(|organization| organization.slug.clone())
                });
                let application = token.application_id.and_then(|id| {
                    applications
                        .iter()
                        .find(|application| application.id == id)
                        .map(|application| application.slug.clone())
                });
                let environment = token.environment_id.and_then(|id| {
                    environments
                        .iter()
                        .find(|environment| environment.id == id)
                        .map(|environment| environment.slug.clone())
                });
                let (limit, used, reset) = rate_window(&token);
                json!({
                    "id": token.id,
                    "name": token.name,
                    "scopes": token.scopes,
                    "actor": token.actor,
                    "budget_requests": token.budget_requests,
                    "budget_used": token.budget_used.unwrap_or(0),
                    "budget_remaining": crate::services::tokens::budget_remaining(token.budget_requests, token.budget_used),
                    "require_approval": token.require_approval,
                    "last_used_at": token.last_used_at,
                    "last_used_ip": token.last_used_ip,
                    "last_used_client": token.last_used_client,
                    "allowed_clients": token.allowed_clients,
                    "allowed_ips": token.allowed_ips,
                    "rate_limit_override": token.rate_limit_per_minute,
                    "previous_expires_at": token.previous_expires_at,
                    "requests_24h": requests_day.get(&token.id).copied().unwrap_or(0),
                    "requests_30d": requests_month.get(&token.id).copied().unwrap_or(0),
                    "expires_at": token.expires_at,
                    "days_remaining": days_remaining(token.expires_at.as_ref()),
                    "days_since_used": idle_days,
                    "stale": idle_days >= 30,
                    "organization": organization,
                    "application": application,
                    "environment": environment,
                    "rate_limit_per_minute": limit,
                    "rate_limit_used": used,
                    "rate_limit_remaining": (limit - used).max(0),
                    "rate_limit_reset_seconds": reset,
                    "created_at": token.created_at,
                })
            })
            .collect(),
    ))
}

/// Request counts per token for the last 24 hours and 30 days.
async fn usage_windows() -> (BTreeMap<i64, i64>, BTreeMap<i64, i64>) {
    let since_day: laravel::time::Timestamp = laravel::now().minus(24.hours()).into();
    let since_month: laravel::time::Timestamp = laravel::now().minus(30.days()).into();
    let records = ApiUsageRecord::query()
        .filter(ApiUsageRecord::period_start.ge(since_month))
        .get()
        .await
        .unwrap_or_default();
    let mut day = BTreeMap::new();
    let mut month = BTreeMap::new();

    for record in records {
        *month.entry(record.token_id).or_insert(0) += record.requests;
        if record.period_start.as_second() >= since_day.as_second() {
            *day.entry(record.token_id).or_insert(0) += record.requests;
        }
    }

    (day, month)
}

fn rate_window(token: &ApiToken) -> (i64, i64, i64) {
    let limit = crate::services::api_rate_limit::window_limit();
    let now = crate::services::api_rate_limit::unix_now();
    let (used, reset) = match token.window_started_at {
        Some(started) if now.saturating_sub(started) < crate::services::api_rate_limit::WINDOW_SECONDS => (
            i64::from(token.window_count.unwrap_or(0)),
            crate::services::api_rate_limit::WINDOW_SECONDS - now.saturating_sub(started),
        ),
        _ => (0, 0),
    };

    (limit, used, reset)
}

fn days_since_used(token: &ApiToken) -> i64 {
    let reference = token.last_used_at.as_ref().unwrap_or(&token.created_at);

    (laravel::now().timestamp().as_second() - reference.as_second()) / 86_400
}

fn days_remaining(expires_at: Option<&laravel::time::Timestamp>) -> Option<i64> {
    expires_at.map(|expires_at| (expires_at.as_second() - laravel::now().timestamp().as_second()) / 86_400)
}

async fn render(created_token: Option<String>) -> laravel::Result<laravel::inertia::Page> {
    if let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }
    let tokens = ApiToken::query().order_by(ApiToken::id.desc()).get().await?;
    let users = User::query().get().await?;
    let applications = crate::models::Application::query().get().await?;
    let environments = crate::models::Environment::query().get().await?;
    let (requests_day, requests_month) = usage_windows().await;
    let rows = tokens
        .into_iter()
        .map(|token| {
            let user = token
                .user_id
                .and_then(|id| users.iter().find(|user| user.id == id))
                .map(|user| user.email.clone());
            let application = token.application_id.and_then(|id| {
                applications
                    .iter()
                    .find(|application| application.id == id)
                    .map(|application| application.slug.clone())
            });
            let environment = token.environment_id.and_then(|id| {
                environments
                    .iter()
                    .find(|environment| environment.id == id)
                    .map(|environment| environment.slug.clone())
            });
            let idle_days = days_since_used(&token);
            let (limit, used, reset) = rate_window(&token);
            serde_json::json!({
                "id": token.id,
                "name": token.name,
                "scopes": token.scopes,
                "actor": token.actor,
                "budget_requests": token.budget_requests,
                "budget_used": token.budget_used.unwrap_or(0),
                "budget_remaining": crate::services::tokens::budget_remaining(token.budget_requests, token.budget_used),
                "require_approval": token.require_approval,
                "last_used_at": token.last_used_at,
                "last_used_ip": token.last_used_ip,
                "last_used_client": token.last_used_client,
                "rate_limit_override": token.rate_limit_per_minute,
                "requests_24h": requests_day.get(&token.id).copied().unwrap_or(0),
                "requests_30d": requests_month.get(&token.id).copied().unwrap_or(0),
                "expires_at": token.expires_at,
                "days_remaining": days_remaining(token.expires_at.as_ref()),
                "days_since_used": idle_days,
                "stale": idle_days >= 30,
                "user": user,
                "application": application,
                "environment": environment,
                "rate_limit_per_minute": limit,
                "rate_limit_used": used,
                "rate_limit_remaining": (limit - used).max(0),
                "rate_limit_reset_seconds": reset,
            })
        })
        .collect::<Vec<_>>();

    Ok(laravel::inertia::render(
        "Tokens/Index",
        laravel::inertia::props! { tokens => rows, created_token => created_token },
    ))
}

/// Download the token inventory as CSV.
pub async fn export_tokens() -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }
    let tokens = match ApiToken::query().order_by(ApiToken::id.desc()).get().await {
        Ok(tokens) => tokens,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let users = User::query().get().await.unwrap_or_default();
    let (requests_day, requests_month) = usage_windows().await;

    let mut csv = String::from(
        "name,scopes,actor,budget_requests,budget_used,require_approval,allowed_clients,rate_limit_override,user,expires_at,days_remaining,last_used_at,last_used_client,requests_24h,requests_30d,days_since_used,stale\n",
    );
    for token in tokens {
        let user = token
            .user_id
            .and_then(|id| users.iter().find(|user| user.id == id))
            .map(|user| user.email.clone())
            .unwrap_or_default();
        let idle = days_since_used(&token);
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            crate::services::exports::csv_field(&token.name),
            crate::services::exports::csv_field(&token.scopes),
            crate::services::exports::csv_field(&token.actor),
            token.budget_requests.map(|value| value.to_string()).unwrap_or_default(),
            token.budget_used.unwrap_or(0),
            token.require_approval,
            token
                .allowed_clients
                .as_deref()
                .map(crate::services::exports::csv_field)
                .unwrap_or_default(),
            token
                .rate_limit_per_minute
                .map(|limit| limit.to_string())
                .unwrap_or_default(),
            crate::services::exports::csv_field(&user),
            token
                .expires_at
                .as_ref()
                .map(|expires_at| crate::services::exports::csv_field(&expires_at.to_string()))
                .unwrap_or_default(),
            days_remaining(token.expires_at.as_ref())
                .map(|days| days.to_string())
                .unwrap_or_default(),
            token
                .last_used_at
                .as_ref()
                .map(|used| crate::services::exports::csv_field(&used.to_string()))
                .unwrap_or_default(),
            token
                .last_used_client
                .as_deref()
                .map(crate::services::exports::csv_field)
                .unwrap_or_default(),
            requests_day.get(&token.id).copied().unwrap_or(0),
            requests_month.get(&token.id).copied().unwrap_or(0),
            idle,
            idle >= 30,
        ));
    }

    crate::services::exports::csv_download(csv, "api-tokens.csv")
}

pub async fn index_page() -> laravel::Result<laravel::inertia::Page> {
    render(None).await
}

pub async fn store_web(Valid(form): Valid<CreateToken>) -> laravel::Result<Response> {
    let scoped = form.organization.is_some() || form.application.is_some() || form.environment.is_some();
    if !scoped && let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }
    let value = issue_token(form).await?;
    let created = value.get("token").and_then(|token| token.as_str()).map(str::to_string);

    Ok(render(created).await?.into_response())
}

pub async fn rotate_web(mut token: ApiToken) -> laravel::Result<Response> {
    if let Err(response) = access::require_platform_admin().await {
        return Err(laravel::abort_with(response.status(), "administrator access required"));
    }
    let (plaintext, token_hash) = tokens::generate();
    let previous_token_hash = Some(token.token_hash.clone());
    let previous_expires_at: Option<laravel::time::Timestamp> =
        Some(laravel::now().plus(tokens::rotation_grace_hours().hours()).into());
    update!(token {
        previous_token_hash,
        previous_expires_at,
        token_hash,
        last_used_at: None,
    })
    .await?;

    audit::record(
        "token.rotated",
        "api_token",
        &token.id.to_string(),
        json!({ "previous_expires_at": token.previous_expires_at }),
    )
    .await;

    Ok(render(Some(plaintext)).await?.into_response())
}

pub async fn destroy_web(token: ApiToken) -> laravel::Result<Response> {
    let response = destroy(token).await;

    if response.status().is_success() {
        Ok(Redirect::to("/tokens").into_response())
    } else {
        Ok(response)
    }
}

pub async fn destroy(token: ApiToken) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }
    let id = token.id;
    if let Err(error) = token.delete().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record("token.deleted", "api_token", &id.to_string(), json!({})).await;

    StatusCode::NO_CONTENT.into_response()
}

pub async fn rotate(mut token: ApiToken) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }
    let (plaintext, token_hash) = tokens::generate();
    let previous_token_hash = Some(token.token_hash.clone());
    let previous_expires_at: Option<laravel::time::Timestamp> =
        Some(laravel::now().plus(tokens::rotation_grace_hours().hours()).into());

    if let Err(error) = update!(token {
        previous_token_hash,
        previous_expires_at,
        token_hash,
        last_used_at: None,
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "token.rotated",
        "api_token",
        &token.id.to_string(),
        json!({ "previous_expires_at": token.previous_expires_at }),
    )
    .await;

    Json(json!({
        "id": token.id,
        "name": token.name,
        "scopes": token.scopes,
        "expires_at": token.expires_at,
        "previous_expires_at": token.previous_expires_at,
        "token": plaintext,
    }))
    .into_response()
}
