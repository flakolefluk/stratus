use std::collections::BTreeMap;

use k8s_openapi::ByteString;
use k8s_openapi::api::core::v1::Secret;
use kube::api::{Api, Patch, PatchParams};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::models::{Application, Bucket};
use crate::services::access::{self, Access};
use crate::services::s3::S3Target;

#[laravel::input]
#[validate(anyone)]
pub struct CreateBucket {
    #[validate(required, max_length(63))]
    name: String,
    /// S3 endpoint; falls back to `STRATUS_S3_ENDPOINT` (bundled MinIO).
    #[validate(max_length(512))]
    endpoint: Option<String>,
    #[validate(required, max_length(255))]
    bucket_name: String,
    #[validate(max_length(64))]
    region: Option<String>,
    path_style: Option<bool>,
    #[validate(required, max_length(255))]
    access_key_id: String,
    #[validate(required, max_length(512))]
    secret_access_key: String,
}

/// The request endpoint, or the platform default (bundled object storage).
fn resolve_endpoint(endpoint: Option<&str>) -> Option<String> {
    endpoint
        .map(str::trim)
        .filter(|endpoint| !endpoint.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            std::env::var("STRATUS_S3_ENDPOINT")
                .ok()
                .map(|endpoint| endpoint.trim().to_string())
                .filter(|endpoint| !endpoint.is_empty())
        })
}

fn env_secret(name: &str, form: &CreateBucket, namespace: &str) -> Secret {
    let mut data = BTreeMap::new();
    let mut insert = |key: &str, value: String| {
        data.insert(key.to_string(), ByteString(value.into_bytes()));
    };
    insert("AWS_ACCESS_KEY_ID", form.access_key_id.clone());
    insert("AWS_SECRET_ACCESS_KEY", form.secret_access_key.clone());
    insert(
        "AWS_DEFAULT_REGION",
        form.region.clone().unwrap_or_else(|| "us-east-1".to_string()),
    );
    insert(
        "AWS_ENDPOINT_URL",
        form.endpoint
            .as_deref()
            .unwrap_or_default()
            .trim_end_matches('/')
            .to_string(),
    );
    insert("AWS_BUCKET", form.bucket_name.clone());
    insert(
        "AWS_USE_PATH_STYLE_ENDPOINT",
        form.path_style.unwrap_or(false).to_string(),
    );
    insert("FILESYSTEM_DISK", "s3".to_string());

    Secret {
        metadata: k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta {
            name: Some(format!("{name}-env")),
            namespace: Some(namespace.to_string()),
            ..Default::default()
        },
        data: Some(data),
        type_: Some("Opaque".to_string()),
        ..Default::default()
    }
}

pub async fn index_json(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    match Bucket::query()
        .filter(Bucket::application_id.eq(application.id))
        .order_by(Bucket::name.asc())
        .get()
        .await
    {
        Ok(buckets) => Json(buckets).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

/// Download the bucket audit timeline as CSV.
pub async fn activity_csv(bucket: Bucket) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    let csv = crate::services::audit::subject_csv("bucket", &bucket.name, 500).await;
    crate::services::exports::csv_download(csv, &format!("{}-activity.csv", bucket.name))
}

/// Download an application's attached buckets as CSV.
pub async fn export(application: Application) -> Response {
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }
    let buckets = match Bucket::query()
        .filter(Bucket::application_id.eq(application.id))
        .order_by(Bucket::name.asc())
        .get()
        .await
    {
        Ok(buckets) => buckets,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };

    let mut csv = String::from("name,endpoint,region,bucket_name,path_style,created_at\n");
    for bucket in buckets {
        csv.push_str(&format!(
            "{},{},{},{},{},{}\n",
            crate::services::exports::csv_field(&bucket.name),
            crate::services::exports::csv_field(&bucket.endpoint),
            crate::services::exports::csv_field(&bucket.region),
            crate::services::exports::csv_field(&bucket.bucket_name),
            bucket.path_style,
            crate::services::exports::csv_field(&bucket.created_at.to_string()),
        ));
    }

    crate::services::exports::csv_download(csv, &format!("{}-buckets.csv", application.slug))
}

pub async fn show(bucket: Bucket) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    Json(bucket).into_response()
}

