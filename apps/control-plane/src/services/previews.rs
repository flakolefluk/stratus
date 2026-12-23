//! Creates and removes `Preview` resources in the cluster.
//!
//! The operator turns a `Preview` into a derived `Environment`; the control
//! plane only owns the request-shaped object.

use std::collections::BTreeSet;

use kube::api::{Api, ApiResource, DeleteParams, DynamicObject, Patch, PatchParams};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Application, Environment, Preview};
use crate::services::audit;
use crate::services::notifications;
use crate::services::preview_branches::{BranchUrl, is_branch_database};

pub struct PreviewTarget {
    client: kube::Client,
    namespace: String,
}

pub struct PreviewSpecInput<'a> {
    pub name: &'a str,
    pub application: &'a str,
    pub pull_request: i64,
    pub branch: &'a str,
    pub host: &'a str,
    pub base_environment: Option<&'a str>,
    pub image: Option<&'a str>,
    pub env: Option<&'a std::collections::BTreeMap<String, String>>,
    pub replicas: Option<i64>,
    pub scale_to_zero: Option<bool>,
    pub sleep_timeout_seconds: Option<i64>,
    pub resources: Option<Vec<String>>,
}

/// Public preview host: `pr-<number>.<preview suffix or base domain>`. Falls
/// back to the legacy `<application>` form in local fixtures without a base
/// domain configured.
pub fn default_host(application: &Application, pull_request: i64) -> String {
    let suffix = std::env::var("STRATUS_PREVIEW_HOST_SUFFIX")
        .ok()
        .or_else(|| std::env::var("STRATUS_BASE_DOMAIN").ok())
        .map(|value| value.trim().trim_start_matches('.').to_string())
        .filter(|value| !value.is_empty());

    match suffix {
        Some(suffix) => format!("pr-{pull_request}.{suffix}"),
        None => stratus_domain::preview::host(None, &application.slug, pull_request as u64),
    }
}

/// Managed resources the application shares with previews.
pub async fn attachable_resources(application: &crate::models::Application) -> Result<Vec<String>, String> {
    let scope = crate::services::clusters::ResourceScope::for_application(application).await?;
    let target = scope.resources();
    let mut names = Vec::new();

    for (kind, plural) in [("Database", "databases"), ("Cache", "caches"), ("Queue", "queues")] {
        for resource in target.list(kind, plural, &application.slug).await? {
            let preview = resource
                .pointer("/spec/preview")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true);
            if let Some(name) = resource.get("name").and_then(serde_json::Value::as_str)
                && preview
            {
                names.push(name.to_string());
            }
        }
    }

    Ok(names)
}

impl PreviewTarget {
    pub async fn connect(namespace: impl Into<String>) -> Result<Self, kube::Error> {
        Ok(Self {
            client: kube::Client::try_default().await?,
            namespace: namespace.into(),
        })
    }

    /// Use an already-resolved client and namespace (multi-cluster routing).
    pub fn with_client(client: kube::Client, namespace: impl Into<String>) -> Self {
        Self {
            client,
            namespace: namespace.into(),
        }
    }

    fn previews(&self) -> Api<DynamicObject> {
        let resource = ApiResource {
            group: "stratus.dev".to_string(),
            version: "v1alpha1".to_string(),
            api_version: "stratus.dev/v1alpha1".to_string(),
            kind: "Preview".to_string(),
            plural: "previews".to_string(),
        };

        Api::namespaced_with(self.client.clone(), &self.namespace, &resource)
    }

    /// Create or update a preview. The operator owns everything downstream.
    pub async fn apply(&self, input: PreviewSpecInput<'_>) -> Result<(), String> {
        let mut spec = json!({
            "application": input.application,
            "pullRequest": input.pull_request,
            "branch": input.branch,
            "hosts": [input.host],
        });

        if let Some(environment) = input.base_environment {
            spec["environment"] = json!(environment);
        }
        if let Some(image) = input.image {
            spec["image"] = json!(image);
        }
        if let Some(env) = input.env {
            spec["env"] = json!(env);
        }
        if let Some(replicas) = input.replicas {
            spec["replicas"] = json!(replicas);
        }
        if let Some(scale_to_zero) = input.scale_to_zero {
            spec["scaleToZero"] = json!(scale_to_zero);
        }
        if let Some(sleep_timeout_seconds) = input.sleep_timeout_seconds {
            spec["sleepTimeoutSeconds"] = json!(sleep_timeout_seconds);
        }
        if let Some(resources) = &input.resources {
            spec["resources"] = json!(resources);
        }

        let body = json!({
            "apiVersion": "stratus.dev/v1alpha1",
            "kind": "Preview",
            "metadata": {
                "name": input.name,
                "namespace": self.namespace,
            },
            "spec": spec,
        });

        self.previews()
            .patch(
                input.name,
                &PatchParams::apply("stratus-control-plane").force(),
                &Patch::Apply(body),
            )
            .await
            .map_err(|error| error.to_string())?;

        audit::record(
            "preview.upserted",
            "preview",
            input.name,
            json!({
                "application": input.application,
                "pull_request": input.pull_request,
                "branch": input.branch,
            }),
        )
        .await;

        Ok(())
    }

