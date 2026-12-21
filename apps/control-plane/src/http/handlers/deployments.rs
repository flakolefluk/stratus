use laravel::inertia::{self, props};
use laravel::model::update;
use laravel::prelude::*;

use crate::http::handlers::pagination::PageQuery;
use crate::models::{Application, Deployment, Environment};
use crate::services::access::{self, Access};
use crate::services::audit;
use crate::services::deployment_retention;

/// Stored build logs, or live Job logs while a build is still running.
async fn effective_logs(deployment: &Deployment) -> Option<String> {
    if let Some(logs) = deployment.logs.as_ref().filter(|logs| !logs.trim().is_empty()) {
        return Some(logs.clone());
    }
    if deployment.status != "building" && deployment.status != "queued" {
        return None;
    }

    let environment = Environment::find_or_fail(deployment.environment_id).await.ok()?;
    let application = Application::find_or_fail(environment.application_id).await.ok()?;
    let cluster = crate::services::clusters::for_environment(&environment).await.ok()?;
    let registry = std::env::var("STRATUS_REGISTRY").unwrap_or_else(|_| "stratus-registry:5000".to_string());
    let image = deployment
        .image
        .clone()
        .unwrap_or_else(|| format!("{}/{}:manual-{}", registry, application.slug, deployment.id));

    if let Some(logs) = crate::services::build_job::live_logs(&cluster.client, &cluster.namespace, &image).await {
        return Some(logs);
    }
    if deployment.status == "building" {
        return Some("Build is in progress; output will appear here as it is produced.\n".to_string());
    }
    None
}

async fn authorize(deployment: &Deployment, access: Access) -> Result<(), Response> {
    let environment = Environment::find_or_fail(deployment.environment_id)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())?;
    access::require_environment(&environment, access).await
}

#[laravel::query]
pub struct FleetDeploymentQuery {
    #[default = 50]
    #[validate(min_value(1), max_value(200))]
    limit: u32,
    #[validate(max_length(64))]
    status: Option<String>,
    #[validate(max_length(255))]
    application: Option<String>,
}

/// Recent deployments across applications (platform admin only).
pub async fn fleet_json(Query(query): Query<FleetDeploymentQuery>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }
    let environments = match Environment::query().get().await {
        Ok(environments) => environments
            .into_iter()
            .map(|environment| (environment.id, environment.application_id))
            .collect::<std::collections::BTreeMap<_, _>>(),
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let application_id = match query
        .application
        .as_deref()
        .map(str::trim)
        .filter(|slug| !slug.is_empty())
    {
        Some(slug) => match crate::models::Application::query()
            .filter(crate::models::Application::slug.eq(slug.to_string()))
            .first()
            .await
        {
            Ok(Some(application)) => Some(application.id),
            Ok(None) => return (StatusCode::NOT_FOUND, "application not found").into_response(),
            Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
        },
        None => None,
    };
    let status = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|status| !status.is_empty());
    let deployments = match Deployment::query()
        .order_by(Deployment::id.desc())
        .limit(500)
        .get()
        .await
    {
        Ok(deployments) => deployments,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let rows = deployments
        .into_iter()
        .filter(|deployment| {
            status.is_none_or(|status| deployment.status == status)
                && application_id.is_none_or(|id| environments.get(&deployment.environment_id) == Some(&id))
        })
        .take(query.limit as usize)
        .collect::<Vec<_>>();

    Json(rows).into_response()
}

pub async fn index_json(
    environment: Environment,
    Query(page): Query<PageQuery>,
) -> laravel::Result<Json<Vec<serde_json::Value>>> {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this environment",
        ));
    }
    let deployments = Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .order_by(Deployment::id.desc())
        .limit(page.limit())
        .offset(page.offset())
        .get()
        .await?;

    Ok(Json(
        deployments
            .iter()
            .map(crate::services::deployment::with_duration)
            .collect(),
    ))
}

pub async fn show(deployment: Deployment) -> Response {
    if let Err(response) = authorize(&deployment, Access::View).await {
        return response;
    }
    let config = crate::services::deployment_compare::masked_config(deployment.config.as_deref());
    inertia::render("Deployments/Show", props! { deployment, config }).into_response()
}

#[laravel::query]
pub struct CompareQuery {
    from: i64,
    to: i64,
}