pub async fn store(
    application: Application,
    headers: laravel::axum::http::HeaderMap,
    Valid(form): Valid<CreateBucket>,
) -> Response {
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    let Some(endpoint) = resolve_endpoint(form.endpoint.as_deref()) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "endpoint is required (set STRATUS_S3_ENDPOINT for bundled object storage)",
        )
            .into_response();
    };
    let mut form = form;
    form.endpoint = Some(endpoint);

    let key = crate::services::idempotency::key(&headers);
    if let Some(key) = key.as_deref() {
        match crate::services::idempotency::lookup(application.id, key, "bucket").await {
            Ok(crate::services::idempotency::Lookup::Hit(body)) => return Json(body).into_response(),
            Ok(crate::services::idempotency::Lookup::Conflict(message)) => {
                return (StatusCode::CONFLICT, message).into_response();
            }
            Ok(crate::services::idempotency::Lookup::Miss) => {}
            Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
        }
    }

    if let Ok(Some(_)) = Bucket::query().filter(Bucket::name.eq(form.name.clone())).first().await {
        return (StatusCode::CONFLICT, "bucket name is already used").into_response();
    }

    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let secrets: Api<Secret> = Api::namespaced(scope.client.clone(), &scope.namespace);
    let secret = env_secret(&form.name, &form, &scope.namespace);
    if let Err(error) = secrets
        .patch(
            &format!("{}-env", form.name),
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(secret),
        )
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response();
    }

    let bucket = match create!(Bucket {
        application_id: application.id,
        name: form.name.clone(),
        endpoint: form
            .endpoint
            .as_deref()
            .unwrap_or_default()
            .trim_end_matches('/')
            .to_string(),
        region: form.region.unwrap_or_else(|| "us-east-1".to_string()),
        bucket_name: form.bucket_name,
        path_style: form.path_style.unwrap_or(false),
    })
    .await
    {
        Ok(bucket) => bucket,
        Err(error) if laravel::db::is_unique_violation(&error) => {
            // A concurrent request may have attached the same bucket first.
            if let Some(key) = key.as_deref()
                && let Ok(crate::services::idempotency::Lookup::Hit(body)) =
                    crate::services::idempotency::lookup(application.id, key, "bucket").await
            {
                return Json(body).into_response();
            }
            // The Secret belongs to the request that won the name.
            return (StatusCode::CONFLICT, "bucket name is already used").into_response();
        }
        Err(error) => {
            let _ = secrets.delete(&format!("{}-env", form.name), &Default::default()).await;
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    };

    crate::services::audit::record(
        "bucket.created",
        "bucket",
        &bucket.name,
        serde_json::json!({
            "application": application.slug,
            "endpoint": bucket.endpoint,
            "credentials_set": true,
        }),
    )
    .await;

    let body = serde_json::to_value(&bucket).unwrap_or(serde_json::Value::Null);
    if let Some(key) = key.as_deref()
        && let Err(error) =
            crate::services::idempotency::remember(application.id, key, "bucket", &bucket.name, &body).await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error).into_response();
    }

    Json(body).into_response()
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateBucket {
    #[validate(max_length(512))]
    endpoint: Option<String>,
    #[validate(max_length(64))]
    region: Option<String>,
    #[validate(max_length(255))]
    bucket_name: Option<String>,
    path_style: Option<bool>,
    #[validate(max_length(255))]
    access_key_id: Option<String>,
    #[validate(max_length(255))]
    secret_access_key: Option<String>,
}

