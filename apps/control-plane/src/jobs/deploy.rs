//! Deploy orchestration.
//!
//! The state machine lives in `stratus-domain`. This job owns the side effects:
//! build, roll out, wait for readiness, post-deploy. Each transition is
//! persisted so the API/dashboard can follow a release.

use std::path::Path;

use laravel::model::create;
use stratus_domain::{DeployEvent, DeploymentRun, DeploymentState, TransitionError};
use thiserror::Error;

use crate::models::Deployment;
use crate::services::build::{BuildBackend, BuildError, BuildOutput, BuildPlan};

#[derive(Debug, Error)]
pub enum DeployError {
    #[error("build failed: {0}")]
    Build(#[from] BuildError),
    #[error("rollout failed: {0}")]
    Rollout(String),
    #[error("deployment was cancelled")]
    Cancelled,
    #[error("status store failed: {0}")]
    Store(String),
    #[error("invalid deployment transition: {0}")]
    Transition(#[from] TransitionError),
}

/// Applies the release to the data plane and waits for it to be healthy.
pub trait DeployTarget {
    async fn run_commands(&self, plan: &BuildPlan, build: &BuildOutput) -> Result<(), String>;
    /// Apply the image and staged config, returning the applied configuration
    /// so the release can snapshot it.
    async fn roll_out(&self, plan: &BuildPlan, build: &BuildOutput) -> Result<serde_json::Value, String>;
    async fn wait_ready(&self, image: &str) -> Result<(), String>;
    async fn rollback(&self, image: &str, config: Option<&serde_json::Value>) -> Result<(), String>;
    async fn post_deploy(&self) -> Result<(), String>;
    /// Capture the app's `schedule:list` after a rollout and store its wake
    /// times. Best-effort: runtimes without support return `None`.
    async fn capture_schedule(&self, _image: &str) -> Result<Option<Vec<String>>, String> {
        Ok(None)
    }
    /// Signal queue workers to restart after a rollout or rollback.
    async fn restart_workers(&self, _image: &str) -> Result<(), String> {
        Ok(())
    }
}

/// Persists the deployment status after every transition.
pub trait DeploymentStore {
    async fn set_status(&self, deployment_id: i64, state: DeploymentState) -> Result<(), String>;
    async fn set_build(
        &self,
        deployment_id: i64,
        image: &str,
        digest: &str,
        logs: &str,
        commit: Option<&str>,
    ) -> Result<(), String>;
    async fn set_failure(&self, deployment_id: i64, reason: &str) -> Result<(), String>;
    async fn set_config(&self, deployment_id: i64, config: &str) -> Result<(), String>;
    async fn status(&self, deployment_id: i64) -> Result<Option<String>, String>;
}

pub struct DeployJob<'a, B, T, S> {
    pub deployment_id: i64,
    pub application: &'a str,
    pub environment: &'a str,
    pub runtime: &'a str,
    pub notifications_url: Option<&'a str>,
    pub notifications_secret: Option<&'a str>,
    pub notifications_email: Option<&'a str>,
    pub notifications_slack: Option<&'a str>,
    pub previous_image: Option<&'a str>,
    pub previous_config: Option<&'a serde_json::Value>,
    pub plan: &'a BuildPlan,
    pub context: &'a Path,
    pub backend: &'a B,
    pub target: &'a T,
    pub store: &'a S,
}

impl<B, T, S> DeployJob<'_, B, T, S>
where
    B: BuildBackend,
    T: DeployTarget,
    S: DeploymentStore,
{
    pub async fn run(self) -> Result<DeploymentState, DeployError> {
        let mut run = DeploymentRun::new();
        persist(self.store, self.deployment_id, &run).await?;

        run.apply(DeployEvent::Start)?;
        persist(self.store, self.deployment_id, &run).await?;

        let build = match self.backend.build(self.plan, self.context).await {
            Ok(build) => build,
            Err(error) => {
                run.apply(DeployEvent::BuildFailed)?;
                persist(self.store, self.deployment_id, &run).await?;
                let reason = error.to_string();
                let _ = self.store.set_failure(self.deployment_id, &reason).await;
                self.notify("deployment.failed", "build_failed", None, Some(&reason))
                    .await;
                return Err(DeployError::Build(error));
            }
        };

        run.apply(DeployEvent::BuildSucceeded)?;
        persist(self.store, self.deployment_id, &run).await?;

        self.store
            .set_build(
                self.deployment_id,
                &build.image,
                &build.digest,
                &build.logs,
                build.commit.as_deref(),
            )
            .await
            .map_err(DeployError::Store)?;

        if self.is_cancelled().await? {
            let _ = self.store.set_failure(self.deployment_id, "cancelled").await;
            self.notify("deployment.cancelled", "cancelled", None, Some("cancelled"))
                .await;
            return Err(DeployError::Cancelled);
        }

        if let Err(error) = self.target.run_commands(self.plan, &build).await {
            run.apply(DeployEvent::DeployCommandsFailed)?;
            persist(self.store, self.deployment_id, &run).await?;
            let _ = self.store.set_failure(self.deployment_id, &error).await;
            self.notify("deployment.failed", "deploy_commands_failed", None, Some(&error))
                .await;
            return Err(DeployError::Rollout(error));
        }

        let config = match self.target.roll_out(self.plan, &build).await {
            Ok(config) => config,
            Err(error) => {
                run.apply(DeployEvent::DeployCommandsFailed)?;
                persist(self.store, self.deployment_id, &run).await?;
                let _ = self.store.set_failure(self.deployment_id, &error).await;
                self.notify("deployment.failed", "deploy_failed", None, Some(&error))
                    .await;
                return Err(DeployError::Rollout(error));
            }
        };

        self.store
            .set_config(self.deployment_id, &config.to_string())
            .await
            .map_err(DeployError::Store)?;

        run.apply(DeployEvent::DeployCommandsSucceeded)?;
        persist(self.store, self.deployment_id, &run).await?;

        if let Err(error) = self.target.wait_ready(&build.image).await {
            run.apply(DeployEvent::HealthFailed)?;
            persist(self.store, self.deployment_id, &run).await?;

            let mut reason = error.clone();
            if let Some(previous) = self.previous_image {
                match self.target.rollback(previous, self.previous_config).await {
                    Ok(()) => {
                        if let Err(error) = self.target.restart_workers(previous).await {
                            tracing::warn!(
                                deployment_id = self.deployment_id,
                                environment = self.environment,
                                %error,
                                "queue restart after rollback failed; continuing"
                            );
                        }
                        reason = format!("{error}; rolled back to {previous}");
                        self.notify("deployment.rolled_back", "rolled_back", Some(previous), Some(&error))
                            .await;
                    }
                    Err(rollback) => {
                        reason = format!("{error}; rollback failed: {rollback}");
                    }
                }
            }

            let _ = self.store.set_failure(self.deployment_id, &reason).await;
            self.notify("deployment.failed", "health_failed", None, Some(&reason))
                .await;
            return Err(DeployError::Rollout(reason));
        }

        run.apply(DeployEvent::HealthPassed)?;
        persist(self.store, self.deployment_id, &run).await?;

        if stratus_domain::RuntimeKind::parse(self.runtime)
            .is_some_and(|runtime| {
                matches!(
                    runtime,
                    stratus_domain::RuntimeKind::LaravelPhp | stratus_domain::RuntimeKind::LaravelGo
                )
            })
        {
            match self.target.capture_schedule(&build.image).await {
                Ok(Some(expressions)) => {
                    tracing::info!(
                        deployment_id = self.deployment_id,
                        environment = self.environment,
                        count = expressions.len(),
                        "captured schedule wake times"
                    );
                }
                Ok(None) => {}
                Err(error) => tracing::warn!(
                    deployment_id = self.deployment_id,
                    environment = self.environment,
                    %error,
                    "schedule capture failed; continuing deployment"
                ),
            }
        }

        match self.target.restart_workers(&build.image).await {
            Ok(()) => {}
            Err(error) => tracing::warn!(
                deployment_id = self.deployment_id,
                environment = self.environment,
                %error,
                "queue restart failed; continuing deployment"
            ),
        }

        if self.is_cancelled().await? {
            let _ = self.store.set_failure(self.deployment_id, "cancelled").await;
            self.notify("deployment.cancelled", "cancelled", None, Some("cancelled"))
                .await;
            return Err(DeployError::Cancelled);
        }

        run.apply(DeployEvent::BeginPostDeploy)?;
        persist(self.store, self.deployment_id, &run).await?;

        if let Err(error) = self.target.post_deploy().await {
            run.apply(DeployEvent::PostDeployFailed)?;
            persist(self.store, self.deployment_id, &run).await?;
            let _ = self.store.set_failure(self.deployment_id, &error).await;
            self.notify("deployment.failed", "post_deploy_failed", None, Some(&error))
                .await;
            return Err(DeployError::Rollout(error));
        }

        run.apply(DeployEvent::PostDeploySucceeded)?;
        persist(self.store, self.deployment_id, &run).await?;

        self.notify("deployment.succeeded", "succeeded", Some(&build.image), None)
            .await;

        Ok(run.state())
    }

    async fn notify(&self, event: &str, status: &str, image: Option<&str>, reason: Option<&str>) {
        crate::services::notifications::deployment(
            self.notifications_url,
            self.notifications_secret,
            self.notifications_slack,
            self.application,
            self.environment,
            serde_json::json!({
                "id": self.deployment_id,
                "event": event,
                "status": status,
                "image": image,
                "failure_reason": reason,
            }),
        )
        .await;

        if let Some(email) = self.notifications_email
            && matches!(
                event,
                "deployment.succeeded" | "deployment.failed" | "deployment.cancelled" | "deployment.rolled_back"
            )
            && let Err(error) = laravel::mail::to(email)
                .send(crate::mail::DeploymentMail {
                    application: self.application.to_string(),
                    environment: self.environment.to_string(),
                    status: status.to_string(),
                    image: image.map(ToString::to_string),
                    reason: reason.map(ToString::to_string),
                })
                .await
        {
            tracing::warn!(%error, "deployment email failed");
        }
    }

    async fn is_cancelled(&self) -> Result<bool, DeployError> {
        let status = self
            .store
            .status(self.deployment_id)
            .await
            .map_err(DeployError::Store)?;

        Ok(matches!(status.as_deref(), Some("cancelled") | Some("superseded")))
    }
}

async fn persist<S: DeploymentStore>(store: &S, deployment_id: i64, run: &DeploymentRun) -> Result<(), DeployError> {
    store
        .set_status(deployment_id, run.state())
        .await
        .map_err(DeployError::Store)
}

/// Create a queued deployment for an environment.
pub async fn enqueue(
    environment_id: i64,
    image: Option<String>,
    commit: Option<String>,
    idempotency_key: Option<String>,
) -> laravel::Result<Deployment> {
    enqueue_triggered(environment_id, image, commit, idempotency_key, "manual").await
}

/// Enqueue a deployment with an explicit trigger label (`manual`, `preview`,
/// `webhook`, ...). The active-deployment uniqueness index still applies.
pub async fn enqueue_triggered(
    environment_id: i64,
    image: Option<String>,
    commit: Option<String>,
    idempotency_key: Option<String>,
    triggered_by: &str,
) -> laravel::Result<Deployment> {
    create!(Deployment {
        environment_id,
        commit_sha: commit.unwrap_or_else(|| "HEAD".to_string()),
        status: DeploymentState::Queued.as_str().to_string(),
        triggered_by: triggered_by.to_string(),
        image,
        digest: None,
        failure_reason: None,
        logs: None,
        started_at: None,
        finished_at: None,
        approved_at: None,
        idempotency_key,
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use super::*;
    use crate::services::build::{FakeBuildBackend, plan_for};

    #[derive(Default)]
    struct FakeTarget {
        calls: Mutex<Vec<&'static str>>,
        fail_commands: bool,
        fail_rollout: bool,
        fail_ready: bool,
        fail_post: bool,
        fail_capture: bool,
    }

    impl DeployTarget for FakeTarget {
        async fn run_commands(&self, _plan: &BuildPlan, _build: &BuildOutput) -> Result<(), String> {
            self.calls.lock().unwrap().push("run_commands");
            if self.fail_commands {
                return Err("command failed".to_string());
            }
            Ok(())
        }

        async fn roll_out(&self, _plan: &BuildPlan, _build: &BuildOutput) -> Result<serde_json::Value, String> {
            self.calls.lock().unwrap().push("roll_out");
            if self.fail_rollout {
                return Err("rollout failed".to_string());
            }
            Ok(serde_json::json!({ "healthPath": "/up" }))
        }

        async fn wait_ready(&self, _image: &str) -> Result<(), String> {
            self.calls.lock().unwrap().push("wait_ready");
            if self.fail_ready {
                return Err("not ready".to_string());
            }
            Ok(())
        }

        async fn rollback(&self, _image: &str, _config: Option<&serde_json::Value>) -> Result<(), String> {
            self.calls.lock().unwrap().push("rollback");
            Ok(())
        }

        async fn post_deploy(&self) -> Result<(), String> {
            self.calls.lock().unwrap().push("post_deploy");
            if self.fail_post {
                return Err("post deploy failed".to_string());
            }
            Ok(())
        }

        async fn capture_schedule(&self, _image: &str) -> Result<Option<Vec<String>>, String> {
            self.calls.lock().unwrap().push("capture_schedule");
            if self.fail_capture {
                return Err("schedule failed".to_string());
            }
            Ok(Some(vec!["0 3 * * *".to_string()]))
        }

        async fn restart_workers(&self, _image: &str) -> Result<(), String> {
            self.calls.lock().unwrap().push("restart_workers");
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeStore {
        statuses: Mutex<Vec<DeploymentState>>,
        configs: Mutex<Vec<String>>,
    }

    impl DeploymentStore for FakeStore {
        async fn set_status(&self, _deployment_id: i64, state: DeploymentState) -> Result<(), String> {
            self.statuses.lock().unwrap().push(state);
            Ok(())
        }

        async fn set_build(
            &self,
            _deployment_id: i64,
            _image: &str,
            _digest: &str,
            _logs: &str,
            _commit: Option<&str>,
        ) -> Result<(), String> {
            Ok(())
        }

        async fn set_config(&self, _deployment_id: i64, config: &str) -> Result<(), String> {
            self.configs.lock().unwrap().push(config.to_string());
            Ok(())
        }

        async fn status(&self, _deployment_id: i64) -> Result<Option<String>, String> {
            Ok(None)
        }

        async fn set_failure(&self, _deployment_id: i64, _reason: &str) -> Result<(), String> {
            Ok(())
        }
    }

    fn plan() -> BuildPlan {
        plan_for("siren", "abc123", "siren", "stratus-registry:5000")
    }

    fn job<'a>(
        plan: &'a BuildPlan,
        backend: &'a FakeBuildBackend,
        target: &'a FakeTarget,
        store: &'a FakeStore,
        context: &'a Path,
    ) -> DeployJob<'a, FakeBuildBackend, FakeTarget, FakeStore> {
        DeployJob {
            deployment_id: 7,
            application: "siren",
            environment: "production",
            runtime: "laravel-rust",
            notifications_url: None,
            notifications_secret: None,
            notifications_email: None,
            notifications_slack: None,
            previous_image: Some("siren:previous"),
            previous_config: None,
            plan,
            context,
            backend,
            target,
            store,
        }
    }

    #[tokio::test]
    async fn happy_path_persists_every_transition() {
        let plan = plan();
        let backend = FakeBuildBackend::default();
        let target = FakeTarget::default();
        let store = FakeStore::default();
        let context = PathBuf::from("/workspace");

        let state = job(&plan, &backend, &target, &store, &context).run().await.unwrap();

        assert_eq!(state, DeploymentState::Succeeded);
        assert_eq!(
            *store.statuses.lock().unwrap(),
            [
                DeploymentState::Queued,
                DeploymentState::Building,
                DeploymentState::Deploying,
                DeploymentState::HealthChecking,
                DeploymentState::Live,
                DeploymentState::PostDeploying,
                DeploymentState::Succeeded,
            ]
        );
        assert_eq!(backend.plans.lock().unwrap().len(), 1);
        assert_eq!(
            *store.configs.lock().unwrap(),
            [serde_json::json!({ "healthPath": "/up" }).to_string()]
        );
    }

    #[tokio::test]
    async fn php_deploy_captures_schedule_but_keeps_going_on_failure() {
        let plan = plan();
        let backend = FakeBuildBackend::default();
        let target = FakeTarget {
            fail_capture: true,
            ..Default::default()
        };
        let store = FakeStore::default();
        let context = PathBuf::from("/workspace");

        let job = DeployJob {
            deployment_id: 7,
            application: "phpfx",
            environment: "production",
            runtime: "php-laravel",
            notifications_url: None,
            notifications_secret: None,
            notifications_email: None,
            notifications_slack: None,
            previous_image: None,
            previous_config: None,
            plan: &plan,
            context: &context,
            backend: &backend,
            target: &target,
            store: &store,
        };
        let state = job.run().await.unwrap();

        assert_eq!(state, DeploymentState::Succeeded);
        assert!(target.calls.lock().unwrap().contains(&"capture_schedule"));
        assert!(target.calls.lock().unwrap().contains(&"restart_workers"));
    }

    #[tokio::test]
    async fn go_deploy_captures_schedule_and_rust_does_not() {
        let plan = plan();
        let backend = FakeBuildBackend::default();
        let target = FakeTarget::default();
        let store = FakeStore::default();
        let context = PathBuf::from("/workspace");

        let job = DeployJob {
            deployment_id: 7,
            application: "gofx",
            environment: "production",
            runtime: "laravel-go",
            notifications_url: None,
            notifications_secret: None,
            notifications_email: None,
            notifications_slack: None,
            previous_image: None,
            previous_config: None,
            plan: &plan,
            context: &context,
            backend: &backend,
            target: &target,
            store: &store,
        };
        assert_eq!(job.run().await.unwrap(), DeploymentState::Succeeded);
        assert!(target.calls.lock().unwrap().contains(&"capture_schedule"));

        let target = FakeTarget::default();
        let store = FakeStore::default();
        let job = job_with_runtime(&plan, &backend, &target, &store, &context, "siren", "laravel-rust");
        assert_eq!(job.run().await.unwrap(), DeploymentState::Succeeded);
        assert!(!target.calls.lock().unwrap().contains(&"capture_schedule"));
    }

    #[allow(clippy::too_many_arguments)]
    fn job_with_runtime<'a>(
        plan: &'a BuildPlan,
        backend: &'a FakeBuildBackend,
        target: &'a FakeTarget,
        store: &'a FakeStore,
        context: &'a Path,
        application: &'a str,
        runtime: &'a str,
    ) -> DeployJob<'a, FakeBuildBackend, FakeTarget, FakeStore> {
        DeployJob {
            deployment_id: 7,
            application,
            environment: "production",
            runtime,
            notifications_url: None,
            notifications_secret: None,
            notifications_email: None,
            notifications_slack: None,
            previous_image: None,
            previous_config: None,
            plan,
            context,
            backend,
            target,
            store,
        }
    }

    #[tokio::test]
    async fn build_failure_stops_before_rollout() {
        struct FailingBackend;

        impl BuildBackend for FailingBackend {
            async fn build(&self, _plan: &BuildPlan, _context: &Path) -> Result<BuildOutput, BuildError> {
                Err(BuildError::Metadata("boom".to_string()))
            }
        }

        let plan = plan();
        let target = FakeTarget::default();
        let store = FakeStore::default();
        let context = PathBuf::from("/workspace");
        let backend = FailingBackend;

        let result = DeployJob {
            deployment_id: 7,
            application: "siren",
            environment: "production",
            runtime: "laravel-rust",
            notifications_url: None,
            notifications_secret: None,
            notifications_email: None,
            notifications_slack: None,
            previous_image: None,
            previous_config: None,
            plan: &plan,
            context: &context,
            backend: &backend,
            target: &target,
            store: &store,
        }
        .run()
        .await;

        assert!(result.is_err());
        assert_eq!(
            *store.statuses.lock().unwrap(),
            [
                DeploymentState::Queued,
                DeploymentState::Building,
                DeploymentState::BuildFailed
            ]
        );
        assert!(target.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn rollout_failure_is_deploy_failed() {
        let plan = plan();
        let backend = FakeBuildBackend::default();
        let target = FakeTarget {
            fail_rollout: true,
            ..Default::default()
        };
        let store = FakeStore::default();
        let context = PathBuf::from("/workspace");

        let result = job(&plan, &backend, &target, &store, &context).run().await;

        assert!(result.is_err());
        assert_eq!(
            *store.statuses.lock().unwrap(),
            [
                DeploymentState::Queued,
                DeploymentState::Building,
                DeploymentState::Deploying,
                DeploymentState::DeployFailed,
            ]
        );
    }

    #[tokio::test]
    async fn readiness_failure_never_switches_traffic() {
        let plan = plan();
        let backend = FakeBuildBackend::default();
        let target = FakeTarget {
            fail_ready: true,
            ..Default::default()
        };
        let store = FakeStore::default();
        let context = PathBuf::from("/workspace");

        let result = job(&plan, &backend, &target, &store, &context).run().await;

        assert!(result.is_err());
        let statuses = store.statuses.lock().unwrap().clone();
        assert!(statuses.contains(&DeploymentState::HealthFailed));
        assert!(!statuses.contains(&DeploymentState::Live));
        assert!(target.calls.lock().unwrap().contains(&"rollback"));
    }

    #[tokio::test]
    async fn post_deploy_failure_keeps_the_release_live() {
        let plan = plan();
        let backend = FakeBuildBackend::default();
        let target = FakeTarget {
            fail_post: true,
            ..Default::default()
        };
        let store = FakeStore::default();
        let context = PathBuf::from("/workspace");

        let result = job(&plan, &backend, &target, &store, &context).run().await;

        assert!(result.is_err());
        let statuses = store.statuses.lock().unwrap().clone();
        assert!(statuses.contains(&DeploymentState::Live));
        assert_eq!(statuses.last(), Some(&DeploymentState::PostDeployFailed));
        assert!(DeploymentState::PostDeployFailed.serves_traffic());
    }

    #[tokio::test]
    async fn deploy_command_failure_stops_before_rollout() {
        let plan = plan();
        let backend = FakeBuildBackend::default();
        let target = FakeTarget {
            fail_commands: true,
            ..Default::default()
        };
        let store = FakeStore::default();
        let context = PathBuf::from("/workspace");

        let result = job(&plan, &backend, &target, &store, &context).run().await;

        assert!(result.is_err());
        assert_eq!(
            *store.statuses.lock().unwrap(),
            [
                DeploymentState::Queued,
                DeploymentState::Building,
                DeploymentState::Deploying,
                DeploymentState::DeployFailed,
            ]
        );
        assert_eq!(*target.calls.lock().unwrap(), ["run_commands"]);
    }
}
