//! Runtime-aware default commands for environments and queues.
//!
//! Rust apps use their compiled binary (`./app` fallback); Laravel PHP apps use
//! the image's `php artisan` entrypoint.

use serde_json::Value;
use stratus_domain::RuntimeKind;

/// Default scheduler CronJob command, or `None` when the runtime keeps the
/// platform's Rust default.
pub fn scheduler_command(runtime: &str) -> Option<Vec<String>> {
    match RuntimeKind::parse(runtime) {
        Some(RuntimeKind::LaravelPhp) => {
            Some(vec!["php".to_string(), "artisan".to_string(), "schedule:run".to_string()])
        }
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
        _ => None,
    }
}

/// Command that lists the app's schedule for the dashboard/API.
pub fn schedule_list_command(runtime: &str, spec: &Value, application: &str) -> String {
    if RuntimeKind::parse(runtime) == Some(RuntimeKind::LaravelPhp) {
        return "php artisan schedule:list".to_string();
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

/// Command run by the dashboard/API "run scheduler" action.
pub fn scheduler_run_command(runtime: &str, spec: &Value) -> String {
    let configured = spec
        .get("schedulerCommand")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|command| !command.is_empty());

    configured
        .or_else(|| scheduler_command(runtime).map(|command| command.join(" ")))
        .unwrap_or_else(|| "./app schedule:run".to_string())
}

#[cfg(test)]
mod tests {
    use super::{queue_command, schedule_list_command, scheduler_command, scheduler_run_command};
    use serde_json::json;

    #[test]
    fn php_uses_artisan_defaults() {
        assert_eq!(
            scheduler_command("php-laravel"),
            Some(vec!["php".to_string(), "artisan".to_string(), "schedule:run".to_string()])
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
}