/// Update bucket settings and/or rotate its credentials.
pub async fn update(mut bucket: Bucket, Valid(form): Valid<UpdateBucket>) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    let credentials = (
        form.access_key_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty()),
        form.secret_access_key
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty()),
    );
    if credentials.0.is_some() != credentials.1.is_some() {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "access_key_id and secret_access_key must be provided together",
        )
            .into_response();
    }
    let endpoint = form
        .endpoint
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.trim_end_matches('/').to_string());
    let bucket_name = form
        .bucket_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string);

    if endpoint.is_none()
        && form.region.is_none()
        && bucket_name.is_none()
        && form.path_style.is_none()
        && credentials.0.is_none()
    {
        return (StatusCode::UNPROCESSABLE_ENTITY, "no fields to update").into_response();
    }

    if let Some(endpoint) = endpoint.clone()
        && let Err(error) = update!(bucket { endpoint: endpoint }).await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }
    if let Some(region) = form.region.clone()
        && let Err(error) = update!(bucket { region: region }).await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }
    if let Some(bucket_name) = bucket_name.clone()
        && let Err(error) = update!(bucket {
            bucket_name: bucket_name
        })
        .await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }
    if let Some(path_style) = form.path_style
        && let Err(error) = update!(bucket { path_style: path_style }).await
    {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let secrets: Api<Secret> = Api::namespaced(scope.client.clone(), &scope.namespace);
    let secret_name = format!("{}-env", bucket.name);
    let mut data = secrets
        .get_opt(&secret_name)
        .await
        .ok()
        .flatten()
        .and_then(|secret| secret.data)
        .unwrap_or_default();

    let mut insert = |key: &str, value: String| {
        data.insert(key.to_string(), ByteString(value.into_bytes()));
    };
    if let (Some(access_key_id), Some(secret_access_key)) = credentials {
        insert("AWS_ACCESS_KEY_ID", access_key_id.to_string());
        insert("AWS_SECRET_ACCESS_KEY", secret_access_key.to_string());
    }
    insert("AWS_ENDPOINT_URL", bucket.endpoint.clone());
    insert("AWS_DEFAULT_REGION", bucket.region.clone());
    insert("AWS_BUCKET", bucket.bucket_name.clone());
    insert("AWS_USE_PATH_STYLE_ENDPOINT", bucket.path_style.to_string());
    insert("FILESYSTEM_DISK", "s3".to_string());

    if let Err(error) = secrets
        .patch(
            &secret_name,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(Secret {
                metadata: k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta {
                    name: Some(secret_name.clone()),
                    namespace: Some(scope.namespace.clone()),
                    ..Default::default()
                },
                data: Some(data),
                type_: Some("Opaque".to_string()),
                ..Default::default()
            }),
        )
        .await
    {
        return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response();
    }

    crate::services::audit::record(
        "bucket.updated",
        "bucket",
        &bucket.name,
        serde_json::json!({
            "endpoint": bucket.endpoint,
            "bucket_name": bucket.bucket_name,
            "credentials_rotated": credentials.0.is_some(),
        }),
    )
    .await;

    Json(bucket).into_response()
}

pub async fn update_web(bucket: Bucket, Valid(form): Valid<UpdateBucket>) -> Response {
    let name = bucket.name.clone();
    let response = update(bucket, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/buckets/{name}")).into_response()
    } else {
        response
    }
}

pub async fn destroy(bucket: Bucket) -> Response {
    let application = match Application::find_or_fail(bucket.application_id).await {
        Ok(application) => application,
        Err(error) => return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    };
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    let name = bucket.name.clone();
    if let Ok(scope) = crate::services::clusters::ResourceScope::for_application(&application).await {
        let secrets: Api<Secret> = Api::namespaced(scope.client.clone(), &scope.namespace);
        let _ = secrets.delete(&format!("{name}-env"), &Default::default()).await;
    }

    if let Err(error) = bucket.delete().await {
        return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
    }

    crate::services::audit::record("bucket.deleted", "bucket", &name, serde_json::json!({})).await;

    StatusCode::NO_CONTENT.into_response()
}

pub async fn store_web(application: Application, Valid(form): Valid<CreateBucket>) -> Response {
    let slug = application.slug.clone();
    let response = store(application, laravel::axum::http::HeaderMap::new(), Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/applications/{slug}/resources")).into_response()
    } else {
        response
    }
}

pub async fn destroy_web(bucket: Bucket) -> Response {
    let application = Application::find_or_fail(bucket.application_id).await.ok();
    let response = destroy(bucket).await;

    match (response.status().is_success(), application) {
        (true, Some(application)) => {
            Redirect::to(format!("/applications/{}/resources", application.slug)).into_response()
        }
        _ => response,
    }
}

#[laravel::query]
pub struct ObjectQuery {
    #[validate(max_length(1024))]
    pub prefix: Option<String>,
    #[validate(max_length(2048))]
    pub continuation_token: Option<String>,
    #[validate(min_value(1), max_value(1000))]
    pub limit: Option<u32>,
}

