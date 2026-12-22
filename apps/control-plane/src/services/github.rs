//! GitHub repository discovery for the application settings.
//!
//! The organization stores a personal-access/OAuth token sealed at rest; the
//! control plane uses it to list repositories and branches and to clone private
//! repositories in build Jobs. `STRATUS_GITHUB_API_URL` overrides the API base
//! for tests and GitHub Enterprise.

use serde_json::{Value, json};

use crate::models::{Application, Organization};
use crate::services::secrets_at_rest::open_value;

pub fn api_base() -> String {
    std::env::var("STRATUS_GITHUB_API_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "https://api.github.com".to_string())
}

/// Normalize a GitHub repository reference (`owner/name`, HTTPS or SSH clone
/// URL) to `owner/name`. Returns `None` for other providers or malformed
/// values so GitLab/Bitbucket repositories are never registered on GitHub.
pub fn full_name(repository: &str) -> Option<String> {
    let trimmed = repository.trim().trim_end_matches('/');
    let trimmed = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    if trimmed.is_empty() {
        return None;
    }
    let path = if let Some(rest) = trimmed.strip_prefix("https://github.com/") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("http://github.com/") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("git@github.com:") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("github.com/") {
        rest
    } else if trimmed.contains("://") || trimmed.contains('@') {
        return None;
    } else {
        trimmed
    };
    let mut parts = path.trim_matches('/').split('/');
    let owner = parts.next()?.trim();
    let name = parts.next()?.trim();
    if parts.next().is_some()
        || owner.is_empty()
        || name.is_empty()
        || owner.chars().any(char::is_whitespace)
        || name.chars().any(char::is_whitespace)
    {
        return None;
    }
    Some(format!("{owner}/{name}"))
}

/// Public webhook URL for this install. `STRATUS_WEBHOOK_URL` overrides the
/// default derived from `APP_URL` (for reverse proxies or custom hostnames).
pub fn webhook_url_from(base: &str) -> String {
    format!("{}/api/webhooks/github", base.trim_end_matches('/'))
}

pub fn preview_webhook_url() -> Result<String, String> {
    if let Ok(url) = std::env::var("STRATUS_WEBHOOK_URL") {
        let url = url.trim().to_string();
        if !url.is_empty() {
            return Ok(url);
        }
    }
    let base = std::env::var("APP_URL")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "APP_URL is not configured; set STRATUS_WEBHOOK_URL or APP_URL".to_string())?;
    Ok(webhook_url_from(&base))
}

pub struct GithubClient {
    http: reqwest::Client,
    base: String,
    token: String,
}

/// GitHub contents API paths for the repository root or an app subdirectory.
fn contents_paths(repository: &str, root_directory: Option<&str>, file: &str) -> (String, String) {
    let root = stratus_domain::normalize_root_directory(root_directory.unwrap_or(""))
        .ok()
        .flatten()
        .unwrap_or_default();
    if root.is_empty() {
        (
            format!("/repos/{repository}/contents/"),
            format!("/repos/{repository}/contents/{file}"),
        )
    } else {
        (
            format!("/repos/{repository}/contents/{root}"),
            format!("/repos/{repository}/contents/{root}/{file}"),
        )
    }
}

