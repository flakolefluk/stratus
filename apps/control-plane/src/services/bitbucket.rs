//! Bitbucket Cloud repository discovery.
//!
//! The organization stores an access token sealed at rest; the control plane
//! lists repositories/branches and uses the token for private clones.
//! `STRATUS_BITBUCKET_API_URL` overrides the API base.

use serde_json::{Value, json};

use crate::models::Organization;
use crate::services::secrets_at_rest::open_value;

pub fn api_base() -> String {
    std::env::var("STRATUS_BITBUCKET_API_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "https://api.bitbucket.org/2.0".to_string())
}

pub struct BitbucketClient {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl BitbucketClient {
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
            .bearer_auth(&self.token)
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
                        .pointer("/error/message")
                        .or_else(|| value.get("message"))
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                })
                .unwrap_or_else(|| body.chars().take(200).collect());
            return Err(format!("Bitbucket API {status}: {message}"));
        }

        serde_json::from_str(&body).map_err(|error| error.to_string())
    }

    pub async fn login(&self) -> Result<String, String> {
        let user = self.get("/user").await?;

        user.get("username")
            .or_else(|| user.get("display_name"))
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .ok_or_else(|| "Bitbucket API returned no username".to_string())
    }

    pub async fn repositories(&self) -> Result<Vec<Value>, String> {
        let response = self.get("/repositories?role=member&pagelen=100").await?;

        Ok(response
            .get("values")
            .and_then(Value::as_array)
            .map(|repositories| {
                repositories
                    .iter()
                    .map(|repository| {
                        json!({
                            "full_name": repository.get("full_name"),
                            "default_branch": repository.pointer("/mainbranch/name"),
                            "web_url": repository.pointer("/links/html/href"),
                            "private": repository.get("is_private"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn branches(&self, repository: &str) -> Result<Vec<Value>, String> {
        let response = self
            .get(&format!("/repositories/{repository}/refs/branches?pagelen=100"))
            .await?;

        Ok(response
            .get("values")
            .and_then(Value::as_array)
            .map(|branches| {
                branches
                    .iter()
                    .map(|branch| json!({ "name": branch.get("name") }))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn repository(&self, repository: &str) -> Result<Value, String> {
        let repository = self.get(&format!("/repositories/{repository}")).await?;

        Ok(json!({
            "full_name": repository.get("full_name"),
            "default_branch": repository.pointer("/mainbranch/name"),
            "web_url": repository.pointer("/links/html/href"),
        }))
    }
}

pub async fn token_for(organization_id: i64) -> Result<Option<String>, String> {
    let organization = Organization::find_or_fail(organization_id)
        .await
        .map_err(|error| error.to_string())?;

    Ok(organization
        .bitbucket_token
        .as_deref()
        .map(open_value)
        .filter(|token| !token.trim().is_empty()))
}

/// `https://bitbucket.org/{workspace}/{repo}.git`
pub fn clone_url(repository: &str) -> String {
    if repository.starts_with("http://") || repository.starts_with("https://") || repository.starts_with("git@") {
        repository.to_string()
    } else {
        format!("https://bitbucket.org/{repository}.git")
    }
}

#[cfg(test)]
mod tests {
    use super::clone_url;

    #[test]
    fn builds_clone_urls() {
        assert_eq!(clone_url("acme/app"), "https://bitbucket.org/acme/app.git");
    }
}

/// Bitbucket OAuth consumer configuration.
pub struct OAuthConfig {
    pub client_id: String,
    pub client_secret: String,
    pub authorize_url: String,
    pub token_url: String,
    pub redirect_uri: String,
}

pub fn oauth_config() -> Option<OAuthConfig> {
    let client_id = std::env::var("STRATUS_BITBUCKET_OAUTH_CLIENT_ID")
        .ok()?
        .trim()
        .to_string();
    let client_secret = std::env::var("STRATUS_BITBUCKET_OAUTH_CLIENT_SECRET")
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
        authorize_url: std::env::var("STRATUS_BITBUCKET_OAUTH_AUTHORIZE_URL")
            .unwrap_or_else(|_| "https://bitbucket.org/site/oauth2/authorize".to_string()),
        token_url: std::env::var("STRATUS_BITBUCKET_OAUTH_TOKEN_URL")
            .unwrap_or_else(|_| "https://bitbucket.org/site/oauth2/access_token".to_string()),
        redirect_uri: std::env::var("STRATUS_BITBUCKET_OAUTH_REDIRECT_URI")
            .unwrap_or_else(|_| format!("{app_url}/auth/bitbucket/callback")),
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
            "{}?client_id={}&response_type=code&state={}",
            self.authorize_url,
            encode(&self.client_id),
            encode(state)
        )
    }
}

/// Bitbucket authenticates the token request with the consumer secret.
pub async fn oauth_token(config: &OAuthConfig, code: &str) -> Result<String, String> {
    let body = [("grant_type", "authorization_code"), ("code", code)]
        .iter()
        .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
        .collect::<Vec<_>>()
        .join("&");

    let response = reqwest::Client::new()
        .post(&config.token_url)
        .basic_auth(&config.client_id, Some(&config.client_secret))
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
            "Bitbucket OAuth {status}: {}",
            text.chars().take(200).collect::<String>()
        ));
    }

    let value: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    value
        .get("access_token")
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .ok_or_else(|| "Bitbucket OAuth response has no access_token".to_string())
}
