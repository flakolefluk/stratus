//! OpenID Connect login (authorization code + PKCE).
//!
//! The ID token is not parsed; the access token is used against the provider's
//! `userinfo` endpoint, which OIDC providers authenticate over TLS. State and
//! PKCE protect the callback. Configuration comes from the environment:
//!
//! - `STRATUS_OIDC_ISSUER` (enables the flow)
//! - `STRATUS_OIDC_CLIENT_ID`, `STRATUS_OIDC_CLIENT_SECRET`
//! - `STRATUS_OIDC_SCOPES` (default `openid email profile`)
//! - `STRATUS_OIDC_REDIRECT_URI` (default `{APP_URL}/auth/oidc/callback`)
//! - `STRATUS_OIDC_LABEL` (login button label, default `SSO`)
//! - `STRATUS_OIDC_ORGANIZATION` (org slug for provisioned users)
//! - `STRATUS_OIDC_TOKEN_AUTH` (`post` default, or `basic`)

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::Rng;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Clone)]
pub struct Config {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: String,
    pub scopes: String,
    pub redirect_uri: String,
    pub label: String,
    pub organization: Option<String>,
    pub token_auth: String,
}

pub fn config() -> Option<Config> {
    let issuer = std::env::var("STRATUS_OIDC_ISSUER")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())?;
    let client_id = std::env::var("STRATUS_OIDC_CLIENT_ID").ok()?.trim().to_string();
    let client_secret = std::env::var("STRATUS_OIDC_CLIENT_SECRET").ok()?.trim().to_string();
    if client_id.is_empty() || client_secret.is_empty() {
        return None;
    }
    let app_url = std::env::var("APP_URL")
        .unwrap_or_else(|_| "http://localhost:8000".to_string())
        .trim_end_matches('/')
        .to_string();

    Some(Config {
        issuer: issuer.clone(),
        client_id,
        client_secret,
        scopes: std::env::var("STRATUS_OIDC_SCOPES").unwrap_or_else(|_| "openid email profile".to_string()),
        redirect_uri: std::env::var("STRATUS_OIDC_REDIRECT_URI")
            .unwrap_or_else(|_| format!("{app_url}/auth/oidc/callback")),
        label: std::env::var("STRATUS_OIDC_LABEL").unwrap_or_else(|_| "SSO".to_string()),
        organization: std::env::var("STRATUS_OIDC_ORGANIZATION")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        token_auth: std::env::var("STRATUS_OIDC_TOKEN_AUTH").unwrap_or_else(|_| "post".to_string()),
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct Discovery {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub userinfo_endpoint: String,
}

pub async fn discover(config: &Config) -> Result<Discovery, String> {
    let response = reqwest::Client::new()
        .get(format!("{}/.well-known/openid-configuration", config.issuer))
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|error| error.to_string())?;

    let status = response.status();
    if !status.is_success() {
        return Err(format!("OIDC discovery failed ({status})"));
    }

    response.json::<Discovery>().await.map_err(|error| error.to_string())
}

impl Discovery {
    /// Authorization URL with state and PKCE.
    pub fn authorization_url(&self, config: &Config, state: &str, challenge: &str) -> String {
        let separator = if self.authorization_endpoint.contains('?') {
            '&'
        } else {
            '?'
        };
        let params = [
            ("response_type", "code"),
            ("client_id", config.client_id.as_str()),
            ("redirect_uri", config.redirect_uri.as_str()),
            ("scope", config.scopes.as_str()),
            ("state", state),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
        ]
        .iter()
        .map(|(key, value)| format!("{key}={}", encode(value)))
        .collect::<Vec<_>>()
        .join("&");

        format!("{}{separator}{params}", self.authorization_endpoint)
    }
}

/// Exchange the authorization code for an access token.
pub async fn exchange(config: &Config, discovery: &Discovery, code: &str, verifier: &str) -> Result<String, String> {
    let http = reqwest::Client::new();
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", config.redirect_uri.as_str()),
        ("client_id", config.client_id.as_str()),
        ("code_verifier", verifier),
    ];
    if config.token_auth != "basic" {
        form.push(("client_secret", config.client_secret.as_str()));
    }

    let request = http
        .post(&discovery.token_endpoint)
        .header("accept", "application/json");
    let request = if config.token_auth == "basic" {
        request.basic_auth(&config.client_id, Some(&config.client_secret))
    } else {
        request
    };

    let body = form
        .iter()
        .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let response = request
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("OIDC token exchange failed ({status})"));
    }

    let value: Value = serde_json::from_str(&body).map_err(|error| error.to_string())?;
    value
        .get("access_token")
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .ok_or_else(|| "OIDC token response has no access_token".to_string())
}

/// The signed-in user's claims from the provider.
pub async fn userinfo(discovery: &Discovery, access_token: &str) -> Result<Value, String> {
    let response = reqwest::Client::new()
        .get(&discovery.userinfo_endpoint)
        .bearer_auth(access_token)
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|error| error.to_string())?;

    let status = response.status();
    if !status.is_success() {
        return Err(format!("OIDC userinfo failed ({status})"));
    }

    response.json::<Value>().await.map_err(|error| error.to_string())
}

/// PKCE verifier: 43 URL-safe characters from 32 random bytes.
pub fn verifier() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// S256 challenge for a verifier.
pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Percent-encode a query component (RFC 3986 unreserved set).
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

pub fn state() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill(&mut bytes);
    hex::encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::{challenge, verifier};
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    #[test]
    fn pkce_challenge_matches_rfc7636() {
        // RFC 7636 appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn verifier_is_url_safe_and_long_enough() {
        let verifier = verifier();
        assert!((43..=128).contains(&verifier.len()));
        assert!(
            URL_SAFE_NO_PAD
                .decode(&verifier)
                .map(|bytes| bytes.len() == 32)
                .unwrap_or(false)
        );
    }
}

/// Comma-separated values in the role claim that grant organization admin.
pub fn admin_values() -> Vec<String> {
    std::env::var("STRATUS_OIDC_ADMIN_VALUES")
        .ok()
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The userinfo claim that carries roles/groups (default `groups`).
pub fn role_claim() -> String {
    std::env::var("STRATUS_OIDC_ROLE_CLAIM")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "groups".to_string())
}

/// Whether the userinfo response carries one of the configured admin values.
pub fn is_admin(info: &Value) -> bool {
    let values = admin_values();
    if values.is_empty() {
        return false;
    }
    let Some(claim) = info.get(role_claim()) else {
        return false;
    };
    let candidates: Vec<String> = match claim {
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .map(ToString::to_string)
            .collect(),
        Value::String(value) => vec![value.clone()],
        _ => Vec::new(),
    };

    candidates.iter().any(|candidate| values.contains(candidate))
}

#[cfg(test)]
mod role_tests {
    use super::is_admin;
    use serde_json::json;

    #[test]
    fn admin_values_match_arrays_and_strings() {
        // The environment is process-wide; set it once for this test.
        unsafe {
            std::env::set_var("STRATUS_OIDC_ADMIN_VALUES", "stratus-admins,platform");
            std::env::set_var("STRATUS_OIDC_ROLE_CLAIM", "groups");
        }

        assert!(is_admin(&json!({ "groups": ["users", "stratus-admins"] })));
        assert!(is_admin(&json!({ "groups": "platform" })));
        assert!(!is_admin(&json!({ "groups": ["users"] })));
        assert!(!is_admin(&json!({ "roles": ["stratus-admins"] })));
        assert!(!is_admin(&json!({})));
    }
}
