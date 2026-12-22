//! Managed Reverb provisioning.
//!
//! The `Reverb` CR is the source of truth: the operator turns it into a
//! Deployment and Service, and the gateway routes the CR's `hosts` to that
//! Service with WebSocket fan-out. Enabling Reverb also writes the matching
//! `REVERB_*` / `VITE_REVERB_*` variables onto the environment so its app can
//! broadcast.

use std::collections::BTreeMap;

use rand::Rng;
use serde_json::{Value, json};
use stratus_domain::RuntimeKind;

use crate::services::environments::EnvironmentTarget;

const REVERB_PORT: u16 = 8080;

/// Variables injected on enable and removed on disable.
const REVERB_KEYS: &[&str] = &[
    "BROADCAST_CONNECTION",
    "REVERB_APP_ID",
    "REVERB_APP_KEY",
    "REVERB_APP_SECRET",
    "REVERB_HOST",
    "REVERB_PORT",
    "REVERB_SCHEME",
    "VITE_REVERB_APP_KEY",
    "VITE_REVERB_HOST",
    "VITE_REVERB_PORT",
    "VITE_REVERB_SCHEME",
    "PUSHER_APP_ID",
    "PUSHER_APP_KEY",
    "PUSHER_APP_SECRET",
    "PUSHER_HOST",
    "PUSHER_PORT",
    "PUSHER_SCHEME",
];

fn base_domain() -> String {
    std::env::var("STRATUS_BASE_DOMAIN").unwrap_or_else(|_| "apps.local".to_string())
}

/// Optional internal gateway host used by server-side broadcasts in local/dev
/// clusters where the public WebSocket hostname is not resolvable from pods.
/// Production leaves it unset and broadcasts through the public TLS host.
fn internal_gateway_host() -> Option<String> {
    std::env::var("STRATUS_REVERB_INTERNAL_HOST")
        .ok()
        .map(|host| host.trim().to_string())
        .filter(|host| !host.is_empty())
}

fn public_scheme() -> String {
    std::env::var("STRATUS_APP_URL_SCHEME")
        .ok()
        .map(|scheme| scheme.trim().to_ascii_lowercase())
        .filter(|scheme| !scheme.is_empty())
        .unwrap_or_else(|| "https".to_string())
}

fn public_port(scheme: &str) -> String {
    std::env::var("STRATUS_APP_URL_PORT")
        .ok()
        .map(|port| port.trim().to_string())
        .filter(|port| !port.is_empty())
        .unwrap_or_else(|| if scheme == "https" { "443" } else { "80" }.to_string())
}

pub fn reverb_name(environment: &str) -> String {
    format!("{environment}-reverb")
}

/// Default WebSocket host, e.g. `ws.siren.local`.
pub fn default_host() -> String {
    format!("ws.{}", base_domain().trim_start_matches('.'))
}

/// WebSocket host for a cloned environment, unique per slug.
pub fn clone_host(slug: &str) -> String {
    format!("ws.{slug}.{}", base_domain().trim_start_matches('.'))
}

/// The Reverb CR that already claims `host`, ignoring `name` itself.
pub fn host_claimant<'a>(reverbs: &'a [Value], name: &str, host: &str) -> Option<&'a str> {
    reverbs.iter().find_map(|reverb| {
        let other = reverb.get("name").and_then(Value::as_str)?;
        if other == name {
            return None;
        }
        let hosts = reverb.pointer("/spec/hosts")?.as_array()?;

        hosts.iter().any(|value| value.as_str() == Some(host)).then_some(other)
    })
}

/// Pick the WebSocket host for an attach.
///
/// An explicit host must be free. Without one, the short `ws.<base>` host is
/// used when free; otherwise the environment-scoped `ws.<env>.<base>` keeps
/// multiple applications from colliding.
pub fn choose_host(
    requested: Option<String>,
    reverbs: &[Value],
    name: &str,
    environment: &str,
) -> Result<String, String> {
    if let Some(host) = requested {
        return match host_claimant(reverbs, name, &host) {
            Some(owner) => Err(conflict_message(&host, owner)),
            None => Ok(host),
        };
    }

    let host = default_host();
    if host_claimant(reverbs, name, &host).is_some() {
        Ok(clone_host(environment))
    } else {
        Ok(host)
    }
}

