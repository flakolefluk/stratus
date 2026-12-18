//! Registry image retention and credentials.
//!
//! Builds push `{registry}/{application-slug}:{commit}`. Every build is close to
//! a gigabyte, so old tags have to go. Retention keeps every tag an environment
//! currently runs and the last `keep` deployments per environment, then deletes
//! the rest through the registry's OCI distribution API.
//!
//! External registries can require credentials and TLS. The same settings feed
//! build Jobs (push credentials), deployed environment pods (a generated
//! `kubernetes.io/dockerconfigjson` pull secret), and the retention API.

use std::collections::BTreeMap;

use base64::Engine;
use k8s_openapi::api::core::v1::Secret;
use k8s_openapi::apimachinery::pkg::apis::meta::v1::ObjectMeta;
use kube::api::{Api, Patch, PatchParams};
use serde_json::{Value, json};

use crate::models::{Application, Deployment, Environment};

/// Docker-registry pull secret created in the environment's namespace.
pub const PULL_SECRET_NAME: &str = "stratus-registry-pull";

/// Registry host used for tenant application images.
pub fn host() -> String {
    std::env::var("STRATUS_REGISTRY").unwrap_or_else(|_| "stratus-registry:5000".to_string())
}

/// Whether the application registry uses plain HTTP / an untrusted certificate.
pub fn insecure() -> bool {
    std::env::var("STRATUS_REGISTRY_INSECURE")
        .map(|value| value != "false")
        .unwrap_or(true)
}

/// Where the registry API lives. Image references use the registry host from
/// `STRATUS_REGISTRY`, while the API itself may need a different address.
fn base_url() -> String {
    if let Ok(url) = std::env::var("STRATUS_REGISTRY_URL")
        && !url.trim().is_empty()
    {
        return url;
    }
    let scheme = if insecure() { "http" } else { "https" };
    format!("{scheme}://{}", host())
}

pub fn credentials() -> Option<(String, String)> {
    let username = std::env::var("STRATUS_REGISTRY_USERNAME").ok()?;
    let password = std::env::var("STRATUS_REGISTRY_PASSWORD").ok()?;

    if username.is_empty() {
        None
    } else {
        Some((username, password))
    }
}

/// A Docker `config.json` document for a single registry credential.
pub fn docker_config_json(host: &str, username: &str, password: &str) -> String {
    let auth = base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));

    json!({
        "auths": {
            host: {
                "username": username,
                "password": password,
                "auth": auth,
            }
        }
    })
    .to_string()
}

/// Kubernetes `dockerconfigjson` Secret for the application registry pull.
///
/// The configuration is plain JSON in `string_data`: the API server encodes
/// the values that are stored in `data`.
fn pull_secret(namespace: &str, registry: &str, username: &str, password: &str) -> Secret {
    Secret {
        metadata: ObjectMeta {
            name: Some(PULL_SECRET_NAME.to_string()),
            namespace: Some(namespace.to_string()),
            labels: Some(BTreeMap::from([(
                "stratus.dev/component".to_string(),
                "registry-pull".to_string(),
            )])),
            ..Default::default()
        },
        type_: Some("kubernetes.io/dockerconfigjson".to_string()),
        string_data: Some(BTreeMap::from([(
            ".dockerconfigjson".to_string(),
            docker_config_json(registry, username, password),
        )])),
        ..Default::default()
    }
}

/// Whether an image reference lives in `registry`.
pub fn image_uses_registry(image: &str, registry: &str) -> bool {
    image
        .split_once('/')
        .is_some_and(|(image_registry, _)| image_registry == registry)
}

/// Ensure the namespace has a pull secret for the configured registry
/// credentials. Returns the secret name when `image` comes from that registry
/// and credentials are configured.
pub async fn ensure_pull_secret(client: &kube::Client, namespace: &str, image: &str) -> Result<Option<String>, String> {
    let registry = host();
    if !image_uses_registry(image, &registry) {
        return Ok(None);
    }
    let Some((username, password)) = credentials() else {
        return Ok(None);
    };
    let secret = pull_secret(namespace, &registry, &username, &password);
    let secrets: Api<Secret> = Api::namespaced(client.clone(), namespace);
    secrets
        .patch(
            PULL_SECRET_NAME,
            &PatchParams::apply("stratus-control-plane").force(),
            &Patch::Apply(secret),
        )
        .await
        .map_err(|error| format!("registry pull secret: {error}"))?;

    Ok(Some(PULL_SECRET_NAME.to_string()))
}

/// Deployment windows kept per environment when nothing else references a tag.
pub fn retention() -> usize {
    std::env::var("STRATUS_REGISTRY_RETENTION")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(10)
}

