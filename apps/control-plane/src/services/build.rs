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
    BuildRuntime, BuildSpec, PhpServer, RuntimeKind, non_secret_build_env, normalize_root_directory,
    render_dockerfile_with_base,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildPlan {
    pub image: String,
    pub binary: String,
    pub binary_path: String,
    /// Effective base image used by the generated Dockerfile's `FROM`.
    pub base_image: String,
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
        Some(RuntimeKind::LaravelGo) => value("STRATUS_BUILD_BASE_IMAGE_GO"),
        _ => value("STRATUS_BUILD_BASE_IMAGE"),
    }
}

/// Environment variable pointing at a `release-manifest.json` whose
/// `release.base_images` entries pin toolchain base images by digest.
pub const BASE_IMAGE_MANIFEST_ENV: &str = "STRATUS_BASE_IMAGE_MANIFEST";

/// Release-manifest base image keys and their expected tagged suffixes.
/// Mirrors `scripts/verify-release.py` and `scripts/assemble-release.sh`.
pub const MANIFEST_BASE_IMAGES: [(&str, &str); 6] = [
    ("rust", "rust:1.100-trixie"),
    ("php-8.5-fpm", "php:8.5-fpm-trixie"),
    ("php-8.5-octane", "php:8.5-octane-trixie"),
    ("php-8.6-fpm", "php:8.6-fpm-trixie"),
    ("php-8.6-octane", "php:8.6-octane-trixie"),
    ("go", "go:1.27-trixie"),
];

/// Release-manifest key for a build runtime (`rust` or `php-<version>-<server>`).
pub fn base_image_manifest_key(runtime: &BuildRuntime) -> String {
    match runtime {
        BuildRuntime::LaravelRust { .. } => "rust".to_string(),
        BuildRuntime::LaravelPhp {
            php_version, server, ..
        } => format!("php-{php_version}-{}", server.as_str()),
        BuildRuntime::LaravelGo { .. } => "go".to_string(),
    }
}

fn valid_sha256_digest(value: &str) -> bool {
    value
        .strip_prefix("sha256:")
        .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
}

fn manifest_reference_suffix_matches(local: &str, suffix: &str) -> bool {
    local == suffix || local.ends_with(&format!("/{suffix}"))
}

/// Parse `release.base_images` from a release manifest into digest-pinned
/// references keyed by base image name (`rust`, `php-8.6-fpm`, ...).
///
/// Fails closed on malformed JSON, unexpected/missing keys, non-sha256
/// digests, mismatched reference/digest pairs, or references whose tag does
/// not match the expected toolchain image.
pub fn parse_base_image_manifest(contents: &str, source: &str) -> Result<BTreeMap<String, String>, String> {
    let manifest: serde_json::Value = serde_json::from_str(contents)
        .map_err(|error| format!("base image manifest {source} is not valid JSON: {error}"))?;
    if manifest.get("schema").and_then(serde_json::Value::as_u64) != Some(1) {
        return Err(format!("base image manifest {source} must have schema 1"));
    }
    if manifest
        .get("tool")
        .and_then(|tool| tool.get("name"))
        .and_then(serde_json::Value::as_str)
        != Some("scripts/release-artifacts.py")
    {
        return Err(format!(
            "base image manifest {source} was not produced by scripts/release-artifacts.py"
        ));
    }
    let base_images = manifest
        .get("release")
        .and_then(|release| release.get("base_images"))
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| format!("base image manifest {source} is missing release.base_images"))?;
    if base_images.len() != MANIFEST_BASE_IMAGES.len()
        || !MANIFEST_BASE_IMAGES
            .iter()
            .all(|(key, _)| base_images.contains_key(*key))
    {
        return Err(format!(
            "base image manifest {source} release.base_images must be exactly: {}",
            MANIFEST_BASE_IMAGES
                .iter()
                .map(|(key, _)| *key)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let mut pins = BTreeMap::new();
    for (name, suffix) in MANIFEST_BASE_IMAGES {
        let entry = base_images
            .get(name)
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| format!("base image manifest {source} base image {name} must be an object"))?;
        let digest = entry
            .get("digest")
            .and_then(serde_json::Value::as_str)
            .filter(|digest| valid_sha256_digest(digest))
            .ok_or_else(|| {
                format!("base image manifest {source} base image {name} must be pinned to sha256:<64 hex>")
            })?;
        let reference = entry
            .get("reference")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("base image manifest {source} base image {name} is missing a reference"))?;
        if reference.trim() != reference || reference.matches('@').count() != 1 {
            return Err(format!(
                "base image manifest {source} base image {name} reference must be <reference>@<digest>: {reference:?}"
            ));
        }
        let Some((local, reference_digest)) = reference.rsplit_once('@') else {
            return Err(format!(
                "base image manifest {source} base image {name} reference must be <reference>@<digest>: {reference:?}"
            ));
        };
        if reference_digest != digest {
            return Err(format!(
                "base image manifest {source} base image {name} reference digest does not match its digest field"
            ));
        }
        if local.is_empty() || local.ends_with('/') || !manifest_reference_suffix_matches(local, suffix) {
            return Err(format!(
                "base image manifest {source} base image {name} reference should end with /{suffix}: {reference}"
            ));
        }
        pins.insert(name.to_string(), reference.to_string());
    }
    Ok(pins)
}