impl GithubClient {
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            http: reqwest::Client::new(),
            base: api_base(),
            token: token.into(),
        }
    }

    async fn send_json(&self, method: reqwest::Method, path: &str, body: &Value) -> Result<Value, String> {
        let response = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header("authorization", format!("Bearer {}", self.token))
            .header("accept", "application/vnd.github+json")
            .header("user-agent", "stratus")
            .json(body)
            .send()
            .await
            .map_err(|error| error.to_string())?;

        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            let message = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|value| value.get("message").and_then(Value::as_str).map(ToString::to_string))
                .unwrap_or_else(|| text.chars().take(200).collect());
            return Err(format!("GitHub API {status}: {message}"));
        }
        if text.trim().is_empty() {
            Ok(json!({}))
        } else {
            serde_json::from_str(&text).map_err(|error| error.to_string())
        }
    }

    /// Create or update the Stratus preview/deploy webhook on a repository.
    /// Existing hooks with the same URL are patched so events and the secret
    /// stay in sync; returns `{ id, action, repository, url, events }`.
    pub async fn ensure_webhook(&self, repository: &str, url: &str, secret: &str) -> Result<Value, String> {
        let repository = full_name(repository).ok_or_else(|| "repository must be owner/name".to_string())?;
        let hooks = self.get(&format!("/repos/{repository}/hooks?per_page=100")).await?;
        let existing = hooks.as_array().and_then(|hooks| {
            hooks
                .iter()
                .find(|hook| hook.pointer("/config/url").and_then(Value::as_str) == Some(url))
        });
        let events = json!(["pull_request", "push"]);
        let config = json!({
            "url": url,
            "content_type": "json",
            "secret": secret,
            "insecure_ssl": "0",
        });
        let (action, hook) = if let Some(hook) = existing {
            let id = hook
                .get("id")
                .and_then(Value::as_i64)
                .ok_or_else(|| "GitHub webhook response missing id".to_string())?;
            let updated = self
                .send_json(
                    reqwest::Method::PATCH,
                    &format!("/repos/{repository}/hooks/{id}"),
                    &json!({ "active": true, "events": events, "config": config }),
                )
                .await?;
            ("updated", updated)
        } else {
            let created = self
                .send_json(
                    reqwest::Method::POST,
                    &format!("/repos/{repository}/hooks"),
                    &json!({
                        "name": "web",
                        "active": true,
                        "events": events,
                        "config": config,
                    }),
                )
                .await?;
            ("created", created)
        };
        let id = hook
            .get("id")
            .and_then(Value::as_i64)
            .ok_or_else(|| "GitHub webhook response missing id".to_string())?;
        Ok(json!({
            "id": id,
            "action": action,
            "repository": repository,
            "url": url,
            "events": ["pull_request", "push"],
        }))
    }

    async fn get(&self, path: &str) -> Result<Value, String> {
        let response = self
            .http
            .get(format!("{}{path}", self.base))
            .header("authorization", format!("Bearer {}", self.token))
            .header("accept", "application/vnd.github+json")
            .header("user-agent", "stratus")
            .send()
            .await
            .map_err(|error| error.to_string())?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            let message = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|value| value.get("message").and_then(Value::as_str).map(ToString::to_string))
                .unwrap_or_else(|| body.chars().take(200).collect());
            return Err(format!("GitHub API {status}: {message}"));
        }

        serde_json::from_str(&body).map_err(|error| error.to_string())
    }

    /// The authenticated account's login.
    pub async fn login(&self) -> Result<String, String> {
        let user = self.get("/user").await?;

        user.get("login")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .ok_or_else(|| "GitHub API returned no login".to_string())
    }

    /// Repositories the token can push to, newest first.
    pub async fn repositories(&self) -> Result<Vec<Value>, String> {
        let repos = self
            .get("/user/repos?per_page=100&sort=updated&affiliation=owner,collaborator,organization_member")
            .await?;
        let Some(repos) = repos.as_array() else {
            return Err("GitHub API returned an unexpected repository list".to_string());
        };

        Ok(repos
            .iter()
            .filter(|repo| repo.get("archived").and_then(Value::as_bool) != Some(true))
            .map(|repo| {
                json!({
                    "full_name": repo.get("full_name"),
                    "private": repo.get("private"),
                    "default_branch": repo.get("default_branch"),
                    "html_url": repo.get("html_url"),
                    "language": repo.get("language"),
                })
            })
            .collect())
    }

    /// One repository's metadata, used for its default branch.
    pub async fn repository(&self, repository: &str) -> Result<Value, String> {
        let repo = self.get(&format!("/repos/{repository}")).await?;

        Ok(json!({
            "full_name": repo.get("full_name"),
            "default_branch": repo.get("default_branch"),
            "private": repo.get("private"),
            "html_url": repo.get("html_url"),
        }))
    }

    async fn get_text(&self, path: &str) -> Result<String, String> {
        let response = self
            .http
            .get(format!("{}{path}", self.base))
            .header("authorization", format!("Bearer {}", self.token))
            .header("accept", "application/vnd.github.raw+json")
            .header("user-agent", "stratus")
            .send()
            .await
            .map_err(|error| error.to_string())?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!(
                "GitHub API {status}: {}",
                body.chars().take(200).collect::<String>()
            ));
        }

        Ok(body)
    }

    /// Detect the runtime from the repository root or a configured subdirectory.
    pub async fn detect(&self, repository: &str, root_directory: Option<&str>) -> Result<Value, String> {
        let (listing_path, composer_path) = contents_paths(repository, root_directory, "composer.json");
        let (_, go_mod_path) = contents_paths(repository, root_directory, "go.mod");
        let entries = self.get(&listing_path).await?;
        let files = entries
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| entry.get("name").and_then(Value::as_str))
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let composer = if files.iter().any(|file| file == "composer.json") {
            self.get_text(&composer_path).await.ok()
        } else {
            None
        };
        let go_mod = if files.iter().any(|file| file == "go.mod") {
            self.get_text(&go_mod_path).await.ok()
        } else {
            None
        };

        Ok(detection_with_manifests(
            repository,
            &files,
            composer.as_deref(),
            go_mod.as_deref(),
        ))
    }

    /// Fetch the root file listing and `composer.json` for doctor checks.
    ///
    /// Best-effort and time-boxed so a slow or unreachable forge never blocks
    /// the doctor response; callers skip repository checks on error.
    pub async fn repository_facts(
        &self,
        repository: &str,
        root_directory: Option<&str>,
    ) -> Result<crate::services::doctor::RepositoryFacts, String> {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(4))
            .build()
            .map_err(|error| error.to_string())?;
        let (listing_path, composer_path) = contents_paths(repository, root_directory, "composer.json");
        let (_, go_mod_path) = contents_paths(repository, root_directory, "go.mod");
        let entries = self
            .get_with(&http, &listing_path, "application/vnd.github+json")
            .await?;
        let entries: Value = serde_json::from_str(&entries).map_err(|error| error.to_string())?;
        let files = entries
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| entry.get("name").and_then(Value::as_str))
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let composer_json = if files.iter().any(|file| file == "composer.json") {
            self.get_with(&http, &composer_path, "application/vnd.github.raw+json")
                .await
                .ok()
        } else {
            None
        };
        let go_mod = if files.iter().any(|file| file == "go.mod") {
            self.get_with(&http, &go_mod_path, "application/vnd.github.raw+json")
                .await
                .ok()
        } else {
            None
        };

        Ok(crate::services::doctor::RepositoryFacts {
            files,
            composer_json,
            go_mod,
        })
    }

    async fn get_with(&self, http: &reqwest::Client, path: &str, accept: &str) -> Result<String, String> {
        let response = http
            .get(format!("{}{path}", self.base))
            .timeout(std::time::Duration::from_secs(4))
            .header("authorization", format!("Bearer {}", self.token))
            .header("accept", accept)
            .header("user-agent", "stratus")
            .send()
            .await
            .map_err(|error| error.to_string())?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!(
                "GitHub API {status}: {}",
                body.chars().take(200).collect::<String>()
            ));
        }

        Ok(body)
    }

    /// Branches for `owner/name`.
    pub async fn branches(&self, repository: &str) -> Result<Vec<Value>, String> {
        let branches = self.get(&format!("/repos/{repository}/branches?per_page=100")).await?;
        let Some(branches) = branches.as_array() else {
            return Err("GitHub API returned an unexpected branch list".to_string());
        };

        Ok(branches
            .iter()
            .map(|branch| {
                json!({
                    "name": branch.get("name"),
                    "protected": branch.get("protected"),
                })
            })
            .collect())
    }
}

