//! Laravel Cloud import.
//!
//! Uses the JSON:API at `https://cloud.laravel.com/api`: applications carry a
//! repository, environments carry variables and a branch. Each imported
//! environment is paused until an operator reviews it; the token is never
//! stored.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

pub fn api_base() -> String {
    std::env::var("STRATUS_LARAVEL_CLOUD_API_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "https://cloud.laravel.com/api".to_string())
}

fn text(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Object(object)) => object
            .get("name")
            .or_else(|| object.get("label"))
            .or_else(|| object.get("value"))
            .and_then(Value::as_str)
            .map(ToString::to_string),
        _ => None,
    }
}

pub struct CloudClient {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl CloudClient {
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
            .header("accept", "application/vnd.api+json")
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
                        .or_else(|| value.pointer("/errors/0/detail"))
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                })
                .unwrap_or_else(|| body.chars().take(200).collect());
            return Err(format!("Laravel Cloud API {status}: {message}"));
        }

        serde_json::from_str(&body).map_err(|error| error.to_string())
    }

    /// Applications in the token's organization.
    pub async fn applications(&self) -> Result<Vec<Value>, String> {
        let response = self.get("/applications").await?;
        let Some(data) = response.get("data").and_then(Value::as_array) else {
            return Err("Laravel Cloud API returned no application list".to_string());
        };

        Ok(data.iter().map(application).collect())
    }

    /// Environments for one application, with their branch names.
    pub async fn environments(&self, application: &str) -> Result<Vec<Value>, String> {
        let response = self
            .get(&format!("/applications/{application}/environments?include=branch"))
            .await?;
        let branches = response
            .get("included")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|resource| {
                let id = resource.get("id").and_then(Value::as_str)?;
                let name = resource.pointer("/attributes/name").and_then(Value::as_str)?;
                Some((id.to_string(), name.to_string()))
            })
            .collect::<HashMap<_, _>>();

        Ok(response
            .get("data")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|environment| environment_resource(environment, &branches))
            .collect())
    }
}

fn application(resource: &Value) -> Value {
    let attributes = resource.get("attributes").cloned().unwrap_or_else(|| json!({}));

    json!({
        "id": resource.get("id"),
        "name": attributes.get("name"),
        "slug": attributes.get("slug"),
        "region": text(attributes.get("region")),
        "repository": attributes.pointer("/repository/full_name"),
        "default_branch": attributes.pointer("/repository/default_branch"),
        "framework": text(attributes.get("framework")),
        "language": text(attributes.get("language")),
    })
}

fn environment_resource(resource: &Value, branches: &HashMap<String, String>) -> Value {
    let attributes = resource.get("attributes").cloned().unwrap_or_else(|| json!({}));
    let branch = resource
        .pointer("/relationships/branch/data/id")
        .and_then(Value::as_str)
        .and_then(|id| branches.get(id))
        .cloned();
    let variables = attributes
        .get("environment_variables")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|variable| {
            let key = variable.get("key").and_then(Value::as_str)?;
            let value = variable.get("value").and_then(Value::as_str).unwrap_or_default();
            Some((key.to_string(), value.to_string()))
        })
        .collect::<BTreeMap<_, _>>();

    json!({
        "id": resource.get("id"),
        "name": attributes.get("name"),
        "slug": attributes.get("slug"),
        "branch": branch,
        "variables": variables,
    })
}

/// Build the Stratus export manifest for one Cloud application.
pub fn manifest(application: &Value, environments: &[Value]) -> Result<Value, String> {
    let name = application
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("imported-app")
        .to_string();
    let slug = crate::services::forge::slugify(&name);
    let repository = application.get("repository").and_then(Value::as_str);
    let default_branch = application
        .get("default_branch")
        .and_then(Value::as_str)
        .unwrap_or("main")
        .to_string();

    let mut environments_json = Vec::new();
    for environment in environments {
        let env_slug = environment
            .get("slug")
            .and_then(Value::as_str)
            .or_else(|| environment.get("name").and_then(Value::as_str))
            .map(crate::services::forge::slugify)
            .unwrap_or_else(|| "production".to_string());
        let branch = environment
            .get("branch")
            .and_then(Value::as_str)
            .unwrap_or(&default_branch)
            .to_string();
        let variables = environment
            .get("variables")
            .and_then(Value::as_object)
            .map(|variables| {
                variables
                    .iter()
                    .filter_map(|(key, value)| value.as_str().map(|value| (key.clone(), value.to_string())))
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_default();

        environments_json.push(json!({
            "name": environment.get("name"),
            "slug": env_slug,
            "branch": branch,
            "spec": {
                "branch": branch,
                "env": crate::services::secrets_at_rest::seal_env(&variables),
            },
        }));
    }

    if environments_json.is_empty() {
        environments_json.push(json!({
            "name": "Production",
            "slug": "production",
            "branch": default_branch,
            "spec": { "branch": default_branch, "env": {} },
        }));
    }

    Ok(json!({
        "version": 1,
        "application": {
            "name": name,
            "slug": slug,
            "region": "local",
            "repository": repository,
            "branch": default_branch,
        },
        "environments": environments_json,
    }))
}

#[cfg(test)]
mod tests {
    use super::{application, environment_resource, manifest};
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn maps_applications_and_environments() {
        let app = application(&json!({
            "id": "app1",
            "attributes": {
                "name": "Acme Cloud",
                "slug": "acme-cloud",
                "region": "us-east-1",
                "repository": { "full_name": "acme/cloud", "default_branch": "main" },
                "framework": "laravel"
            }
        }));
        assert_eq!(app["slug"], json!("acme-cloud"));
        assert_eq!(app["repository"], json!("acme/cloud"));
        assert_eq!(app["default_branch"], json!("main"));

        let branches = HashMap::from([("b1".to_string(), "develop".to_string())]);
        let env = environment_resource(
            &json!({
                "id": "env1",
                "attributes": {
                    "name": "Staging",
                    "slug": "staging",
                    "environment_variables": [
                        { "key": "APP_ENV", "value": "staging" },
                        { "key": "DB_PASSWORD", "value": "secret" }
                    ]
                },
                "relationships": { "branch": { "data": { "id": "b1", "type": "branches" } } }
            }),
            &branches,
        );
        assert_eq!(env["branch"], json!("develop"));
        assert_eq!(env["variables"]["APP_ENV"], json!("staging"));

        let manifest = manifest(&app, &[env]).expect("manifest");
        assert_eq!(manifest["application"]["repository"], json!("acme/cloud"));
        assert_eq!(manifest["environments"][0]["slug"], json!("staging"));
        assert_eq!(manifest["environments"][0]["branch"], json!("develop"));
        assert_eq!(manifest["environments"][0]["spec"]["env"]["APP_ENV"], json!("staging"));
    }

    #[test]
    fn an_application_without_environments_gets_production() {
        let app = json!({ "name": "Empty", "default_branch": "main" });
        let manifest = manifest(&app, &[]).expect("manifest");
        assert_eq!(manifest["environments"][0]["slug"], json!("production"));
        assert_eq!(manifest["environments"][0]["branch"], json!("main"));
    }
}
