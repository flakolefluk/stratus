//! Runtime-aware default commands for environments and queues.
//!
//! Rust apps use their compiled binary (`./app` fallback); Laravel PHP apps use
//! the image's `php artisan` entrypoint; Laravel Go apps use `/usr/local/bin/app`.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use stratus_domain::RuntimeKind;

/// Effective runtime/server configuration shown in doctor reports and the
/// dashboard/CLI/MCP surfaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuntimeSummary {
    pub runtime: String,
    pub php_version: Option<String>,
    pub go_version: Option<String>,
    pub server: Option<String>,
    pub octane_workers: Option<u32>,
    pub octane_workers_source: Option<String>,
    pub schedule_command: String,
    pub queue_command: String,
    pub deploy_command: Option<String>,
    pub health_path: String,
    pub health_initial_delay_seconds: Option<u32>,
    pub health_period_seconds: Option<u32>,
    pub worker_sizing: String,
}

/// Resolve the effective runtime settings for an environment spec.
pub fn runtime_summary(
    runtime: &str,
    application: &str,
    spec: &Value,
    variables: &BTreeMap<String, String>,
    prebuilt_image: bool,
) -> RuntimeSummary {
    let kind = RuntimeKind::parse(runtime).unwrap_or(RuntimeKind::DEFAULT);
    let deploy_explicit = spec
        .get("deployCommand")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|command| !command.is_empty());
    let prebuilt = prebuilt_image;
    let health_path = spec
        .get("healthPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .unwrap_or("/up")
        .to_string();
    let (default_delay, default_period) = crate::services::build::runtime_health_defaults(runtime);
    let health_initial_delay_seconds = spec
        .get("healthInitialDelaySeconds")
        .and_then(Value::as_u64)
        .map(|value| value as u32)
        .or(default_delay);
    let health_period_seconds = spec
        .get("healthPeriodSeconds")
        .and_then(Value::as_u64)
        .map(|value| value as u32)
        .or(default_period);
    let schedule_command = scheduler_run_command(runtime, spec);

    match kind {
        RuntimeKind::LaravelPhp => {
            let php_version = crate::services::build::resolve_php_version(runtime, Some(variables)).ok();
            let server = crate::services::build::resolve_php_runtime(runtime, Some(variables))
                .ok()
                .map(|server| server.as_str().to_string());
            let override_workers = crate::services::build::resolve_octane_workers(runtime, Some(variables))
                .ok()
                .flatten();
            let memory_mb = parse_memory_limit_mb(spec.get("memoryLimit").and_then(Value::as_str));
            let (octane_workers, octane_workers_source) = if server.as_deref() == Some("octane") {
                if let Some(workers) = override_workers {
                    (Some(workers), Some("override".to_string()))
                } else if let Some(memory_mb) = memory_mb {
                    (
                        Some(stratus_domain::autoscale::php_octane_workers(memory_mb)),
                        Some("memory-derived".to_string()),
                    )
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            };
            let deploy_command = deploy_explicit
                .map(ToString::to_string)
                .or_else(|| (!prebuilt).then(|| "php artisan migrate --force".to_string()));
            let queue_command = queue_command(runtime, "<name>")
                .map(|command| command.join(" "))
                .unwrap_or_else(|| "./app queue:work --queue=<name>".to_string());
            RuntimeSummary {
                runtime: kind.as_str().to_string(),
                php_version,
                go_version: None,
                server,
                octane_workers,
                octane_workers_source,
                schedule_command,
                queue_command,
                deploy_command,
                health_path,
                health_initial_delay_seconds,
                health_period_seconds,
                worker_sizing: "PHP-FPM uses floor(memory_mb / 30) workers (clamped 2..512, PHP_FPM_MAX_CHILDREN overrides); Octane uses one third of the FPM pool (min 1) with OCTANE_WORKERS/LARAVEL_CLOUD_OCTANE_WORKERS override; queue workers inherit environment CPU/memory sizing with a 90 s grace.".to_string(),
            }
        }
        RuntimeKind::LaravelRust => {
            let deploy_command = deploy_explicit
                .map(ToString::to_string)
                .or_else(|| (!prebuilt).then(|| format!("/usr/local/bin/{application} migrate --force")));
            RuntimeSummary {
                runtime: kind.as_str().to_string(),
                php_version: None,
                go_version: None,
                server: None,
                octane_workers: None,
                octane_workers_source: None,
                schedule_command,
                queue_command: format!("./{application} queue:work --queue=<name>"),
                deploy_command,
                health_path,
                health_initial_delay_seconds,
                health_period_seconds,
                worker_sizing: "Queue workers inherit environment CPU/memory limits with a 90 s termination grace; durable workers stay awake.".to_string(),
            }
        }
        RuntimeKind::LaravelGo => {
            let deploy_command = deploy_explicit
                .map(ToString::to_string)
                .or_else(|| (!prebuilt).then(|| "/usr/local/bin/app migrate --force".to_string()));
            let go_version = crate::services::build::resolve_go_version(runtime, Some(variables)).ok();
            RuntimeSummary {
                runtime: kind.as_str().to_string(),
                php_version: None,
                go_version,
                server: None,
                octane_workers: None,
                octane_workers_source: None,
                schedule_command,
                queue_command: "/usr/local/bin/app queue:work --queue=<name>".to_string(),
                deploy_command,
                health_path,
                health_initial_delay_seconds,
                health_period_seconds,
                worker_sizing: "Laravel Go serves from `/workspace` on `SERVER_HOST=0.0.0.0:8080` with `CGO_ENABLED=0`; queue workers inherit environment CPU/memory limits with a 90 s termination grace and stay awake.".to_string(),
            }
        }
    }
}

/// Parse a simple Kubernetes memory quantity (`512Mi`, `1Gi`, `512M`, `1G`,
/// or plain bytes) into MiB for worker estimates.
fn parse_memory_limit_mb(value: Option<&str>) -> Option<u32> {
    let raw = value?.trim();
    let (number, multiplier) = if let Some(number) = raw.strip_suffix("Gi") {
        (number, 1024u64)
    } else if let Some(number) = raw.strip_suffix("Mi") {
        (number, 1u64)
    } else if let Some(number) = raw.strip_suffix('G') {
        (number, 1000)
    } else if let Some(number) = raw.strip_suffix('M') {
        (number, 1)
    } else {
        (raw, 0)
    };
    if multiplier == 0 {
        let bytes = number.parse::<u64>().ok()?;
        return u32::try_from(bytes / (1024 * 1024)).ok();
    }
    let amount = number.parse::<u64>().ok()?;
    let mb = amount.checked_mul(multiplier)?;
    u32::try_from(mb).ok()
}

/// Default scheduler CronJob command, or `None` when the runtime keeps the
/// platform's Rust default.
pub fn scheduler_command(runtime: &str) -> Option<Vec<String>> {
    match RuntimeKind::parse(runtime) {
        Some(RuntimeKind::LaravelPhp) => Some(vec![
            "php".to_string(),
            "artisan".to_string(),
            "schedule:run".to_string(),
        ]),
        Some(RuntimeKind::LaravelGo) => Some(vec!["/usr/local/bin/app".to_string(), "schedule:run".to_string()]),
        _ => None,
    }
}

/// Default queue worker command for a queue name, or `None` for the Rust
/// default (`./app queue:work`).
pub fn queue_command(runtime: &str, queue_name: &str) -> Option<Vec<String>> {
    match RuntimeKind::parse(runtime) {
        Some(RuntimeKind::LaravelPhp) => Some(vec![
            "php".to_string(),
            "artisan".to_string(),
            "queue:work".to_string(),
            format!("--queue={queue_name}"),
        ]),
        Some(RuntimeKind::LaravelGo) => Some(vec![
            "/usr/local/bin/app".to_string(),
            "queue:work".to_string(),
            format!("--queue={queue_name}"),
        ]),
        _ => None,
    }
}

/// Command that signals queue workers to exit after their current job so the
/// deployment restarts them with the new release. Runtimes without a shared
/// restart signal rely on the worker Deployment rolling to the new image.
pub fn queue_restart_command(runtime: &str, _application: &str) -> Option<Vec<String>> {
    match RuntimeKind::parse(runtime) {
        Some(RuntimeKind::LaravelPhp) => Some(vec![
            "php".to_string(),
            "artisan".to_string(),
            "queue:restart".to_string(),
        ]),
        Some(RuntimeKind::LaravelGo) => Some(vec!["/usr/local/bin/app".to_string(), "queue:restart".to_string()]),
        _ => None,
    }
}

/// Command that lists the app's schedule for the dashboard/API.
pub fn schedule_list_command(runtime: &str, spec: &Value, application: &str) -> String {
    if RuntimeKind::parse(runtime) == Some(RuntimeKind::LaravelPhp) {
        return "php artisan schedule:list".to_string();
    }
    if RuntimeKind::parse(runtime) == Some(RuntimeKind::LaravelGo) {
        return "/usr/local/bin/app schedule:list".to_string();
    }
    let binary = spec
        .get("schedulerCommand")
        .and_then(Value::as_array)
        .and_then(|command| command.first())
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("/usr/local/bin/{application}"));

    format!("{binary} schedule:list")
}

