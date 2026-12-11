use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::Environment;
use crate::services::access::{self, Access};
use crate::services::audit;
use crate::services::environments::EnvironmentTarget;

#[laravel::input]
#[validate(anyone)]
pub struct StartCanary {
    #[validate(required, max_length(512))]
    image: String,
    #[validate(min_value(1), max_value(5))]
    replicas: Option<u32>,
    /// Percentage of ordinary traffic sent to the canary (0-100).
    #[validate(max_value(100))]
    weight: Option<u32>,
    /// Promote the canary automatically once it has enough healthy traffic.
    auto_promote: Option<bool>,
}

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

async fn target(_environment: &Environment) -> Result<EnvironmentTarget, Response> {
    EnvironmentTarget::connect(namespace())
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response())
}

fn status(spec: &Value) -> Value {
    json!({
        "image": spec.get("canaryImage").and_then(Value::as_str),
        "replicas": spec.get("canaryReplicas").and_then(Value::as_u64).unwrap_or(1),
        "weight": spec.get("canaryWeight").and_then(Value::as_u64).unwrap_or(0),
        "auto_promote": spec.get("canaryAutoPromote").and_then(Value::as_bool).unwrap_or(false),
        "active": spec.get("canaryImage").and_then(Value::as_str).is_some(),
    })
}

pub async fn show(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let target = match target(&environment).await {
        Ok(target) => target,
        Err(response) => return response,
    };
    let spec = match target.spec(&environment.slug).await {
        Ok(spec) => spec,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let canary = status(&spec);
    let ready = target
        .cr_status(&environment.slug)
        .await
        .ok()
        .and_then(|status| status.get("canaryReadyReplicas").and_then(Value::as_u64))
        .unwrap_or(0);

    let traffic = crate::services::route_traffic::current().await;
    let analysis = crate::services::canary_analysis::analysis_for(&spec, &traffic);

    Json(json!({ "canary": canary, "ready": ready, "analysis": analysis })).into_response()
}

pub async fn start(environment: Environment, Valid(form): Valid<StartCanary>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let target = match target(&environment).await {
        Ok(target) => target,
        Err(response) => return response,
    };

    let auto_promote = form.auto_promote.unwrap_or(false);
    // Snapshot the host's canary counters so the analysis only sees this run.
    let (start_requests, start_5xx) = match target
        .spec(&environment.slug)
        .await
        .ok()
        .and_then(|spec| spec.get("hosts")?.as_array()?.first()?.as_str().map(str::to_string))
    {
        Some(host) => crate::services::route_traffic::current()
            .await
            .get(&host)
            .map(|traffic| (traffic.canary_requests, traffic.canary_5xx))
            .unwrap_or((0, 0)),
        None => (0, 0),
    };
    let spec = json!({
        "canaryImage": form.image.trim(),
        "canaryReplicas": form.replicas.unwrap_or(1),
        "canaryWeight": form.weight.unwrap_or(0),
        "canaryAutoPromote": auto_promote,
        "canaryStartRequests": start_requests,
        "canaryStart5xx": start_5xx,
    });

    if let Err(error) = target.update(&environment.slug, spec.clone()).await {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        "canary.started",
        "environment",
        &environment.slug,
        json!({
            "image": form.image,
            "replicas": form.replicas.unwrap_or(1),
            "weight": form.weight.unwrap_or(0),
            "auto_promote": auto_promote,
        }),
    )
    .await;

    Json(json!({
        "canary": status(&spec),
        "hint": "send x-stratus-canary: 1 (or the stratus-canary=1 cookie) to reach it",
    }))
    .into_response()
}

pub async fn promote(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let target = match target(&environment).await {
        Ok(target) => target,
        Err(response) => return response,
    };
    let spec = match target.spec(&environment.slug).await {
        Ok(spec) => spec,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    if spec.get("deployLocked").and_then(Value::as_bool).unwrap_or(false) {
        return (StatusCode::CONFLICT, "deployments are locked for this environment").into_response();
    }

    let Some(image) = spec.get("canaryImage").and_then(Value::as_str).map(ToString::to_string) else {
        return (StatusCode::CONFLICT, "no canary is running").into_response();
    };

    if let Err(error) = target
        .update(
            &environment.slug,
            json!({
                "image": image,
                "canaryImage": null,
                "canaryReplicas": null,
                "canaryWeight": null,
                "canaryAutoPromote": null,
                "canaryStartRequests": null,
                "canaryStart5xx": null,
            }),
        )
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record(
        "canary.promoted",
        "environment",
        &environment.slug,
        json!({ "image": image }),
    )
    .await;

    Json(json!({ "environment": environment.slug, "promoted": image })).into_response()
}

pub async fn abort(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::Write).await {
        return response;
    }

    let target = match target(&environment).await {
        Ok(target) => target,
        Err(response) => return response,
    };

    if let Err(error) = target
        .update(
            &environment.slug,
            json!({
                "canaryImage": null,
                "canaryReplicas": null,
                "canaryWeight": null,
                "canaryAutoPromote": null,
                "canaryStartRequests": null,
                "canaryStart5xx": null,
            }),
        )
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    audit::record("canary.aborted", "environment", &environment.slug, json!({})).await;

    StatusCode::NO_CONTENT.into_response()
}

pub async fn start_web(environment: Environment, Valid(form): Valid<StartCanary>) -> Response {
    let slug = environment.slug.clone();
    let response = start(environment, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn promote_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = promote(environment).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn abort_web(environment: Environment) -> Response {
    let slug = environment.slug.clone();
    let response = abort(environment).await;

    if response.status().is_success() {
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}
