//! Real implementations of the deploy job's ports.
//!
//! `DatabaseDeploymentStore` persists status transitions; `OperatorDeployTarget`
//! updates the `Environment` CR and waits for the operator's Deployment.

use std::time::Duration;

use k8s_openapi::api::apps::v1::Deployment as K8sDeployment;
use kube::api::{Api, ApiResource, DynamicObject, Patch, PatchParams};
use laravel::model::update;
use serde_json::json;

use crate::jobs::deploy::{DeployTarget, DeploymentStore};
use crate::models::Deployment;
use crate::services::build::{BuildOutput, BuildPlan};
use stratus_domain::DeploymentState;

#[derive(Debug, Default)]
pub struct DatabaseDeploymentStore;

impl DeploymentStore for DatabaseDeploymentStore {
    async fn set_status(&self, deployment_id: i64, state: DeploymentState) -> Result<(), String> {
        let mut deployment = Deployment::find_or_fail(deployment_id)
            .await
            .map_err(|error| error.to_string())?;

        update!(deployment {
            status: state.as_str().to_string()
        })
        .await
        .map_err(|error| error.to_string())?;

        Ok(())
    }

    async fn set_build(&self, deployment_id: i64, image: &str, digest: &str, logs: &str) -> Result<(), String> {
        let mut deployment = Deployment::find_or_fail(deployment_id)
            .await
            .map_err(|error| error.to_string())?;

        update!(deployment {
            image: Some(image.to_string()),
            digest: Some(digest.to_string()),
            logs: Some(logs.to_string()),
            started_at: Some(laravel::now()),
        })
        .await
        .map_err(|error| error.to_string())?;

        Ok(())
    }

    async fn status(&self, deployment_id: i64) -> Result<Option<String>, String> {
        match Deployment::find(deployment_id).await {
            Ok(Some(deployment)) => Ok(Some(deployment.status)),
            Ok(None) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    async fn set_failure(&self, deployment_id: i64, reason: &str) -> Result<(), String> {
        let mut deployment = Deployment::find_or_fail(deployment_id)
            .await
            .map_err(|error| error.to_string())?;

        update!(deployment {
            failure_reason: Some(reason.to_string()),
            finished_at: Some(laravel::now()),
        })
        .await
        .map_err(|error| error.to_string())?;

        Ok(())
    }
}

pub struct OperatorDeployTarget {
    client: kube::Client,
    namespace: String,
    environment: String,
}

impl OperatorDeployTarget {
    pub async fn connect(namespace: impl Into<String>, environment: impl Into<String>) -> Result<Self, kube::Error> {
        Ok(Self {
            client: kube::Client::try_default().await?,
            namespace: namespace.into(),
            environment: environment.into(),
        })
    }

    fn environments(&self) -> Api<DynamicObject> {
        let resource = ApiResource {
            group: "stratus.dev".to_string(),
            version: "v1alpha1".to_string(),
            api_version: "stratus.dev/v1alpha1".to_string(),
            kind: "Environment".to_string(),
            plural: "environments".to_string(),
        };

        Api::namespaced_with(self.client.clone(), &self.namespace, &resource)
    }
}

impl DeployTarget for OperatorDeployTarget {
    async fn roll_out(&self, _plan: &BuildPlan, build: &BuildOutput) -> Result<(), String> {
        self.environments()
            .patch(
                &self.environment,
                &PatchParams::default(),
                &Patch::Merge(json!({ "spec": { "image": build.image } })),
            )
            .await
            .map_err(|error| error.to_string())?;

        Ok(())
    }

    async fn wait_ready(&self) -> Result<(), String> {
        let deployments: Api<K8sDeployment> = Api::namespaced(self.client.clone(), &self.namespace);

        for _ in 0..90 {
            if let Ok(Some(deployment)) = deployments.get_opt(&self.environment).await {
                let generation = deployment.metadata.generation.unwrap_or(0);
                let desired = deployment.spec.as_ref().and_then(|spec| spec.replicas).unwrap_or(1);
                let status = deployment.status.unwrap_or_default();
                let observed = status.observed_generation.unwrap_or(0);
                let updated = status.updated_replicas.unwrap_or(0);
                let available = status.available_replicas.unwrap_or(0);
                let unavailable = status.unavailable_replicas.unwrap_or(0);
                let failed = status.conditions.unwrap_or_default().iter().any(|condition| {
                    condition.type_ == "Progressing"
                        && (condition.status == "False"
                            || condition.reason.as_deref() == Some("ProgressDeadlineExceeded"))
                });

                if failed {
                    return Err("rollout deadline exceeded".to_string());
                }

                // The old ReplicaSet can still be ready while the new one is
                // rolling out, so require the observed generation and updated
                // replicas to catch up instead of accepting any ready pod.
                if observed >= generation && updated >= desired && available >= desired && unavailable == 0 {
                    return Ok(());
                }
            }

            tokio::time::sleep(Duration::from_secs(2)).await;
        }

        Err("deployment did not finish rolling out within 180 seconds".to_string())
    }

    async fn post_deploy(&self) -> Result<(), String> {
        Ok(())
    }
}