#[laravel::query]
pub struct DeleteObjectQuery {
    #[validate(required, max_length(1024))]
    pub key: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct DeletePrefix {
    #[validate(required, max_length(1024))]
    prefix: String,
    /// Must be true; protects against accidental destructive calls.
    confirm: bool,
}

#[laravel::input]
#[validate(anyone)]
pub struct CopyObject {
    #[validate(required, max_length(1024))]
    from: String,
    #[validate(required, max_length(1024))]
    to: String,
    /// Delete the source after a successful copy.
    move_source: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct PutObject {
    #[validate(required, max_length(1024))]
    key: String,
    #[validate(required, max_length(1_000_000))]
    content: String,
    #[validate(max_length(255))]
    content_type: Option<String>,
}

async fn owner(bucket: &Bucket) -> Result<Application, Response> {
    Application::find_or_fail(bucket.application_id)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response())
}

pub async fn objects(bucket: Bucket, Query(query): Query<ObjectQuery>) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    let target = match S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target
        .list(
            query.prefix.as_deref().unwrap_or(""),
            query.continuation_token.as_deref(),
            query.limit.unwrap_or(100),
        )
        .await
    {
        Ok((objects, next_token)) => Json(serde_json::json!({
            "bucket": bucket.name,
            "bucket_name": bucket.bucket_name,
            "prefix": query.prefix.clone().unwrap_or_default(),
            "objects": objects,
            "next_token": next_token,
        }))
        .into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

pub async fn put_object(bucket: Bucket, Valid(form): Valid<PutObject>) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    let target = match S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target
        .put(
            form.key.trim_start_matches('/'),
            form.content.into_bytes(),
            form.content_type.as_deref().unwrap_or("text/plain"),
        )
        .await
    {
        Ok(()) => Json(serde_json::json!({ "key": form.key, "status": "uploaded" })).into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

pub async fn delete_prefix(bucket: Bucket, Valid(form): Valid<DeletePrefix>) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }
    if !form.confirm {
        return (StatusCode::UNPROCESSABLE_ENTITY, "confirm must be true").into_response();
    }
    let prefix = form.prefix.trim_start_matches('/').to_string();
    if prefix.is_empty() {
        return (StatusCode::UNPROCESSABLE_ENTITY, "prefix is required").into_response();
    }

    let target = match S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let mut token = None;
    let mut deleted = 0;

    for _ in 0..5 {
        let (objects, next) = match target.list(&prefix, token.as_deref(), 500).await {
            Ok(page) => page,
            Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
        };
        for object in &objects {
            let Some(key) = object.get("key").and_then(serde_json::Value::as_str) else {
                continue;
            };
            match target.delete(key).await {
                Ok(()) => deleted += 1,
                Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
            }
        }

        token = next;
        if token.is_none() {
            break;
        }
    }

    crate::services::audit::record(
        "bucket.prefix_deleted",
        "bucket",
        &bucket.name,
        serde_json::json!({ "prefix": prefix, "deleted": deleted }),
    )
    .await;

    Json(serde_json::json!({
        "bucket": bucket.name,
        "prefix": prefix,
        "deleted": deleted,
    }))
    .into_response()
}

/// Delete a prefix from the dashboard, then return to the bucket.
pub async fn delete_prefix_web(bucket: Bucket, Valid(form): Valid<DeletePrefix>) -> Response {
    let name = bucket.name.clone();
    let response = delete_prefix(bucket, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/buckets/{name}")).into_response()
    } else {
        response
    }
}

pub async fn copy_object(bucket: Bucket, Valid(form): Valid<CopyObject>) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    let target = match S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    let from = form.from.trim_start_matches('/').to_string();
    let to = form.to.trim_start_matches('/').to_string();
    if from.is_empty() || to.is_empty() {
        return (StatusCode::UNPROCESSABLE_ENTITY, "from and to are required").into_response();
    }

    let bytes = match target.copy(&from, &to).await {
        Ok(bytes) => bytes,
        Err(error) => return (StatusCode::BAD_GATEWAY, error).into_response(),
    };
    let moved = form.move_source.unwrap_or(false);
    if moved && let Err(error) = target.delete(&from).await {
        return (StatusCode::BAD_GATEWAY, error).into_response();
    }

    crate::services::audit::record(
        if moved {
            "bucket.object_moved"
        } else {
            "bucket.object_copied"
        },
        "bucket",
        &bucket.name,
        serde_json::json!({ "from": from, "to": to, "bytes": bytes }),
    )
    .await;

    Json(serde_json::json!({
        "bucket": bucket.name,
        "from": from,
        "to": to,
        "bytes": bytes,
        "moved": moved,
    }))
    .into_response()
}

/// Copy or move from the dashboard, then return to the bucket.
pub async fn copy_object_web(bucket: Bucket, Valid(form): Valid<CopyObject>) -> Response {
    let name = bucket.name.clone();
    let response = copy_object(bucket, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/buckets/{name}")).into_response()
    } else {
        response
    }
}

