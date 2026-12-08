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

/// Evaluate every rule; blockers first so the report reads worst-first.
pub fn diagnose(facts: &EnvironmentFacts<'_>) -> Vec<Check> {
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

    let sensitive = facts
        .env
        .keys()
        .filter(|key| crate::services::application_export::sensitive_key(key))
        .cloned()
        .collect::<Vec<_>>();
    if !sensitive.is_empty() {
        warnings.push(check(
            "secret_in_spec",
            "warning",
            format!(
                "{} stored in the environment spec; move it to a secret so it stays out of the CR.",
                sensitive.join(", ")
            ),
        ));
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
}