/// Deploy-time `schedule:list` capture command. PHP prints the table; Go uses
/// JSON so expression extraction is deterministic. Runtimes without capture
/// return `None`.
pub fn schedule_capture_command(runtime: &str) -> Option<Vec<String>> {
    match RuntimeKind::parse(runtime) {
        Some(RuntimeKind::LaravelPhp) => Some(vec![
            "php".to_string(),
            "artisan".to_string(),
            "schedule:list".to_string(),
        ]),
        Some(RuntimeKind::LaravelGo) => Some(vec![
            "/usr/local/bin/app".to_string(),
            "schedule:list".to_string(),
            "--json".to_string(),
        ]),
        _ => None,
    }
}

/// Command run by the dashboard/API "run scheduler" action.
pub fn scheduler_run_command(runtime: &str, spec: &Value) -> String {
    let configured = spec
        .get("schedulerCommand")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
        .filter(|command| !command.is_empty());

    configured
        .or_else(|| scheduler_command(runtime).map(|command| command.join(" ")))
        .unwrap_or_else(|| "./app schedule:run".to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        queue_command, queue_restart_command, runtime_summary, schedule_capture_command, schedule_list_command,
        scheduler_command, scheduler_run_command,
    };
    use serde_json::json;

    #[test]
    fn php_uses_artisan_defaults() {
        assert_eq!(
            scheduler_command("php-laravel"),
            Some(vec![
                "php".to_string(),
                "artisan".to_string(),
                "schedule:run".to_string()
            ])
        );
        assert_eq!(
            queue_command("php-laravel", "notifications"),
            Some(vec![
                "php".to_string(),
                "artisan".to_string(),
                "queue:work".to_string(),
                "--queue=notifications".to_string()
            ])
        );
        assert_eq!(scheduler_command("laravel-rust"), None);
        assert_eq!(queue_command("laravel-rust", "default"), None);
    }

    #[test]
    fn queue_restart_uses_the_runtime_signal_command() {
        assert_eq!(
            queue_restart_command("laravel-go", "goapp"),
            Some(vec!["/usr/local/bin/app".to_string(), "queue:restart".to_string()])
        );
        assert_eq!(
            queue_restart_command("php-laravel", "phpapp"),
            Some(vec![
                "php".to_string(),
                "artisan".to_string(),
                "queue:restart".to_string()
            ])
        );
        assert_eq!(queue_restart_command("laravel-rust", "siren"), None);
    }

    #[test]
    fn go_uses_the_app_binary_defaults() {
        assert_eq!(
            scheduler_command("laravel-go"),
            Some(vec!["/usr/local/bin/app".to_string(), "schedule:run".to_string()])
        );
        assert_eq!(
            queue_command("laravel-go", "default"),
            Some(vec![
                "/usr/local/bin/app".to_string(),
                "queue:work".to_string(),
                "--queue=default".to_string()
            ])
        );
        assert_eq!(
            schedule_list_command("laravel-go", &json!({}), "goapp"),
            "/usr/local/bin/app schedule:list"
        );
        assert_eq!(
            schedule_capture_command("laravel-go"),
            Some(vec![
                "/usr/local/bin/app".to_string(),
                "schedule:list".to_string(),
                "--json".to_string()
            ])
        );
        assert_eq!(
            schedule_capture_command("php-laravel"),
            Some(vec![
                "php".to_string(),
                "artisan".to_string(),
                "schedule:list".to_string()
            ])
        );
        assert_eq!(schedule_capture_command("laravel-rust"), None);
        assert_eq!(
            scheduler_run_command("laravel-go", &json!({})),
            "/usr/local/bin/app schedule:run"
        );

        let variables = BTreeMap::new();
        let summary = runtime_summary("laravel-go", "goapp", &json!({}), &variables, false);
        assert_eq!(summary.runtime, "laravel-go");
        assert_eq!(summary.php_version, None);
        assert_eq!(summary.go_version.as_deref(), Some("1.27"));
        assert_eq!(summary.server, None);
        assert_eq!(summary.schedule_command, "/usr/local/bin/app schedule:run");
        assert_eq!(summary.queue_command, "/usr/local/bin/app queue:work --queue=<name>");
        assert_eq!(
            summary.deploy_command.as_deref(),
            Some("/usr/local/bin/app migrate --force")
        );
        assert_eq!(summary.health_path, "/up");
    }

    #[test]
    fn schedule_list_dispatches_by_runtime() {
        assert_eq!(
            schedule_list_command("php-laravel", &json!({}), "phpfx"),
            "php artisan schedule:list"
        );
        let spec = json!({ "schedulerCommand": ["/usr/local/bin/siren", "schedule:work"] });
        assert_eq!(
            schedule_list_command("laravel-rust", &spec, "siren"),
            "/usr/local/bin/siren schedule:list"
        );
        assert_eq!(
            schedule_list_command("laravel-rust", &json!({}), "siren"),
            "/usr/local/bin/siren schedule:list"
        );
    }

    #[test]
    fn scheduler_run_prefers_configured_command_then_runtime_default() {
        let configured = json!({ "schedulerCommand": ["php", "artisan", "schedule:work"] });
        assert_eq!(
            scheduler_run_command("php-laravel", &configured),
            "php artisan schedule:work"
        );
        assert_eq!(
            scheduler_run_command("php-laravel", &json!({})),
            "php artisan schedule:run"
        );
        assert_eq!(scheduler_run_command("laravel-rust", &json!({})), "./app schedule:run");
    }

    #[test]
    fn runtime_summary_resolves_php_defaults_and_octane_overrides() {
        let variables = BTreeMap::new();
        let summary = runtime_summary(
            "php-laravel",
            "phpfx",
            &json!({ "memoryLimit": "512Mi" }),
            &variables,
            false,
        );
        assert_eq!(summary.runtime, "php-laravel");
        assert_eq!(summary.php_version.as_deref(), Some("8.6"));
        assert_eq!(summary.server.as_deref(), Some("fpm"));
        assert_eq!(summary.octane_workers, None);
        assert_eq!(summary.schedule_command, "php artisan schedule:run");
        assert_eq!(summary.queue_command, "php artisan queue:work --queue=<name>");
        assert_eq!(summary.deploy_command.as_deref(), Some("php artisan migrate --force"));
        assert_eq!(summary.health_path, "/up");
        assert_eq!(summary.health_initial_delay_seconds, Some(10));
        assert_eq!(summary.health_period_seconds, Some(5));

        let variables = BTreeMap::from([
            ("PHP_RUNTIME".to_string(), "octane".to_string()),
            ("PHP_VERSION".to_string(), "8.6".to_string()),
        ]);
        let summary = runtime_summary(
            "php-laravel",
            "phpfx",
            &json!({ "memoryLimit": "512Mi", "deployCommand": "php artisan migrate --force --seed" }),
            &variables,
            false,
        );
        assert_eq!(summary.php_version.as_deref(), Some("8.6"));
        assert_eq!(summary.server.as_deref(), Some("octane"));
        assert_eq!(summary.octane_workers, Some(5));
        assert_eq!(summary.octane_workers_source.as_deref(), Some("memory-derived"));
        assert_eq!(
            summary.deploy_command.as_deref(),
            Some("php artisan migrate --force --seed")
        );

        let variables = BTreeMap::from([
            ("PHP_RUNTIME".to_string(), "octane".to_string()),
            ("OCTANE_WORKERS".to_string(), "7".to_string()),
        ]);
        let summary = runtime_summary(
            "php-laravel",
            "phpfx",
            &json!({ "memoryLimit": "512Mi" }),
            &variables,
            false,
        );
        assert_eq!(summary.octane_workers, Some(7));
        assert_eq!(summary.octane_workers_source.as_deref(), Some("override"));
    }

    #[test]
    fn runtime_summary_handles_prebuilt_and_rust_environments() {
        let variables = BTreeMap::new();
        let summary = runtime_summary(
            "php-laravel",
            "phpfx",
            &json!({ "image": "registry/app:1" }),
            &variables,
            true,
        );
        assert_eq!(summary.deploy_command, None);

        let summary = runtime_summary(
            "php-laravel",
            "phpfx",
            &json!({ "image": "registry/phpfx:manual-42" }),
            &variables,
            false,
        );
        assert_eq!(summary.deploy_command.as_deref(), Some("php artisan migrate --force"));

        let summary = runtime_summary("laravel-rust", "siren", &json!({}), &variables, false);
        assert_eq!(summary.runtime, "laravel-rust");
        assert_eq!(summary.php_version, None);
        assert_eq!(summary.server, None);
        assert_eq!(summary.schedule_command, "./app schedule:run");
        assert_eq!(summary.queue_command, "./siren queue:work --queue=<name>");
        assert_eq!(
            summary.deploy_command.as_deref(),
            Some("/usr/local/bin/siren migrate --force")
        );

        let summary = runtime_summary(
            "laravel-rust",
            "siren",
            &json!({ "image": "registry/siren:manual-42" }),
            &variables,
            false,
        );
        assert_eq!(
            summary.deploy_command.as_deref(),
            Some("/usr/local/bin/siren migrate --force")
        );
    }
}