/// Compare two deployments' image, digest, and commit.
pub async fn compare(Query(query): Query<CompareQuery>) -> Response {
    let from = match Deployment::find_or_fail(query.from).await {
        Ok(deployment) => deployment,
        Err(_) => return (StatusCode::NOT_FOUND, "from deployment not found").into_response(),
    };
    let to = match Deployment::find_or_fail(query.to).await {
        Ok(deployment) => deployment,
        Err(_) => return (StatusCode::NOT_FOUND, "to deployment not found").into_response(),
    };
    if let Err(response) = authorize(&from, Access::View).await {
        return response;
    }
    if let Err(response) = authorize(&to, Access::View).await {
        return response;
    }

    Json(crate::services::deployment_compare::comparison(&from, &to)).into_response()
}

#[laravel::query]
pub struct DurationQuery {
    #[default = 7]
    #[validate(min_value(1), max_value(90))]
    days: u32,
}

/// Duration summary for an environment's recent deployments.
pub async fn durations(environment: Environment, Query(query): Query<DurationQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(query.days).days()).into();
    let deployments = match Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .filter(Deployment::started_at.gt(cutoff))
        .get()
        .await
    {
        Ok(deployments) => deployments,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    let durations = deployments
        .iter()
        .filter_map(crate::services::deployment::duration_seconds)
        .collect::<Vec<_>>();
    let mut summary = crate::services::deployment::duration_summary(&durations);
    if let Some(object) = summary.as_object_mut() {
        object.insert("environment".to_string(), serde_json::json!(environment.slug));
        object.insert("days".to_string(), serde_json::json!(query.days));
    }

    Json(summary).into_response()
}

/// Download per-deployment durations for an environment as CSV.
pub async fn durations_export(environment: Environment, Query(query): Query<DurationQuery>) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }

    let cutoff: laravel::time::Timestamp = laravel::now().minus(i64::from(query.days).days()).into();
    let deployments = match Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .filter(Deployment::started_at.gt(cutoff))
        .order_by(Deployment::id.desc())
        .get()
        .await
    {
        Ok(deployments) => deployments,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut csv = String::from("id,status,image,started_at,finished_at,duration_seconds,duration_bucket\n");
    for deployment in deployments {
        let Some(duration) = crate::services::deployment::duration_seconds(&deployment) else {
            continue;
        };
        csv.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            deployment.id,
            deployment.status,
            deployment.image.as_deref().unwrap_or(""),
            deployment.started_at.map(|value| value.to_string()).unwrap_or_default(),
            deployment
                .finished_at
                .map(|value| value.to_string())
                .unwrap_or_default(),
            duration,
            crate::services::deployment::duration_bucket(duration),
        ));
    }

    let mut response = csv.into_response();
    let headers = response.headers_mut();
    headers.insert("content-type", "text/csv; charset=utf-8".parse().expect("valid header"));
    headers.insert(
        "content-disposition",
        format!("attachment; filename=\"{}-durations.csv\"", environment.slug)
            .parse()
            .expect("valid header"),
    );

    response
}

pub async fn show_json(deployment: Deployment) -> Response {
    if let Err(response) = authorize(&deployment, Access::View).await {
        return response;
    }
    let mut value = crate::services::deployment::with_duration(&deployment);
    value["config"] = crate::services::deployment_compare::masked_config(deployment.config.as_deref());

    Json(value).into_response()
}

#[laravel::query]
pub struct LogSearchQuery {
    /// Case-insensitive text to find in the build logs.
    q: Option<String>,
    #[default = 500]
    #[validate(min_value(1), max_value(2000))]
    limit: u32,
    /// Lines of context around each match.
    #[default = 0]
    #[validate(max_value(10))]
    context: u32,
}

/// Case-insensitive line search returning `(line number, text)` pairs, the
/// total match count, and whether the limit truncated the result.
pub(crate) fn search_lines(logs: &str, query: &str, limit: usize) -> (Vec<(usize, String)>, usize, bool) {
    let needle = query.to_lowercase();
    let mut matches = Vec::new();
    let mut total = 0;

    for (index, line) in logs.lines().enumerate() {
        if line.to_lowercase().contains(&needle) {
            total += 1;
            if matches.len() < limit {
                matches.push((index + 1, line.to_string()));
            }
        }
    }

    let truncated = total > matches.len();

    (matches, total, truncated)
}

fn search_groups(logs: &str, query: &str, limit: usize, context: usize) -> Vec<serde_json::Value> {
    let needle = query.to_lowercase();
    let lines: Vec<&str> = logs.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }

    let matched: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.to_lowercase().contains(&needle))
        .map(|(index, _)| index)
        .take(limit)
        .collect();
    let matched_set: std::collections::HashSet<usize> = matched.iter().copied().collect();

    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for index in matched {
        let start = index.saturating_sub(context);
        let end = (index + context).min(lines.len() - 1);
        match ranges.last_mut() {
            Some(last) if start <= last.1 + 1 => last.1 = last.1.max(end),
            _ => ranges.push((start, end)),
        }
    }

    ranges
        .into_iter()
        .map(|(start, end)| {
            let entries: Vec<serde_json::Value> = (start..=end)
                .map(|index| {
                    serde_json::json!({
                        "line": index + 1,
                        "text": lines[index],
                        "matched": matched_set.contains(&index),
                    })
                })
                .collect();
            serde_json::json!({
                "start_line": start + 1,
                "end_line": end + 1,
                "lines": entries,
            })
        })
        .collect()
}

