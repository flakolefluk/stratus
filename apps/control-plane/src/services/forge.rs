//! Laravel Forge site import.
//!
//! A Forge site carries a repository, branch, and `.env`; the importer maps it
//! to a Stratus application with one paused environment. The Forge token is
//! used for this request only and is never stored.

use std::collections::BTreeMap;

use serde_json::{Value, json};

pub fn api_base() -> String {
    std::env::var("STRATUS_FORGE_API_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "https://forge.laravel.com/api/v1".to_string())
}

pub struct ForgeClient {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl ForgeClient {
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
                .and_then(|value| value.get("message").and_then(Value::as_str).map(ToString::to_string))
                .unwrap_or_else(|| body.chars().take(200).collect());
            return Err(format!("Forge API {status}: {message}"));
        }

        serde_json::from_str(&body).map_err(|error| error.to_string())
    }

    /// Sites on one server.
    pub async fn sites(&self, server: &str) -> Result<Vec<Value>, String> {
        let response = self.get(&format!("/servers/{server}/sites")).await?;

        Ok(response
            .get("sites")
            .and_then(Value::as_array)
            .map(|sites| {
                sites
                    .iter()
                    .map(|site| {
                        json!({
                            "id": site.get("id"),
                            "name": site.get("name"),
                            "repository": site.get("repository"),
                            "branch": site.get("repository_branch"),
                            "directory": site.get("directory"),
                            "project_type": site.get("project_type"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// `.env` for a site, as key/value pairs.
    pub async fn environment(&self, server: &str, site: i64) -> Result<BTreeMap<String, String>, String> {
        let response = self
            .http
            .get(format!("{}/servers/{server}/sites/{site}/env", self.base))
            .header("authorization", format!("Bearer {}", self.token))
            .header("accept", "application/json")
            .header("user-agent", "stratus")
            .send()
            .await
            .map_err(|error| error.to_string())?;

        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!(
                "Forge API {status}: {}",
                body.chars().take(200).collect::<String>()
            ));
        }

        // The documented response is a string; accept a `{"content": "..."}`
        // envelope as well for older/newer versions.
        let text = serde_json::from_str::<String>(&body).unwrap_or_else(|_| {
            serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|value| value.get("content").and_then(Value::as_str).map(ToString::to_string))
                .unwrap_or(body)
        });

        Ok(parse_env(&text))
    }
}

/// Parse a dotenv document, dropping comments and expanding nothing.
pub fn parse_env(text: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty()
            || !key
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            continue;
        }
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .or_else(|| value.strip_prefix('\'').and_then(|value| value.strip_suffix('\'')))
            .unwrap_or(value);

        values.insert(key.to_string(), value.to_string());
    }

    values
}

/// A slug that satisfies the import validator.
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for character in name.chars().flat_map(char::to_lowercase) {
        if character.is_ascii_alphanumeric() {
            slug.push(character);
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_matches('-').chars().take(63).collect::<String>();
    if slug.is_empty() {
        "imported-site".to_string()
    } else {
        slug
    }
}

/// Build the Stratus export manifest for one Forge site.
pub fn manifest(site: &Value, env: BTreeMap<String, String>) -> Value {
    let name = site
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Imported site")
        .to_string();
    let slug = slugify(&name);
    let repository = site.get("repository").and_then(Value::as_str);
    let branch = site.get("branch").and_then(Value::as_str).unwrap_or("main").to_string();
    // Forge hands back plaintext; seal credential-like values before they are
    // written to the Environment CR.
    let env = crate::services::secrets_at_rest::seal_env(&env);

    json!({
        "version": 1,
        "application": {
            "name": name,
            "slug": slug,
            "region": "local",
            "repository": repository,
            "branch": branch,
        },
        "environments": [{
            "name": "Production",
            "slug": "production",
            "branch": branch,
            "spec": {
                "branch": branch,
                "env": env,
            },
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::{manifest, parse_env, slugify};
    use serde_json::json;

    #[test]
    fn parses_dotenv_lines_and_quotes() {
        let env = parse_env("# comment\nAPP_ENV=production\nDB_PASSWORD=\"p a s s\"\nEMPTY=\nBAD KEY=x\n");

        assert_eq!(env.get("APP_ENV").map(String::as_str), Some("production"));
        assert_eq!(env.get("DB_PASSWORD").map(String::as_str), Some("p a s s"));
        assert_eq!(env.get("EMPTY").map(String::as_str), Some(""));
        assert!(!env.contains_key("BAD KEY"));
    }

    #[test]
    fn slugs_are_import_safe() {
        assert_eq!(slugify("Acme App!"), "acme-app");
        assert_eq!(slugify("--"), "imported-site");
        assert!(slugify(&"a".repeat(100)).len() <= 63);
    }

    #[test]
    fn manifest_maps_the_site() {
        let site = json!({
            "name": "Acme",
            "repository": "acme/app",
            "branch": "develop",
        });
        let env = parse_env("APP_ENV=production\n");

        let manifest = manifest(&site, env);
        assert_eq!(manifest["version"], json!(1));
        assert_eq!(manifest["application"]["slug"], json!("acme"));
        assert_eq!(manifest["application"]["repository"], json!("acme/app"));
        assert_eq!(manifest["environments"][0]["slug"], json!("production"));
        assert_eq!(
            manifest["environments"][0]["spec"]["env"]["APP_ENV"],
            json!("production")
        );
    }
}