/// Load digest-pinned base-image references from a release manifest file.
pub fn load_base_image_manifest(path: &str) -> Result<BTreeMap<String, String>, String> {
    let path = path.trim();
    let contents =
        std::fs::read_to_string(path).map_err(|error| format!("could not read base image manifest {path}: {error}"))?;
    parse_base_image_manifest(&contents, path)
}

/// Resolve the manifest-pinned base image for a runtime.
pub fn pinned_base_image_for(runtime: &BuildRuntime, manifest_path: &str) -> Result<String, String> {
    let pins = load_base_image_manifest(manifest_path)?;
    let key = base_image_manifest_key(runtime);
    pins.get(&key)
        .cloned()
        .ok_or_else(|| format!("base image manifest has no `{key}` base image"))
}

/// Validate a configured base-image manifest for a runtime before a deploy is
/// enqueued. An unset/blank path is a no-op; a bad manifest fails closed.
pub fn validate_base_image_manifest(
    runtime: &str,
    variables: Option<&BTreeMap<String, String>>,
    manifest_path: Option<&str>,
) -> Result<(), String> {
    let Some(path) = manifest_path.map(str::trim).filter(|path| !path.is_empty()) else {
        return Ok(());
    };
    let runtime = RuntimeKind::parse(runtime).unwrap_or(RuntimeKind::DEFAULT);
    let spec_runtime = match runtime {
        RuntimeKind::LaravelRust => BuildRuntime::laravel_rust(),
        RuntimeKind::LaravelPhp => {
            let php_version = resolve_php_version(runtime.as_str(), variables)?;
            let server = resolve_php_runtime(runtime.as_str(), variables)?;
            BuildRuntime::laravel_php_with(php_version, server)
        }
        RuntimeKind::LaravelGo => {
            let go_version = resolve_go_version(runtime.as_str(), variables)?;
            BuildRuntime::laravel_go_with(go_version)
        }
    };
    pinned_base_image_for(&spec_runtime, path).map(|_| ())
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

/// Default Go version when the environment does not pin `GO_VERSION`.
pub const DEFAULT_GO_VERSION: &str = "1.27";

/// Normalize a Go version to the base-image `major.minor` tag.
///
/// Accepts exact supported minors (`1.27`) and Go patch versions (`1.27.5` ->
/// `1.27`). Versions outside the shipped base-image matrix are rejected so a
/// deploy fails before BuildKit pulls a missing tag.
pub fn normalize_go_version(raw: &str) -> Option<String> {
    let raw = raw.trim().trim_start_matches("go");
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
    matches!(version.as_str(), "1.27").then_some(version)
}

/// Resolve the Go base-image version for a runtime from environment settings.
///
/// Laravel PHP/Rust ignore `GO_VERSION`. Laravel Go reads `GO_VERSION` from
/// the environment variables and defaults to `1.27`; unsupported values return
/// a clear error instead of building against a missing base tag.
pub fn resolve_go_version(runtime: &str, variables: Option<&BTreeMap<String, String>>) -> Result<String, String> {
    if RuntimeKind::parse(runtime) != Some(RuntimeKind::LaravelGo) {
        return Ok(DEFAULT_GO_VERSION.to_string());
    }
    let Some(raw) = variables
        .and_then(|variables| variables.get("GO_VERSION"))
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    else {
        return Ok(DEFAULT_GO_VERSION.to_string());
    };
    normalize_go_version(raw)
        .ok_or_else(|| format!("Go version `{raw}` is not available in the base image matrix; use 1.27"))
}

/// Doctor and deploy fix message for a Laravel Go environment missing `APP_KEY`.
pub const GO_MISSING_APP_KEY_MESSAGE: &str = "APP_KEY is not set; sessions, encryption, and cookies fail at boot. Set APP_KEY (`./app key:generate --show`) as an environment secret.";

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

/// Reject a Laravel Go deploy that has no `APP_KEY` in its env or injected
/// secrets. Environments normally receive a generated key at creation; this
/// catches removed or never-written keys before enqueueing a doomed rollout.
pub fn resolve_go_app_key(
    runtime: &str,
    variables: &BTreeMap<String, String>,
    secret_keys: &[String],
) -> Result<(), String> {
    if RuntimeKind::parse(runtime) != Some(RuntimeKind::LaravelGo) {
        return Ok(());
    }
    if php_app_key_available(variables, secret_keys) {
        return Ok(());
    }
    Err(GO_MISSING_APP_KEY_MESSAGE.to_string())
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
/// environment's variables; only non-secret entries become the PHP/Go build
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

/// Build a plan with an explicit environment-variable map for PHP/Go build `.env`.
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
    let manifest = std::env::var(BASE_IMAGE_MANIFEST_ENV).ok();
    plan_for_runtime_with_manifest(
        runtime,
        application_slug,
        commit,
        binary,
        registry,
        base_image,
        commands,
        build_env,
        root_directory,
        manifest.as_deref(),
    )
}

/// Build a plan with an explicit manifest path (used by tests and the env wrapper).
#[allow(clippy::too_many_arguments)]
fn plan_for_runtime_with_manifest(
    runtime: &str,
    application_slug: &str,
    commit: &str,
    binary: &str,
    registry: &str,
    base_image: Option<&str>,
    commands: Option<Vec<String>>,
    build_env: Option<&BTreeMap<String, String>>,
    root_directory: Option<&str>,
    manifest_path: Option<&str>,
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
    match runtime {
        RuntimeKind::LaravelPhp => {
            let php_version = resolve_php_version(runtime.as_str(), build_env)?;
            let server = resolve_php_runtime(runtime.as_str(), build_env)?;
            resolve_octane_workers(runtime.as_str(), build_env)?;
            spec.runtime = BuildRuntime::laravel_php_with(php_version, server);
            let env = build_env.cloned().unwrap_or_default();
            spec.build_env = non_secret_build_env(&env);
            spec.config_cache = config_cache_override(runtime.as_str(), |key| std::env::var(key).ok());
        }
        RuntimeKind::LaravelGo => {
            let go_version = resolve_go_version(runtime.as_str(), build_env)?;
            spec.runtime = BuildRuntime::laravel_go_with(go_version);
            let env = build_env.cloned().unwrap_or_default();
            spec.build_env = non_secret_build_env(&env);
        }
        RuntimeKind::LaravelRust => {}
    }

    // An explicit local/private registry override wins over digest pins from a
    // release manifest; otherwise the manifest supplies the pinned reference.
    let pinned_base = match base_image {
        Some(_) => None,
        None => manifest_path
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(|path| pinned_base_image_for(&spec.runtime, path))
            .transpose()?,
    };
    let resolved_base = base_image
        .map(ToString::to_string)
        .or(pinned_base)
        .unwrap_or_else(|| spec.runtime.base_image());
    let dockerfile = render_dockerfile_with_base(&spec, &resolved_base);

    Ok(BuildPlan {
        image: format!("{registry}/{application_slug}:{commit}"),
        binary: spec.binary.clone(),
        binary_path: spec.binary_path(),
        base_image: resolved_base,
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
                .contains("FROM ghcr.io/flakolefluk/stratus/php:8.6-fpm-trixie")
        );
        assert!(plan.dockerfile.contains("composer install --no-dev"));
        assert!(!plan.dockerfile.contains("cargo build"));
    }

    #[test]
    fn plan_dispatches_laravel_go_to_the_go_dockerfile() {
        let plan = plan_for_runtime(
            "laravel-go",
            "acme-go",
            "abc123",
            "acme-go",
            "stratus-registry:5000",
            None,
            None,
        );

        assert_eq!(plan.binary, "app");
        assert_eq!(plan.binary_path, "/usr/local/bin/app");
        assert_eq!(plan.deploy_command, "/usr/local/bin/app migrate --force");
        assert!(
            plan.dockerfile
                .contains("FROM ghcr.io/flakolefluk/stratus/go:1.27-trixie")
        );
        assert!(plan.dockerfile.contains("CGO_ENABLED=0 go build -o app ."));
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
                .contains("ghcr.io/flakolefluk/stratus/rust:1.100-trixie")
        );
    }

    #[test]
    fn plan_can_use_a_custom_base_image() {
        let plan = plan_for_with_base(
            "siren",
            "abc123",
            "siren",
            "host.docker.internal:5000",
            "host.docker.internal:5000/stratus/rust:1.100-trixie",
        );

        assert!(
            plan.dockerfile
                .starts_with("FROM host.docker.internal:5000/stratus/rust:1.100-trixie")
        );
        assert_eq!(plan.image, "host.docker.internal:5000/siren:abc123");
    }

    #[test]
    fn base_image_override_is_runtime_specific() {
        let lookup = |key: &str| match key {
            "STRATUS_BUILD_BASE_IMAGE" => Some("host.docker.internal:5050/stratus/rust:1.100-trixie".to_string()),
            "STRATUS_BUILD_BASE_IMAGE_PHP" => Some("host.docker.internal:5050/stratus/php:8.5-fpm-trixie".to_string()),
            "STRATUS_BUILD_BASE_IMAGE_GO" => Some("host.docker.internal:5050/stratus/go:1.27-trixie".to_string()),
            _ => None,
        };

        assert_eq!(
            base_image_override("php-laravel", lookup).as_deref(),
            Some("host.docker.internal:5050/stratus/php:8.5-fpm-trixie")
        );
        assert_eq!(
            base_image_override("laravel-go", lookup).as_deref(),
            Some("host.docker.internal:5050/stratus/go:1.27-trixie")
        );
        assert_eq!(
            base_image_override("laravel-rust", lookup).as_deref(),
            Some("host.docker.internal:5050/stratus/rust:1.100-trixie")
        );
        assert_eq!(
            base_image_override("unknown", lookup).as_deref(),
            Some("host.docker.internal:5050/stratus/rust:1.100-trixie")
        );

        let only_generic = |key: &str| (key == "STRATUS_BUILD_BASE_IMAGE").then(|| "generic".to_string());
        assert_eq!(base_image_override("php-laravel", only_generic), None);
        assert_eq!(base_image_override("laravel-go", only_generic), None);
        let blank = |_: &str| Some("   ".to_string());
        assert_eq!(base_image_override("php-laravel", blank), None);
        assert_eq!(base_image_override("laravel-go", blank), None);
    }

    #[test]
    fn php_plan_can_use_a_custom_base_image() {
        let plan = plan_for_runtime(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "host.docker.internal:5050",
            Some("host.docker.internal:5050/stratus/php:8.5-fpm-trixie"),
            None,
        );

        assert!(
            plan.dockerfile
                .starts_with("FROM host.docker.internal:5050/stratus/php:8.5-fpm-trixie")
        );
        assert!(plan.dockerfile.contains("CMD [\"/usr/local/bin/php-entrypoint\"]"));
    }

    #[test]
    fn php_plan_exposes_secret_mounts_and_filters_build_env() {
        let env = BTreeMap::from([
            ("APP_NAME".to_string(), "Acme Corp".to_string()),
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
                .contains("'APP_NAME=\"Acme Corp\"' 'APP_URL=\"https://acme.example.test\"' > /workspace/.env")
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
    fn go_plan_exposes_npm_secret_filters_build_env_and_is_multi_stage() {
        let env = BTreeMap::from([
            ("VITE_APP_NAME".to_string(), "Acme Go".to_string()),
            ("APP_URL".to_string(), "https://go.acme.test".to_string()),
            ("APP_KEY".to_string(), "base64:secret".to_string()),
            ("DATABASE_URL".to_string(), "postgres://u:p@db/acme".to_string()),
            ("NPM_TOKEN".to_string(), "npm-secret".to_string()),
        ]);
        let plan = plan_for_runtime_with_env(
            "laravel-go",
            "acme-go",
            "abc123",
            "acme-go",
            "stratus-registry:5000",
            None,
            None,
            Some(&env),
        )
        .expect("plan");

        assert_eq!(
            plan.build_env.keys().cloned().collect::<Vec<_>>(),
            ["APP_URL", "VITE_APP_NAME"]
        );
        assert_eq!(plan.build_secrets, ["npm_token"]);
        assert!(!plan.config_cache);
        assert!(
            plan.dockerfile
                .contains("FROM ghcr.io/flakolefluk/stratus/go:1.27-trixie AS build")
        );
        assert!(
            plan.dockerfile
                .contains("FROM ghcr.io/flakolefluk/stratus/go:1.27-trixie AS runtime")
        );
        assert!(plan.dockerfile.contains("--mount=type=cache,target=/go/pkg/mod"));
        assert!(
            plan.dockerfile
                .contains("--mount=type=secret,id=npm_token,required=false,mode=0444")
        );
        assert!(
            plan.dockerfile
                .contains("COPY --from=build --chown=1000:1000 /workspace/app /usr/local/bin/app")
        );
        assert!(
            plan.dockerfile
                .contains("'APP_URL=\"https://go.acme.test\"' 'VITE_APP_NAME=\"Acme Go\"' > /workspace/.env")
        );
        assert!(!plan.dockerfile.contains("base64:secret"));
        assert!(!plan.dockerfile.contains("postgres://u:p@db/acme"));
        assert!(!plan.dockerfile.contains("npm-secret"));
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
                .contains("FROM ghcr.io/flakolefluk/stratus/php:8.6-fpm-trixie")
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
    fn go_plan_uses_configured_go_version_and_rejects_unsupported() {
        let env = BTreeMap::from([("GO_VERSION".to_string(), "1.27.5".to_string())]);
        let plan = plan_for_runtime_with_env(
            "laravel-go",
            "acme-go",
            "abc1234",
            "acme-go",
            "registry.test/acme",
            None,
            None,
            Some(&env),
        )
        .expect("go plan");
        assert_eq!(plan.base_image, "ghcr.io/flakolefluk/stratus/go:1.27-trixie");
        assert_eq!(resolve_go_version("laravel-go", Some(&env)).unwrap(), "1.27");

        let bad = BTreeMap::from([("GO_VERSION".to_string(), "1.22".to_string())]);
        let error = plan_for_runtime_with_env(
            "laravel-go",
            "acme-go",
            "abc1234",
            "acme-go",
            "registry.test/acme",
            None,
            None,
            Some(&bad),
        )
        .expect_err("unsupported Go version");
        assert!(error.contains("use 1.27"));
        assert_eq!(resolve_go_version("laravel-rust", Some(&bad)).unwrap(), "1.27");
    }

    #[test]
    fn go_deploy_requires_an_app_key_in_env_or_secret() {
        let empty = BTreeMap::new();
        let error = resolve_go_app_key("laravel-go", &empty, &[]).expect_err("missing APP_KEY");
        assert!(error.contains("APP_KEY"));
        assert!(error.contains("./app key:generate"));
        assert_eq!(resolve_go_app_key("laravel-rust", &empty, &[]), Ok(()));
        assert_eq!(resolve_go_app_key("php-laravel", &empty, &[]), Ok(()));

        let env = BTreeMap::from([("APP_KEY".to_string(), "base64:key".to_string())]);
        assert_eq!(resolve_go_app_key("laravel-go", &env, &[]), Ok(()));

        let blank = BTreeMap::from([("APP_KEY".to_string(), "  ".to_string())]);
        assert!(resolve_go_app_key("laravel-go", &blank, &[]).is_err());

        let keys = vec!["APP_KEY".to_string()];
        assert_eq!(resolve_go_app_key("laravel-go", &empty, &keys), Ok(()));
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
                .contains("FROM ghcr.io/flakolefluk/stratus/php:8.6-octane-trixie")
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
                .contains("FROM ghcr.io/flakolefluk/stratus/rust:1.100-trixie")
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

    fn pin_manifest(registry: &str) -> serde_json::Value {
        let keys = [
            ("rust", "rust:1.100-trixie", 'a'),
            ("php-8.5-fpm", "php:8.5-fpm-trixie", 'b'),
            ("php-8.5-octane", "php:8.5-octane-trixie", 'c'),
            ("php-8.6-fpm", "php:8.6-fpm-trixie", 'd'),
            ("php-8.6-octane", "php:8.6-octane-trixie", 'e'),
            ("go", "go:1.27-trixie", 'f'),
        ];
        let base_images = keys
            .into_iter()
            .map(|(name, suffix, hex)| {
                let digest = format!("sha256:{}", hex.to_string().repeat(64));
                let reference = format!("{registry}/{suffix}@{digest}");
                (
                    name.to_string(),
                    serde_json::json!({"reference": reference, "digest": digest}),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        serde_json::json!({
            "schema": 1,
            "tool": {"name": "scripts/release-artifacts.py"},
            "release": {"base_images": base_images}
        })
    }

    fn write_pin_manifest(name: &str, value: &serde_json::Value) -> PathBuf {
        let root = test_root(name);
        let path = root.join("release-manifest.json");
        fs::write(&path, value.to_string()).expect("write manifest");
        path
    }

    #[test]
    fn manifest_pins_default_rust_and_php_base_images() {
        let manifest = write_pin_manifest("manifest-default-pins", &pin_manifest("ghcr.io/flakolefluk/stratus"));
        let manifest_path = manifest.to_str().expect("manifest path");

        let rust = plan_for_runtime_with_manifest(
            "laravel-rust",
            "siren",
            "abc123",
            "siren",
            "stratus-registry:5000",
            None,
            None,
            None,
            None,
            Some(manifest_path),
        )
        .expect("rust plan");
        let rust_pin = format!(
            "ghcr.io/flakolefluk/stratus/rust:1.100-trixie@sha256:{}",
            "a".repeat(64)
        );
        assert_eq!(rust.base_image, rust_pin);
        assert!(rust.dockerfile.starts_with(&format!("FROM {rust_pin}\n")));
        assert!(!rust.dockerfile.contains("stratus/rust:1.100-trixie\n"));

        let env = BTreeMap::from([
            ("PHP_VERSION".to_string(), "8.5".to_string()),
            ("PHP_RUNTIME".to_string(), "octane".to_string()),
        ]);
        let php = plan_for_runtime_with_manifest(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            None,
            None,
            Some(&env),
            None,
            Some(manifest_path),
        )
        .expect("php plan");
        let php_pin = format!(
            "ghcr.io/flakolefluk/stratus/php:8.5-octane-trixie@sha256:{}",
            "c".repeat(64)
        );
        assert_eq!(php.base_image, php_pin);
        assert!(php.dockerfile.starts_with(&format!("FROM {php_pin}\n")));

        let default = plan_for_runtime_with_manifest(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            None,
            None,
            None,
            None,
            Some(manifest_path),
        )
        .expect("default php plan");
        assert_eq!(
            default.base_image,
            format!(
                "ghcr.io/flakolefluk/stratus/php:8.6-fpm-trixie@sha256:{}",
                "d".repeat(64)
            )
        );

        let go = plan_for_runtime_with_manifest(
            "laravel-go",
            "acme-go",
            "abc123",
            "acme-go",
            "stratus-registry:5000",
            None,
            None,
            None,
            None,
            Some(manifest_path),
        )
        .expect("go plan");
        let go_pin = format!("ghcr.io/flakolefluk/stratus/go:1.27-trixie@sha256:{}", "f".repeat(64));
        assert_eq!(go.base_image, go_pin);
        assert!(go.dockerfile.starts_with(&format!("FROM {go_pin} AS build\n")));
        assert!(go.dockerfile.contains(&format!("FROM {go_pin} AS runtime\n")));

        let blank = plan_for_runtime_with_manifest(
            "laravel-rust",
            "siren",
            "abc123",
            "siren",
            "stratus-registry:5000",
            None,
            None,
            None,
            None,
            Some("  "),
        )
        .expect("blank manifest");
        assert_eq!(blank.base_image, "ghcr.io/flakolefluk/stratus/rust:1.100-trixie");
    }

    #[test]
    fn manifest_pins_accept_custom_registry_and_override_still_wins() {
        let manifest = write_pin_manifest(
            "manifest-custom-registry",
            &pin_manifest("registry.example.test/stratus"),
        );
        let manifest_path = manifest.to_str().expect("manifest path");

        let pinned = plan_for_runtime_with_manifest(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            None,
            None,
            None,
            None,
            Some(manifest_path),
        )
        .expect("custom registry plan");
        assert_eq!(
            pinned.base_image,
            format!(
                "registry.example.test/stratus/php:8.6-fpm-trixie@sha256:{}",
                "d".repeat(64)
            )
        );

        let overridden = plan_for_runtime_with_manifest(
            "php-laravel",
            "acme-php",
            "abc123",
            "acme-php",
            "stratus-registry:5000",
            Some("host.docker.internal:5050/stratus/php:8.6-fpm-trixie"),
            None,
            None,
            None,
            Some(manifest_path),
        )
        .expect("override plan");
        assert_eq!(
            overridden.base_image,
            "host.docker.internal:5050/stratus/php:8.6-fpm-trixie"
        );
        assert!(
            overridden
                .dockerfile
                .starts_with("FROM host.docker.internal:5050/stratus/php:8.6-fpm-trixie\n")
        );
    }

    #[test]
    fn invalid_base_image_manifest_fails_closed() {
        let valid = pin_manifest("ghcr.io/flakolefluk/stratus");
        assert!(parse_base_image_manifest("not json", "test.json").is_err());

        let mut cases = Vec::new();
        let mut schema = valid.clone();
        schema["schema"] = serde_json::json!(2);
        cases.push(("schema", schema, "must have schema 1"));

        let mut tool = valid.clone();
        tool["tool"]["name"] = serde_json::json!("other.py");
        cases.push(("tool", tool, "scripts/release-artifacts.py"));

        let mut missing = valid.clone();
        missing["release"]["base_images"]
            .as_object_mut()
            .expect("base images")
            .remove("php-8.6-octane");
        cases.push(("missing key", missing, "must be exactly"));

        let mut extra = valid.clone();
        extra["release"]["base_images"]["php-8.7-fpm"] = serde_json::json!({
            "reference": format!("ghcr.io/flakolefluk/stratus/php:8.7-fpm-trixie@sha256:{}", "f".repeat(64)),
            "digest": format!("sha256:{}", "f".repeat(64))
        });
        cases.push(("extra key", extra, "must be exactly"));

        let mut uppercase = valid.clone();
        uppercase["release"]["base_images"]["rust"]["digest"] = serde_json::json!(format!("sha256:{}", "A".repeat(64)));
        cases.push(("uppercase digest", uppercase, "sha256:<64 hex>"));

        let mut mismatch = valid.clone();
        mismatch["release"]["base_images"]["rust"]["reference"] = serde_json::json!(format!(
            "ghcr.io/flakolefluk/stratus/rust:1.100-trixie@sha256:{}",
            "b".repeat(64)
        ));
        cases.push(("digest mismatch", mismatch, "does not match"));

        let mut wrong_tag = valid.clone();
        let wrong_digest = format!("sha256:{}", "a".repeat(64));
        wrong_tag["release"]["base_images"]["rust"]["reference"] =
            serde_json::json!(format!("ghcr.io/flakolefluk/stratus/rust:1.99-trixie@{wrong_digest}"));
        cases.push(("wrong tag", wrong_tag, "should end with /rust:1.100-trixie"));

        let mut double_at = valid.clone();
        double_at["release"]["base_images"]["rust"]["reference"] = serde_json::json!(format!(
            "ghcr.io/flakolefluk/stratus/rust:1.100-trixie@sha256:{}@{wrong_digest}",
            "a".repeat(64)
        ));
        cases.push(("double @", double_at, "<reference>@<digest>"));

        for (label, value, expected) in cases {
            let error =
                parse_base_image_manifest(&value.to_string(), "test.json").expect_err(&format!("{label} should fail"));
            assert!(error.contains(expected), "{label}: expected `{expected}` in `{error}`");
        }

        let valid_text = valid.to_string();
        let pins = parse_base_image_manifest(&valid_text, "test.json").expect("valid manifest");
        assert_eq!(pins.len(), 6);
        assert_eq!(base_image_manifest_key(&BuildRuntime::laravel_rust()), "rust");
        assert_eq!(
            base_image_manifest_key(&BuildRuntime::laravel_php_with("8.5", PhpServer::Octane)),
            "php-8.5-octane"
        );
        assert_eq!(base_image_manifest_key(&BuildRuntime::laravel_go()), "go");
        assert_eq!(
            pins.get("go").map(String::as_str),
            Some(format!("ghcr.io/flakolefluk/stratus/go:1.27-trixie@sha256:{}", "f".repeat(64)).as_str())
        );
    }

    #[test]
    fn manifest_validation_checks_path_and_runtime_before_deploy() {
        assert_eq!(validate_base_image_manifest("laravel-rust", None, None), Ok(()));
        assert_eq!(validate_base_image_manifest("php-laravel", None, Some("  ")), Ok(()));
        let missing = validate_base_image_manifest("laravel-rust", None, Some("/nonexistent/stratus-manifest.json"))
            .expect_err("missing file");
        assert!(missing.contains("could not read base image manifest"));

        let manifest = write_pin_manifest("manifest-validation", &pin_manifest("ghcr.io/flakolefluk/stratus"));
        let manifest_path = manifest.to_str().expect("manifest path");
        assert_eq!(
            validate_base_image_manifest("laravel-rust", None, Some(manifest_path)),
            Ok(())
        );
        assert_eq!(
            validate_base_image_manifest("php-laravel", None, Some(manifest_path)),
            Ok(())
        );
        let invalid_env = BTreeMap::from([("PHP_VERSION".to_string(), "8.2".to_string())]);
        assert!(validate_base_image_manifest("php-laravel", Some(&invalid_env), Some(manifest_path)).is_err());
    }

    #[test]
    fn runtime_specs_document_base_image_manifest_keys() {
        let rust_spec = include_str!("../../../../packages/runtime-specs/laravel-rust.yaml");
        let php_spec = include_str!("../../../../packages/runtime-specs/php-laravel.yaml");
        let go_spec = include_str!("../../../../packages/runtime-specs/laravel-go.yaml");

        assert!(rust_spec.contains("base_image_manifest_key: rust"));
        assert!(rust_spec.contains(BASE_IMAGE_MANIFEST_ENV));
        assert!(php_spec.contains("base_image_manifest_key: \"php-{php_version}-{server}\""));
        assert!(php_spec.contains(BASE_IMAGE_MANIFEST_ENV));
        assert!(go_spec.contains("base_image_manifest_key: go"));
        assert!(go_spec.contains(BASE_IMAGE_MANIFEST_ENV));
    }
}
