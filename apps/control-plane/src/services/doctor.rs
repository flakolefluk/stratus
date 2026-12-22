//! Environment doctor: configuration checks that need only the environment
//! spec (plus best-effort repository facts for PHP manifests).
//!
//! Rules come from `packages/runtime-specs/{laravel-rust,php-laravel,laravel-go}.yaml`
//! and `docs/37-laravel-php-runtime-plan.md` / `docs/39-laravel-go-runtime-plan.md`.
//! Nothing here inspects the running app or the cluster, so a report is cheap,
//! deterministic, and safe to run on every environment page load.

use std::collections::BTreeMap;

use serde::Serialize;
use stratus_domain::PhpServer;

/// One finding. `severity` is `blocker`, `warning`, or `info`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub severity: &'static str,
    pub message: String,
}

/// Best-effort repository facts used for manifest/extension checks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepositoryFacts {
    /// File names at the application root.
    pub files: Vec<String>,
    /// Raw `composer.json` text when the file exists and could be fetched.
    pub composer_json: Option<String>,
    /// Raw `go.mod` text when the file exists and could be fetched.
    pub go_mod: Option<String>,
}

/// The spec-derived inputs a report needs.
pub struct EnvironmentFacts<'a> {
    pub env: &'a BTreeMap<String, String>,
    /// Keys injected through `envFrom` Secrets: organization, attached
    /// resource, and environment Secrets.
    pub secret_keys: &'a [String],
    pub replicas: u32,
    pub resources: Vec<String>,
    pub reverb_enabled: bool,
    /// Whether the scheduler CronJob is enabled on the environment spec.
    pub scheduler_enabled: bool,
    /// Image currently on the environment spec (prebuilt or built), when one is set.
    pub image: Option<&'a str>,
    /// Whether that image was deployed as-is (prebuilt) rather than built.
    pub prebuilt_image: bool,
    /// Explicit pre-rollout deploy command on the environment spec.
    pub deploy_command: Option<&'a str>,
    /// Repository facts, when the organization has a connected forge token.
    pub repository: Option<&'a RepositoryFacts>,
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

/// Whether `spec_image` should be treated as a prebuilt image.
///
/// `matching_digests` holds the digests of deployments that used that exact
/// image, newest first (including `None` while a redeploy is still queued or
/// building). A source build records a build digest (anything except
/// `"prebuilt"`); an image with no matching deployment was set directly on the
/// spec and is treated as prebuilt.
pub fn image_is_prebuilt<'a>(
    spec_image: Option<&str>,
    matching_digests: impl IntoIterator<Item = Option<&'a str>>,
) -> bool {
    if spec_image.map(str::trim).filter(|image| !image.is_empty()).is_none() {
        return false;
    }
    match matching_digests.into_iter().flatten().next() {
        Some(digest) => digest == "prebuilt",
        None => true,
    }
}