/// Split `registry.example.com/team/app:tag` into `(app, tag)`.
pub fn parse_image(image: &str) -> Option<(String, String)> {
    if image.contains('@') {
        return None;
    }

    let (name, tag) = image.rsplit_once(':')?;
    let (_, repository) = name.rsplit_once('/')?;

    if repository.is_empty() || tag.is_empty() || tag.contains('/') {
        return None;
    }

    Some((repository.to_string(), tag.to_string()))
}

struct Registry {
    base: String,
    client: reqwest::Client,
    auth: Option<(String, String)>,
}

impl Registry {
    fn connect() -> Result<Self, String> {
        let mut builder = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30));
        if let Ok(pem) = std::env::var("STRATUS_REGISTRY_CA_CERT")
            && !pem.trim().is_empty()
        {
            let certificate = reqwest::Certificate::from_pem(pem.as_bytes())
                .map_err(|error| format!("STRATUS_REGISTRY_CA_CERT is not valid PEM: {error}"))?;
            builder = builder.add_root_certificate(certificate);
        }
        let client = builder.build().map_err(|error| format!("registry client: {error}"))?;

        Ok(Self {
            base: base_url().trim_end_matches('/').to_string(),
            client,
            auth: credentials(),
        })
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let request = self.client.request(method, format!("{}{}", self.base, path));

        match &self.auth {
            Some((username, password)) => request.basic_auth(username, Some(password)),
            None => request,
        }
    }

    async fn tags(&self, repository: &str) -> Result<Option<Vec<String>>, String> {
        let response = self
            .request(reqwest::Method::GET, &format!("/v2/{repository}/tags/list"))
            .send()
            .await
            .map_err(|error| error.to_string())?;

        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }

        if !response.status().is_success() {
            return Err(format!("tags/list returned {}", response.status()));
        }

        let body: Value = response.json().await.map_err(|error| error.to_string())?;

        Ok(Some(
            body.get("tags")
                .and_then(Value::as_array)
                .map(|tags| tags.iter().filter_map(Value::as_str).map(ToString::to_string).collect())
                .unwrap_or_default(),
        ))
    }

    async fn digest(&self, repository: &str, tag: &str) -> Result<String, String> {
        let response = self
            .request(reqwest::Method::HEAD, &format!("/v2/{repository}/manifests/{tag}"))
            .header(
                reqwest::header::ACCEPT,
                "application/vnd.oci.image.manifest.v1+json, \
                 application/vnd.docker.distribution.manifest.v2+json, \
                 application/vnd.oci.image.index.v1+json",
            )
            .send()
            .await
            .map_err(|error| error.to_string())?;

        if !response.status().is_success() {
            return Err(format!("manifest {tag} returned {}", response.status()));
        }

        response
            .headers()
            .get("docker-content-digest")
            .and_then(|digest| digest.to_str().ok())
            .map(ToString::to_string)
            .ok_or_else(|| format!("manifest {tag} has no digest"))
    }

    async fn delete(&self, repository: &str, digest: &str) -> Result<(), String> {
        let response = self
            .request(reqwest::Method::DELETE, &format!("/v2/{repository}/manifests/{digest}"))
            .send()
            .await
            .map_err(|error| error.to_string())?;

        match response.status().as_u16() {
            202 | 200 | 204 | 404 => Ok(()),
            status => Err(format!("delete {digest} returned {status}")),
        }
    }
}

/// Tags that must survive a prune for one application.
async fn referenced_tags(application: &Application, keep: usize) -> Result<Vec<String>, String> {
    let mut tags = Vec::new();

    for environment in Environment::query()
        .filter(Environment::application_id.eq(application.id))
        .get()
        .await
        .map_err(|error| error.to_string())?
    {
        if let Some(image) = environment
            .settings
            .as_deref()
            .and_then(|settings| serde_json::from_str::<Value>(settings).ok())
            .and_then(|settings| settings.get("image").and_then(Value::as_str).map(ToString::to_string))
            && let Some((repository, tag)) = parse_image(&image)
            && repository == application.slug
        {
            tags.push(tag);
        }

        for deployment in Deployment::query()
            .filter(Deployment::environment_id.eq(environment.id))
            .order_by(Deployment::id.desc())
            .limit(keep as u64)
            .get()
            .await
            .map_err(|error| error.to_string())?
        {
            if let Some((repository, tag)) = deployment.image.as_deref().and_then(parse_image)
                && repository == application.slug
            {
                tags.push(tag);
            }
        }
    }

    tags.sort();
    tags.dedup();

    Ok(tags)
}