fn conflict_message(host: &str, owner: &str) -> String {
    format!("host `{host}` is already used by Reverb `{owner}`")
}

/// True when an attach error is a host conflict rather than a cluster error.
pub fn is_conflict(error: &str) -> bool {
    error.contains("is already used by Reverb")
}

/// True for variables owned by managed Reverb.
pub fn is_managed_key(key: &str) -> bool {
    key == "BROADCAST_CONNECTION"
        || key.starts_with("REVERB_")
        || key.starts_with("VITE_REVERB_")
        || key.starts_with("PUSHER_")
}

/// Remove every managed Reverb variable from an environment spec.
///
/// Clones copy the source spec; without this the clone would broadcast to the
/// source environment's server with the source credentials.
pub fn strip_managed_env(spec: &mut Value) -> usize {
    let Some(env) = spec.get_mut("env").and_then(Value::as_object_mut) else {
        return 0;
    };
    let keys = env
        .keys()
        .filter(|key| is_managed_key(key))
        .cloned()
        .collect::<Vec<_>>();
    let removed = keys.len();
    for key in keys {
        env.remove(&key);
    }
    removed
}

/// `Reverb` CR names whose environment no longer exists.
pub fn orphan_reverbs(reverbs: &[Value], environments: &std::collections::BTreeSet<String>) -> Vec<String> {
    reverbs
        .iter()
        .filter_map(|reverb| {
            let name = reverb.get("name").and_then(Value::as_str)?;
            let environment = name
                .strip_suffix("-reverb")
                .filter(|environment| !environment.is_empty())?;

            (!environments.contains(environment)).then(|| name.to_string())
        })
        .collect()
}

/// The app binary to run `reverb:start` with.
///
/// Prefers the environment's deploy command (its first token is the installed
/// binary), then the environment command, then `/usr/local/bin/{application}`.
/// Relative paths are resolved under `/usr/local/bin`, where the build installs
/// the binary.
pub fn reverb_binary(spec: &Value, application: &str) -> String {
    let command = spec
        .get("deployCommand")
        .and_then(Value::as_str)
        .or_else(|| spec.get("command").and_then(Value::as_str))
        .or_else(|| {
            spec.get("command")
                .and_then(Value::as_array)
                .and_then(|items| items.first())
                .and_then(Value::as_str)
        });

    let binary = command
        .and_then(|command| command.split_whitespace().next())
        .unwrap_or(application);

    if binary.starts_with('/') {
        binary.to_string()
    } else {
        format!("/usr/local/bin/{}", binary.trim_start_matches("./"))
    }
}

/// Command that starts the managed Reverb server for a runtime.
///
/// Laravel PHP runs `php artisan reverb:start`; Laravel Go runs
/// `/usr/local/bin/app reverb:start`; Laravel Rust runs the application binary
/// (`<binary> reverb:start`).
pub fn reverb_command(runtime: &str, spec: &Value, application: &str) -> Vec<String> {
    match RuntimeKind::parse(runtime) {
        Some(RuntimeKind::LaravelPhp) => vec!["php".to_string(), "artisan".to_string(), "reverb:start".to_string()],
        Some(RuntimeKind::LaravelGo) => vec!["/usr/local/bin/app".to_string(), "reverb:start".to_string()],
        _ => vec![reverb_binary(spec, application), "reverb:start".to_string()],
    }
}

fn variable<'a>(env: Option<&'a serde_json::Map<String, Value>>, key: &str) -> Option<&'a str> {
    env.and_then(|env| env.get(key))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

