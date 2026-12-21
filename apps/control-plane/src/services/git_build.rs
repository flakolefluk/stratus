//! Shared git-source build setup for deployments and previews.
//!
//! Keeps runtime/build-plan selection, BuildKit/in-cluster backend choice, and
//! git clone credentials in one place so PR previews build exactly like
//! production environments for every supported runtime.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::models::Application;
use crate::services::build::{
    BuildBackendKind, BuildKitBackend, BuildPlan, base_image_override, build_secret_values, plan_for_runtime_with_root,
};
use crate::services::build_job::{InClusterBuildBackend, wants_in_cluster};

/// Build a plan for an application at a unique image tag.
pub fn plan(application: &Application, tag: &str, build_env: &BTreeMap<String, String>) -> Result<BuildPlan, String> {
    let registry = std::env::var("STRATUS_REGISTRY").unwrap_or_else(|_| "stratus-registry:5000".to_string());
    let base_image = base_image_override(&application.runtime, |key| std::env::var(key).ok());
    let commands = application.build_command_list().or_else(|| {
        std::env::var("STRATUS_BUILD_COMMANDS").ok().map(|commands| {
            commands
                .split(',')
                .map(str::trim)
                .filter(|command| !command.is_empty())
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        })
    });

    plan_for_runtime_with_root(
        &application.runtime,
        &application.slug,
        tag,
        &application.slug,
        &registry,
        base_image.as_deref(),
        commands,
        (!build_env.is_empty()).then_some(build_env),
        application.root_directory.as_deref(),
    )
}

/// Resolve the build backend for an application branch. `source_repository`
/// optionally overrides the clone source (for example an allowed fork PR).
pub async fn backend(
    application: &Application,
    branch: &str,
    commit: Option<&str>,
    namespace: &str,
    plan: &BuildPlan,
    build_env: &BTreeMap<String, String>,
    source_repository: Option<&str>,
) -> Result<(BuildBackendKind, PathBuf), String> {
    let build_secrets = build_secret_values(&plan.build_secrets, build_env);
    let context = PathBuf::from(std::env::var("STRATUS_SOURCE_ROOT").unwrap_or_else(|_| "/workspace".to_string()));
    let build_mode = std::env::var("STRATUS_BUILD_IN_CLUSTER").unwrap_or_else(|_| "auto".to_string());
    let repository = source_repository
        .map(str::trim)
        .filter(|repository| !repository.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            application
                .repository
                .clone()
                .filter(|repository| !repository.trim().is_empty())
        });
    let in_cluster = wants_in_cluster(&build_mode, repository.as_deref());
    let application_buildkit = remote_buildkit(application.buildkit_addr.as_deref());

    let backend = if let Some(addr) = application_buildkit {
        BuildBackendKind::BuildKit(BuildKitBackend::new(addr, true))
    } else if in_cluster {
        let repository =
            repository.ok_or_else(|| "application has no repository; set one before building".to_string())?;
        let mut backend = InClusterBuildBackend::new(namespace.to_string(), repository, branch.to_string())
            .with_commit(commit.map(ToString::to_string))
            .with_build_secrets(build_secrets);
        let token = match crate::services::github::token_for(application.organization_id).await {
            Ok(Some(token)) => Some(token),
            _ => match crate::services::gitlab::token_for(application.organization_id).await {
                Ok(Some(token)) => Some(token),
                _ => crate::services::bitbucket::token_for(application.organization_id)
                    .await
                    .ok()
                    .flatten(),
            },
        };
        if let Some(token) = token {
            backend.git_token = Some(token);
        }
        BuildBackendKind::InCluster(backend)
    } else {
        BuildBackendKind::BuildKit(BuildKitBackend::new(
            std::env::var("STRATUS_BUILDKIT_ADDR").unwrap_or_else(|_| "tcp://127.0.0.1:1234".to_string()),
            true,
        ))
    };

    Ok((backend, context))
}

fn remote_buildkit(configured: Option<&str>) -> Option<String> {
    configured
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}