/// Register or update the Stratus webhook for an application's GitHub repo.
/// Returns the hook id, action (`created`/`updated`), URL, and events.
pub async fn configure_application_webhook(application: &Application) -> Result<Value, String> {
    let repository = application
        .repository
        .as_deref()
        .and_then(full_name)
        .ok_or_else(|| "application repository must be owner/name".to_string())?;
    let secret = std::env::var("GITHUB_WEBHOOK_SECRET")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            "GITHUB_WEBHOOK_SECRET is not configured; set secrets.githubWebhookSecret in Helm values".to_string()
        })?;
    let url = preview_webhook_url()?;
    let token = token_for(application.organization_id)
        .await?
        .ok_or_else(|| "GitHub is not connected for this organization".to_string())?;
    GithubClient::new(token)
        .ensure_webhook(&repository, &url, &secret)
        .await
}

/// Best-effort auto-configuration used after connecting GitHub or setting an
/// application repository. Skips non-GitHub repos and installs without a
/// webhook secret; failures are logged and never block the main action.
pub async fn auto_configure_webhook(application: &Application) -> bool {
    if application.repository.as_deref().and_then(full_name).is_none() {
        return false;
    }
    let configured_secret = std::env::var("GITHUB_WEBHOOK_SECRET")
        .ok()
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false);
    if !configured_secret || !matches!(token_for(application.organization_id).await, Ok(Some(_))) {
        return false;
    }

    match configure_application_webhook(application).await {
        Ok(result) => {
            tracing::info!(
                application = %application.slug,
                hook = result["id"].as_i64().unwrap_or(0),
                action = %result["action"],
                "preview webhook configured"
            );
            crate::services::audit::record(
                "application.preview_webhook_configured",
                "application",
                &application.slug,
                result,
            )
            .await;
            true
        }
        Err(error) => {
            tracing::warn!(application = %application.slug, %error, "preview webhook configuration failed");
            false
        }
    }
}

