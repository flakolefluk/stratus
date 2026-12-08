//! Portable application export.
//!
//! The manifest captures the application config, its environments (with
//! Kubernetes-level specs), custom domains, and the specs of its managed
//! resources. Environment values that look like credentials are redacted
//! unless `include_secrets` is requested.

use k8s_openapi::api::core::v1::Secret;
use kube::api::Api;
use serde_json::{Value, json};

use crate::models::{Application, Bucket, Domain, Environment, Preview};
use crate::services::environments::EnvironmentTarget;
use crate::services::resources::ResourceTarget;

fn namespace() -> String {
    std::env::var("STRATUS_NAMESPACE").unwrap_or_else(|_| "default".to_string())
}

pub fn sensitive_key(key: &str) -> bool {
    let key = key.to_ascii_uppercase();

    key.ends_with("_KEY")
        || key.contains("SECRET")
        || key.contains("TOKEN")
        || key.contains("PASSWORD")
        || key.contains("PRIVATE")
        || key.contains("CREDENTIAL")
}

/// Replace `user:password@` in a URL-like value with `[redacted]@`.
pub fn redact_credentials(value: &str) -> Option<String> {
    let (scheme, rest) = value.split_once("://")?;
    let (authority, tail) = rest.split_once('@')?;

    if !authority.contains(':') {
        return None;
    }

    Some(format!("{scheme}://[redacted]@{tail}"))
}

fn redact_env(env: &mut serde_json::Map<String, Value>) {
    for (key, value) in env.iter_mut() {
        if sensitive_key(key) {
            *value = json!("[redacted]");
            continue;
        }
        if let Some(text) = value.as_str()
            && let Some(redacted) = redact_credentials(text)
        {
            *value = json!(redacted);
        }
    }
}