fn random_token() -> String {
    rand::rng()
        .sample_iter(&rand::distr::Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}

fn credentials(spec: &Value) -> (String, String, String) {
    let env = spec.get("env").and_then(Value::as_object);

    let app_id = variable(env, "REVERB_APP_ID")
        .map(ToString::to_string)
        .unwrap_or_else(|| "10001".to_string());
    let app_key = variable(env, "REVERB_APP_KEY")
        .map(ToString::to_string)
        .unwrap_or_else(random_token);
    let app_secret = variable(env, "REVERB_APP_SECRET")
        .map(ToString::to_string)
        .unwrap_or_else(random_token);

    (app_id, app_key, app_secret)
}

/// Parse a comma-separated allowed-origin list.
///
/// Reverb compares the `Origin` header's host, so full URLs are normalized to
/// their host (`https://app.example.com:443` -> `app.example.com`). Bare hosts
/// and wildcard host patterns (`*.example.com`) pass through unchanged.
pub fn parse_origins(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .map(normalize_origin)
        .collect()
}

fn normalize_origin(origin: &str) -> String {
    if origin == "*" {
        return origin.to_string();
    }

    let host_port = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    let host_port = host_port.split('/').next().unwrap_or(host_port);
    if let Some(rest) = host_port.strip_prefix('[')
        && let Some((host, _)) = rest.split_once(']')
    {
        return format!("[{host}]");
    }

    host_port
        .split(':')
        .next()
        .filter(|host| !host.is_empty())
        .unwrap_or(host_port)
        .to_string()
}

/// Variables the app needs to broadcast through its managed Reverb server.
///
/// Matches Laravel Cloud by injecting both the `REVERB_*` (Laravel) and
/// `PUSHER_*` (Pusher SDK) names.
pub fn environment_variables(host: &str, app_id: &str, app_key: &str, app_secret: &str) -> BTreeMap<String, String> {
    let scheme = public_scheme();
    let port = public_port(&scheme);
    let (server_host, server_port, server_scheme) = match internal_gateway_host() {
        Some(internal) => (internal, "80".to_string(), "http".to_string()),
        None => (host.to_string(), port.clone(), scheme.clone()),
    };

    BTreeMap::from([
        ("BROADCAST_CONNECTION".to_string(), "reverb".to_string()),
        ("REVERB_APP_ID".to_string(), app_id.to_string()),
        ("REVERB_APP_KEY".to_string(), app_key.to_string()),
        ("REVERB_APP_SECRET".to_string(), app_secret.to_string()),
        ("REVERB_HOST".to_string(), server_host.clone()),
        ("REVERB_PORT".to_string(), server_port.clone()),
        ("REVERB_SCHEME".to_string(), server_scheme.clone()),
        ("VITE_REVERB_APP_KEY".to_string(), app_key.to_string()),
        ("VITE_REVERB_HOST".to_string(), host.to_string()),
        ("VITE_REVERB_PORT".to_string(), port.clone()),
        ("VITE_REVERB_SCHEME".to_string(), scheme),
        ("PUSHER_APP_ID".to_string(), app_id.to_string()),
        ("PUSHER_APP_KEY".to_string(), app_key.to_string()),
        ("PUSHER_APP_SECRET".to_string(), app_secret.to_string()),
        ("PUSHER_HOST".to_string(), server_host),
        ("PUSHER_PORT".to_string(), server_port),
        ("PUSHER_SCHEME".to_string(), server_scheme),
    ])
}

#[derive(Debug, Clone, Default)]
pub struct AttachInput {
    /// Public WebSocket host. Defaults to `ws.<base domain>`.
    pub host: Option<String>,
    pub replicas: Option<u32>,
    /// Browser origins allowed to connect. Unset allows every origin.
    pub allowed_origins: Option<Vec<String>>,
}

/// Create or update the environment's `Reverb` CR and inject its variables.
pub async fn attach(
    scope: &crate::services::clusters::ResourceScope,
    environment: &str,
    runtime: &str,
    input: AttachInput,
) -> Result<Value, String> {
    let target = EnvironmentTarget::with_client(scope.client.clone(), scope.namespace.clone());

    let spec = target.spec(environment).await?;
    let image = spec
        .get("image")
        .and_then(Value::as_str)
        .filter(|image| !image.is_empty())
        .ok_or_else(|| "deploy the environment once before enabling Reverb".to_string())?;
    let application = spec.get("application").and_then(Value::as_str).unwrap_or(environment);
    let command = reverb_command(runtime, &spec, application);
    let (app_id, app_key, app_secret) = credentials(&spec);

    let replicas = input.replicas.unwrap_or(1).clamp(1, 10);
    let name = reverb_name(environment);

    let resources = scope.resources();
    let reverbs = resources.list_all("Reverb", "reverbs").await?;
    let host = choose_host(input.host, &reverbs, &name, environment)?;

    let origins = input
        .allowed_origins
        .as_ref()
        .map(|origins| parse_origins(&origins.join(",")))
        .filter(|origins| !origins.is_empty());
    let mut reverb_env = json!({
        "APP_ENV": "production",
        "REVERB_APP_ID": app_id,
        "REVERB_APP_KEY": app_key,
        "REVERB_APP_SECRET": app_secret,
        "REVERB_SERVER_HOST": "0.0.0.0",
        "REVERB_SERVER_PORT": REVERB_PORT.to_string(),
    });
    if let Some(origins) = &origins {
        reverb_env["REVERB_APP_ALLOWED_ORIGINS"] = json!(origins.join(","));
    }

    let mut hosts = vec![host.clone()];
    if let Some(internal) = internal_gateway_host()
        && !hosts.contains(&internal)
    {
        hosts.push(internal);
    }

    resources
        .apply(
            "Reverb",
            "reverbs",
            &name,
            json!({
                "image": image,
                "command": command,
                "port": REVERB_PORT,
                "replicas": replicas,
                "env": reverb_env,
                "hosts": hosts,
            }),
        )
        .await?;

    target
        .set_variables(
            environment,
            &environment_variables(&host, &app_id, &app_key, &app_secret),
        )
        .await?;

    crate::services::certificates::kick_backfill();

    status(scope, environment).await
}

/// Delete the environment's `Reverb` CR and remove its variables.
pub async fn detach(scope: &crate::services::clusters::ResourceScope, environment: &str) -> Result<Value, String> {
    remove(scope, environment).await?;

    let target = EnvironmentTarget::with_client(scope.client.clone(), scope.namespace.clone());
    let removals = REVERB_KEYS
        .iter()
        .map(|key| (key.to_string(), Value::Null))
        .collect::<serde_json::Map<String, Value>>();
    target.update(environment, json!({ "env": removals })).await?;

    status(scope, environment).await
}

/// Delete the environment's Reverb CR without touching its variables.
///
/// Used when the environment is being deleted: patching its spec afterwards
/// would be pointless.
pub async fn remove(scope: &crate::services::clusters::ResourceScope, environment: &str) -> Result<(), String> {
    scope
        .resources()
        .delete("Reverb", "reverbs", &reverb_name(environment))
        .await
}

/// Delete Reverb CRs whose environment no longer exists.
pub async fn prune_orphans() -> Result<usize, String> {
    let mut removed = 0;

    for scope in crate::services::clusters::candidate_scopes().await? {
        removed += prune_scope(&scope).await?;
    }

    Ok(removed)
}

async fn prune_scope(scope: &crate::services::clusters::ResourceScope) -> Result<usize, String> {
    let resources = scope.resources();
    let reverbs = resources.list_all("Reverb", "reverbs").await?;
    let environments = resources
        .list_all("Environment", "environments")
        .await?
        .iter()
        .filter_map(|environment| environment.get("name").and_then(Value::as_str).map(ToString::to_string))
        .collect::<std::collections::BTreeSet<_>>();

    let mut removed = 0;
    for name in orphan_reverbs(&reverbs, &environments) {
        resources.delete("Reverb", "reverbs", &name).await?;
        removed += 1;
    }

    Ok(removed)
}

/// Managed Reverb state for an environment.
pub async fn status(scope: &crate::services::clusters::ResourceScope, environment: &str) -> Result<Value, String> {
    let name = reverb_name(environment);
    let resources = scope.resources();

    let Some(reverb) = resources.get("Reverb", "reverbs", &name).await? else {
        return Ok(json!({ "enabled": false, "name": name }));
    };

    let spec = reverb.get("spec").cloned().unwrap_or(Value::Null);
    let status = reverb.get("status").cloned().unwrap_or(Value::Null);

    Ok(json!({
        "enabled": true,
        "name": name,
        "hosts": spec.get("hosts").cloned().unwrap_or_else(|| json!([])),
        "replicas": spec.get("replicas").cloned().unwrap_or(Value::Null),
        "allowed_origins": spec
            .pointer("/env/REVERB_APP_ALLOWED_ORIGINS")
            .and_then(Value::as_str)
            .map(parse_origins)
            .unwrap_or_default(),
        "ready_replicas": status
            .get("readyReplicas")
            .cloned()
            .unwrap_or_else(|| json!(0)),
        "url": status.get("url").cloned().unwrap_or(Value::Null),
        "image": spec.get("image").cloned().unwrap_or(Value::Null),
    }))
}

/// Managed Reverb state for an environment, on its application's cluster.
pub async fn status_for(environment: &crate::models::Environment) -> Result<Value, String> {
    let scope = crate::services::clusters::ResourceScope::for_environment(environment).await?;

    status(&scope, &environment.slug).await
}

/// Enable Reverb on an environment's application cluster.
pub async fn attach_for(environment: &crate::models::Environment, input: AttachInput) -> Result<Value, String> {
    let application = crate::models::Application::find_or_fail(environment.application_id)
        .await
        .map_err(|error| error.to_string())?;
    let scope = crate::services::clusters::ResourceScope::for_environment(environment).await?;

    attach(&scope, &environment.slug, &application.runtime, input).await
}

/// Disable Reverb on an environment's application cluster.
pub async fn detach_for(environment: &crate::models::Environment) -> Result<Value, String> {
    let scope = crate::services::clusters::ResourceScope::for_environment(environment).await?;

    detach(&scope, &environment.slug).await
}

/// Remove an environment's Reverb CR without patching its spec.
pub async fn remove_for(environment: &crate::models::Environment) -> Result<(), String> {
    let scope = crate::services::clusters::ResourceScope::for_environment(environment).await?;

    remove(&scope, &environment.slug).await
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        choose_host, default_host, environment_variables, orphan_reverbs, reverb_binary, reverb_command, reverb_name,
        strip_managed_env,
    };
    use serde_json::json;

    #[test]
    fn derives_the_binary_from_the_deploy_command() {
        let spec = json!({ "deployCommand": "/usr/local/bin/siren migrate --force" });
        assert_eq!(reverb_binary(&spec, "app"), "/usr/local/bin/siren");
    }

    #[test]
    fn resolves_relative_binaries_under_the_install_path() {
        let spec = json!({ "deployCommand": "./app migrate" });
        assert_eq!(reverb_binary(&spec, "app"), "/usr/local/bin/app");

        let spec = json!({ "command": "siren migrate" });
        assert_eq!(reverb_binary(&spec, "siren"), "/usr/local/bin/siren");
    }

    #[test]
    fn falls_back_to_the_application_binary() {
        assert_eq!(reverb_binary(&json!({}), "siren"), "/usr/local/bin/siren");
    }

    #[test]
    fn uses_artisan_for_php_and_the_binary_for_rust() {
        let spec = json!({ "deployCommand": "php artisan migrate --force" });
        assert_eq!(
            reverb_command("php-laravel", &spec, "app"),
            vec!["php".to_string(), "artisan".to_string(), "reverb:start".to_string()]
        );
        assert_eq!(
            reverb_command("laravel-rust", &spec, "siren"),
            vec!["/usr/local/bin/php".to_string(), "reverb:start".to_string()]
        );
        assert_eq!(
            reverb_command(
                "laravel-rust",
                &json!({ "deployCommand": "/usr/local/bin/siren migrate --force" }),
                "app"
            ),
            vec!["/usr/local/bin/siren".to_string(), "reverb:start".to_string()]
        );
        assert_eq!(
            reverb_command(
                "laravel-go",
                &json!({ "deployCommand": "/usr/local/bin/app migrate --force" }),
                "app"
            ),
            vec!["/usr/local/bin/app".to_string(), "reverb:start".to_string()]
        );
    }

    #[test]
    fn go_runs_the_installed_app_binary_for_reverb() {
        assert_eq!(
            reverb_command("laravel-go", &json!({}), "custom-name"),
            vec!["/usr/local/bin/app".to_string(), "reverb:start".to_string()]
        );
    }

    #[test]
    fn names_the_cr_after_the_environment() {
        assert_eq!(reverb_name("staging"), "staging-reverb");
    }

    #[test]
    fn injects_the_reverb_variables_and_the_websocket_host() {
        let variables = environment_variables("ws.siren.local", "10001", "key_123", "secret_123");

        assert_eq!(variables["BROADCAST_CONNECTION"], "reverb");
        assert_eq!(variables["REVERB_APP_ID"], "10001");
        assert_eq!(variables["REVERB_APP_KEY"], "key_123");
        assert_eq!(variables["REVERB_APP_SECRET"], "secret_123");
        assert_eq!(variables["VITE_REVERB_APP_KEY"], "key_123");
        assert_eq!(variables["VITE_REVERB_HOST"], "ws.siren.local");
        assert_eq!(variables["VITE_REVERB_PORT"], "443");
        assert_eq!(variables["VITE_REVERB_SCHEME"], "https");
        assert_eq!(variables["REVERB_HOST"], "ws.siren.local");
        assert_eq!(variables["REVERB_PORT"], "443");
        assert_eq!(variables["REVERB_SCHEME"], "https");

        assert_eq!(variables["PUSHER_APP_ID"], "10001");
        assert_eq!(variables["PUSHER_APP_KEY"], "key_123");
        assert_eq!(variables["PUSHER_APP_SECRET"], "secret_123");
        assert_eq!(variables["PUSHER_HOST"], "ws.siren.local");
        assert_eq!(variables["PUSHER_PORT"], "443");
        assert_eq!(variables["PUSHER_SCHEME"], "https");
    }

    #[test]
    fn parses_a_comma_separated_origin_list() {
        assert_eq!(
            super::parse_origins(" https://app.example.com, http://localhost:18084 ,, "),
            vec!["app.example.com".to_string(), "localhost".to_string()]
        );
        assert_eq!(
            super::parse_origins("*.example.com, *"),
            vec!["*.example.com".to_string(), "*".to_string()]
        );
        assert!(super::parse_origins("  ").is_empty());
    }

    #[test]
    fn strips_pusher_variables_from_a_clone() {
        let mut spec = json!({
            "env": {
                "KEEP": "1",
                "PUSHER_APP_KEY": "key",
                "PUSHER_HOST": "gateway",
            }
        });

        assert_eq!(strip_managed_env(&mut spec), 2);
        assert_eq!(spec["env"], json!({ "KEEP": "1" }));
    }

    #[test]
    fn defaults_the_host_to_the_base_domain() {
        assert_eq!(default_host(), format!("ws.{}", super::base_domain()));
    }

    #[test]
    fn strips_only_the_managed_variables_from_a_clone() {
        let mut spec = json!({
            "env": {
                "KEEP": "1",
                "BROADCAST_CONNECTION": "reverb",
                "REVERB_APP_KEY": "key",
                "VITE_REVERB_HOST": "ws.siren.local",
                "REVERBISH": "keep",
            }
        });

        assert_eq!(strip_managed_env(&mut spec), 3);
        assert_eq!(spec["env"], json!({ "KEEP": "1", "REVERBISH": "keep" }));
    }

    #[test]
    fn reuses_its_own_host_but_rejects_another_claim() {
        let reverbs = vec![
            json!({ "name": "staging-reverb", "spec": { "hosts": ["ws.siren.local"] } }),
            json!({ "name": "other-reverb", "spec": { "hosts": ["ws.other.local"] } }),
        ];

        assert_eq!(
            choose_host(Some("ws.siren.local".into()), &reverbs, "staging-reverb", "staging"),
            Ok("ws.siren.local".to_string())
        );
        assert_eq!(
            choose_host(Some("ws.other.local".into()), &reverbs, "staging-reverb", "staging"),
            Err("host `ws.other.local` is already used by Reverb `other-reverb`".to_string())
        );
    }

    #[test]
    fn falls_back_to_an_environment_host_when_the_short_host_is_taken() {
        let reverbs = vec![json!({ "name": "staging-reverb", "spec": { "hosts": [default_host()] } })];

        assert_eq!(
            choose_host(None, &reverbs, "other-reverb", "other"),
            Ok(super::clone_host("other"))
        );
    }

    #[test]
    fn finds_reverbs_without_an_environment() {
        let reverbs = vec![
            json!({ "name": "staging-reverb" }),
            json!({ "name": "ghost-reverb" }),
            json!({ "name": "hand-made" }),
        ];
        let environments = BTreeSet::from(["staging".to_string()]);

        assert_eq!(orphan_reverbs(&reverbs, &environments), vec!["ghost-reverb"]);
    }
}
