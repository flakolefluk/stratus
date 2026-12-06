use std::collections::BTreeMap;

use k8s_openapi::ByteString;
use k8s_openapi::api::core::v1::Secret;
use kube::api::{Api, Patch, PatchParams};
use laravel::model::create;
use laravel::prelude::*;

use crate::models::{Application, Bucket};
use crate::services::access::{self, Access};

#[laravel::input]
#[validate(anyone)]
pub struct CreateBucket {
    #[validate(required, max_length(63))]
    name: String,
    #[validate(required, max_length(512))]
    endpoint: String,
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

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

fn env_secret(name: &str, form: &CreateBucket) -> Secret {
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
    insert("AWS_ENDPOINT_URL", form.endpoint.trim_end_matches('/').to_string());
    insert("AWS_BUCKET", form.bucket_name.clone());
    insert(
        "AWS_USE_PATH_STYLE_ENDPOINT",
        form.path_style.unwrap_or(false).to_string(),
    );
    insert("FILESYSTEM_DISK", "s3".to_string());

    Secret {
        metadata: k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta {
            name: Some(format!("{name}-env")),
            namespace: Some(namespace()),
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

pub async fn show(bucket: Bucket) -> Json<Bucket> {
    Json(bucket)
}

pub async fn store(application: Application, Valid(form): Valid<CreateBucket>) -> Response {
    if let Err(response) = access::require_application(&application, Access::Write).await {
        return response;
    }

    if let Ok(Some(_)) = Bucket::query().filter(Bucket::name.eq(form.name.clone())).first().await {
        return (StatusCode::CONFLICT, "bucket name is already used").into_response();
    }

    let client = match kube::Client::try_default().await {
        Ok(client) => client,
        Err(error) => return (StatusCode::SERVICE_UNAVAILABLE, error.to_string()).into_response(),
    };
    let namespace = namespace();
    let secrets: Api<Secret> = Api::namespaced(client, &namespace);
    let secret = env_secret(&form.name, &form);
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
        endpoint: form.endpoint.trim_end_matches('/').to_string(),
        region: form.region.unwrap_or_else(|| "us-east-1".to_string()),
        bucket_name: form.bucket_name,
        path_style: form.path_style.unwrap_or(false),
    })
    .await
    {
        Ok(bucket) => bucket,
        Err(error) => {
            let _ = secrets.delete(&format!("{}-env", form.name), &Default::default()).await;
            return (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response();
        }
    };

    crate::services::audit::record(
        "bucket.created",
        "bucket",
        &bucket.name,
        serde_json::json!({ "application": application.slug, "endpoint": bucket.endpoint }),
    )
    .await;

    Json(bucket).into_response()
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
    if let Ok(client) = kube::Client::try_default().await {
        let namespace = namespace();
        let secrets: Api<Secret> = Api::namespaced(client, &namespace);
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
    let response = store(application, Valid(form)).await;

    if response.status().is_success() {
        Redirect::to(&format!("/applications/{slug}/resources")).into_response()
    } else {
        response
    }
}

pub async fn destroy_web(bucket: Bucket) -> Response {
    let application = Application::find_or_fail(bucket.application_id).await.ok();
    let response = destroy(bucket).await;

    match (response.status().is_success(), application) {
        (true, Some(application)) => {
            Redirect::to(&format!("/applications/{}/resources", application.slug)).into_response()
        }
        _ => response,
    }
}
