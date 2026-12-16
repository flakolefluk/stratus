//! Build plans and the BuildKit backend.
//!
//! The control plane owns the image name and registry; `stratus-domain` owns
//! the deterministic Dockerfile. This module joins the two and executes the
//! build through `buildctl`.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use stratus_domain::{BuildSpec, RuntimeKind, render_dockerfile, render_dockerfile_with_base};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildPlan {
    pub image: String,
    pub binary: String,
    pub binary_path: String,
    pub dockerfile: String,
    /// Default pre-rollout command for the generated image.
    pub deploy_command: String,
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

/// Build a plan for an application's runtime identifier.
///
/// Unknown values fall back to Laravel Rust; API validation rejects them
/// before an application reaches the build pipeline.
pub fn plan_for_runtime(
    runtime: &str,
    application_slug: &str,
    commit: &str,
    binary: &str,
    registry: &str,
    base_image: Option<&str>,
    commands: Option<Vec<String>>,
) -> BuildPlan {
    let runtime = RuntimeKind::parse(runtime).unwrap_or(RuntimeKind::DEFAULT);
    let mut spec = BuildSpec::for_runtime(runtime, binary);
    if let Some(commands) = commands {
        spec.build_commands = commands;
    }

    let dockerfile = match base_image {
        Some(base_image) => render_dockerfile_with_base(&spec, base_image),
        None => render_dockerfile(&spec),
    };

    BuildPlan {
        image: format!("{registry}/{application_slug}:{commit}"),
        binary: spec.binary.clone(),
        binary_path: spec.binary_path(),
        dockerfile,
        deploy_command: spec.deploy_command(),
    }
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
        assert!(plan.dockerfile.contains("FROM ghcr.io/stratus/php:8.5-fpm-bookworm"));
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
        assert!(plan.dockerfile.contains("ghcr.io/stratus/rust:1.100-bookworm"));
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

        assert!(plan.dockerfile.contains("FROM ghcr.io/stratus/rust:1.100-bookworm"));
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
