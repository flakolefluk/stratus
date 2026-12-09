use laravel::model::create;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::Valid;
use serde_json::json;

use crate::models::{Domain, Environment};
use crate::services::access::{self, Access};
use crate::services::certificates;
use crate::services::environments::EnvironmentTarget;

#[laravel::input]
#[validate(anyone)]
pub struct StoreDomain {
    #[validate(required, max_length(255))]
    hostname: String,
}

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

pub async fn index_json(environment: Environment) -> laravel::Result<Json<Vec<Domain>>> {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this environment",
        ));
    }

    let domains = Domain::query()
        .filter(Domain::environment_id.eq(environment.id))
        .order_by(Domain::hostname.asc())
        .get()
        .await?;

    Ok(Json(domains))
}

pub async fn store(environment: Environment, Valid(form): Valid<StoreDomain>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let domain = match create!(Domain {
        environment_id: environment.id,
        hostname: form.hostname,
        kind: "custom".to_string(),
        status: "active".to_string(),
    })
    .await
    {
        Ok(domain) => domain,
        Err(error) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    };

    let target = match EnvironmentTarget::connect(namespace()).await {
        Ok(target) => target,
        Err(error) => {
            return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response();
        }
    };

    let applied = match target.hosts(&environment.slug).await {
        Ok(hosts) => hosts,
        Err(error) => {
            let _ = Domain::query().filter(Domain::id.eq(domain.id)).delete().await;
            return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
        }
    };
    let mut hosts = crate::services::config_staging::effective_hosts(
        &applied,
        &crate::services::config_staging::pending(&environment),
    );
    if !hosts.iter().any(|host| host == &domain.hostname) {
        hosts.push(domain.hostname.clone());
    }

    if let Err(error) = crate::services::config_staging::stage_hosts(&environment, hosts).await {
        let _ = Domain::query().filter(Domain::id.eq(domain.id)).delete().await;
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    if auto_issue_enabled()
        && let Err(error) = certificates::issue(&domain.hostname).await
    {
        tracing::warn!(%error, hostname = %domain.hostname, "certificate issuance failed");
    }

    crate::services::audit::record(
        "domain.created",
        "domain",
        &domain.hostname,
        serde_json::json!({ "environment": environment.slug, "kind": "custom" }),
    )
    .await;

    Json(domain).into_response()
}

fn auto_issue_enabled() -> bool {
    std::env::var("STRATUS_AUTO_CERTIFICATES")
        .map(|value| value != "false" && value != "0")
        .unwrap_or(true)
}

/// Issue or renew a certificate from the dashboard, then return to the
/// environment page.
pub async fn issue_certificate_web(domain: Domain) -> Response {
    let environment = Environment::find_or_fail(domain.environment_id).await.ok();
    let response = issue_certificate(domain).await;

    match (response.status().is_success(), environment) {
        (true, Some(environment)) => Redirect::to(format!("/environments/{}", environment.slug)).into_response(),
        _ => response,
    }
}

/// Issue or renew the certificate stored for a domain.
pub async fn issue_certificate(domain: Domain) -> Response {
    if let Ok(environment) = Environment::find_or_fail(domain.environment_id).await
        && let Err(response) = access::require_environment(&environment, Access::Write).await
    {
        return response;
    }

    match certificates::issue(&domain.hostname).await {
        Ok(certificate) => Json(certificate).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Show the certificate stored for a domain.
pub async fn certificate(domain: Domain) -> Response {
    if let Ok(environment) = Environment::find_or_fail(domain.environment_id).await
        && let Err(response) = access::require_environment(&environment, Access::View).await
    {
        return response;
    }

    match certificates::show(&domain.hostname).await {
        Ok(Some(certificate)) => Json(certificate).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "no certificate issued").into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn verify(mut domain: Domain) -> Response {
    if let Ok(environment) = Environment::find_or_fail(domain.environment_id).await
        && let Err(response) = access::require_environment(&environment, Access::Write).await
    {
        return response;
    }

    let resolved = tokio::net::lookup_host((domain.hostname.as_str(), 80))
        .await
        .map(|mut addresses| addresses.next().is_some())
        .unwrap_or(false);
    let status = if resolved { "verified" } else { "pending" };
    let was_verified = domain.status == "verified";

    if let Err(error) = update!(domain {
        status: status.to_string()
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    if resolved {
        if !was_verified
            && let Ok(environment) = Environment::find_or_fail(domain.environment_id).await
            && let Ok(application) = crate::models::Application::find_or_fail(environment.application_id).await
            && let Some(email) = application
                .notifications_email
                .as_deref()
                .filter(|email| !email.trim().is_empty())
            && let Err(error) = laravel::mail::to(email)
                .send(crate::mail::DomainVerifiedMail {
                    application: application.name.clone(),
                    environment: environment.slug.clone(),
                    hostname: domain.hostname.clone(),
                })
                .await
        {
            tracing::warn!(%error, hostname = %domain.hostname, "domain verified email failed");
        }

        crate::services::audit::record(
            "domain.verified",
            "domain",
            &domain.hostname,
            serde_json::json!({ "automatic": false, "notified": !was_verified }),
        )
        .await;
    }

    Json(domain).into_response()
}

pub async fn verify_web(domain: Domain) -> Response {
    let environment = Environment::find_or_fail(domain.environment_id).await.ok();
    let response = verify(domain).await;

    match (response.status().is_success(), environment) {
        (true, Some(environment)) => Redirect::to(format!("/environments/{}", environment.slug)).into_response(),
        _ => response,
    }
}

pub async fn destroy(domain: Domain) -> Response {
    if let Ok(environment) = Environment::find_or_fail(domain.environment_id).await
        && let Err(response) = access::require_environment(&environment, Access::Write).await
    {
        return response;
    }

    let environment = match Environment::find_or_fail(domain.environment_id).await {
        Ok(environment) => environment,
        Err(error) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    };

    if let Ok(target) = EnvironmentTarget::connect(namespace()).await {
        let applied = match target.hosts(&environment.slug).await {
            Ok(hosts) => hosts,
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        };
        let mut hosts = crate::services::config_staging::effective_hosts(
            &applied,
            &crate::services::config_staging::pending(&environment),
        );
        hosts.retain(|host| host != &domain.hostname);

        if let Err(error) = crate::services::config_staging::stage_hosts(&environment, hosts).await {
            return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
        }
    }

    let hostname = domain.hostname.clone();

    if let Err(error) = domain.delete().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    if let Err(error) = certificates::remove(&hostname).await {
        tracing::warn!(%error, hostname = %hostname, "certificate removal failed");
    }

    crate::services::audit::record(
        "domain.deleted",
        "domain",
        &hostname,
        serde_json::json!({ "environment": environment.slug }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

/// Add a domain from the dashboard, then return to the environment page.
pub async fn store_web(environment: Environment, Valid(form): Valid<StoreDomain>) -> Response {
    let slug = environment.slug.clone();
    let response = store(environment, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

/// Delete a domain from the dashboard, then return to the environment page.
pub async fn destroy_web(domain: Domain) -> Response {
    let environment = Environment::find_or_fail(domain.environment_id).await.ok();
    let response = destroy(domain).await;

    match (response.status().is_success(), environment) {
        (true, Some(environment)) => Redirect::to(format!("/environments/{}", environment.slug)).into_response(),
        _ => response,
    }
}

#[laravel::query]
pub struct CertificateAlertQuery {
    /// Override STRATUS_CERT_ALERT_DAYS for this run.
    #[validate(min_value(0), max_value(3650))]
    days: Option<i64>,
}

/// Email/webhook owners about certificates close to expiry.
pub async fn alerts(Query(query): Query<CertificateAlertQuery>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    match crate::services::certificate_alerts::send_alerts(query.days).await {
        Ok(sent) => Json(json!({ "sent": sent })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}
