use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{Application, Environment};
use crate::services::access;
use crate::services::audit;
use crate::services::environments::EnvironmentTarget;
use crate::services::failed_jobs::FailedJobs;

async fn environment_target(environment: &Environment) -> Result<EnvironmentTarget, Response> {
    EnvironmentTarget::for_environment(environment)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())
}

async fn jobs(environment: &Environment) -> Result<FailedJobs, Response> {
    let target = crate::services::clusters::for_environment(environment)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?;

    Ok(FailedJobs::with_client(target.client, target.namespace))
}

async fn spec(environment: &Environment) -> Result<Value, Response> {
    let target = environment_target(environment).await?;

    target
        .spec(&environment.slug)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())
}

async fn variable(environment: &Environment, spec: &Value, key: &str, message: &str) -> Result<String, Response> {
    let scope = crate::services::clusters::ResourceScope::for_environment(environment)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?;
    crate::services::environments::environment_variable(&scope, &environment.slug, spec, key)
        .await
        .ok_or_else(|| (StatusCode::UNPROCESSABLE_ENTITY, message.to_string()).into_response())
}

/// Redis key convention for retried jobs: Laravel Rust pushes to the
/// unprefixed cluster-style `queues:{name}`; standalone Laravel PHP uses its
/// Redis prefix and `queues:name`.
async fn queue_target(environment: &Environment, spec: &Value, runtime: &str) -> (String, bool) {
    if runtime == "php-laravel" {
        let prefix = match crate::services::clusters::ResourceScope::for_environment(environment).await {
            Ok(scope) => crate::services::environments::laravel_redis_prefix_for(&scope, &environment.slug, spec).await,
            Err(_) => crate::services::environments::laravel_redis_prefix(spec, &[]),
        };
        (prefix, false)
    } else {
        (String::new(), true)
    }
}

async fn runtime_of(environment: &Environment) -> String {
    Application::find_or_fail(environment.application_id)
        .await
        .map(|application| application.runtime)
        .unwrap_or_default()
}

async fn database_url(environment: &Environment, spec: &Value) -> Result<String, Response> {
    variable(environment, spec, "DATABASE_URL", "environment has no DATABASE_URL").await
}

async fn redis_url(environment: &Environment, spec: &Value) -> Result<String, Response> {
    variable(environment, spec, "REDIS_URL", "environment has no REDIS_URL").await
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
    let database_url = match database_url(&environment, &spec).await {
        Ok(url) => url,
        Err(response) => return response,
    };
    let jobs = match jobs(&environment).await {
        Ok(jobs) => jobs,
        Err(response) => return response,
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
    let database_url = match database_url(&environment, &spec).await {
        Ok(url) => url,
        Err(response) => return response,
    };
    let jobs = match jobs(&environment).await {
        Ok(jobs) => jobs,
        Err(response) => return response,
    };
    let runtime = runtime_of(&environment).await;

    let result = if runtime == "laravel-go" {
        jobs.retry_go(&environment.slug, &database_url, job).await
    } else {
        let redis_url = match redis_url(&environment, &spec).await {
            Ok(url) => url,
            Err(response) => return response,
        };
        let (prefix, braced) = queue_target(&environment, &spec, &runtime).await;
        jobs.retry(&database_url, &redis_url, job, &prefix, braced).await
    };

    match result {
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
    let database_url = match database_url(&environment, &spec).await {
        Ok(url) => url,
        Err(response) => return response,
    };
    let jobs = match jobs(&environment).await {
        Ok(jobs) => jobs,
        Err(response) => return response,
    };
    let runtime = runtime_of(&environment).await;
    let limit = form.limit.unwrap_or(50);

    let result = if runtime == "laravel-go" {
        jobs.retry_all_go(&environment.slug, &database_url, limit).await
    } else {
        let redis_url = match redis_url(&environment, &spec).await {
            Ok(url) => url,
            Err(response) => return response,
        };
        let (prefix, braced) = queue_target(&environment, &spec, &runtime).await;
        jobs.retry_all(&database_url, &redis_url, limit, &prefix, braced).await
    };

    match result {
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
        Redirect::to(format!("/environments/{slug}")).into_response()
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
    let database_url = match database_url(&environment, &spec).await {
        Ok(url) => url,
        Err(response) => return response,
    };
    let jobs = match jobs(&environment).await {
        Ok(jobs) => jobs,
        Err(response) => return response,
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
        Redirect::to(format!("/environments/{slug}")).into_response()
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
    let database_url = match database_url(&environment, &spec).await {
        Ok(url) => url,
        Err(response) => return response,
    };
    let jobs = match jobs(&environment).await {
        Ok(jobs) => jobs,
        Err(response) => return response,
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
        Redirect::to(format!("/environments/{slug}")).into_response()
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
        Redirect::to(format!("/environments/{slug}")).into_response()
    } else {
        response
    }
}