    /// Read a preview's spec, if it exists.
    pub async fn spec(&self, name: &str) -> Result<Option<serde_json::Value>, String> {
        let Some(preview) = self.previews().get_opt(name).await.map_err(|error| error.to_string())? else {
            return Ok(None);
        };

        Ok(Some(preview.data.get("spec").cloned().unwrap_or_else(|| json!({}))))
    }

    /// Replace a preview's spec with the given value.
    pub async fn apply_spec(&self, name: &str, spec: serde_json::Value) -> Result<(), String> {
        let body = json!({
            "apiVersion": "stratus.dev/v1alpha1",
            "kind": "Preview",
            "metadata": {
                "name": name,
                "namespace": self.namespace,
            },
            "spec": spec,
        });

        self.previews()
            .patch(
                name,
                &PatchParams::apply("stratus-control-plane").force(),
                &Patch::Apply(body),
            )
            .await
            .map_err(|error| error.to_string())?;

        Ok(())
    }

    /// Set or clear the image override in a preview's spec, preserving the
    /// rest of the spec. Used by preview builds once an image is ready.
    pub async fn set_image(&self, name: &str, image: Option<&str>) -> Result<(), String> {
        let Some(mut spec) = self.spec(name).await? else {
            return Err(format!("preview {name} not found"));
        };

        match image {
            Some(image) => {
                spec["image"] = json!(image);
            }
            None => {
                if let Some(object) = spec.as_object_mut() {
                    object.remove("image");
                }
            }
        }

        self.apply_spec(name, spec).await
    }

    /// Read the operator-reported status, if the preview exists.
    pub async fn status(&self, name: &str) -> Result<Option<String>, String> {
        let preview = self.previews().get_opt(name).await.map_err(|error| error.to_string())?;

        let Some(preview) = preview else {
            return Ok(None);
        };

        let ready = preview
            .data
            .pointer("/status/ready")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);

        Ok(Some(if ready { "ready" } else { "provisioning" }.to_string()))
    }

    /// Delete a preview. Missing previews are already in the desired state.
    pub async fn delete(&self, name: &str) -> Result<(), String> {
        let previews = self.previews();

        if previews
            .get_opt(name)
            .await
            .map_err(|error| error.to_string())?
            .is_none()
        {
            return Ok(());
        }

        previews
            .delete(name, &DeleteParams::default())
            .await
            .map_err(|error| error.to_string())?;

        audit::record("preview.deleted", "preview", name, json!({})).await;

        Ok(())
    }
}

/// Body of the pull-request comment for a preview, including build state.
pub fn comment_body(preview: &Preview) -> String {
    let scheme = std::env::var("STRATUS_PREVIEW_URL_SCHEME").unwrap_or_else(|_| "https".to_string());
    let url = match std::env::var("STRATUS_PREVIEW_URL_PORT") {
        Ok(port) => format!("{scheme}://{}:{port}", preview.host),
        Err(_) => format!("{scheme}://{}", preview.host),
    };
    let mut body = format!("Stratus preview: {url}");
    let status = preview.status.as_str();
    let commit = preview
        .commit_sha
        .as_deref()
        .filter(|sha| !sha.is_empty())
        .map(|sha| format!(" · {}", &sha[..sha.len().min(7)]))
        .unwrap_or_default();
    body.push_str(&format!("\n\nStatus: {status}{commit}"));
    if let Some(reason) = preview
        .failure_reason
        .as_deref()
        .filter(|reason| !reason.trim().is_empty())
    {
        body.push_str(&format!(
            "\n\n```\n{}\n```",
            reason.chars().take(600).collect::<String>()
        ));
    }
    body
}