fn search_json(logs: &str, query: &str, limit: usize, context: usize) -> serde_json::Value {
    let (matches, total, truncated) = search_lines(logs, query, limit);
    let entries: Vec<serde_json::Value> = matches
        .into_iter()
        .map(|(line, text)| serde_json::json!({ "line": line, "text": text }))
        .collect();

    serde_json::json!({
        "query": query,
        "total_lines": logs.lines().count(),
        "match_count": total,
        "truncated": truncated,
        "matches": entries,
        "groups": search_groups(logs, query, limit, context),
    })
}

pub async fn logs_page(deployment: Deployment, Query(query): Query<LogSearchQuery>) -> Response {
    if let Err(response) = authorize(&deployment, Access::View).await {
        return response;
    }
    let logs = effective_logs(&deployment).await;
    let needle = query.q.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let result = needle
        .zip(logs.as_deref())
        .map(|(needle, logs)| search_json(logs, needle, query.limit as usize, query.context as usize));

    inertia::render(
        "Deployments/Logs",
        props! {
            deployment => deployment,
            logs => logs,
            query => needle,
            context => query.context,
            search => result
        },
    )
    .into_response()
}

/// Search stored build logs with line numbers.
pub async fn search_logs(deployment: Deployment, Query(query): Query<LogSearchQuery>) -> Response {
    if let Err(response) = authorize(&deployment, Access::View).await {
        return response;
    }
    let limit = query.limit as usize;
    let context = query.context as usize;
    let Some(query) = query.q.as_deref().map(str::trim).filter(|value| !value.is_empty()) else {
        return (StatusCode::UNPROCESSABLE_ENTITY, "q is required").into_response();
    };
    let logs = effective_logs(&deployment).await;
    let Some(logs) = logs.as_deref().filter(|logs| !logs.trim().is_empty()) else {
        return (StatusCode::NOT_FOUND, "no build logs for this deployment").into_response();
    };

    Json(search_json(logs, query, limit, context)).into_response()
}

/// Download the stored build logs as a text file.
pub async fn logs_download(deployment: Deployment) -> Response {
    if let Err(response) = authorize(&deployment, Access::View).await {
        return response;
    }
    let Some(logs) = effective_logs(&deployment).await.filter(|logs| !logs.trim().is_empty()) else {
        return (StatusCode::NOT_FOUND, "no build logs for this deployment").into_response();
    };

    let mut response = logs.into_response();
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        "text/plain; charset=utf-8".parse().expect("valid header"),
    );
    headers.insert(
        "content-disposition",
        format!("attachment; filename=\"deployment-{}.log\"", deployment.id)
            .parse()
            .expect("valid header"),
    );

    response
}

pub async fn logs(deployment: Deployment) -> Response {
    if let Err(response) = authorize(&deployment, Access::View).await {
        return response;
    }
    match effective_logs(&deployment).await.filter(|logs| !logs.trim().is_empty()) {
        Some(logs) => (StatusCode::OK, logs).into_response(),
        None => (StatusCode::NOT_FOUND, "no build logs for this deployment").into_response(),
    }
}

pub async fn releases(environment: Environment) -> laravel::Result<Json<Vec<serde_json::Value>>> {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return Err(laravel::abort_with(
            response.status(),
            "you do not have access to this environment",
        ));
    }
    let deployments = Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .filter(Deployment::status.eq("succeeded"))
        .order_by(Deployment::id.desc())
        .get()
        .await?;

    Ok(Json(
        deployments
            .into_iter()
            .map(|deployment| {
                serde_json::json!({
                    "id": deployment.id,
                    "image": deployment.image,
                    "digest": deployment.digest,
                    "commit_sha": deployment.commit_sha,
                    "created_at": deployment.created_at,
                })
            })
            .collect(),
    ))
}