pub async fn build(application: &Application, include_secrets: bool) -> Result<Value, String> {
    let environment_target = EnvironmentTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let environments = Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .order_by(Environment::name.asc())
        .get()
        .await
        .map_err(|error| error.to_string())?;
    let mut exported_environments = Vec::new();

    for environment in environments {
        let mut spec = environment_target.spec(&environment.slug).await.unwrap_or(Value::Null);

        if !include_secrets && let Some(env) = spec.get_mut("env").and_then(Value::as_object_mut) {
            redact_env(env);
        }

        let domains = Domain::query()
            .filter(Domain::environment_id.eq(environment.id))
            .order_by(Domain::hostname.asc())
            .get()
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|domain| json!({ "hostname": domain.hostname, "kind": domain.kind, "status": domain.status }))
            .collect::<Vec<_>>();

        exported_environments.push(json!({
            "name": environment.name,
            "slug": environment.slug,
            "branch": environment.branch,
            "status": environment.status,
            "settings": environment.settings,
            "spec": spec,
            "domains": domains,
        }));
    }

    let mut preview_environment_ids = std::collections::BTreeMap::new();
    for environment in Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .get()
        .await
        .unwrap_or_default()
    {
        preview_environment_ids.insert(environment.id, environment.slug);
    }

    let previews = Preview::query()
        .filter(Preview::application_id.eq(application.id))
        .order_by(Preview::pull_request.desc())
        .get()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|preview| {
            json!({
                "pull_request": preview.pull_request,
                "branch": preview.branch,
                "host": preview.host,
                "status": preview.status,
                "environment": preview_environment_ids.get(&preview.environment_id),
            })
        })
        .collect::<Vec<_>>();

    let resources = ResourceTarget::connect(namespace())
        .await
        .map_err(|error| error.to_string())?;
    let mut collections = serde_json::Map::new();
    for (kind, plural, key) in [
        ("Database", "databases", "databases"),
        ("Cache", "caches", "caches"),
        ("Queue", "queues", "queues"),
    ] {
        let rows = resources
            .list_all(kind, plural)
            .await?
            .into_iter()
            .filter(|object| {
                object
                    .pointer("/spec/application")
                    .and_then(Value::as_str)
                    .is_some_and(|owner| owner == application.slug)
            })
            .collect::<Vec<_>>();
        collections.insert(key.to_string(), json!(rows));
    }
    let environment_slugs = exported_environments
        .iter()
        .filter_map(|environment| environment.get("slug").and_then(Value::as_str).map(ToString::to_string))
        .collect::<std::collections::BTreeSet<_>>();
    let reverbs = resources
        .list_all("Reverb", "reverbs")
        .await?
        .into_iter()
        .filter_map(|reverb| {
            let name = reverb.get("name").and_then(Value::as_str)?;
            let environment = name.strip_suffix("-reverb")?;
            if !environment_slugs.contains(environment) {
                return None;
            }
            Some(json!({
                "environment": environment,
                "hosts": reverb.pointer("/spec/hosts").cloned().unwrap_or_else(|| json!([])),
                "replicas": reverb.pointer("/spec/replicas").cloned().unwrap_or_else(|| json!(1)),
            }))
        })
        .collect::<Vec<_>>();

    let secrets: Api<Secret> = Api::namespaced(
        kube::Client::try_default().await.map_err(|error| error.to_string())?,
        &namespace(),
    );
    let mut exported_buckets = Vec::new();
    for bucket in Bucket::query()
        .filter(Bucket::application_id.eq(application.id))
        .order_by(Bucket::name.asc())
        .get()
        .await
        .unwrap_or_default()
    {
        let mut object = json!({
            "name": bucket.name,
            "endpoint": bucket.endpoint,
            "region": bucket.region,
            "bucket_name": bucket.bucket_name,
            "path_style": bucket.path_style,
        });
        if include_secrets
            && let Ok(Some(secret)) = secrets.get_opt(&format!("{}-env", bucket.name)).await
            && let Some(data) = secret.data.as_ref()
        {
            let decode = |key: &str| data.get(key).map(|value| String::from_utf8_lossy(&value.0).to_string());
            if let (Some(access_key_id), Some(secret_access_key)) =
                (decode("AWS_ACCESS_KEY_ID"), decode("AWS_SECRET_ACCESS_KEY"))
            {
                object["access_key_id"] = json!(access_key_id);
                object["secret_access_key"] = json!(secret_access_key);
            }
        }
        exported_buckets.push(object);
    }
    let buckets = exported_buckets;
    collections.insert("buckets".to_string(), json!(buckets));

    Ok(json!({
        "version": 1,
        "exported_at": laravel::now().to_string(),
        "include_secrets": include_secrets,
        "application": {
            "name": application.name,
            "slug": application.slug,
            "region": application.region,
            "repository": application.repository,
            "branch": application.branch,
            "root_directory": application.root_directory,
            "framework": application.framework,
            "runtime": application.runtime,
            "notifications_url": if include_secrets { application.notifications_url.clone() } else { None::<String> },
            "notifications_email": application.notifications_email,
            "build_commands": application.build_command_list(),
        },
        "environments": exported_environments,
        "previews": previews,
        "reverbs": reverbs,
        "resources": collections,
    }))
}

#[cfg(test)]
mod tests {
    use super::{redact_credentials, sensitive_key};

    #[test]
    fn detects_credential_like_keys() {
        assert!(sensitive_key("APP_KEY"));
        assert!(sensitive_key("DB_PASSWORD"));
        assert!(sensitive_key("AWS_SECRET_ACCESS_KEY"));
        assert!(sensitive_key("GITHUB_TOKEN"));
        assert!(sensitive_key("TLS_PRIVATE_KEY"));
        assert!(!sensitive_key("APP_NAME"));
        assert!(!sensitive_key("DATABASE_URL"));
    }

    #[test]
    fn redacts_url_userinfo() {
        assert_eq!(
            redact_credentials("postgres://stratus:hunter2@db:5432/stratus").as_deref(),
            Some("postgres://[redacted]@db:5432/stratus")
        );
        assert_eq!(
            redact_credentials("redis://:pw@cache:6379").as_deref(),
            Some("redis://[redacted]@cache:6379")
        );
        assert_eq!(redact_credentials("https://example.test/path"), None);
        assert_eq!(redact_credentials("no-url"), None);
    }
}
