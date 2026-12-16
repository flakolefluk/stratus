//! Environment doctor: configuration checks that need only the environment
//! spec.
//!
//! Rules come from `packages/runtime-specs/laravel-rust.yaml` and
//! `docs/05-dogfood-siren.md` §3.6. Nothing here inspects the running app or
//! the cluster, so a report is cheap, deterministic, and safe to run on every
//! environment page load.

use std::collections::BTreeMap;

use serde::Serialize;

/// One finding. `severity` is `blocker`, `warning`, or `info`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub severity: &'static str,
    pub message: String,
}

/// The spec-derived inputs a report needs.
pub struct EnvironmentFacts<'a> {
    pub env: &'a BTreeMap<String, String>,
    /// Keys that live in the environment's Kubernetes Secret.
    pub secret_keys: &'a [String],
    pub replicas: u32,
    pub resources: Vec<String>,
    pub reverb_enabled: bool,
}

impl<'a> EnvironmentFacts<'a> {
    fn value(&self, key: &str) -> Option<&'a str> {
        self.env
            .get(key)
            .map(String::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    fn is(&self, key: &str, expected: &str) -> bool {
        self.value(key)
            .is_some_and(|value| value.eq_ignore_ascii_case(expected))
    }

    fn truthy(&self, key: &str) -> bool {
        self.value(key)
            .is_some_and(|value| matches!(value.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
    }

    /// Laravel treats a missing `APP_ENV` as production.
    fn production_like(&self) -> bool {
        !self.value("APP_ENV").is_some_and(|value| {
            matches!(
                value.to_ascii_lowercase().as_str(),
                "local" | "dev" | "development" | "testing"
            )
        })
    }
}

fn check(id: &'static str, severity: &'static str, message: impl Into<String>) -> Check {
    Check {
        id,
        severity,
        message: message.into(),
    }
}

/// Evaluate the rules for the application's runtime; blockers first so the
/// report reads worst-first.
pub fn diagnose_for(runtime: &str, facts: &EnvironmentFacts<'_>) -> Vec<Check> {
    match stratus_domain::RuntimeKind::parse(runtime).unwrap_or(stratus_domain::RuntimeKind::DEFAULT) {
        stratus_domain::RuntimeKind::LaravelRust => diagnose_laravel_rust(facts),
        stratus_domain::RuntimeKind::LaravelPhp => diagnose_laravel_php(facts),
    }
}

/// Evaluate every Laravel Rust rule; blockers first so the report reads worst-first.
pub fn diagnose(facts: &EnvironmentFacts<'_>) -> Vec<Check> {
    diagnose_laravel_rust(facts)
}

fn secret_in_spec_check(facts: &EnvironmentFacts<'_>) -> Option<Check> {
    let sensitive = facts
        .env
        .keys()
        .filter(|key| crate::services::application_export::sensitive_key(key))
        .cloned()
        .collect::<Vec<_>>();
    if sensitive.is_empty() {
        return None;
    }

    Some(check(
        "secret_in_spec",
        "warning",
        format!(
            "{} stored in the environment spec; move it to a secret so it stays out of the CR.",
            sensitive.join(", ")
        ),
    ))
}

fn diagnose_laravel_rust(facts: &EnvironmentFacts<'_>) -> Vec<Check> {
    let mut blockers = Vec::new();
    let mut warnings = Vec::new();
    let mut info = Vec::new();

    if facts.production_like() && facts.truthy("APP_DEBUG") {
        blockers.push(check(
            "app_debug",
            "blocker",
            "APP_DEBUG is on in a production-like environment; stack traces and config leak.",
        ));
    }

    let app_key = facts.value("APP_KEY").is_some() || facts.secret_keys.iter().any(|key| key == "APP_KEY");
    if !app_key {
        blockers.push(check(
            "missing_app_key",
            "blocker",
            "APP_KEY is not set; sessions, encryption, and cookies fail at boot.",
        ));
    }

    if facts.is("SEARCH_ENGINE", "database") && facts.resources.is_empty() {
        blockers.push(check(
            "search_without_postgres",
            "blocker",
            "SEARCH_ENGINE=database needs a Postgres resource with pgvector attached.",
        ));
    }

    if let Some(host) = facts.value("SERVER_HOST")
        && host != "0.0.0.0"
        && host != "::"
    {
        warnings.push(check(
            "server_host",
            "warning",
            format!("SERVER_HOST is {host}; the container must listen on 0.0.0.0."),
        ));
    }

    if facts.is("QUEUE_CONNECTION", "database") && facts.replicas > 1 {
        warnings.push(check(
            "database_queue_replicas",
            "warning",
            "QUEUE_CONNECTION=database with more than one replica; jobs may be picked up twice. Use Redis.",
        ));
    }

    if let Some(warning) = secret_in_spec_check(facts) {
        warnings.push(warning);
    }

    if facts.is("BROADCAST_CONNECTION", "log") && facts.reverb_enabled {
        warnings.push(check(
            "broadcast_log_with_reverb",
            "warning",
            "BROADCAST_CONNECTION=log while Reverb is attached; broadcasts never leave the process.",
        ));
    }

    if facts
        .value("FILESYSTEM_DISK")
        .is_none_or(|disk| disk.eq_ignore_ascii_case("local"))
    {
        info.push(check(
            "local_filesystem",
            "info",
            "The filesystem is ephemeral per replica; uploads need an S3-compatible bucket.",
        ));
    }

    info.push(check(
        "trust_proxies",
        "info",
        "The gateway sets X-Forwarded-*; confirm the app trusts the proxy for URLs and client IPs.",
    ));

    blockers.extend(warnings);
    blockers.extend(info);
    blockers
}

fn diagnose_laravel_php(facts: &EnvironmentFacts<'_>) -> Vec<Check> {
    let mut blockers = Vec::new();
    let mut warnings = Vec::new();
    let mut info = Vec::new();

    if facts.production_like() && facts.truthy("APP_DEBUG") {
        blockers.push(check(
            "app_debug",
            "blocker",
            "APP_DEBUG is on in a production-like environment; stack traces and config leak.",
        ));
    }

    let app_key = facts.value("APP_KEY").is_some() || facts.secret_keys.iter().any(|key| key == "APP_KEY");
    if !app_key {
        blockers.push(check(
            "missing_app_key",
            "blocker",
            "APP_KEY is not set; sessions, encryption, and cookies fail at boot.",
        ));
    }

    if let Some(version) = facts.value("PHP_VERSION") {
        match version {
            "8.5" | "8.6" => {}
            "8.3" | "8.4" => warnings.push(check(
                "legacy_php_version",
                "warning",
                format!("PHP_VERSION={version} is a legacy, security-only version; upgrade to 8.5 or 8.6."),
            )),
            other => blockers.push(check(
                "unsupported_php_version",
                "blocker",
                format!("PHP_VERSION={other} is not supported by the PHP base image matrix; use 8.5 or 8.6."),
            )),
        }
    }

    if facts.production_like() && facts.is("DB_CONNECTION", "sqlite") {
        blockers.push(check(
            "sqlite_production",
            "blocker",
            "DB_CONNECTION=sqlite is not durable in production; attach a managed Postgres or MySQL database.",
        ));
    }

    if facts.replicas > 1 && facts.is("CACHE_STORE", "file") {
        warnings.push(check(
            "file_cache_replicas",
            "warning",
            "CACHE_STORE=file with more than one replica; cache is per replica. Use Redis.",
        ));
    }

    if facts.replicas > 1 && facts.is("SESSION_DRIVER", "file") {
        warnings.push(check(
            "file_session_replicas",
            "warning",
            "SESSION_DRIVER=file with more than one replica; sessions drop across replicas. Use Redis.",
        ));
    }

    if facts.is("QUEUE_CONNECTION", "database") && facts.replicas > 1 {
        warnings.push(check(
            "database_queue_replicas",
            "warning",
            "QUEUE_CONNECTION=database with more than one replica; jobs may be picked up twice. Use Redis.",
        ));
    }

    if facts
        .value("FILESYSTEM_DISK")
        .is_none_or(|disk| matches!(disk.to_ascii_lowercase().as_str(), "local" | "public"))
    {
        warnings.push(check(
            "local_filesystem",
            "warning",
            "The filesystem is ephemeral per replica; move Laravel uploads to an S3-compatible bucket.",
        ));
    }

    if let Some(warning) = secret_in_spec_check(facts) {
        warnings.push(warning);
    }

    if facts.is("BROADCAST_CONNECTION", "log") && facts.reverb_enabled {
        warnings.push(check(
            "broadcast_log_with_reverb",
            "warning",
            "BROADCAST_CONNECTION=log while Reverb is attached; broadcasts never leave the process.",
        ));
    }

    info.push(check(
        "trust_proxies",
        "info",
        "The gateway sets X-Forwarded-*; configure Laravel trusted proxies for URLs and client IPs.",
    ));

    blockers.extend(warnings);
    blockers.extend(info);
    blockers
}

/// Worst severity present, as a short status for badges and exit codes.
pub fn status(checks: &[Check]) -> &'static str {
    if checks.iter().any(|check| check.severity == "blocker") {
        "blockers"
    } else if checks.iter().any(|check| check.severity == "warning") {
        "warnings"
    } else {
        "ok"
    }
}

#[cfg(test)]
mod tests {
    use super::{EnvironmentFacts, diagnose, status};

    fn facts<'a>(env: &'a std::collections::BTreeMap<String, String>) -> EnvironmentFacts<'a> {
        EnvironmentFacts {
            env,
            secret_keys: &[],
            replicas: 1,
            resources: Vec::new(),
            reverb_enabled: false,
        }
    }

