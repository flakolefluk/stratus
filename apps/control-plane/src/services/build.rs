//! Build plans and the BuildKit backend.
//!
//! The control plane owns the image name and registry; `stratus-domain` owns
//! the deterministic Dockerfile. This module joins the two and executes the
//! build through `buildctl`.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use stratus_domain::{
    BuildRuntime, BuildSpec, PhpServer, RuntimeKind, non_secret_build_env, normalize_root_directory, render_dockerfile,
    render_dockerfile_with_base,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildPlan {
    pub image: String,
    pub binary: String,
    pub binary_path: String,
    pub dockerfile: String,
    /// Default pre-rollout command for the generated image.
    pub deploy_command: String,
    /// Non-secret build environment rendered into the PHP build `.env`.
    pub build_env: BTreeMap<String, String>,
    /// BuildKit secret mount ids declared by the Dockerfile.
    pub build_secrets: Vec<String>,
    /// Whether config caching runs at build time instead of runtime.
    pub config_cache: bool,
    /// Normalized application subdirectory inside the repository, when set.
    pub root_directory: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildOutput {
    pub image: String,
    pub digest: String,
    pub logs: String,
    /// Resolved source commit, when the backend knows it.
    pub commit: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error("build I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("buildkit exited with {status}: {stderr}")]
    BuildKit { status: String, stderr: String },
    #[error("invalid build metadata: {0}")]
    Metadata(String),
    #[error("in-cluster build failed: {0}")]
    BuildJob(String),
}

/// Execute a build plan against a backend. Kept as a trait so the deploy job can
/// be tested with a fake and a future remote builder can be added.
pub trait BuildBackend {
    async fn build(&self, plan: &BuildPlan, context: &Path) -> Result<BuildOutput, BuildError>;
}

/// Build a plan for a Laravel Rust application at a specific commit.
///
/// The commit is used as the image tag; callers should pass a short SHA.
pub fn plan_for(application_slug: &str, commit: &str, binary: &str, registry: &str) -> BuildPlan {
    plan_for_with(application_slug, commit, binary, registry, None, None)
}

/// Build a plan against an explicit base image, for local or private builders.
pub fn plan_for_with_base(
    application_slug: &str,
    commit: &str,
    binary: &str,
    registry: &str,
    base_image: &str,
) -> BuildPlan {
    plan_for_with(application_slug, commit, binary, registry, Some(base_image), None)
}

/// Build a plan with optional base-image and command overrides.
pub fn plan_for_with(
    application_slug: &str,
    commit: &str,
    binary: &str,
    registry: &str,
    base_image: Option<&str>,
    commands: Option<Vec<String>>,
) -> BuildPlan {
    plan_for_runtime(
        "laravel-rust",
        application_slug,
        commit,
        binary,
        registry,
        base_image,
        commands,
    )
}

/// Resolve the local/private base-image override for a runtime.
///
/// Laravel PHP uses `STRATUS_BUILD_BASE_IMAGE_PHP`; Laravel Rust keeps the
/// generic `STRATUS_BUILD_BASE_IMAGE` contract. The overrides are deliberately
/// separate so a dev stack serving both runtimes never substitutes the Rust
/// base image into a PHP build.
pub fn base_image_override(runtime: &str, lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    let value = |key: &str| {
        lookup(key)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    match RuntimeKind::parse(runtime) {
        Some(RuntimeKind::LaravelPhp) => value("STRATUS_BUILD_BASE_IMAGE_PHP"),
        _ => value("STRATUS_BUILD_BASE_IMAGE"),
    }
}

/// Resolve whether a runtime bakes Laravel's config cache at build time.
///
/// The default is runtime caching: the PHP entrypoint renders `.env` from
/// runtime env and runs `php artisan optimize` after it. `STRATUS_PHP_CONFIG_CACHE=build`
/// opts back into build-time caching for apps whose build env matches runtime.
pub fn config_cache_override(runtime: &str, lookup: impl Fn(&str) -> Option<String>) -> bool {
    match RuntimeKind::parse(runtime) {
        Some(RuntimeKind::LaravelPhp) => lookup("STRATUS_PHP_CONFIG_CACHE")
            .map(|value| value.trim().eq_ignore_ascii_case("build"))
            .unwrap_or(false),
        _ => false,
    }
}

/// Default PHP version when the environment does not pin `PHP_VERSION`.
pub const DEFAULT_PHP_VERSION: &str = "8.6";

/// Normalize a PHP version to the base-image `major.minor` tag.
///
/// Accepts exact supported minors (`8.5`, `8.6`) and Composer-style patch
/// versions (`8.5.13` -> `8.5`). Versions outside the shipped base-image
/// matrix are rejected so a deploy fails before BuildKit pulls a missing tag.
pub fn normalize_php_version(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let mut parts = raw.split('.');
    let major = parts.next()?;
    let minor = parts.next()?;
    if parts.any(|part| part.is_empty() || !part.chars().all(|character| character.is_ascii_digit())) {
        return None;
    }
    if !major.chars().all(|character| character.is_ascii_digit())
        || !minor.chars().all(|character| character.is_ascii_digit())
    {
        return None;
    }
    let version = format!("{major}.{minor}");
    matches!(version.as_str(), "8.5" | "8.6").then_some(version)
}

/// Resolve the PHP base-image version for a runtime from environment settings.
///
/// Laravel Rust ignores `PHP_VERSION`. Laravel PHP reads `PHP_VERSION` from
/// the environment variables and defaults to `8.6`; unsupported values return
/// a clear error instead of building against a missing base tag.
pub fn resolve_php_version(runtime: &str, variables: Option<&BTreeMap<String, String>>) -> Result<String, String> {
    if RuntimeKind::parse(runtime) != Some(RuntimeKind::LaravelPhp) {
        return Ok(DEFAULT_PHP_VERSION.to_string());
    }
    let Some(raw) = variables
        .and_then(|variables| variables.get("PHP_VERSION"))
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    else {
        return Ok(DEFAULT_PHP_VERSION.to_string());
    };
    normalize_php_version(raw)
        .ok_or_else(|| format!("PHP version `{raw}` is not available in the base image matrix; use 8.5 or 8.6"))
}

/// Resolve the PHP server mode for a runtime from environment settings.
///
/// `PHP_RUNTIME=fpm` (default) uses Nginx + PHP-FPM; `PHP_RUNTIME=octane`
/// selects the Octane/FrankenPHP base variant. Laravel Rust ignores the
/// setting; unknown PHP values fail before BuildKit pulls a missing base tag.
pub fn resolve_php_runtime(runtime: &str, variables: Option<&BTreeMap<String, String>>) -> Result<PhpServer, String> {
    if RuntimeKind::parse(runtime) != Some(RuntimeKind::LaravelPhp) {
        return Ok(PhpServer::Fpm);
    }
    let Some(raw) = variables
        .and_then(|variables| variables.get("PHP_RUNTIME"))
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    else {
        return Ok(PhpServer::Fpm);
    };
    PhpServer::parse(raw).ok_or_else(|| format!("PHP runtime `{raw}` is not supported; use fpm or octane"))
}

/// Doctor and deploy fix message for a Laravel PHP environment missing `APP_KEY`.
pub const PHP_MISSING_APP_KEY_MESSAGE: &str = "APP_KEY is not set; sessions, encryption, and cookies fail at boot. Set APP_KEY (`php artisan key:generate --show`) as an environment secret.";

/// Whether a Laravel application key is present in explicit env or an injected Secret.
pub fn php_app_key_available(variables: &BTreeMap<String, String>, secret_keys: &[String]) -> bool {
    variables.get("APP_KEY").is_some_and(|value| !value.trim().is_empty())
        || secret_keys.iter().any(|key| key == "APP_KEY")
}

/// Reject a Laravel PHP deploy that has no `APP_KEY` in its env or injected
/// secrets (organization, attached resource, or environment Secret).
///
/// Mirrors the doctor's `missing_app_key` blocker so a misconfigured deploy
/// fails before enqueueing instead of booting a pod without an application key.
pub fn resolve_php_app_key(
    runtime: &str,
    variables: &BTreeMap<String, String>,
    secret_keys: &[String],
) -> Result<(), String> {
    if RuntimeKind::parse(runtime) != Some(RuntimeKind::LaravelPhp) {
        return Ok(());
    }
    if php_app_key_available(variables, secret_keys) {
        return Ok(());
    }
    Err(PHP_MISSING_APP_KEY_MESSAGE.to_string())
}

/// Validate an explicit Octane worker override (`OCTANE_WORKERS`, falling back
/// to the Laravel Cloud alias `LARAVEL_CLOUD_OCTANE_WORKERS`).
///
/// When neither is set the entrypoint derives workers from the container
/// memory limit (`php_octane_workers`). Values must be integers in 1..=512.
pub fn resolve_octane_workers(
    runtime: &str,
    variables: Option<&BTreeMap<String, String>>,
) -> Result<Option<u32>, String> {
    if RuntimeKind::parse(runtime) != Some(RuntimeKind::LaravelPhp) {
        return Ok(None);
    }
    let variables = variables.cloned().unwrap_or_default();
    let raw = ["OCTANE_WORKERS", "LARAVEL_CLOUD_OCTANE_WORKERS"]
        .into_iter()
        .find_map(|key| {
            variables
                .get(key)
                .map(|value| value.trim())
                .filter(|value| !value.is_empty())
                .map(|value| (key, value))
        });
    let Some((key, raw)) = raw else {
        return Ok(None);
    };
    match raw.parse::<u32>() {
        Ok(workers) if (1..=512).contains(&workers) => Ok(Some(workers)),
        _ => Err(format!("{key}=`{raw}` must be an integer between 1 and 512")),
    }
}

/// Probe timing defaults for a runtime when the environment leaves them unset.
///
/// PHP-FPM + Nginx warm up slower than the Rust binary, so Laravel PHP starts
/// with a longer initial delay and a tighter readiness period around `/up`.
pub fn runtime_health_defaults(runtime: &str) -> (Option<u32>, Option<u32>) {
    match RuntimeKind::parse(runtime) {
        Some(RuntimeKind::LaravelPhp) => (Some(10), Some(5)),
        _ => (None, None),
    }
}

/// Build a plan for an application's runtime identifier.
///
/// Unknown values fall back to Laravel Rust; API validation rejects them
/// before an application reaches the build pipeline. `build_env` is the
/// environment's variables; only non-secret entries become the PHP build
/// `.env`.
pub fn plan_for_runtime(
    runtime: &str,
    application_slug: &str,
    commit: &str,
    binary: &str,
    registry: &str,
    base_image: Option<&str>,
    commands: Option<Vec<String>>,
) -> BuildPlan {
    plan_for_runtime_with_env(
        runtime,
        application_slug,
        commit,
        binary,
        registry,
        base_image,
        commands,
        None,
    )
    .expect("default runtime plan is valid")
}

/// Build a plan with an explicit environment-variable map for PHP build `.env`.
#[allow(clippy::too_many_arguments)]
pub fn plan_for_runtime_with_env(
    runtime: &str,
    application_slug: &str,
    commit: &str,
    binary: &str,
    registry: &str,
    base_image: Option<&str>,
    commands: Option<Vec<String>>,
    build_env: Option<&BTreeMap<String, String>>,
) -> Result<BuildPlan, String> {
    plan_for_runtime_with_root(
        runtime,
        application_slug,
        commit,
        binary,
        registry,
        base_image,
        commands,
        build_env,
        None,
    )
}

/// Build a plan for an application, including its monorepo root directory.
#[allow(clippy::too_many_arguments)]
pub fn plan_for_runtime_with_root(
    runtime: &str,
    application_slug: &str,
    commit: &str,
    binary: &str,
    registry: &str,
    base_image: Option<&str>,
    commands: Option<Vec<String>>,
    build_env: Option<&BTreeMap<String, String>>,
    root_directory: Option<&str>,
) -> Result<BuildPlan, String> {
    let runtime = RuntimeKind::parse(runtime).unwrap_or(RuntimeKind::DEFAULT);
    let mut spec = BuildSpec::for_runtime(runtime, binary);
    if let Some(commands) = commands {
        spec.build_commands = commands;
    }
    let normalized_root = match root_directory {
        Some(raw) => normalize_root_directory(raw)?,
        None => None,
    };
    spec.root_directory = normalized_root.clone();
    if runtime == RuntimeKind::LaravelPhp {
        let php_version = resolve_php_version(runtime.as_str(), build_env)?;
        let server = resolve_php_runtime(runtime.as_str(), build_env)?;
        resolve_octane_workers(runtime.as_str(), build_env)?;
        spec.runtime = BuildRuntime::laravel_php_with(php_version, server);
        let env = build_env.cloned().unwrap_or_default();
        spec.build_env = non_secret_build_env(&env);
        spec.config_cache = config_cache_override(runtime.as_str(), |key| std::env::var(key).ok());
    }

    let dockerfile = match base_image {
        Some(base_image) => render_dockerfile_with_base(&spec, base_image),
        None => render_dockerfile(&spec),
    };

    Ok(BuildPlan {
        image: format!("{registry}/{application_slug}:{commit}"),
        binary: spec.binary.clone(),
        binary_path: spec.binary_path(),
        dockerfile,
        deploy_command: spec.deploy_command(),
        build_env: spec.build_env.clone(),
        build_secrets: spec.build_secrets.clone(),
        config_cache: spec.config_cache,
        root_directory: normalized_root,
    })
}

/// Environment variable that supplies each declared BuildKit build secret.
pub fn build_secret_env_key(secret_id: &str) -> Option<&'static str> {
    match secret_id {
        "composer_auth" => Some("COMPOSER_AUTH"),
        "npm_token" => Some("NPM_TOKEN"),
        _ => None,
    }
}

/// Resolve build secret values from environment variables for the secret ids a
/// plan declares. Secrets travel to the build backend out of band: they are
/// never rendered into the build plan, Dockerfile, or temporary build `.env`.
pub fn build_secret_values(secret_ids: &[String], variables: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    secret_ids
        .iter()
        .filter_map(|id| {
            let key = build_secret_env_key(id)?;
            let value = variables.get(key)?.trim();
            (!value.is_empty()).then(|| (id.clone(), value.to_string()))
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct BuildKitBackend {
    pub addr: String,
    pub insecure_registry: bool,
    pub buildctl_bin: String,
}

impl BuildKitBackend {
    pub fn new(addr: impl Into<String>, insecure_registry: bool) -> Self {
        Self {
            addr: addr.into(),
            insecure_registry,
            buildctl_bin: "buildctl".to_string(),
        }
    }

    pub fn with_binary(mut self, binary: impl Into<String>) -> Self {
        self.buildctl_bin = binary.into();
        self
    }
}

impl BuildBackend for BuildKitBackend {
    async fn build(&self, plan: &BuildPlan, context: &Path) -> Result<BuildOutput, BuildError> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let work = std::env::temp_dir().join(format!("stratus-build-{}-{}", std::process::id(), stamp));
        tokio::fs::create_dir_all(&work).await?;

        let dockerfile = work.join("Dockerfile");
        let metadata = work.join("metadata.json");
        tokio::fs::write(&dockerfile, &plan.dockerfile).await?;

        let args = buildkit_args(&self.addr, plan, context, &work, &metadata, self.insecure_registry);

        let output = tokio::process::Command::new(&self.buildctl_bin)
            .args(&args)
            .output()
            .await?;

        if !output.status.success() {
            return Err(BuildError::BuildKit {
                status: output.status.to_string(),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            });
        }

        let raw = tokio::fs::read_to_string(&metadata).await.unwrap_or_default();
        let digest = extract_digest(&raw).unwrap_or_else(|| "unknown".to_string());
        let logs = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        let _ = tokio::fs::remove_dir_all(&work).await;

        Ok(BuildOutput {
            image: plan.image.clone(),
            digest,
            logs,
            commit: None,
        })
    }
}

fn buildkit_args(
    addr: &str,
    plan: &BuildPlan,
    context: &Path,
    dockerfile_dir: &Path,
    metadata: &Path,
    insecure_registry: bool,
) -> Vec<String> {
    let output = if insecure_registry {
        format!("type=image,name={},push=true,registry.insecure=true", plan.image)
    } else {
        format!("type=image,name={},push=true", plan.image)
    };

    vec![
        "--addr".to_string(),
        addr.to_string(),
        "build".to_string(),
        "--frontend".to_string(),
        "dockerfile.v0".to_string(),
        "--local".to_string(),
        format!("context={}", context.display()),
        "--local".to_string(),
        format!("dockerfile={}", dockerfile_dir.display()),
        "--opt".to_string(),
        "filename=Dockerfile".to_string(),
        "--metadata-file".to_string(),
        metadata.display().to_string(),
        "--output".to_string(),
        output,
    ]
}

pub(crate) fn extract_digest(raw: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    value
        .get("containerimage.digest")
        .and_then(|digest| digest.as_str())
        .map(ToString::to_string)
}

/// A backend for deploying an image that already exists (no build step).
#[derive(Debug, Clone)]
pub struct PrebuiltBuildBackend {
    pub image: String,
}

impl PrebuiltBuildBackend {
    pub fn new(image: impl Into<String>) -> Self {
        Self { image: image.into() }
    }
}

impl BuildBackend for PrebuiltBuildBackend {
    async fn build(&self, _plan: &BuildPlan, _context: &Path) -> Result<BuildOutput, BuildError> {
        Ok(BuildOutput {
            image: self.image.clone(),
            digest: "prebuilt".to_string(),
            logs: format!("prebuilt image {}\n", self.image),
            commit: None,
        })
    }
}

/// Runtime-selectable backend for the API/CLI.
pub enum BuildBackendKind {
    Prebuilt(PrebuiltBuildBackend),
    BuildKit(BuildKitBackend),
    InCluster(crate::services::build_job::InClusterBuildBackend),
}

impl BuildBackend for BuildBackendKind {
    async fn build(&self, plan: &BuildPlan, context: &Path) -> Result<BuildOutput, BuildError> {
        match self {
            Self::Prebuilt(backend) => backend.build(plan, context).await,
            Self::BuildKit(backend) => backend.build(plan, context).await,
            Self::InCluster(backend) => backend.build(plan, context).await,
        }
    }
}

#[cfg(test)]
pub struct FakeBuildBackend {
    pub plans: std::sync::Mutex<Vec<BuildPlan>>,
}
#[cfg(test)]
impl Default for FakeBuildBackend {
    fn default() -> Self {
        Self {
            plans: std::sync::Mutex::new(Vec::new()),
        }
    }
}

#[cfg(test)]
impl BuildBackend for FakeBuildBackend {
    async fn build(&self, plan: &BuildPlan, _context: &Path) -> Result<BuildOutput, BuildError> {
        self.plans.lock().expect("build plans poisoned").push(plan.clone());
        Ok(BuildOutput {
            image: plan.image.clone(),
            digest: "sha256:fake".to_string(),
            logs: "fake build\n".to_string(),
            commit: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn plan_uses_the_registry_and_commit() {
        let plan = plan_for("siren", "abc123", "siren", "stratus-registry:5000");

        assert_eq!(plan.image, "stratus-registry:5000/siren:abc123");
        assert_eq!(plan.binary, "siren");
        assert_eq!(plan.binary_path, "/workspace/target/release/siren");
        assert_eq!(plan.deploy_command, "/usr/local/bin/siren migrate --force");
    }

    #[test]
    fn plan_dispatches_laravel_php_to_the_php_dockerfile() {
        let plan = plan_for_runtime(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            None,
            None,
        );

        assert_eq!(plan.binary, "php-entrypoint");
        assert_eq!(plan.binary_path, "/usr/local/bin/php-entrypoint");
        assert_eq!(plan.deploy_command, "php artisan migrate --force");
        assert!(
            plan.dockerfile
                .contains("FROM ghcr.io/flakolefluk/stratus/php:8.6-fpm-bookworm")
        );
        assert!(plan.dockerfile.contains("composer install --no-dev"));
        assert!(!plan.dockerfile.contains("cargo build"));
    }

    #[test]
    fn plan_defaults_unknown_runtimes_to_laravel_rust() {
        let plan = plan_for_runtime(
            "unknown",
            "siren",
            "abc123",
            "siren",
            "stratus-registry:5000",
            None,
            None,
        );

        assert_eq!(plan.binary, "siren");
        assert!(
            plan.dockerfile
                .contains("ghcr.io/flakolefluk/stratus/rust:1.100-bookworm")
        );
    }

    #[test]
    fn plan_can_use_a_custom_base_image() {
        let plan = plan_for_with_base(
            "siren",
            "abc123",
            "siren",
            "host.docker.internal:5000",
            "host.docker.internal:5000/stratus/rust:1.100-bookworm",
        );

        assert!(
            plan.dockerfile
                .starts_with("FROM host.docker.internal:5000/stratus/rust:1.100-bookworm")
        );
        assert_eq!(plan.image, "host.docker.internal:5000/siren:abc123");
    }

    #[test]
    fn base_image_override_is_runtime_specific() {
        let lookup = |key: &str| match key {
            "STRATUS_BUILD_BASE_IMAGE" => Some("host.docker.internal:5050/stratus/rust:1.100-bookworm".to_string()),
            "STRATUS_BUILD_BASE_IMAGE_PHP" => {
                Some("host.docker.internal:5050/stratus/php:8.5-fpm-bookworm".to_string())
            }
            _ => None,
        };

        assert_eq!(
            base_image_override("php-laravel", lookup).as_deref(),
            Some("host.docker.internal:5050/stratus/php:8.5-fpm-bookworm")
        );
        assert_eq!(
            base_image_override("laravel-rust", lookup).as_deref(),
            Some("host.docker.internal:5050/stratus/rust:1.100-bookworm")
        );
        assert_eq!(
            base_image_override("unknown", lookup).as_deref(),
            Some("host.docker.internal:5050/stratus/rust:1.100-bookworm")
        );

        let only_generic = |key: &str| (key == "STRATUS_BUILD_BASE_IMAGE").then(|| "generic".to_string());
        assert_eq!(base_image_override("php-laravel", only_generic), None);
        let blank = |_: &str| Some("   ".to_string());
        assert_eq!(base_image_override("php-laravel", blank), None);
    }

    #[test]
    fn php_plan_can_use_a_custom_base_image() {
        let plan = plan_for_runtime(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "host.docker.internal:5050",
            Some("host.docker.internal:5050/stratus/php:8.5-fpm-bookworm"),
            None,
        );

        assert!(
            plan.dockerfile
                .starts_with("FROM host.docker.internal:5050/stratus/php:8.5-fpm-bookworm")
        );
        assert!(plan.dockerfile.contains("CMD [\"/usr/local/bin/php-entrypoint\"]"));
    }

    #[test]
    fn php_plan_exposes_secret_mounts_and_filters_build_env() {
        let env = BTreeMap::from([
            ("APP_NAME".to_string(), "Acme".to_string()),
            ("APP_URL".to_string(), "https://acme.example.test".to_string()),
            ("APP_KEY".to_string(), "base64:secret".to_string()),
            ("DATABASE_URL".to_string(), "postgres://u:p@db/acme".to_string()),
            ("STRIPE_SECRET".to_string(), "sk_live".to_string()),
        ]);
        let plan = plan_for_runtime_with_env(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            None,
            None,
            Some(&env),
        )
        .expect("plan");

        assert_eq!(
            plan.build_env.keys().cloned().collect::<Vec<_>>(),
            ["APP_NAME", "APP_URL"]
        );
        assert_eq!(plan.build_secrets, ["composer_auth", "npm_token"]);
        assert!(!plan.config_cache);
        assert!(
            plan.dockerfile
                .contains("'APP_NAME=Acme' 'APP_URL=https://acme.example.test' > /workspace/.env")
        );
        assert!(!plan.dockerfile.contains("base64:secret"));
        assert!(!plan.dockerfile.contains("postgres://u:p@db/acme"));
        assert!(!plan.dockerfile.contains("sk_live"));
        assert!(plan.dockerfile.contains("--mount=type=secret,id=composer_auth"));
        assert!(plan.dockerfile.contains("ENV STRATUS_CONFIG_CACHE=runtime"));
    }

    #[test]
    fn php_plan_gates_npm_steps_on_package_json() {
        let plan = plan_for_runtime(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            None,
            None,
        );

        assert!(
            plan.dockerfile
                .contains("if [ -f package.json ]; then if [ -f package-lock.json ]; then npm ci; fi; if node -e \"const s=require('./package.json').scripts||{}; process.exit(s.build ? 0 : 1)\"; then npm run build; fi; fi || exit 1")
        );
    }

    #[test]
    fn php_build_secret_values_come_from_environment_variables() {
        let variables = BTreeMap::from([
            ("APP_NAME".to_string(), "Acme".to_string()),
            (
                "COMPOSER_AUTH".to_string(),
                r#"{"bearer":{"repo.example.test":"token-123"}}"#.to_string(),
            ),
            ("NPM_TOKEN".to_string(), "  ".to_string()),
        ]);
        let ids = vec!["composer_auth".to_string(), "npm_token".to_string()];
        let secrets = build_secret_values(&ids, &variables);

        assert_eq!(
            secrets.get("composer_auth").map(String::as_str),
            Some(r#"{"bearer":{"repo.example.test":"token-123"}}"#)
        );
        assert!(!secrets.contains_key("npm_token"));
        assert!(!secrets.contains_key("APP_NAME"));

        let plan = plan_for_runtime_with_env(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            None,
            None,
            Some(&variables),
        )
        .expect("plan");
        assert_eq!(plan.build_secrets, ["composer_auth", "npm_token"]);
        assert!(!plan.build_env.contains_key("COMPOSER_AUTH"));
        assert!(!plan.dockerfile.contains("token-123"));
    }

    #[test]
    fn rust_plan_keeps_no_php_build_env_or_secret_mounts() {
        let env = BTreeMap::from([("APP_NAME".to_string(), "Siren".to_string())]);
        let plan = plan_for_runtime_with_env(
            "laravel-rust",
            "siren",
            "abc123",
            "siren",
            "stratus-registry:5000",
            None,
            None,
            Some(&env),
        )
        .expect("plan");

        assert!(plan.build_env.is_empty());
        assert!(plan.build_secrets.is_empty());
        assert!(!plan.config_cache);
        assert!(!plan.dockerfile.contains("type=secret"));
        assert!(!plan.dockerfile.contains("STRATUS_CONFIG_CACHE"));
        assert!(!plan.dockerfile.contains(".env"));
    }

    #[test]
    fn config_cache_override_defaults_to_runtime() {
        assert!(!config_cache_override("php-laravel", |_| None));
        assert!(!config_cache_override("php-laravel", |_| Some("runtime".to_string())));
        assert!(!config_cache_override("php-laravel", |_| Some("off".to_string())));
        assert!(config_cache_override("php-laravel", |_| Some("build".to_string())));
        assert!(config_cache_override("php-laravel", |_| Some(" BUILD ".to_string())));
        assert!(!config_cache_override("laravel-rust", |_| Some("build".to_string())));
    }

    #[test]
    fn php_plan_can_override_build_commands_and_toggle_config_cache() {
        let plan = plan_for_runtime_with_env(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            None,
            Some(vec!["composer install --no-scripts".to_string()]),
            None,
        )
        .expect("plan");

        assert!(plan.dockerfile.contains("composer install --no-scripts || exit 1;"));
        assert!(!plan.dockerfile.contains("npm ci"));
        assert_eq!(plan.deploy_command, "php artisan migrate --force");
    }

    #[test]
    fn php_version_setting_selects_the_base_image() {
        let env = BTreeMap::from([("PHP_VERSION".to_string(), "8.6".to_string())]);
        let plan = plan_for_runtime_with_env(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            None,
            None,
            Some(&env),
        )
        .expect("plan");

        assert!(
            plan.dockerfile
                .contains("FROM ghcr.io/flakolefluk/stratus/php:8.6-fpm-bookworm")
        );
        assert_eq!(plan.deploy_command, "php artisan migrate --force");
        assert_eq!(normalize_php_version(" 8.5.13 "), Some("8.5".to_string()));
        assert_eq!(resolve_php_version("php-laravel", None).unwrap(), "8.6");
    }

    #[test]
    fn unsupported_php_version_is_rejected() {
        let env = BTreeMap::from([("PHP_VERSION".to_string(), "8.2".to_string())]);
        let error = plan_for_runtime_with_env(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            None,
            None,
            Some(&env),
        )
        .expect_err("unsupported version");

        assert!(error.contains("8.2"));
        assert!(error.contains("use 8.5 or 8.6"));
        assert_eq!(resolve_php_version("laravel-rust", Some(&env)).unwrap(), "8.6");
        assert_eq!(runtime_health_defaults("php-laravel"), (Some(10), Some(5)));
        assert_eq!(runtime_health_defaults("laravel-rust"), (None, None));
    }

    #[test]
    fn php_deploy_requires_an_app_key_in_env_or_secret() {
        let empty = BTreeMap::new();
        let error = resolve_php_app_key("php-laravel", &empty, &[]).expect_err("missing APP_KEY");
        assert!(error.contains("APP_KEY"));
        assert!(error.contains("php artisan key:generate"));
        assert_eq!(resolve_php_app_key("laravel-rust", &empty, &[]), Ok(()));

        let env = BTreeMap::from([("APP_KEY".to_string(), "base64:key".to_string())]);
        assert_eq!(resolve_php_app_key("php-laravel", &env, &[]), Ok(()));

        let blank = BTreeMap::from([("APP_KEY".to_string(), "  ".to_string())]);
        assert!(resolve_php_app_key("php-laravel", &blank, &[]).is_err());

        let keys = vec!["APP_KEY".to_string()];
        assert_eq!(resolve_php_app_key("php-laravel", &empty, &keys), Ok(()));
    }

    #[test]
    fn php_runtime_setting_selects_octane_and_validates_values() {
        let env = BTreeMap::from([
            ("PHP_RUNTIME".to_string(), " Octane ".to_string()),
            ("OCTANE_WORKERS".to_string(), "8".to_string()),
        ]);
        let plan = plan_for_runtime_with_env(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            None,
            None,
            Some(&env),
        )
        .expect("octane plan");

        assert!(
            plan.dockerfile
                .contains("FROM ghcr.io/flakolefluk/stratus/php:8.6-octane-bookworm")
        );
        assert!(plan.dockerfile.contains("ENV PHP_RUNTIME=octane"));
        assert_eq!(
            resolve_php_runtime("php-laravel", Some(&env)).unwrap(),
            PhpServer::Octane
        );
        assert_eq!(resolve_octane_workers("php-laravel", Some(&env)).unwrap(), Some(8));
        assert_eq!(
            resolve_octane_workers(
                "php-laravel",
                Some(&BTreeMap::from([(
                    "LARAVEL_CLOUD_OCTANE_WORKERS".to_string(),
                    "6".to_string()
                )]))
            )
            .unwrap(),
            Some(6)
        );
        assert_eq!(resolve_octane_workers("php-laravel", None).unwrap(), None);
        assert_eq!(resolve_php_runtime("laravel-rust", Some(&env)).unwrap(), PhpServer::Fpm);

        let invalid_runtime = BTreeMap::from([("PHP_RUNTIME".to_string(), "swoole".to_string())]);
        let error = plan_for_runtime_with_env(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            None,
            None,
            Some(&invalid_runtime),
        )
        .expect_err("invalid runtime");
        assert!(error.contains("swoole"));
        assert!(error.contains("fpm or octane"));

        let invalid_workers = BTreeMap::from([("LARAVEL_CLOUD_OCTANE_WORKERS".to_string(), "0".to_string())]);
        let error = resolve_octane_workers("php-laravel", Some(&invalid_workers)).expect_err("zero");
        assert!(error.contains("LARAVEL_CLOUD_OCTANE_WORKERS"));
        assert!(error.contains("between 1 and 512"));
        assert_eq!(
            resolve_octane_workers("laravel-rust", Some(&invalid_workers)).unwrap(),
            None
        );
    }

    #[test]
    fn php_plan_honors_root_directory_and_rejects_unsafe_paths() {
        let plan = plan_for_runtime_with_root(
            "php-laravel",
            "monorepo",
            "abc123",
            "monorepo",
            "stratus-registry:5000",
            None,
            None,
            None,
            Some(" ./apps/shop/ "),
        )
        .expect("plan");

        assert_eq!(plan.root_directory.as_deref(), Some("apps/shop"));
        assert!(plan.dockerfile.contains("COPY --chown=1000:1000 apps/shop /workspace"));
        assert_eq!(plan.deploy_command, "php artisan migrate --force");

        let error = plan_for_runtime_with_root(
            "php-laravel",
            "monorepo",
            "abc123",
            "monorepo",
            "stratus-registry:5000",
            None,
            None,
            None,
            Some("../outside"),
        )
        .expect_err("unsafe root directory");
        assert!(error.contains(".."));
    }

    #[test]
    fn plan_can_override_build_commands() {
        let plan = plan_for_with(
            "siren",
            "abc123",
            "siren",
            "registry.local",
            None,
            Some(vec!["cargo build --release".to_string()]),
        );

        assert!(plan.dockerfile.contains("cargo build --release"));
        assert!(!plan.dockerfile.contains("npm ci"));
        assert!(plan.dockerfile.contains("/usr/local/bin/siren"));
    }

    #[test]
    fn plan_contains_the_laravel_rust_dockerfile() {
        let plan = plan_for("siren", "abc123", "siren", "stratus-registry:5000");

        assert!(
            plan.dockerfile
                .contains("FROM ghcr.io/flakolefluk/stratus/rust:1.100-bookworm")
        );
        assert!(plan.dockerfile.contains("cargo build --release"));
        assert!(
            plan.dockerfile
                .contains("cp /workspace/target/release/siren /usr/local/bin/siren")
        );
        assert!(plan.dockerfile.contains("CMD [\"/usr/local/bin/siren\"]"));
    }

    #[test]
    fn buildkit_args_include_context_frontend_and_push() {
        let plan = plan_for("siren", "abc123", "siren", "stratus-registry:5000");
        let args = buildkit_args(
            "tcp://buildkit:1234",
            &plan,
            Path::new("/workspace"),
            Path::new("/tmp/dockerfile"),
            Path::new("/tmp/meta.json"),
            true,
        );

        assert!(args.windows(2).any(|w| w == ["--addr", "tcp://buildkit:1234"]));
        assert!(args.windows(2).any(|w| w == ["--frontend", "dockerfile.v0"]));
        assert!(args.iter().any(|arg| arg.contains("context=/workspace")));
        assert!(args.iter().any(|arg| arg.contains("push=true")));
        assert!(args.iter().any(|arg| arg.contains("registry.insecure=true")));
    }

    #[test]
    fn digest_is_read_from_buildkit_metadata() {
        let raw = r#"{"containerimage.digest":"sha256:abc123"}"#;
        assert_eq!(extract_digest(raw), Some("sha256:abc123".to_string()));
        assert_eq!(extract_digest("{}"), None);
        assert_eq!(extract_digest("not json"), None);
    }

    fn fake_buildctl(root: &Path, body: &str) -> PathBuf {
        let path = root.join("buildctl");
        fs::write(&path, body).expect("write fake buildctl");
        let mut permissions = fs::metadata(&path).expect("stat fake buildctl").permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&path, permissions).expect("chmod fake buildctl");
        path
    }

    fn test_root(name: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stratus-build-test-{}-{}-{stamp}", name, std::process::id()));
        fs::create_dir_all(&root).expect("create test root");
        root
    }

    /// Executing a just-written script can transiently fail with ETXTBSY on
    /// some CI filesystems; retry only that error.
    async fn build_with_retry(
        backend: &BuildKitBackend,
        plan: &BuildPlan,
        root: &Path,
    ) -> Result<BuildOutput, BuildError> {
        let mut last = None;
        for _ in 0..20 {
            match backend.build(plan, root).await {
                Err(error) if error.to_string().contains("Text file busy") => {
                    last = Some(error);
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                other => return other,
            }
        }

        Err(last.expect("at least one busy attempt"))
    }

    #[tokio::test]
    async fn buildkit_backend_runs_buildctl_and_reads_digest() {
        let root = test_root("success");
        let script = fake_buildctl(
            &root,
            "#!/bin/sh\nmeta=\"\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"--metadata-file\" ]; then shift; meta=\"$1\"; fi\n  shift\ndone\n[ -n \"$meta\" ] || exit 2\nprintf '%s' '{\"containerimage.digest\":\"sha256:test\"}' > \"$meta\"\n",
        );
        let plan = plan_for("siren", "abc123", "siren", "stratus-registry:5000");
        let backend = BuildKitBackend::new("tcp://buildkit:1234", true).with_binary(script.to_string_lossy());

        let output = build_with_retry(&backend, &plan, &root).await.expect("fake build");

        assert_eq!(output.image, plan.image);
        assert_eq!(output.digest, "sha256:test");
    }

    #[tokio::test]
    async fn buildkit_backend_reports_a_failed_build() {
        let root = test_root("failure");
        let script = fake_buildctl(&root, "#!/bin/sh\necho boom >&2\nexit 7\n");
        let plan = plan_for("siren", "abc123", "siren", "stratus-registry:5000");
        let backend = BuildKitBackend::new("tcp://buildkit:1234", true).with_binary(script.to_string_lossy());

        let result = build_with_retry(&backend, &plan, &root).await;

        assert!(matches!(result, Err(BuildError::BuildKit { .. })));
    }
}
