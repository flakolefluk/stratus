//! Heroku app import.
//!
//! Heroku exposes config vars and app metadata but not the source repository, so
//! an imported app starts paused with its config vars and no repository; point
//! it at GitHub afterwards. The token is used for this request only.

use std::collections::BTreeMap;

use serde_json::{Value, json};

pub fn api_base() -> String {
    std::env::var("STRATUS_HEROKU_API_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "https://api.heroku.com".to_string())
}

pub struct HerokuClient {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl HerokuClient {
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
            .header("accept", "application/vnd.heroku+json; version=3")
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
                        .or_else(|| value.get("id"))
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                })
                .unwrap_or_else(|| body.chars().take(200).collect());
            return Err(format!("Heroku API {status}: {message}"));
        }

        serde_json::from_str(&body).map_err(|error| error.to_string())
    }

    /// Apps the token can see.
    pub async fn apps(&self) -> Result<Vec<Value>, String> {
        let apps = self.get("/apps").await?;

        Ok(apps
            .as_array()
            .map(|apps| {
                apps.iter()
                    .map(|app| {
                        json!({
                            "id": app.get("id"),
                            "name": app.get("name"),
                            "region": app.pointer("/region/name"),
                            "stack": app.pointer("/stack/name").or_else(|| app.pointer("/build_stack/name")),
                            "web_url": app.get("web_url"),
                            "git_url": app.get("git_url"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Config vars for one app.
    pub async fn config_vars(&self, app: &str) -> Result<BTreeMap<String, String>, String> {
        let value = self.get(&format!("/apps/{app}/config-vars")).await?;

        Ok(value
            .as_object()
            .map(|vars| {
                vars.iter()
                    .filter_map(|(key, value)| value.as_str().map(|value| (key.clone(), value.to_string())))
                    .collect()
            })
            .unwrap_or_default())
    }
}

/// Build the Stratus export manifest for one Heroku app.
pub fn manifest(app: &Value, env: BTreeMap<String, String>) -> Value {
    let name = app
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("imported-app")
        .to_string();
    let slug = crate::services::forge::slugify(&name);
    let env = crate::services::secrets_at_rest::seal_env(&env);

    json!({
        "version": 1,
        "application": {
            "name": name,
            "slug": slug,
            "region": "local",
            "repository": Value::Null,
            "branch": "main",
        },
        "environments": [{
            "name": "Production",
            "slug": "production",
            "branch": "main",
            "spec": {
                "branch": "main",
                "env": env,
            },
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::manifest;
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn manifest_maps_the_app_without_a_repository() {
        let app = json!({ "id": "abc", "name": "Acme API" });
        let env = BTreeMap::from([("APP_ENV".to_string(), "production".to_string())]);

        let manifest = manifest(&app, env);
        assert_eq!(manifest["application"]["slug"], json!("acme-api"));
        assert_eq!(manifest["application"]["repository"], Value::Null);
        assert_eq!(manifest["environments"][0]["slug"], json!("production"));
        assert_eq!(
            manifest["environments"][0]["spec"]["env"]["APP_ENV"],
            json!("production")
        );
    }

    use serde_json::Value;
}
