//! Registry image retention.
//!
//! Builds push `{registry}/{application-slug}:{commit}`. Every build is close to
//! a gigabyte, so old tags have to go. Retention keeps every tag an environment
//! currently runs and the last `keep` deployments per environment, then deletes
//! the rest through the registry's OCI distribution API.

use serde_json::{Value, json};

use crate::models::{Application, Deployment, Environment};

/// Where the registry API lives. Image references use the registry host from
/// `STRATUS_REGISTRY`, while the API itself may need a different address.
fn base_url() -> String {
    std::env::var("STRATUS_REGISTRY_URL").unwrap_or_else(|_| {
        format!(
            "http://{}",
            std::env::var("STRATUS_REGISTRY").unwrap_or_else(|_| "stratus-registry:5000".to_string())
        )
    })
}

fn credentials() -> Option<(String, String)> {
    let username = std::env::var("STRATUS_REGISTRY_USERNAME").ok()?;
    let password = std::env::var("STRATUS_REGISTRY_PASSWORD").ok()?;

    if username.is_empty() {
        None
    } else {
        Some((username, password))
    }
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
    fn connect() -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap_or_default();

        Self {
            base: base_url().trim_end_matches('/').to_string(),
            client,
            auth: credentials(),
        }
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
    let registry = Registry::connect();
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
    use super::{parse_image, retention};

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