pub async fn delete_object(bucket: Bucket, Query(query): Query<DeleteObjectQuery>) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    let target = match S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target.delete(query.key.trim_start_matches('/')).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

pub async fn put_object_web(bucket: Bucket, Valid(form): Valid<PutObject>) -> Response {
    let slug = bucket.name.clone();
    let response = put_object(bucket, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(format!("/buckets/{slug}")).into_response()
    } else {
        response
    }
}

pub async fn delete_object_web(bucket: Bucket, Query(query): Query<DeleteObjectQuery>) -> Response {
    let slug = bucket.name.clone();
    let response = delete_object(bucket, Query(query)).await;

    if response.status().is_success() {
        Redirect::to(format!("/buckets/{slug}")).into_response()
    } else {
        response
    }
}

#[laravel::query]
pub struct PresignObjectQuery {
    #[validate(required, max_length(1024))]
    key: String,
    #[validate(min_value(1), max_value(604_800))]
    expires: Option<u64>,
    /// Bind an upload to this Content-Type (optional).
    #[validate(max_length(255))]
    content_type: Option<String>,
}

/// Presign a GET URL for an object so it can be fetched without credentials.
async fn presigned_url(bucket: &Bucket, key: &str, expires: u64) -> Result<String, Response> {
    let application = owner(bucket).await?;
    access::require_application(&application, Access::View).await?;
    let scope = crate::services::clusters::ResourceScope::for_application(&application)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?;

    let target = S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name)
        .await
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())?;

    target
        .presign_get(key.trim_start_matches('/'), expires)
        .map_err(|error| (StatusCode::SERVICE_UNAVAILABLE, error).into_response())
}

/// Presign a GET URL for an object so it can be fetched without credentials.
pub async fn presign_object(bucket: Bucket, Query(query): Query<PresignObjectQuery>) -> Response {
    let expires = query.expires.unwrap_or(900);

    match presigned_url(&bucket, &query.key, expires).await {
        Ok(url) => Json(serde_json::json!({
            "bucket": bucket.name,
            "key": query.key,
            "expires_in": expires,
            "url": url
        }))
        .into_response(),
        Err(response) => response,
    }
}

/// Presign a PUT URL so a client can upload an object directly.
pub async fn presign_upload(bucket: Bucket, Query(query): Query<PresignObjectQuery>) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    let expires = query.expires.unwrap_or(900);
    let content_type = match bound_content_type(query.content_type.as_deref()) {
        Ok(content_type) => content_type,
        Err(response) => return response,
    };
    let target = match S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target.presign_put_typed(query.key.trim_start_matches('/'), expires, content_type.as_deref()) {
        Ok(url) => Json(serde_json::json!({
            "bucket": bucket.name,
            "key": query.key,
            "expires_in": expires,
            "content_type": content_type,
            "url": url
        }))
        .into_response(),
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

fn bound_content_type(value: Option<&str>) -> Result<Option<String>, Response> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    crate::services::s3::normalize_content_type(value)
        .map(Some)
        .map_err(|error| (StatusCode::UNPROCESSABLE_ENTITY, error).into_response())
}

/// Plain-text upload URL, easy to copy from the dashboard.
pub async fn presign_upload_text(bucket: Bucket, Query(query): Query<PresignObjectQuery>) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    let expires = query.expires.unwrap_or(900);
    let content_type = match bound_content_type(query.content_type.as_deref()) {
        Ok(content_type) => content_type,
        Err(response) => return response,
    };
    let target = match S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target.presign_put_typed(query.key.trim_start_matches('/'), expires, content_type.as_deref()) {
        Ok(url) => {
            let instructions = match content_type.as_deref() {
                Some(content_type) => {
                    format!("PUT this URL within {expires} seconds with `Content-Type: {content_type}`:\n\n{url}\n")
                }
                None => format!("PUT this URL within {expires} seconds:\n\n{url}\n"),
            };
            let mut response = instructions.into_response();
            response.headers_mut().insert(
                "content-type",
                "text/plain; charset=utf-8".parse().expect("valid header"),
            );
            response
        }
        Err(error) => (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    }
}

/// Redirect the browser to the signed object URL.
pub async fn presign_object_web(bucket: Bucket, Query(query): Query<PresignObjectQuery>) -> Response {
    let expires = query.expires.unwrap_or(900);

    match presigned_url(&bucket, &query.key, expires).await {
        Ok(url) => Redirect::to(&url).into_response(),
        Err(response) => response,
    }
}

