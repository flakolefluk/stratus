//! Cluster registry endpoints (platform admin only).

use laravel::prelude::*;
use serde_json::json;

use crate::services::access;
use crate::services::clusters;

#[laravel::input]
#[validate(anyone)]
pub struct StoreCluster {
    /// Short slug used by deploys and the CLI.
    #[validate(required, max_length(63))]
    name: String,
    /// Informational API URL.
    #[validate(required, max_length(255))]
    api_url: String,
    /// Namespace the control plane creates resources in.
    #[validate(max_length(63))]
    namespace: Option<String>,
    /// Public edge URL of a gateway in this cluster (optional).
    #[validate(max_length(255))]
    gateway_url: Option<String>,
    /// Namespace the edge gateway runs in (default `stratus-edge`).
    #[validate(max_length(63))]
    edge_namespace: Option<String>,
    /// Kubeconfig YAML; sealed at rest.
    #[validate(required, max_length(16384))]
    kubeconfig: String,
}

pub async fn index_json() -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    match clusters::list().await {
        Ok(clusters) => Json(json!({ "data": clusters })).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn store(Valid(form): Valid<StoreCluster>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    let name = form.name.trim().to_string();
    if name.is_empty()
        || !name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
    {
        return (StatusCode::UNPROCESSABLE_ENTITY, "name must be a slug").into_response();
    }

    let namespace = form
        .namespace
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("default")
        .to_string();

    match clusters::create(
        &name,
        form.api_url.trim(),
        &namespace,
        form.gateway_url.as_deref(),
        form.edge_namespace.as_deref(),
        &form.kubeconfig,
    )
    .await
    {
        Ok(cluster) => {
            crate::services::audit::record(
                "cluster.created",
                "cluster",
                &name,
                json!({
                    "api_url": form.api_url,
                    "namespace": namespace,
                    "gateway_url": form.gateway_url,
                    "edge_namespace": form.edge_namespace,
                }),
            )
            .await;
            Json(cluster).into_response()
        }
        Err(error) if error.contains("already exists") => (StatusCode::CONFLICT, error).into_response(),
        Err(error) => (StatusCode::UNPROCESSABLE_ENTITY, error).into_response(),
    }
}

pub async fn destroy(Params(cluster): Params<String>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    match clusters::remove(&cluster).await {
        Ok(()) => {
            crate::services::audit::record("cluster.deleted", "cluster", &cluster, json!({})).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(error) if error.contains("not found") => (StatusCode::NOT_FOUND, error).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

pub async fn health(Params(cluster): Params<String>) -> Response {
    if let Err(response) = access::require_platform_admin().await {
        return response;
    }

    match clusters::health(&cluster).await {
        Ok(health) => Json(health).into_response(),
        Err(error) if error.contains("not found") => (StatusCode::NOT_FOUND, error).into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}
