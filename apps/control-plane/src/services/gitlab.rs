//! GitLab repository discovery.
//!
//! The organization stores a personal-access token sealed at rest; the control
//! plane uses it to list projects/branches and to clone private repositories in
//! build Jobs. `STRATUS_GITLAB_API_URL` overrides the API base.

use serde_json::{Value, json};

use crate::models::Organization;
use crate::services::secrets_at_rest::open_value;

pub fn api_base() -> String {
    std::env::var("STRATUS_GITLAB_API_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "https://gitlab.com/api/v4".to_string())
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

pub struct GitlabClient {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl GitlabClient {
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
            .header("private-token", &self.token)
            .header("accept", "application/json")
            .header("user-agent", "stratus")
            .send()
            .await
            .map_err(|error| error.to_string())?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            let message = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|value| {
                    value
                        .get("message")
                        .or_else(|| value.get("error"))
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                })
                .unwrap_or_else(|| body.chars().take(200).collect());
            return Err(format!("GitLab API {status}: {message}"));
        }

        serde_json::from_str(&body).map_err(|error| error.to_string())
    }

    pub async fn login(&self) -> Result<String, String> {
        let user = self.get("/user").await?;

        user.get("username")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .ok_or_else(|| "GitLab API returned no username".to_string())
    }

    pub async fn projects(&self) -> Result<Vec<Value>, String> {
        let projects = self
            .get("/projects?membership=true&per_page=100&order_by=last_activity_at")
            .await?;
        let Some(projects) = projects.as_array() else {
            return Err("GitLab API returned an unexpected project list".to_string());
        };

        Ok(projects
            .iter()
            .filter(|project| project.get("archived").and_then(Value::as_bool) != Some(true))
            .map(|project| {
                json!({
                    "path_with_namespace": project.get("path_with_namespace"),
                    "default_branch": project.get("default_branch"),
                    "web_url": project.get("web_url"),
                    "visibility": project.get("visibility"),
                })
            })
            .collect())
    }

    pub async fn branches(&self, project: &str) -> Result<Vec<Value>, String> {
        let branches = self
            .get(&format!(
                "/projects/{}/repository/branches?per_page=100",
                encode(project)
            ))
            .await?;
        let Some(branches) = branches.as_array() else {
            return Err("GitLab API returned an unexpected branch list".to_string());
        };

        Ok(branches
            .iter()
            .map(|branch| {
                json!({
                    "name": branch.get("name"),
                    "default": branch.get("default"),
                    "protected": branch.get("protected"),
                })
            })
            .collect())
    }

    /// Project metadata, used for the default branch.
    pub async fn project(&self, project: &str) -> Result<Value, String> {
        let project = self.get(&format!("/projects/{}", encode(project))).await?;

        Ok(json!({
            "path_with_namespace": project.get("path_with_namespace"),
            "default_branch": project.get("default_branch"),
            "web_url": project.get("web_url"),
        }))
    }
}

pub async fn token_for(organization_id: i64) -> Result<Option<String>, String> {
    let organization = Organization::find_or_fail(organization_id)
        .await
        .map_err(|error| error.to_string())?;

    Ok(organization
        .gitlab_token
        .as_deref()
        .map(open_value)
        .filter(|token| !token.trim().is_empty()))
}

/// A clone URL for a GitLab project path (`group/project`).
pub fn clone_url(project: &str) -> String {
    if project.starts_with("http://") || project.starts_with("https://") || project.starts_with("git@") {
        project.to_string()
    } else {
        format!("https://gitlab.com/{project}.git")
    }
}

#[cfg(test)]
mod tests {
    use super::clone_url;

    #[test]
    fn builds_clone_urls() {
        assert_eq!(clone_url("acme/app"), "https://gitlab.com/acme/app.git");
        assert_eq!(
            clone_url("https://gitlab.example.com/acme/app.git"),
            "https://gitlab.example.com/acme/app.git"
        );
    }
}