/// Download one environment's deployment history as CSV.
pub async fn export_environment(environment: Environment) -> Response {
    if let Err(response) = access::require_environment(&environment, Access::View).await {
        return response;
    }
    let deployments = match Deployment::query()
        .filter(Deployment::environment_id.eq(environment.id))
        .order_by(Deployment::id.desc())
        .limit(500)
        .get()
        .await
    {
        Ok(deployments) => deployments,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut csv = String::from("id,status,commit_sha,image,created_at,approved_at,duration_seconds\n");
    for deployment in deployments {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            deployment.id,
            crate::services::exports::csv_field(&deployment.status),
            crate::services::exports::csv_field(&deployment.commit_sha),
            crate::services::exports::csv_field(deployment.image.as_deref().unwrap_or_default()),
            crate::services::exports::csv_field(&deployment.created_at.to_string()),
            deployment
                .approved_at
                .as_ref()
                .map(|approved| crate::services::exports::csv_field(&approved.to_string()))
                .unwrap_or_default(),
            crate::services::deployment::duration_seconds(&deployment)
                .map(|seconds| seconds.to_string())
                .unwrap_or_default(),
        ));
    }

    crate::services::exports::csv_download(csv, &format!("{}-deployments.csv", environment.slug))
}

/// Cancel from the dashboard, then return to the deployment.
pub async fn cancel_web(deployment: Deployment) -> Response {
    let id = deployment.id;
    let response = cancel(deployment).await;

    if response.status().is_success() {
        Redirect::to(format!("/deployments/{id}")).into_response()
    } else {
        response
    }
}

pub async fn cancel(deployment: Deployment) -> Response {
    if let Err(response) = authorize(&deployment, Access::Write).await {
        return response;
    }

    let terminal = matches!(
        deployment.status.as_str(),
        "succeeded"
            | "build_failed"
            | "deploy_failed"
            | "health_failed"
            | "post_deploy_failed"
            | "cancelled"
            | "superseded"
    );

    if terminal {
        return (StatusCode::CONFLICT, "deployment is already terminal").into_response();
    }

    let mut deployment = deployment;
    if let Err(error) = update!(deployment {
        status: "cancelled".to_string(),
        failure_reason: Some("cancelled".to_string()),
        finished_at: Some(laravel::now()),
    })
    .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    audit::record(
        "deployment.cancelled",
        "deployment",
        &deployment.id.to_string(),
        serde_json::json!({ "environment_id": deployment.environment_id }),
    )
    .await;

    // Stop a running build Job now instead of waiting for its timeout/TTL.
    crate::services::deployment::cleanup_build_artifacts(&deployment).await;

    Json(deployment).into_response()
}

#[laravel::input]
#[validate(anyone)]
pub struct PruneDeployments {
    older_than_days: Option<u32>,
    dry_run: Option<bool>,
}

/// Delete terminal deployment history older than the retention window.
pub async fn prune(Valid(form): Valid<PruneDeployments>) -> Response {
    if let Err(response) = crate::services::access::require_platform_admin().await {
        return response;
    }

    let days = form
        .older_than_days
        .unwrap_or_else(deployment_retention::retention_days);
    let dry_run = form.dry_run.unwrap_or(false);

    match deployment_retention::prune(days, dry_run).await {
        Ok(result) => Json(result).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_logs_case_insensitively_with_line_numbers() {
        let logs = "Compiling app\nerror: missing field\nFinished\nERROR: failed";
        let (matches, total, truncated) = search_lines(logs, "error", 10);

        assert_eq!(total, 2);
        assert!(!truncated);
        assert_eq!(matches[0], (2, "error: missing field".to_string()));
        assert_eq!(matches[1], (4, "ERROR: failed".to_string()));
    }

    #[test]
    fn limits_search_results_and_reports_truncation() {
        let logs = "hit\nhit\nhit";
        let (matches, total, truncated) = search_lines(logs, "hit", 2);

        assert_eq!(matches.len(), 2);
        assert_eq!(total, 3);
        assert!(truncated);
    }

    #[test]
    fn groups_merge_overlapping_context_windows() {
        let logs = "one\ntwo\nerror here\nfour\nerror again\nsix";
        let groups = search_groups(logs, "error", 10, 0);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0]["start_line"], 3);
        assert_eq!(groups[1]["start_line"], 5);

        let groups = search_groups(logs, "error", 10, 1);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0]["start_line"], 2);
        assert_eq!(groups[0]["end_line"], 6);
        assert_eq!(groups[0]["lines"][1]["matched"], true);
        assert_eq!(groups[0]["lines"][0]["matched"], false);
    }

    #[test]
    fn search_without_matches_returns_empty() {
        let (matches, total, truncated) = search_lines("nothing here", "error", 10);

        assert!(matches.is_empty());
        assert_eq!(total, 0);
        assert!(!truncated);
    }
}