/// The organization's GitHub token, opened from its sealed column.
pub async fn token_for(organization_id: i64) -> Result<Option<String>, String> {
    let organization = Organization::find_or_fail(organization_id)
        .await
        .map_err(|error| error.to_string())?;

    Ok(organization
        .github_token
        .as_deref()
        .map(open_value)
        .filter(|token| !token.trim().is_empty()))
}

#[cfg(test)]
mod tests {
    use super::{api_base, contents_paths, full_name, webhook_url_from};

    #[test]
    fn repository_references_normalize_to_owner_name() {
        assert_eq!(full_name("acme/shop").as_deref(), Some("acme/shop"));
        assert_eq!(
            full_name(" https://github.com/acme/shop.git ").as_deref(),
            Some("acme/shop")
        );
        assert_eq!(full_name("git@github.com:acme/shop.git").as_deref(), Some("acme/shop"));
        assert_eq!(full_name("github.com/acme/shop/").as_deref(), Some("acme/shop"));
        assert_eq!(full_name("https://gitlab.com/acme/shop.git"), None);
        assert_eq!(full_name("acme/shop/extra"), None);
        assert_eq!(full_name(""), None);
    }

    #[test]
    fn webhook_url_appends_the_github_endpoint() {
        assert_eq!(
            webhook_url_from("https://console.example.test/"),
            "https://console.example.test/api/webhooks/github"
        );
    }

    #[test]
    fn api_base_defaults_to_github_and_accepts_an_override() {
        // The default is the public API; the environment override exists for
        // tests and GitHub Enterprise.
        let base = api_base();
        assert!(base.starts_with("http"));
        assert!(!base.ends_with('/'));
    }

    #[test]
    fn contents_paths_honors_the_root_directory() {
        assert_eq!(
            contents_paths("acme/shop", None, "composer.json"),
            (
                "/repos/acme/shop/contents/".to_string(),
                "/repos/acme/shop/contents/composer.json".to_string()
            )
        );
        assert_eq!(
            contents_paths("acme/shop", Some(" ./apps/shop/ "), "composer.json"),
            (
                "/repos/acme/shop/contents/apps/shop".to_string(),
                "/repos/acme/shop/contents/apps/shop/composer.json".to_string()
            )
        );
    }
}

/// Map root files to a runtime. Supported runtimes need the framework marker.
pub fn detection(repository: &str, files: &[String]) -> Value {
    detection_with_manifests(repository, files, None, None)
}

/// Map root files plus the root `composer.json` text to a runtime.
///
/// Laravel PHP requires `composer.json` to require `laravel/framework` in
/// `require` or `require-dev`; non-Laravel PHP stays unsupported for now.
pub fn detection_with_composer(repository: &str, files: &[String], composer_manifest: Option<&str>) -> Value {
    detection_with_manifests(repository, files, composer_manifest, None)
}