/// Prune old image tags from the registry.
///
/// With `application` set, only that application's repository is inspected.
/// `apply = false` reports what would be deleted without calling the registry's
/// delete endpoint.
pub async fn prune(application: Option<&str>, keep: usize, apply: bool) -> Result<Value, String> {
    let registry = Registry::connect()?;
    let applications = match application {
        Some(slug) => Application::query()
            .filter(Application::slug.eq(slug))
            .get()
            .await
            .map_err(|error| error.to_string())?,
        None => Application::query()
            .order_by(Application::slug.asc())
            .get()
            .await
            .map_err(|error| error.to_string())?,
    };

    let mut reports = Vec::new();

    for application in applications {
        let referenced = referenced_tags(&application, keep).await?;
        let Some(tags) = registry.tags(&application.slug).await? else {
            reports.push(json!({
                "application": application.slug,
                "repository": application.slug,
                "present": false,
                "kept": referenced,
                "deleted": [],
            }));
            continue;
        };

        let mut deleted = Vec::new();
        let mut errors = Vec::new();

        for tag in tags.iter().filter(|tag| !referenced.contains(tag)) {
            if !apply {
                deleted.push(tag.clone());
                continue;
            }

            match registry.digest(&application.slug, tag).await {
                Ok(digest) => match registry.delete(&application.slug, &digest).await {
                    Ok(()) => deleted.push(tag.clone()),
                    Err(error) => errors.push(json!({ "tag": tag, "error": error })),
                },
                Err(error) => errors.push(json!({ "tag": tag, "error": error })),
            }
        }

        reports.push(json!({
            "application": application.slug,
            "repository": application.slug,
            "present": true,
            "kept": referenced,
            "deleted": deleted,
            "errors": errors,
        }));
    }

    let summary = json!({
        "registry": registry.base,
        "keep": keep,
        "dry_run": !apply,
        "applications": reports,
    });

    if apply {
        crate::services::audit::record(
            "registry.pruned",
            "registry",
            &registry.base,
            json!({
                "keep": keep,
                "deleted": summary
                    .pointer("/applications")
                    .and_then(Value::as_array)
                    .map(|apps| apps.iter().map(|app| app.get("deleted").cloned().unwrap_or_default()).collect::<Vec<_>>())
                    .unwrap_or_default(),
            }),
        )
        .await;
    }

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::{docker_config_json, image_uses_registry, parse_image, pull_secret, retention};
    use base64::Engine;

    #[test]
    fn docker_config_encodes_credentials_for_the_registry() {
        let config = docker_config_json("registry.example.com:5000", "robot", "s3cret");
        let value: serde_json::Value = serde_json::from_str(&config).expect("docker config json");
        let entry = value
            .pointer("/auths/registry.example.com:5000")
            .expect("registry auth entry");
        assert_eq!(entry["username"], "robot");
        assert_eq!(entry["password"], "s3cret");
        assert_eq!(
            entry["auth"],
            base64::engine::general_purpose::STANDARD.encode("robot:s3cret")
        );
    }

    #[test]
    fn pull_secret_keeps_the_docker_config_as_string_data() {
        let secret = pull_secret("default", "registry.example.com:5000", "robot", "s3cret");
        assert_eq!(secret.type_.as_deref(), Some("kubernetes.io/dockerconfigjson"));
        assert!(secret.data.is_none());
        let config = secret
            .string_data
            .as_ref()
            .and_then(|data| data.get(".dockerconfigjson"))
            .expect("docker config string data");
        let value: serde_json::Value = serde_json::from_str(config).expect("docker config json");
        assert_eq!(
            value.pointer("/auths/registry.example.com:5000/username"),
            Some(&serde_json::Value::String("robot".to_string()))
        );
    }

    #[test]
    fn images_are_matched_by_exact_registry_host() {
        assert!(image_uses_registry(
            "registry.example.com:5000/siren:manual-1",
            "registry.example.com:5000"
        ));
        assert!(!image_uses_registry(
            "ghcr.io/flakolefluk/stratus/control-plane:0.1.0",
            "registry.example.com:5000"
        ));
        assert!(!image_uses_registry("siren:manual-1", "registry.example.com:5000"));
    }

    #[test]
    fn parses_registry_image_references() {
        assert_eq!(
            parse_image("registry.local:5000/siren:abc123"),
            Some(("siren".to_string(), "abc123".to_string()))
        );
        assert_eq!(
            parse_image("host.docker.internal:5050/siren:HEAD"),
            Some(("siren".to_string(), "HEAD".to_string()))
        );
        assert_eq!(parse_image("siren"), None);
        assert_eq!(parse_image("registry/siren@sha256:abc"), None);
    }

    #[test]
    fn retention_defaults_to_ten() {
        if std::env::var("STRATUS_REGISTRY_RETENTION").is_err() {
            assert_eq!(retention(), 10);
        }
    }
}
