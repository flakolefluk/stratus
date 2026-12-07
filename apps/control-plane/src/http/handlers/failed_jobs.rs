use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::Environment;
use crate::services::access;
use crate::services::audit;
use crate::services::environments::EnvironmentTarget;
use crate::services::failed_jobs::FailedJobs;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

async fn spec(environment: &Environment) -> Result<Value, Response> {
    let target = EnvironmentTarget::connect(namespace())
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response())?;

    target
        .spec(&environment.slug)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())
}

fn database_url(spec: &Value) -> Result<String, Response> {
    spec.pointer("/env/DATABASE_URL")
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
        .map(ToString::to_string)
        .ok_or_else(|| (StatusCode::UNPROCESSABLE_ENTITY, "environment has no DATABASE_URL").into_response())
}

fn redis_url(spec: &Value) -> Result<String, Response> {
    spec.pointer("/env/REDIS_URL")
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
        .map(ToString::to_string)
        .ok_or_else(|| (StatusCode::UNPROCESSABLE_ENTITY, "environment has no REDIS_URL").into_response())
}

#[laravel::query]
pub struct FailedJobQuery {
    #[default = 50]
    #[validate(min_value(1), max_value(200))]
    limit: u32,
}

pub async fn index_json(environment: Environment, Query(query): Query<FailedJobQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, access::Access::View).await {
        return response;
    }

    let spec = match spec(&environment).await {
        Ok(spec) => spec,
        Err(response) => return response,
    };
    let database_url = match database_url(&spec) {
        Ok(url) => url,
        Err(response) => return response,
    };
    let jobs = match FailedJobs::connect(namespace()).await {
        Ok(jobs) => jobs,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match jobs.list(&database_url, query.limit).await {
        Ok(result) => Json(result).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn retry(environment: Environment, Params((_, job)): Params<(String, i64)>) -> Response {
    if let Err(response) = access::require_environment(&environment, access::Access::Write).await {
        return response;
    }

    let spec = match spec(&environment).await {
        Ok(spec) => spec,
        Err(response) => return response,
    };
    let database_url = match database_url(&spec) {
        Ok(url) => url,
        Err(response) => return response,
    };
    let redis_url = match redis_url(&spec) {
        Ok(url) => url,
        Err(response) => return response,
    };
    let jobs = match FailedJobs::connect(namespace()).await {
        Ok(jobs) => jobs,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match jobs.retry(&database_url, &redis_url, job).await {
        Ok(result) => {
            audit::record(
                "environment.failed_job_retried",
                "environment",
                &environment.slug,
                json!({ "job": job }),
            )
            .await;

            Json(result).into_response()
        }
        Err(error) if error.contains("not found") => (StatusCode::NOT_FOUND, error).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct RetryAllFailed {
    /// Must be true; pushes every selected payload back onto its queue.
    confirm: bool,
    #[validate(min_value(1), max_value(200))]
    limit: Option<u32>,
}

pub async fn retry_all(environment: Environment, Valid(form): Valid<RetryAllFailed>) -> Response {
    if let Err(response) = access::require_environment(&environment, access::Access::Write).await {
        return response;
    }
    if !form.confirm {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm must be true").into_response();
    }

    let spec = match spec(&environment).await {
        Ok(spec) => spec,
        Err(response) => return response,
    };
    let database_url = match database_url(&spec) {
        Ok(url) => url,
        Err(response) => return response,
    };
    let redis_url = match redis_url(&spec) {
        Ok(url) => url,
        Err(response) => return response,
    };
    let jobs = match FailedJobs::connect(namespace()).await {
        Ok(jobs) => jobs,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match jobs
        .retry_all(&database_url, &redis_url, form.limit.unwrap_or(50))
        .await
    {
        Ok(result) => {
            audit::record(
                "environment.failed_jobs_retried",
                "environment",
                &environment.slug,
                json!({ "retried": result["retried"], "failed": result["failed"] }),
            )
            .await;

            Json(result).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn retry_all_web(environment: Environment, Valid(form): Valid<RetryAllFailed>) -> Response {
    let slug = environment.slug.clone();
    let response = retry_all(environment, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(&format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct PurgeFailed {
    /// Must be true; deletes the oldest failed jobs without retrying.
    confirm: bool,
    #[validate(min_value(1), max_value(200))]
    limit: Option<u32>,
}

pub async fn purge(environment: Environment, Valid(form): Valid<PurgeFailed>) -> Response {
    if let Err(response) = access::require_environment(&environment, access::Access::Write).await {
        return response;
    }
    if !form.confirm {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm must be true").into_response();
    }

    let spec = match spec(&environment).await {
        Ok(spec) => spec,
        Err(response) => return response,
    };
    let database_url = match database_url(&spec) {
        Ok(url) => url,
        Err(response) => return response,
    };
    let jobs = match FailedJobs::connect(namespace()).await {
        Ok(jobs) => jobs,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match jobs.purge(&database_url, form.limit.unwrap_or(50)).await {
        Ok(result) => {
            audit::record(
                "environment.failed_jobs_purged",
                "environment",
                &environment.slug,
                json!({ "deleted": result["deleted"] }),
            )
            .await;

            Json(result).into_response()
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn purge_web(environment: Environment, Valid(form): Valid<PurgeFailed>) -> Response {
    let slug = environment.slug.clone();
    let response = purge(environment, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(&format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

#[laravel::input]
#[validate(anyone)]
pub struct ForgetFailedJob {
    /// Must be true; forgetting a failed job loses its payload.
    confirm: bool,
}

pub async fn forget(
    environment: Environment,
    Params((_, job)): Params<(String, i64)>,
    Valid(form): Valid<ForgetFailedJob>,
) -> Response {
    if let Err(response) = access::require_environment(&environment, access::Access::Write).await {
        return response;
    }
    if !form.confirm {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm must be true").into_response();
    }

    let spec = match spec(&environment).await {
        Ok(spec) => spec,
        Err(response) => return response,
    };
    let database_url = match database_url(&spec) {
        Ok(url) => url,
        Err(response) => return response,
    };
    let jobs = match FailedJobs::connect(namespace()).await {
        Ok(jobs) => jobs,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };

    match jobs.forget(&database_url, job).await {
        Ok(result) => {
            audit::record(
                "environment.failed_job_forgotten",
                "environment",
                &environment.slug,
                json!({ "job": job }),
            )
            .await;

            Json(result).into_response()
        }
        Err(error) if error.contains("not found") => (StatusCode::NOT_FOUND, error).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn retry_web(environment: Environment, Params((slug, job)): Params<(String, i64)>) -> Response {
    let response = retry(environment, Params((slug.clone(), job))).await;

    if response.status().is_success() {
        Redirect::to(&format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn forget_web(
    environment: Environment,
    Params((slug, job)): Params<(String, i64)>,
    Valid(form): Valid<ForgetFailedJob>,
) -> Response {
    let response = forget(environment, Params((slug.clone(), job)), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(&format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}