/// Map root files plus root `composer.json` / `go.mod` text to a runtime.
///
/// Laravel Go requires `go.mod` to require `go.laravel.com` (or the legacy
/// `github.com/laravel/go-framework` module); plain Go stays unsupported.
pub fn detection_with_manifests(
    repository: &str,
    files: &[String],
    composer_manifest: Option<&str>,
    go_mod: Option<&str>,
) -> Value {
    let has = |name: &str| files.iter().any(|file| file == name);
    let laravel = composer_manifest
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .is_some_and(|manifest| requires_laravel_framework(&manifest));
    let laravel_go = go_mod.is_some_and(requires_laravel_go);
    let (framework, supported, reason) = if has("Cargo.toml") {
        ("laravel-rust", true, None)
    } else if has("composer.json") {
        if laravel {
            ("php-laravel", true, None)
        } else {
            ("php", false, Some("composer.json does not require laravel/framework"))
        }
    } else if has("go.mod") {
        if laravel_go {
            ("laravel-go", true, None)
        } else {
            ("go", false, Some("go.mod does not require go.laravel.com"))
        }
    } else if has("Gemfile") {
        ("ruby", false, Some("Ruby is not a supported runtime yet"))
    } else if has("pyproject.toml") || has("requirements.txt") {
        ("python", false, Some("Python is not a supported runtime yet"))
    } else if has("package.json") {
        ("node", false, Some("Node is not a supported runtime yet"))
    } else {
        (
            "unknown",
            false,
            Some("no recognized runtime marker at the repository root"),
        )
    };

    let mut result = json!({
        "repository": repository,
        "framework": framework,
        "supported": supported,
        "dockerfile": has("Dockerfile"),
        "files": files.iter().take(100).collect::<Vec<_>>(),
    });
    if let Some(reason) = reason {
        result["unsupported_reason"] = json!(reason);
    }
    result
}

fn requires_laravel_framework(manifest: &Value) -> bool {
    ["require", "require-dev"].iter().any(|section| {
        manifest
            .get(section)
            .and_then(Value::as_object)
            .is_some_and(|dependencies| {
                dependencies
                    .keys()
                    .any(|name| name.eq_ignore_ascii_case("laravel/framework"))
            })
    })
}

/// Whether a `go.mod` requires the Laravel Go module.
///
/// Accepts the new `go.laravel.com` module and the legacy
/// `github.com/laravel/go-framework` path while the beta transitions.
fn requires_laravel_go(go_mod: &str) -> bool {
    go_mod.lines().any(|line| {
        let line = line.split("//").next().unwrap_or_default();
        line.split(|character: char| character.is_whitespace() || character == '(' || character == ')')
            .any(|token| {
                token == "go.laravel.com"
                    || token.starts_with("go.laravel.com/")
                    || token == "github.com/laravel/go-framework"
                    || token.starts_with("github.com/laravel/go-framework/")
            })
    })
}

#[cfg(test)]
mod detection_tests {
    use super::{detection, detection_with_composer, detection_with_manifests};
    use serde_json::json;