    fn ids(checks: &[super::Check]) -> Vec<&'static str> {
        checks.iter().map(|check| check.id).collect()
    }

    #[test]
    fn a_bare_environment_has_only_reminders() {
        let env = std::collections::BTreeMap::from([
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("APP_ENV".to_string(), "production".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let checks = diagnose(&facts(&env));

        assert_eq!(ids(&checks), vec!["secret_in_spec", "trust_proxies"]);
        assert_eq!(status(&checks), "warnings");
    }

    #[test]
    fn warns_about_sensitive_values_in_the_spec() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let checks = diagnose(&facts(&env));

        let check = checks
            .iter()
            .find(|check| check.id == "secret_in_spec")
            .expect("warning");
        assert!(check.message.contains("APP_KEY"));
        assert_eq!(status(&checks), "warnings");
    }

    #[test]
    fn an_app_key_in_the_secret_counts() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let keys = vec!["APP_KEY".to_string()];
        let mut facts = facts(&env);
        facts.secret_keys = &keys;
        let checks = diagnose(&facts);

        assert!(!ids(&checks).contains(&"missing_app_key"));
    }

    #[test]
    fn blocks_debug_and_missing_keys() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_DEBUG".to_string(), "true".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let checks = diagnose(&facts(&env));

        assert_eq!(ids(&checks), vec!["app_debug", "missing_app_key", "trust_proxies"]);
        assert_eq!(status(&checks), "blockers");
    }

    #[test]
    fn ignores_debug_locally() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "local".to_string()),
            ("APP_DEBUG".to_string(), "1".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let checks = diagnose(&facts(&env));

        assert!(!ids(&checks).contains(&"app_debug"));
    }

    #[test]
    fn warns_about_server_host_and_database_queues() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("SERVER_HOST".to_string(), "127.0.0.1".to_string()),
            ("QUEUE_CONNECTION".to_string(), "database".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let mut facts = facts(&env);
        facts.replicas = 3;
        let checks = diagnose(&facts);

        assert_eq!(
            ids(&checks),
            vec![
                "server_host",
                "database_queue_replicas",
                "secret_in_spec",
                "trust_proxies"
            ]
        );
        assert_eq!(status(&checks), "warnings");
    }

    #[test]
    fn warns_when_broadcasts_go_nowhere() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("BROADCAST_CONNECTION".to_string(), "log".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let mut facts = facts(&env);
        facts.reverb_enabled = true;
        let checks = diagnose(&facts);

        assert!(ids(&checks).contains(&"broadcast_log_with_reverb"));
    }

    #[test]
    fn blocks_database_search_without_postgres() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("SEARCH_ENGINE".to_string(), "database".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let checks = diagnose(&facts(&env));
        assert!(ids(&checks).contains(&"search_without_postgres"));

        let mut with_database = facts(&env);
        with_database.resources = vec!["siren-db".to_string()];
        let checks = diagnose(&with_database);
        assert!(!ids(&checks).contains(&"search_without_postgres"));
    }

    fn php_facts<'a>(env: &'a std::collections::BTreeMap<String, String>) -> EnvironmentFacts<'a> {
        EnvironmentFacts {
            env,
            secret_keys: &[],
            replicas: 1,
            resources: Vec::new(),
            reverb_enabled: false,
        }
    }

    #[test]
    fn php_runtime_uses_php_rules() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("PHP_VERSION".to_string(), "8.5".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let checks = super::diagnose_for("php-laravel", &php_facts(&env));

        assert_eq!(ids(&checks), vec!["secret_in_spec", "trust_proxies"]);
        assert!(
            checks
                .iter()
                .any(|check| check.id == "trust_proxies" && check.message.contains("Laravel"))
        );
    }

    #[test]
    fn php_runtime_blocks_sqlite_and_unsupported_versions() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_DEBUG".to_string(), "true".to_string()),
            ("PHP_VERSION".to_string(), "8.2".to_string()),
            ("DB_CONNECTION".to_string(), "sqlite".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let checks = super::diagnose_for("php-laravel", &php_facts(&env));

        assert!(ids(&checks).contains(&"app_debug"));
        assert!(ids(&checks).contains(&"missing_app_key"));
        assert!(ids(&checks).contains(&"unsupported_php_version"));
        assert!(ids(&checks).contains(&"sqlite_production"));
        assert_eq!(status(&checks), "blockers");
    }

    #[test]
    fn php_runtime_warns_on_legacy_php_and_replica_local_state() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("PHP_VERSION".to_string(), "8.4".to_string()),
            ("CACHE_STORE".to_string(), "file".to_string()),
            ("SESSION_DRIVER".to_string(), "file".to_string()),
            ("QUEUE_CONNECTION".to_string(), "database".to_string()),
            ("FILESYSTEM_DISK".to_string(), "local".to_string()),
            ("BROADCAST_CONNECTION".to_string(), "log".to_string()),
        ]);
        let mut facts = php_facts(&env);
        facts.replicas = 3;
        facts.reverb_enabled = true;
        let checks = super::diagnose_for("php-laravel", &facts);

        for id in [
            "legacy_php_version",
            "file_cache_replicas",
            "file_session_replicas",
            "database_queue_replicas",
            "local_filesystem",
            "broadcast_log_with_reverb",
        ] {
            assert!(ids(&checks).contains(&id), "missing {id}");
        }
        assert_eq!(status(&checks), "warnings");
    }
}