/// Update the pull-request comment Stratus already posted, if any. Failures
/// are swallowed so a build never fails because GitHub is unreachable.
pub async fn sync_comment(preview: &Preview) {
    let Some(id) = preview.github_comment_id else {
        return;
    };
    let Ok(application) = Application::find_or_fail(preview.application_id).await else {
        return;
    };
    let Some(repository) = application
        .repository
        .as_deref()
        .filter(|repository| repository.contains('/'))
    else {
        return;
    };
    if !crate::http::handlers::previews::update_comment_public(repository, id, comment_body(preview)).await {
        tracing::debug!(preview_id = preview.id, comment = id, "preview comment update skipped");
    }
}

/// Delete a preview, its derived environment, and its database branch.
pub async fn delete_preview(application: &Application, preview: Preview) -> Result<(), String> {
    let name = stratus_domain::preview::environment_name(&application.slug, preview.pull_request as u64);
    let _ = crate::services::preview_build::cancel_for_environment(preview.environment_id).await;
    let mut hosts = vec![preview.host.clone()];

    if let Ok(scope) = crate::services::clusters::ResourceScope::for_application(application).await {
        let target = scope.previews();
        if let Ok(Some(spec)) = target.spec(&name).await {
            if let Some(list) = spec.get("hosts").and_then(serde_json::Value::as_array) {
                hosts.extend(
                    list.iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(ToString::to_string),
                );
            }
            if let Some(branch_url) = spec.pointer("/env/DATABASE_URL").and_then(serde_json::Value::as_str)
                && BranchUrl::parse(branch_url).is_some_and(|url| is_branch_database(&url.database))
            {
                let branches = scope.preview_branches();
                let _ = branches.drop_branch(&name, branch_url).await;
            }
        }

        target.delete(&name).await?;
    }

    let environment_id = preview.environment_id;
    let pull_request = preview.pull_request;
    let host = preview.host.clone();
    preview.delete().await.map_err(|error| error.to_string())?;

    if let Some(environment) = Environment::query()
        .filter(Environment::id.eq(environment_id))
        .first()
        .await
        .map_err(|error| error.to_string())?
    {
        environment.delete().await.map_err(|error| error.to_string())?;
    }

    let mut seen = BTreeSet::new();
    for hostname in hosts {
        let hostname = hostname.trim().trim_end_matches('.').to_ascii_lowercase();
        if hostname.is_empty() || !seen.insert(hostname.clone()) {
            continue;
        }
        if let Err(error) = crate::services::certificates::remove(&hostname).await {
            tracing::warn!(%error, %hostname, "certificate removal failed");
        }
    }

    notifications::event(
        application.notifications_url.as_deref(),
        application.notifications_secret.as_deref(),
        json!({
            "event": "preview.deleted",
            "application": application.slug,
            "pull_request": pull_request,
            "host": host,
        }),
    )
    .await;

    Ok(())
}

/// List or delete previews older than a cutoff.
pub async fn prune(
    older_than_days: u32,
    application: Option<&str>,
    pull_request: Option<i64>,
    dry_run: bool,
) -> Result<(usize, Vec<serde_json::Value>), String> {
    let mut query =
        Preview::query().filter(Preview::created_at.lt(laravel::now().minus(i64::from(older_than_days).days())));

    if let Some(application) = application {
        let Some(application) = Application::query()
            .filter(Application::slug.eq(application.to_string()))
            .first()
            .await
            .map_err(|error| error.to_string())?
        else {
            return Ok((0, Vec::new()));
        };

        query = query.filter(Preview::application_id.eq(application.id));
    }

    if let Some(pull_request) = pull_request {
        query = query.filter(Preview::pull_request.eq(pull_request));
    }

    let previews = query
        .order_by(Preview::created_at.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let mut pruned = Vec::new();

    for preview in previews {
        let application = Application::find_or_fail(preview.application_id)
            .await
            .map_err(|error| error.to_string())?;

        if !dry_run {
            delete_preview(&application, preview.clone()).await?;
        }

        pruned.push(json!({
            "id": preview.id,
            "application": application.slug,
            "pull_request": preview.pull_request,
            "host": preview.host,
            "created_at": preview.created_at,
        }));
    }

    let count = pruned.len();

    Ok((count, pruned))
}