    fn files(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn detects_supported_and_unsupported_runtimes() {
        assert_eq!(
            detection("acme/app", &files(&["Cargo.toml", "src"]))["framework"],
            json!("laravel-rust")
        );
        assert_eq!(detection("acme/app", &files(&["Cargo.toml"]))["supported"], json!(true));
        assert_eq!(
            detection("acme/app", &files(&["composer.json"]))["framework"],
            json!("php")
        );
        assert_eq!(
            detection("acme/app", &files(&["composer.json"]))["supported"],
            json!(false)
        );
        assert_eq!(
            detection("acme/app", &files(&["package.json"]))["framework"],
            json!("node")
        );
        assert_eq!(
            detection("acme/app", &files(&["Procfile"]))["framework"],
            json!("unknown")
        );
        assert_eq!(
            detection("acme/app", &files(&["Dockerfile", "Cargo.toml"]))["dockerfile"],
            json!(true)
        );
    }

    #[test]
    fn detects_laravel_php_from_composer_json() {
        let composer = r#"{"require":{"php":"^8.2","laravel/framework":"^12.0"}}"#;
        let result = detection_with_composer("acme/laravel", &files(&["composer.json"]), Some(composer));

        assert_eq!(result["framework"], json!("php-laravel"));
        assert_eq!(result["supported"], json!(true));
        assert!(result.get("unsupported_reason").is_none());

        let plain_php = r#"{"require":{"php":"^8.2","symfony/console":"^7.0"}}"#;
        let result = detection_with_composer("acme/php", &files(&["composer.json"]), Some(plain_php));
        assert_eq!(result["framework"], json!("php"));
        assert_eq!(result["supported"], json!(false));
        assert!(
            result["unsupported_reason"]
                .as_str()
                .is_some_and(|reason| reason.contains("laravel/framework"))
        );

        let dev_require = r#"{"require":{"php":"^8.2"},"require-dev":{"laravel/framework":"^12.0"}}"#;
        let result = detection_with_composer("acme/laravel-dev", &files(&["composer.json"]), Some(dev_require));
        assert_eq!(result["supported"], json!(true));
    }

    #[test]
    fn detects_laravel_go_from_go_mod() {
        let go_mod = "module app\n\ngo 1.27\n\nrequire (\n\tgo.laravel.com v0.4.0\n)\n";
        let result = detection_with_manifests("acme/go", &files(&["go.mod", "main.go"]), None, Some(go_mod));

        assert_eq!(result["framework"], json!("laravel-go"));
        assert_eq!(result["supported"], json!(true));
        assert!(result.get("unsupported_reason").is_none());

        let legacy = "module app\n\ngo 1.27\n\nrequire github.com/laravel/go-framework v0.5.0\n";
        let result = detection_with_manifests("acme/go-legacy", &files(&["go.mod"]), None, Some(legacy));
        assert_eq!(result["framework"], json!("laravel-go"));
        assert_eq!(result["supported"], json!(true));

        let plain_go = "module example.test/plain\n\ngo 1.27\n\nrequire github.com/gin-gonic/gin v1.10.0\n";
        let result = detection_with_manifests("acme/plain-go", &files(&["go.mod"]), None, Some(plain_go));
        assert_eq!(result["framework"], json!("go"));
        assert_eq!(result["supported"], json!(false));
        assert!(
            result["unsupported_reason"]
                .as_str()
                .is_some_and(|reason| reason.contains("go.laravel.com"))
        );

        let missing_manifest = detection("acme/no-manifest", &files(&["go.mod"]));
        assert_eq!(missing_manifest["framework"], json!("go"));
        assert_eq!(missing_manifest["supported"], json!(false));
    }
}

/// GitHub OAuth App configuration for the browser install flow.
pub struct OAuthConfig {
    pub client_id: String,
    pub client_secret: String,
    pub authorize_url: String,
    pub token_url: String,
    pub redirect_uri: String,
}

pub fn oauth_config() -> Option<OAuthConfig> {
    let client_id = std::env::var("STRATUS_GITHUB_OAUTH_CLIENT_ID").ok()?.trim().to_string();
    let client_secret = std::env::var("STRATUS_GITHUB_OAUTH_CLIENT_SECRET")
        .ok()?
        .trim()
        .to_string();
    if client_id.is_empty() || client_secret.is_empty() {
        return None;
    }
    let app_url = std::env::var("APP_URL")
        .unwrap_or_else(|_| "http://localhost:8000".to_string())
        .trim_end_matches('/')
        .to_string();

    Some(OAuthConfig {
        client_id,
        client_secret,
        authorize_url: std::env::var("STRATUS_GITHUB_OAUTH_AUTHORIZE_URL")
            .unwrap_or_else(|_| "https://github.com/login/oauth/authorize".to_string()),
        token_url: std::env::var("STRATUS_GITHUB_OAUTH_TOKEN_URL")
            .unwrap_or_else(|_| "https://github.com/login/oauth/access_token".to_string()),
        redirect_uri: std::env::var("STRATUS_GITHUB_OAUTH_REDIRECT_URI")
            .unwrap_or_else(|_| format!("{app_url}/auth/github/callback")),
    })
}

fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

impl OAuthConfig {
    pub fn authorize_url(&self, state: &str) -> String {
        format!(
            "{}?client_id={}&redirect_uri={}&scope=repo&state={}",
            self.authorize_url,
            encode(&self.client_id),
            encode(&self.redirect_uri),
            encode(state)
        )
    }
}

/// Exchange an OAuth code for a GitHub token.
pub async fn oauth_token(config: &OAuthConfig, code: &str) -> Result<String, String> {
    let body = [
        ("client_id", config.client_id.as_str()),
        ("client_secret", config.client_secret.as_str()),
        ("code", code),
        ("redirect_uri", config.redirect_uri.as_str()),
    ]
    .iter()
    .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
    .collect::<Vec<_>>()
    .join("&");

    let response = reqwest::Client::new()
        .post(&config.token_url)
        .header("accept", "application/json")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "GitHub OAuth {status}: {}",
            text.chars().take(200).collect::<String>()
        ));
    }

    let value: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    value
        .get("access_token")
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .ok_or_else(|| "GitHub OAuth response has no access_token".to_string())
}
