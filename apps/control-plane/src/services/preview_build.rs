//! Native preview builds.
//!
//! A preview is built from the pull-request branch with the same build plan,
//! backend, deploy command, and readiness checks as a production environment,
//! then its image is published to the `Preview` CR and rolled out through the
//! operator-derived environment. Each build is recorded as a regular
//! `Deployment` for the preview environment so logs/status stay in the normal
//! deployment history.

use std::collections::BTreeMap;

use laravel::model::update;
use serde_json::json;
use stratus_domain::{DeploymentState, RuntimeKind};

use crate::jobs::deploy::{DeployJob, DeployTarget, DeploymentStore, enqueue_triggered};
use crate::models::{Application, Deployment, Environment, Preview};
use crate::services::audit;
use crate::services::build::{BuildOutput, BuildPlan};
use crate::services::clusters::ResourceScope;
use crate::services::deployment::{DatabaseDeploymentStore, OperatorDeployTarget, cleanup_build_artifacts};
use crate::services::environments::EnvironmentTarget;
use crate::services::git_build;
use crate::services::previews::PreviewTarget;

pub struct PreviewBuildInput<'a> {
    /// Base environment whose env/build settings and resources the preview
    /// inherits (defaults to `production`).
    pub base_environment: Option<&'a str>,
    /// Exact commit SHA from the pull request, when known.
    pub commit: Option<&'a str>,
    /// Clone source override (for example an explicitly allowed fork PR).
    pub source_repository: Option<&'a str>,
}

/// Cancel every non-terminal deployment for a preview environment.
pub async fn cancel_for_environment(environment_id: i64) -> Result<(), String> {
    let deployments = Deployment::query()
        .filter(Deployment::environment_id.eq(environment_id))
        .get()
        .await
        .map_err(|error| error.to_string())?;

    for mut deployment in deployments {
        if !DeploymentState::parse(&deployment.status).is_some_and(|state| !state.is_terminal()) {
            continue;
        }
        let previous = deployment.clone();
        update!(deployment {
            status: DeploymentState::Cancelled.as_str().to_string(),
            failure_reason: Some("superseded by a newer preview build".to_string()),
            finished_at: Some(laravel::now()),
        })
        .await
        .map_err(|error| error.to_string())?;
        cleanup_build_artifacts(&previous).await;
    }

    Ok(())
}

/// Start a build-and-deploy for a preview branch. Returns the queued
/// deployment row; the build runs in the background and updates the preview
/// row/CR when it completes.
pub async fn schedule(
    application: &Application,
    preview: &Preview,
    input: PreviewBuildInput<'_>,
) -> Result<Deployment, String> {
    let scope = ResourceScope::for_application(application).await?;
    let derived_name = stratus_domain::preview::environment_name(&application.slug, preview.pull_request as u64);

    cancel_for_environment(preview.environment_id).await?;

    let base_name = input
        .base_environment
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
        .or_else(|| std::env::var("STRATUS_PREVIEW_BASE_ENV").ok())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "production".to_string());

    let build_env = if matches!(
        RuntimeKind::parse(&application.runtime),
        Some(RuntimeKind::LaravelPhp | RuntimeKind::LaravelGo)
    ) {
        base_environment_variables(application, &base_name, &scope).await
    } else {
        BTreeMap::new()
    };

    let deployment = enqueue_triggered(
        preview.environment_id,
        None,
        input.commit.map(ToString::to_string),
        None,
        "preview",
    )
    .await
    .map_err(|error| error.to_string())?;
    let deployment_id = deployment.id;
    let commit = input.commit.map(ToString::to_string);

    let mut row = Preview::find_or_fail(preview.id)
        .await
        .map_err(|error| error.to_string())?;
    update!(row {
        deployment_id: Some(deployment_id),
        commit_sha: commit.clone(),
        failure_reason: None::<String>,
        status: "building".to_string(),
    })
    .await
    .map_err(|error| error.to_string())?;

    let tag = format!("manual-{deployment_id}");
    let plan = match git_build::plan(application, &tag, &build_env) {
        Ok(plan) => plan,
        Err(error) => {
            fail_build(deployment_id, preview.id, &error).await;
            return Err(error);
        }
    };
    let (backend, context) = match git_build::backend(
        application,
        &preview.branch,
        commit.as_deref(),
        &scope.namespace,
        &plan,
        &build_env,
        input.source_repository,
    )
    .await
    {
        Ok(result) => result,
        Err(error) => {
            fail_build(deployment_id, preview.id, &error).await;
            return Err(error);
        }
    };

    let previous = Deployment::query()
        .filter(Deployment::environment_id.eq(preview.environment_id))
        .filter(Deployment::status.eq("succeeded"))
        .order_by(Deployment::id.desc())
        .first()
        .await
        .ok()
        .flatten();
    let previous_image = previous.as_ref().and_then(|deployment| deployment.image.clone());
    let previous_config = previous
        .as_ref()
        .and_then(|deployment| deployment.config.as_deref())
        .and_then(crate::services::snapshots::open_json);

    let application_slug = application.slug.clone();
    let runtime = application.runtime.clone();
    let preview_id = preview.id;
    let preview_host = preview.host.clone();
    let client = scope.client.clone();
    let namespace = scope.namespace.clone();

    laravel::task::spawn(async move {
        let result = run_build(
            &client,
            &namespace,
            &derived_name,
            &preview_host,
            &application_slug,
            &runtime,
            deployment_id,
            preview_id,
            &plan,
            &backend,
            &context,
            previous_image.as_deref(),
            previous_config.as_ref(),
        )
        .await;

        match result {
            Ok(image) => {
                if let Err(error) = finish_preview(preview_id, "ready", Some(image), None).await {
                    tracing::warn!(preview_id, %error, "failed to record ready preview");
                }
                crate::services::certificates::kick_backfill();
            }
            Err(error) => {
                tracing::warn!(preview_id, deployment_id, %error, "preview build failed");
                if let Err(record_error) =
                    finish_preview(preview_id, "failed", None, Some(error.chars().take(2000).collect())).await
                {
                    tracing::warn!(preview_id, %record_error, "failed to record failed preview");
                }
            }
        }
    });

    Ok(deployment)
}