/// Evaluate the rules for the application's runtime; blockers first so the
/// report reads worst-first.
pub fn diagnose_for(runtime: &str, facts: &EnvironmentFacts<'_>) -> Vec<Check> {
    match stratus_domain::RuntimeKind::parse(runtime).unwrap_or(stratus_domain::RuntimeKind::DEFAULT) {
        stratus_domain::RuntimeKind::LaravelRust => diagnose_laravel_rust(facts),
        stratus_domain::RuntimeKind::LaravelPhp => diagnose_laravel_php(facts),
        stratus_domain::RuntimeKind::LaravelGo => diagnose_laravel_go(facts),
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
            "APP_DEBUG is on in a production-like environment; stack traces and config leak. Set APP_DEBUG=false.",
        ));
    }

    let app_key = facts.value("APP_KEY").is_some() || facts.secret_keys.iter().any(|key| key == "APP_KEY");
    if !app_key {
        blockers.push(check(
            "missing_app_key",
            "blocker",
            "APP_KEY is not set; sessions, encryption, and cookies fail at boot. Set APP_KEY in the environment secret.",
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

/// Extensions baked into the Laravel PHP base image matrix
/// (`deploy/images/php/Dockerfile`).
const PHP_BASE_EXTENSIONS: [&str; 19] = [
    "bcmath",
    "ctype",
    "curl",
    "dom",
    "exif",
    "fileinfo",
    "gd",
    "intl",
    "mbstring",
    "openssl",
    "opcache",
    "pcntl",
    "pdo_mysql",
    "pdo_pgsql",
    "pgsql",
    "redis",
    "sodium",
    "xml",
    "zip",
];

fn diagnose_laravel_php(facts: &EnvironmentFacts<'_>) -> Vec<Check> {
    let mut blockers = Vec::new();
    let mut warnings = Vec::new();
    let mut info = Vec::new();

    if facts.production_like() && facts.truthy("APP_DEBUG") {
        blockers.push(check(
            "app_debug",
            "blocker",
            "APP_DEBUG is on in a production-like environment; stack traces and config leak. Set APP_DEBUG=false.",
        ));
    }

    let app_key = crate::services::build::php_app_key_available(facts.env, facts.secret_keys);
    if !app_key {
        blockers.push(check(
            "missing_app_key",
            "blocker",
            crate::services::build::PHP_MISSING_APP_KEY_MESSAGE,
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

    let server = match facts.value("PHP_RUNTIME") {
        None => Some(PhpServer::Fpm),
        Some(raw) => match PhpServer::parse(raw) {
            Some(server) => Some(server),
            None => {
                blockers.push(check(
                    "unsupported_php_runtime",
                    "blocker",
                    format!("PHP_RUNTIME={raw} is not supported; use fpm or octane."),
                ));
                None
            }
        },
    };

    if let Err(error) = crate::services::build::resolve_octane_workers("php-laravel", Some(facts.env)) {
        blockers.push(check("invalid_octane_workers", "blocker", error));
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

    if facts.prebuilt_image
        && let Some(image) = facts.image.map(str::trim).filter(|image| !image.is_empty())
        && facts
            .deploy_command
            .map(str::trim)
            .is_none_or(|command| command.is_empty())
    {
        warnings.push(check(
            "prebuilt_deploy_command",
            "warning",
            format!(
                "Prebuilt image {image} has no deployCommand; migrations will not run before rollout. Set deployCommand to `php artisan migrate --force` if the app needs migrations."
            ),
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

    if let Some(repository) = facts.repository {
        repository_checks(facts, server, repository, &mut blockers, &mut warnings);
    }

    if server == Some(PhpServer::Octane) {
        info.push(check(
            "php_octane_runtime",
            "info",
            "PHP_RUNTIME=octane serves through FrankenPHP (`php artisan octane:start --server=frankenphp --host=0.0.0.0 --port=8080`); worker count comes from OCTANE_WORKERS/LARAVEL_CLOUD_OCTANE_WORKERS or one third of the FPM pool.",
        ));
    }

    info.push(check(
        "queue_worker_guidance",
        "info",
        "Queues default to `php artisan queue:work --queue=<name>` (explicit `php artisan horizon` wins); worker pods inherit the environment CPU/memory sizing with a 90 s termination grace. Keep durable workers awake.",
    ));

    info.push(check(
        "schedule_guidance",
        "info",
        "The scheduler runs `php artisan schedule:run` every minute; deploys capture `php artisan schedule:list` UTC wake times so scale-to-zero environments wake for due tasks. Use `onOneServer()` for tasks that must not overlap across replicas.",
    ));

    info.push(check(
        "trust_proxies",
        "info",
        "The gateway sets X-Forwarded-*; configure Laravel trusted proxies for URLs and client IPs.",
    ));

    blockers.extend(warnings);
    blockers.extend(info);
    blockers
}

fn diagnose_laravel_go(facts: &EnvironmentFacts<'_>) -> Vec<Check> {
    let mut blockers = Vec::new();
    let mut warnings = Vec::new();
    let mut info = Vec::new();

    if facts.production_like() && facts.truthy("APP_DEBUG") {
        blockers.push(check(
            "app_debug",
            "blocker",
            "APP_DEBUG is on in a production-like environment; stack traces and config leak. Set APP_DEBUG=false.",
        ));
    }

    let app_key = crate::services::build::php_app_key_available(facts.env, facts.secret_keys);
    if !app_key {
        blockers.push(check(
            "missing_app_key",
            "blocker",
            crate::services::build::GO_MISSING_APP_KEY_MESSAGE,
        ));
    }

    if let Some(raw) = facts.value("GO_VERSION")
        && crate::services::build::normalize_go_version(raw).is_none()
    {
        blockers.push(check(
            "unsupported_go_version",
            "blocker",
            format!("GO_VERSION={raw} is not supported by the Go base image matrix; use 1.27."),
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

    if facts.scheduler_enabled && facts.is("CACHE_STORE", "memory") {
        warnings.push(check(
            "memory_cache_scheduler_locks",
            "warning",
            "CACHE_STORE=memory with the scheduler enabled; OnOneRunner/WithoutOverlapping locks are per process. Use CACHE_STORE=database or Redis.",
        ));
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

    if let Some(repository) = facts.repository {
        go_repository_checks(repository, &mut blockers, &mut warnings);
    }

    info.push(check(
        "queue_schedule_guidance",
        "info",
        "Queues default to `/usr/local/bin/app queue:work --queue=<name>` and the scheduler runs `/usr/local/bin/app schedule:run`; use a shared cache such as `UseCache(\"database\")` with `CACHE_STORE=database` for OnOneRunner/WithoutOverlapping and keep durable workers awake.",
    ));

    info.push(check(
        "go_build_guidance",
        "info",
        "Builds run `npm ci` when package-lock.json exists, `npm run build` when package.json defines a build script, then `CGO_ENABLED=0 go build -o app .`; commit go.mod, go.sum, and package-lock.json for reproducible builds.",
    ));

    info.push(check(
        "trust_proxies",
        "info",
        "The gateway sets X-Forwarded-*; configure Laravel trusted proxies for URLs and client IPs.",
    ));

    blockers.extend(warnings);
    blockers.extend(info);
    blockers
}

/// Laravel Go repository checks: go.mod directive/dependency, go.sum, and
/// frontend lockfiles used by the generated Dockerfile.
fn go_repository_checks(repository: &RepositoryFacts, blockers: &mut Vec<Check>, warnings: &mut Vec<Check>) {
    let has = |name: &str| repository.files.iter().any(|file| file.eq_ignore_ascii_case(name));
    if has("go.mod") && !has("go.sum") {
        warnings.push(check(
            "missing_go_sum",
            "warning",
            "go.sum is not committed; builds may fail checksum verification or resolve different dependency versions. Commit go.sum (`go mod tidy`).",
        ));
    }
    if has("package.json") && !has("package-lock.json") {
        warnings.push(check(
            "missing_package_lock",
            "warning",
            "package.json has no committed package-lock.json; the Go build skips `npm ci` and frontend dependencies may be missing. Commit package-lock.json.",
        ));
    }

    let Some(go_mod) = repository.go_mod.as_deref() else {
        return;
    };
    match go_mod_version(go_mod) {
        None => warnings.push(check(
            "missing_go_version",
            "warning",
            "go.mod has no `go` directive; the Go base image defaults to 1.27. Add `go 1.27` to go.mod.",
        )),
        Some(version) if crate::services::build::normalize_go_version(&version).is_none() => {
            blockers.push(check(
                "unsupported_go_version",
                "blocker",
                format!(
                    "go.mod requires Go {version}; the Go base image matrix supports 1.27. Update go.mod or wait for a newer base image."
                ),
            ));
        }
        Some(_) => {}
    }
    let has_laravel_go = go_mod.lines().any(|line| {
        let line = line.split("//").next().unwrap_or("").trim();
        line.contains("go.laravel.com") || line.contains("github.com/laravel/go-framework")
    });
    if !has_laravel_go {
        warnings.push(check(
            "missing_laravel_go_dependency",
            "warning",
            "go.mod does not require go.laravel.com (or github.com/laravel/go-framework); the app may not be a Laravel Go application.",
        ));
    }
}

/// Extract the `go` directive version from `go.mod` text.
fn go_mod_version(go_mod: &str) -> Option<String> {
    go_mod.lines().find_map(|line| {
        let line = line.split("//").next().unwrap_or("").trim();
        let mut parts = line.split_whitespace();
        match (parts.next(), parts.next()) {
            (Some("go"), Some(version)) => Some(version.to_string()),
            _ => None,
        }
    })
}

fn repository_checks(
    facts: &EnvironmentFacts<'_>,
    server: Option<PhpServer>,
    repository: &RepositoryFacts,
    blockers: &mut Vec<Check>,
    warnings: &mut Vec<Check>,
) {
    let has = |name: &str| repository.files.iter().any(|file| file.eq_ignore_ascii_case(name));
    if has("composer.json") && !has("composer.lock") {
        warnings.push(check(
            "missing_composer_lock",
            "warning",
            "composer.lock is not committed; builds may resolve different dependency versions. Commit composer.lock (`composer update --lock`).",
        ));
    }
    if has("package.json")
        && !["package-lock.json", "pnpm-lock.yaml", "yarn.lock"]
            .iter()
            .any(|lock| has(lock))
    {
        warnings.push(check(
            "missing_package_lock",
            "warning",
            "package.json has no committed lockfile (package-lock.json, pnpm-lock.yaml, or yarn.lock); npm ci may fail or drift. Commit a lockfile.",
        ));
    }

    let Some(manifest) = repository
        .composer_json
        .as_deref()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
    else {
        return;
    };

    let require = manifest.get("require").and_then(serde_json::Value::as_object);
    let required_package = |name: &str| {
        ["require", "require-dev"].iter().any(|section| {
            manifest
                .get(section)
                .and_then(serde_json::Value::as_object)
                .is_some_and(|packages| packages.keys().any(|key| key.eq_ignore_ascii_case(name)))
        })
    };

    let php_constraint = manifest
        .pointer("/config/platform/php")
        .and_then(serde_json::Value::as_str)
        .or_else(|| {
            require
                .and_then(|packages| packages.get("php"))
                .and_then(serde_json::Value::as_str)
        });
    if let Some(constraint) = php_constraint {
        let versions = php_versions(constraint);
        if let Some((major, minor)) = versions.iter().min() {
            if *major < 8 || (*major == 8 && *minor < 3) {
                blockers.push(check(
                    "unsupported_php_requirement",
                    "blocker",
                    format!(
                        "composer.json requires PHP {constraint}; the PHP base image matrix supports 8.5 and 8.6 (legacy 8.3/8.4). Raise the PHP requirement or use 8.5."
                    ),
                ));
            } else if *major == 8 && (*minor == 3 || *minor == 4) {
                warnings.push(check(
                    "legacy_php_requirement",
                    "warning",
                    format!(
                        "composer.json requires PHP {constraint}; 8.3/8.4 are legacy. Prefer 8.5 or 8.6 (set config.platform.php to 8.5)."
                    ),
                ));
            }
        }
    }

    if let Some(packages) = require {
        let missing = packages
            .keys()
            .filter_map(|key| key.to_ascii_lowercase().strip_prefix("ext-").map(ToString::to_string))
            .filter(|extension| !PHP_BASE_EXTENSIONS.contains(&extension.as_str()))
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            blockers.push(check(
                "missing_php_extension",
                "blocker",
                format!(
                    "composer.json requires PHP extension(s) not in the base image: {}. Remove the requirement or add a custom image extension before deploying.",
                    missing.join(", ")
                ),
            ));
        }
    }

    if server == Some(PhpServer::Octane) && !required_package("laravel/octane") {
        warnings.push(check(
            "octane_package_missing",
            "warning",
            "PHP_RUNTIME=octane is set but composer.json does not require laravel/octane; `php artisan octane:start` will fail at boot.",
        ));
    }
    if facts.reverb_enabled && !required_package("laravel/reverb") {
        warnings.push(check(
            "reverb_package_missing",
            "warning",
            "Managed Reverb is attached but composer.json does not require laravel/reverb; the app cannot broadcast over Reverb.",
        ));
    }
}

/// Extract `major.minor` PHP versions mentioned in a Composer constraint.
fn php_versions(constraint: &str) -> Vec<(u32, u32)> {
    let bytes = constraint.as_bytes();
    let mut versions = Vec::new();
    let mut index = 0;
    while index + 2 < bytes.len() {
        if bytes[index].is_ascii_digit()
            && bytes[index + 1] == b'.'
            && bytes[index + 2].is_ascii_digit()
            && (index == 0 || !bytes[index - 1].is_ascii_digit())
        {
            let major = (bytes[index] - b'0') as u32;
            let minor = (bytes[index + 2] - b'0') as u32;
            if matches!(major, 7 | 8) {
                versions.push((major, minor));
            }
            index += 3;
        } else {
            index += 1;
        }
    }
    versions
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
    use super::{EnvironmentFacts, RepositoryFacts, diagnose, status};

    fn facts<'a>(env: &'a std::collections::BTreeMap<String, String>) -> EnvironmentFacts<'a> {
        EnvironmentFacts {
            env,
            secret_keys: &[],
            replicas: 1,
            resources: Vec::new(),
            reverb_enabled: false,
            scheduler_enabled: false,
            image: None,
            prebuilt_image: false,
            deploy_command: None,
            repository: None,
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
            scheduler_enabled: false,
            image: None,
            prebuilt_image: false,
            deploy_command: None,
            repository: None,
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

        assert_eq!(
            ids(&checks),
            vec![
                "secret_in_spec",
                "queue_worker_guidance",
                "schedule_guidance",
                "trust_proxies"
            ]
        );
        assert!(
            checks
                .iter()
                .any(|check| check.id == "trust_proxies" && check.message.contains("Laravel"))
        );
        assert!(
            checks
                .iter()
                .any(|check| check.id == "queue_worker_guidance" && check.message.contains("90 s"))
        );
    }

    #[test]
    fn php_app_key_can_come_from_pending_env_or_injected_secret() {
        let base = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let pending = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:pending".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let checks = super::diagnose_for("php-laravel", &php_facts(&pending));
        assert!(!ids(&checks).contains(&"missing_app_key"));

        let injected = vec!["APP_KEY".to_string()];
        let mut with_secret = php_facts(&base);
        with_secret.secret_keys = &injected;
        let checks = super::diagnose_for("php-laravel", &with_secret);
        assert!(!ids(&checks).contains(&"missing_app_key"));
    }

    #[test]
    fn php_runtime_blocks_sqlite_and_unsupported_versions() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_DEBUG".to_string(), "true".to_string()),
            ("PHP_VERSION".to_string(), "8.2".to_string()),
            ("PHP_RUNTIME".to_string(), "swoole".to_string()),
            ("OCTANE_WORKERS".to_string(), "0".to_string()),
            ("DB_CONNECTION".to_string(), "sqlite".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let checks = super::diagnose_for("php-laravel", &php_facts(&env));

        assert!(ids(&checks).contains(&"app_debug"));
        assert!(ids(&checks).contains(&"missing_app_key"));
        assert!(ids(&checks).contains(&"unsupported_php_version"));
        assert!(ids(&checks).contains(&"unsupported_php_runtime"));
        assert!(ids(&checks).contains(&"invalid_octane_workers"));
        assert!(ids(&checks).contains(&"sqlite_production"));
        assert_eq!(status(&checks), "blockers");
        let message = |id: &str| {
            checks
                .iter()
                .find(|check| check.id == id)
                .map(|check| check.message.as_str())
                .unwrap_or_default()
        };
        assert!(message("app_debug").contains("Set APP_DEBUG=false"));
        assert!(message("missing_app_key").contains("php artisan key:generate"));
        assert!(message("unsupported_php_version").contains("use 8.5 or 8.6"));
        assert!(message("unsupported_php_runtime").contains("use fpm or octane"));
        assert!(message("sqlite_production").contains("Postgres or MySQL"));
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

    #[test]
    fn php_flags_prebuilt_deploy_command_and_octane_mode() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("PHP_RUNTIME".to_string(), "octane".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let mut facts = php_facts(&env);
        facts.image = Some("ghcr.io/acme/app:1");
        facts.prebuilt_image = true;
        let checks = super::diagnose_for("php-laravel", &facts);
        assert!(ids(&checks).contains(&"prebuilt_deploy_command"));
        assert!(ids(&checks).contains(&"php_octane_runtime"));

        let mut with_command = php_facts(&env);
        with_command.image = Some("ghcr.io/acme/app:1");
        with_command.prebuilt_image = true;
        with_command.deploy_command = Some("php artisan migrate --force");
        let checks = super::diagnose_for("php-laravel", &with_command);
        assert!(!ids(&checks).contains(&"prebuilt_deploy_command"));

        let mut git_built = php_facts(&env);
        git_built.image = Some("registry.example.com/acme/app:manual-42");
        git_built.prebuilt_image = false;
        let checks = super::diagnose_for("php-laravel", &git_built);
        assert!(!ids(&checks).contains(&"prebuilt_deploy_command"));
    }

    #[test]
    fn image_provenance_distinguishes_built_and_prebuilt_images() {
        use super::image_is_prebuilt;

        assert!(!image_is_prebuilt(None, []));
        assert!(!image_is_prebuilt(Some("  "), []));
        assert!(image_is_prebuilt(Some("ghcr.io/acme/app:1"), []));
        assert!(image_is_prebuilt(Some("ghcr.io/acme/app:1"), [Some("prebuilt")]));
        assert!(!image_is_prebuilt(
            Some("registry/acme:manual-42"),
            [Some("sha256:abc")]
        ));
        assert!(image_is_prebuilt(Some("ghcr.io/acme/app:1"), [None, Some("prebuilt")]));
        assert!(!image_is_prebuilt(
            Some("registry/acme:manual-42"),
            [None, Some("sha256:abc")]
        ));
    }

    #[test]
    fn php_repository_checks_lockfiles_php_version_and_extensions() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("PHP_RUNTIME".to_string(), "octane".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let repository = RepositoryFacts {
            files: vec!["composer.json".to_string(), "package.json".to_string()],
            composer_json: Some(
                serde_json::json!({
                    "require": {
                        "php": "^8.2",
                        "laravel/framework": "^12.0",
                        "ext-mbstring": "*",
                        "ext-imagick": "*"
                    }
                })
                .to_string(),
            ),
            go_mod: None,
        };
        let mut facts = php_facts(&env);
        facts.reverb_enabled = true;
        facts.repository = Some(&repository);
        let checks = super::diagnose_for("php-laravel", &facts);

        assert!(ids(&checks).contains(&"missing_composer_lock"));
        assert!(ids(&checks).contains(&"missing_package_lock"));
        assert!(ids(&checks).contains(&"unsupported_php_requirement"));
        assert!(ids(&checks).contains(&"missing_php_extension"));
        assert!(ids(&checks).contains(&"octane_package_missing"));
        assert!(ids(&checks).contains(&"reverb_package_missing"));
        let extension = checks
            .iter()
            .find(|check| check.id == "missing_php_extension")
            .expect("extension check");
        assert!(extension.message.contains("imagick"));
        assert!(!extension.message.contains("mbstring"));
        assert_eq!(status(&checks), "blockers");

        let clean = RepositoryFacts {
            files: vec![
                "composer.json".to_string(),
                "composer.lock".to_string(),
                "package.json".to_string(),
                "package-lock.json".to_string(),
            ],
            composer_json: Some(
                serde_json::json!({
                    "require": {
                        "php": "^8.5",
                        "laravel/framework": "^12.0",
                        "laravel/octane": "^2.0",
                        "laravel/reverb": "^1.0",
                        "ext-mbstring": "*"
                    }
                })
                .to_string(),
            ),
            go_mod: None,
        };
        let mut facts = php_facts(&env);
        facts.reverb_enabled = true;
        facts.repository = Some(&clean);
        let checks = super::diagnose_for("php-laravel", &facts);
        for id in [
            "missing_composer_lock",
            "missing_package_lock",
            "unsupported_php_requirement",
            "missing_php_extension",
            "octane_package_missing",
            "reverb_package_missing",
        ] {
            assert!(!ids(&checks).contains(&id), "unexpected {id}");
        }
    }

    fn fixture_repository(dir: &str) -> RepositoryFacts {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../deploy/images/php/fixtures")
            .join(dir);
        let mut files = std::fs::read_dir(&root)
            .unwrap_or_else(|error| panic!("fixture {} unreadable: {error}", root.display()))
            .map(|entry| entry.expect("fixture entry").file_name().to_string_lossy().to_string())
            .collect::<Vec<_>>();
        files.sort();
        RepositoryFacts {
            files,
            composer_json: std::fs::read_to_string(root.join("composer.json")).ok(),
            go_mod: std::fs::read_to_string(root.join("go.mod")).ok(),
        }
    }

    fn go_fixture_repository(dir: &str) -> RepositoryFacts {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../deploy/images/go/fixtures")
            .join(dir);
        let mut files = std::fs::read_dir(&root)
            .unwrap_or_else(|error| panic!("fixture {} unreadable: {error}", root.display()))
            .map(|entry| entry.expect("fixture entry").file_name().to_string_lossy().to_string())
            .collect::<Vec<_>>();
        files.sort();
        RepositoryFacts {
            files,
            composer_json: None,
            go_mod: std::fs::read_to_string(root.join("go.mod")).ok(),
        }
    }

    #[test]
    fn php_negative_unsupported_fixture_blocks_with_fixes() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let repository = fixture_repository("negative/unsupported-app");
        assert!(repository.files.iter().all(|file| file != "composer.lock"));
        let mut facts = php_facts(&env);
        facts.repository = Some(&repository);
        let checks = super::diagnose_for("php-laravel", &facts);

        assert!(ids(&checks).contains(&"missing_composer_lock"));
        let requirement = checks
            .iter()
            .find(|check| check.id == "unsupported_php_requirement")
            .expect("unsupported PHP requirement blocker");
        assert_eq!(requirement.severity, "blocker");
        assert!(requirement.message.contains("^8.2"));
        assert!(requirement.message.contains("use 8.5"));
        let extension = checks
            .iter()
            .find(|check| check.id == "missing_php_extension")
            .expect("missing extension blocker");
        assert_eq!(extension.severity, "blocker");
        assert!(extension.message.contains("imagick"));
        assert!(extension.message.contains("custom image extension"));
        assert!(!extension.message.contains("mbstring"));
        assert_eq!(status(&checks), "blockers");
    }

    #[test]
    fn php_negative_incomplete_fixture_reports_lock_and_package_gaps() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("PHP_RUNTIME".to_string(), "octane".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let repository = fixture_repository("negative/incomplete-app");
        let mut facts = php_facts(&env);
        facts.reverb_enabled = true;
        facts.repository = Some(&repository);
        let checks = super::diagnose_for("php-laravel", &facts);

        for id in [
            "missing_composer_lock",
            "missing_package_lock",
            "octane_package_missing",
            "reverb_package_missing",
        ] {
            assert!(ids(&checks).contains(&id), "missing {id}");
        }
        for id in ["unsupported_php_requirement", "missing_php_extension"] {
            assert!(!ids(&checks).contains(&id), "unexpected {id}");
        }
        let lock = checks
            .iter()
            .find(|check| check.id == "missing_composer_lock")
            .expect("composer lock check");
        assert!(lock.message.contains("composer update --lock"));
        let package_lock = checks
            .iter()
            .find(|check| check.id == "missing_package_lock")
            .expect("package lock check");
        assert!(package_lock.message.contains("Commit a lockfile"));
        assert_eq!(status(&checks), "warnings");
    }

    #[test]
    fn go_runtime_uses_go_rules() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let facts = php_facts(&env);
        let checks = super::diagnose_for("laravel-go", &facts);

        assert_eq!(
            ids(&checks),
            vec![
                "secret_in_spec",
                "queue_schedule_guidance",
                "go_build_guidance",
                "trust_proxies"
            ]
        );
        assert!(
            checks.iter().any(|check| check.id == "queue_schedule_guidance"
                && check.message.contains("/usr/local/bin/app schedule:run")
                && check.message.contains("UseCache(\"database\")"))
        );
        assert!(
            checks
                .iter()
                .any(|check| check.id == "go_build_guidance" && check.message.contains("package-lock.json"))
        );
    }

    #[test]
    fn go_runtime_blocks_debug_missing_key_and_sqlite() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_DEBUG".to_string(), "true".to_string()),
            ("DB_CONNECTION".to_string(), "sqlite".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let checks = super::diagnose_for("laravel-go", &php_facts(&env));

        assert!(ids(&checks).contains(&"app_debug"));
        assert!(ids(&checks).contains(&"missing_app_key"));
        assert!(ids(&checks).contains(&"sqlite_production"));
        let missing = checks
            .iter()
            .find(|check| check.id == "missing_app_key")
            .expect("missing app key");
        assert!(missing.message.contains("key:generate --show"));
        assert_eq!(status(&checks), "blockers");
    }

    #[test]
    fn go_runtime_warns_on_replica_local_state() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("SERVER_HOST".to_string(), "127.0.0.1".to_string()),
            ("CACHE_STORE".to_string(), "file".to_string()),
            ("SESSION_DRIVER".to_string(), "file".to_string()),
            ("QUEUE_CONNECTION".to_string(), "database".to_string()),
            ("FILESYSTEM_DISK".to_string(), "local".to_string()),
            ("BROADCAST_CONNECTION".to_string(), "log".to_string()),
        ]);
        let mut facts = php_facts(&env);
        facts.replicas = 3;
        facts.reverb_enabled = true;
        let checks = super::diagnose_for("laravel-go", &facts);

        for id in [
            "server_host",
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

    #[test]
    fn go_runtime_blocks_unsupported_go_version_and_warns_on_memory_scheduler_locks() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("GO_VERSION".to_string(), "1.22".to_string()),
            ("CACHE_STORE".to_string(), "memory".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let mut facts = php_facts(&env);
        facts.scheduler_enabled = true;
        let checks = super::diagnose_for("laravel-go", &facts);

        let version = checks
            .iter()
            .find(|check| check.id == "unsupported_go_version")
            .expect("unsupported Go version blocker");
        assert_eq!(version.severity, "blocker");
        assert!(version.message.contains("use 1.27"));
        let memory = checks
            .iter()
            .find(|check| check.id == "memory_cache_scheduler_locks")
            .expect("memory cache scheduler lock warning");
        assert_eq!(memory.severity, "warning");
        assert!(memory.message.contains("CACHE_STORE=database"));
        assert_eq!(status(&checks), "blockers");
    }

    #[test]
    fn go_repository_checks_version_dependency_and_lockfiles() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let clean = RepositoryFacts {
            files: vec![
                "go.mod".to_string(),
                "go.sum".to_string(),
                "package.json".to_string(),
                "package-lock.json".to_string(),
            ],
            composer_json: None,
            go_mod: Some("module app\n\ngo 1.27\n\nrequire go.laravel.com v0.5.0\n".to_string()),
        };
        let mut facts = php_facts(&env);
        facts.repository = Some(&clean);
        let checks = super::diagnose_for("laravel-go", &facts);
        for id in [
            "missing_go_sum",
            "missing_package_lock",
            "missing_go_version",
            "unsupported_go_version",
            "missing_laravel_go_dependency",
        ] {
            assert!(!ids(&checks).contains(&id), "unexpected {id}");
        }

        let gaps = RepositoryFacts {
            files: vec!["go.mod".to_string(), "package.json".to_string()],
            composer_json: None,
            go_mod: Some("module app\n\ngo 1.24\n\nrequire github.com/gin-gonic/gin v1.10.0\n".to_string()),
        };
        let mut facts = php_facts(&env);
        facts.repository = Some(&gaps);
        let checks = super::diagnose_for("laravel-go", &facts);
        for id in [
            "missing_go_sum",
            "missing_package_lock",
            "unsupported_go_version",
            "missing_laravel_go_dependency",
        ] {
            assert!(ids(&checks).contains(&id), "missing {id}");
        }
        assert_eq!(status(&checks), "blockers");

        let no_directive = RepositoryFacts {
            files: vec!["go.mod".to_string(), "go.sum".to_string()],
            composer_json: None,
            go_mod: Some("module app\n\nrequire go.laravel.com v0.5.0\n".to_string()),
        };
        let mut facts = php_facts(&env);
        facts.repository = Some(&no_directive);
        let checks = super::diagnose_for("laravel-go", &facts);
        assert!(ids(&checks).contains(&"missing_go_version"));
        assert!(!ids(&checks).contains(&"unsupported_go_version"));
    }

    #[test]
    fn go_negative_fixtures_report_doctor_findings() {
        let env = std::collections::BTreeMap::from([
            ("APP_ENV".to_string(), "production".to_string()),
            ("APP_KEY".to_string(), "base64:key".to_string()),
            ("FILESYSTEM_DISK".to_string(), "s3".to_string()),
        ]);
        let unsupported = go_fixture_repository("negative/unsupported-app");
        assert!(unsupported.files.iter().all(|file| file != "go.sum"));
        let mut facts = php_facts(&env);
        facts.repository = Some(&unsupported);
        let checks = super::diagnose_for("laravel-go", &facts);
        assert!(ids(&checks).contains(&"unsupported_go_version"));
        assert!(ids(&checks).contains(&"missing_laravel_go_dependency"));
        assert!(ids(&checks).contains(&"missing_go_sum"));
        assert!(ids(&checks).contains(&"missing_package_lock"));
        assert_eq!(status(&checks), "blockers");

        let incomplete = go_fixture_repository("negative/incomplete-app");
        assert!(incomplete.files.iter().all(|file| file != "go.sum"));
        let mut facts = php_facts(&env);
        facts.repository = Some(&incomplete);
        let checks = super::diagnose_for("laravel-go", &facts);
        for id in ["missing_go_sum", "missing_package_lock"] {
            assert!(ids(&checks).contains(&id), "missing {id}");
        }
        for id in [
            "unsupported_go_version",
            "missing_go_version",
            "missing_laravel_go_dependency",
        ] {
            assert!(!ids(&checks).contains(&id), "unexpected {id}");
        }
        assert_eq!(status(&checks), "warnings");
    }
}