pub async fn download_object(bucket: Bucket, Query(query): Query<DeleteObjectQuery>) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    let target = match S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target.get(query.key.trim_start_matches('/')).await {
        Ok(bytes) => {
            let filename = query.key.rsplit('/').next().unwrap_or("object").to_string();
            let mut response = (StatusCode::OK, bytes).into_response();
            let headers = response.headers_mut();
            headers.insert(
                "content-type",
                "application/octet-stream".parse().expect("valid header"),
            );
            headers.insert(
                "content-disposition",
                format!("attachment; filename=\"{filename}\"")
                    .parse()
                    .expect("valid header"),
            );
            response
        }
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

/// Best-effort UTF-8 text preview of an object, truncated to 64 KiB.
pub fn preview_text(bytes: &[u8]) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    if text
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        return None;
    }

    Some(text.chars().take(65_536).collect())
}

pub async fn preview_object(bucket: Bucket, Query(query): Query<DeleteObjectQuery>) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    let target = match S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target.get(query.key.trim_start_matches('/')).await {
        Ok(bytes) => match preview_text(&bytes) {
            Some(text) => Json(serde_json::json!({
                "bucket": bucket.name,
                "key": query.key,
                "size_bytes": bytes.len(),
                "truncated": text.len() < bytes.len(),
                "text": text,
            }))
            .into_response(),
            None => (StatusCode::UNSUPPORTED_MEDIA_TYPE, "object is not UTF-8 text").into_response(),
        },
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

/// Plain-text preview for the dashboard's "View" link.
pub async fn preview_object_web(bucket: Bucket, Query(query): Query<DeleteObjectQuery>) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    if let Err(response) = access::require_application(&application, Access::View).await {
        return response;
    }

    let target = match S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target.get(query.key.trim_start_matches('/')).await {
        Ok(bytes) => match preview_text(&bytes) {
            Some(text) => (StatusCode::OK, [("content-type", "text/plain; charset=utf-8")], text).into_response(),
            None => (StatusCode::UNSUPPORTED_MEDIA_TYPE, "object is not UTF-8 text").into_response(),
        },
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

pub async fn put_object_raw(
    bucket: Bucket,
    Query(query): Query<DeleteObjectQuery>,
    headers: laravel::axum::http::HeaderMap,
    body: laravel::axum::body::Bytes,
) -> Response {
    let application = match owner(&bucket).await {
        Ok(application) => application,
        Err(response) => return response,
    };
    let scope = match crate::services::clusters::ResourceScope::for_application(&application).await {
        Ok(scope) => scope,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    if body.len() > 25 * 1024 * 1024 {
        return (StatusCode::PAYLOAD_TOO_LARGE, "file must be 25 MB or smaller").into_response();
    }

    let content_type = headers
        .get(laravel::axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();

    let target = match S3Target::connect_with(scope.client.clone(), &scope.namespace, &bucket.name).await {
        Ok(target) => target,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error).into_response(),
    };

    match target
        .put(query.key.trim_start_matches('/'), body.to_vec(), &content_type)
        .await
    {
        Ok(()) => Json(serde_json::json!({
            "key": query.key,
            "size": body.len(),
            "status": "uploaded",
        }))
        .into_response(),
        Err(error) => (StatusCode::BAD_GATEWAY, error).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_only_utf8_text() {
        assert_eq!(preview_text(b"hello\nworld").as_deref(), Some("hello\nworld"));
        assert!(preview_text(&[0, 1, 2]).is_none());
        assert!(preview_text(&[0xff, 0xfe]).is_none());
    }

    #[test]
    fn request_endpoint_wins_and_blank_falls_back() {
        assert_eq!(
            resolve_endpoint(Some(" https://s3.example.com ")).as_deref(),
            Some("https://s3.example.com")
        );

        // SAFETY: this test only reads and restores the variable it sets.
        unsafe { std::env::set_var("STRATUS_S3_ENDPOINT", "http://stratus-minio:9000") };
        assert_eq!(resolve_endpoint(None).as_deref(), Some("http://stratus-minio:9000"));
        assert_eq!(
            resolve_endpoint(Some("  ")).as_deref(),
            Some("http://stratus-minio:9000")
        );
        unsafe { std::env::remove_var("STRATUS_S3_ENDPOINT") };
        assert!(resolve_endpoint(None).is_none());
    }
}
