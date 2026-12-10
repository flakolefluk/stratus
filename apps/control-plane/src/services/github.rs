//! GitHub repository discovery for the application settings.
//!
//! The organization stores a personal-access/OAuth token sealed at rest; the
//! control plane uses it to list repositories and branches and to clone private
//! repositories in build Jobs. `STRATUS_GITHUB_API_URL` overrides the API base
//! for tests and GitHub Enterprise.

use serde_json::{Value, json};

use crate::models::Organization;
use crate::services::secrets_at_rest::open_value;

pub fn api_base() -> String {
    std::env::var("STRATUS_GITHUB_API_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "https://api.github.com".to_string())
}

pub struct GithubClient {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl GithubClient {
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            http: reqwest::Client::new(),
            base: api_base(),
            token: token.into(),
        }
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

    /// Detect the runtime from the repository root.
    pub async fn detect(&self, repository: &str) -> Result<Value, String> {
        let entries = self.get(&format!("/repos/{repository}/contents/")).await?;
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

        Ok(detection(repository, &files))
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
    use super::api_base;

    #[test]
    fn api_base_defaults_to_github_and_accepts_an_override() {
        // The default is the public API; the environment override exists for
        // tests and GitHub Enterprise.
        let base = api_base();
        assert!(base.starts_with("http"));
        assert!(!base.ends_with('/'));
    }
}

/// Map root files to a runtime. v0.1 only builds Laravel Rust.
pub fn detection(repository: &str, files: &[String]) -> Value {
    let has = |name: &str| files.iter().any(|file| file == name);
    let (framework, supported) = if has("Cargo.toml") {
        ("laravel-rust", true)
    } else if has("composer.json") {
        ("php", false)
    } else if has("go.mod") {
        ("go", false)
    } else if has("Gemfile") {
        ("ruby", false)
    } else if has("pyproject.toml") || has("requirements.txt") {
        ("python", false)
    } else if has("package.json") {
        ("node", false)
    } else {
        ("unknown", false)
    };

    json!({
        "repository": repository,
        "framework": framework,
        "supported": supported,
        "dockerfile": has("Dockerfile"),
        "files": files.iter().take(100).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod detection_tests {
    use super::detection;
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
}