#[allow(clippy::too_many_arguments)]
async fn run_build(
    client: &kube::Client,
    namespace: &str,
    derived_name: &str,
    preview_host: &str,
    application_slug: &str,
    runtime: &str,
    deployment_id: i64,
    preview_id: i64,
    plan: &BuildPlan,
    backend: &crate::services::build::BuildBackendKind,
    context: &std::path::Path,
    previous_image: Option<&str>,
    previous_config: Option<&serde_json::Value>,
) -> Result<String, String> {
    wait_for_environment(client, namespace, derived_name).await?;

    let inner = OperatorDeployTarget::with_client(
        client.clone(),
        namespace.to_string(),
        derived_name.to_string(),
        runtime.to_string(),
        json!({}),
    );
    let target = PreviewDeployTarget {
        inner,
        previews: PreviewTarget::with_client(client.clone(), namespace.to_string()),
        name: derived_name.to_string(),
        previous_image: previous_image.map(ToString::to_string),
    };
    let store = DatabaseDeploymentStore;

    let job = DeployJob {
        deployment_id,
        application: application_slug,
        environment: preview_host,
        runtime,
        notifications_url: None,
        notifications_secret: None,
        notifications_email: None,
        notifications_slack: None,
        previous_image,
        previous_config,
        plan,
        context,
        backend,
        target: &target,
        store: &store,
    };

    match audit::with_actor("system:preview".to_string(), job.run()).await {
        Ok(_) => {
            let deployment = Deployment::find_or_fail(deployment_id)
                .await
                .map_err(|error| error.to_string())?;
            deployment.image.ok_or_else(|| {
                let _ = preview_id;
                "preview build produced no image".to_string()
            })
        }
        Err(error) => Err(error.to_string()),
    }
}

async fn wait_for_environment(client: &kube::Client, namespace: &str, name: &str) -> Result<(), String> {
    let target = EnvironmentTarget::with_client(client.clone(), namespace.to_string());
    for _ in 0..45 {
        if target.spec(name).await.is_ok() {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    Err(format!("preview environment {name} was not created in time"))
}

async fn base_environment_variables(
    application: &Application,
    base_name: &str,
    scope: &ResourceScope,
) -> BTreeMap<String, String> {
    let Ok(Some(environment)) = Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .filter(Environment::slug.eq(base_name.to_string()))
        .first()
        .await
    else {
        return BTreeMap::new();
    };
    let target = EnvironmentTarget::with_client(scope.client.clone(), scope.namespace.clone());
    let Ok(spec) = target.spec(&environment.slug).await else {
        return BTreeMap::new();
    };
    crate::services::environments::variables_from_spec(&spec)
}

async fn finish_preview(
    preview_id: i64,
    status: &str,
    image: Option<String>,
    failure_reason: Option<String>,
) -> Result<(), String> {
    let mut preview = Preview::find_or_fail(preview_id)
        .await
        .map_err(|error| error.to_string())?;
    let image = image.or_else(|| preview.image.clone());
    update!(preview {
        status: status.to_string(),
        image,
        failure_reason,
    })
    .await
    .map_err(|error| error.to_string())?;
    crate::services::previews::sync_comment(&preview).await;
    Ok(())
}

async fn fail_build(deployment_id: i64, preview_id: i64, reason: &str) {
    let store = DatabaseDeploymentStore;
    let _ = store.set_status(deployment_id, DeploymentState::BuildFailed).await;
    let _ = store.set_failure(deployment_id, reason).await;
    let _ = finish_preview(preview_id, "failed", None, Some(reason.chars().take(2000).collect())).await;
}

struct PreviewDeployTarget {
    inner: OperatorDeployTarget,
    previews: PreviewTarget,
    name: String,
    previous_image: Option<String>,
}

impl DeployTarget for PreviewDeployTarget {
    async fn run_commands(&self, plan: &BuildPlan, build: &BuildOutput) -> Result<(), String> {
        self.inner.run_commands(plan, build).await
    }

    async fn roll_out(&self, plan: &BuildPlan, build: &BuildOutput) -> Result<serde_json::Value, String> {
        self.previews.set_image(&self.name, Some(&build.image)).await?;
        match self.inner.roll_out(plan, build).await {
            Ok(config) => Ok(config),
            Err(error) => {
                let _ = self
                    .previews
                    .set_image(&self.name, self.previous_image.as_deref())
                    .await;
                Err(error)
            }
        }
    }

    async fn wait_ready(&self, image: &str) -> Result<(), String> {
        self.inner.wait_ready(image).await
    }

    async fn rollback(&self, image: &str, config: Option<&serde_json::Value>) -> Result<(), String> {
        let _ = self.previews.set_image(&self.name, Some(image)).await;
        self.inner.rollback(image, config).await
    }

    async fn post_deploy(&self) -> Result<(), String> {
        self.inner.post_deploy().await
    }
}
