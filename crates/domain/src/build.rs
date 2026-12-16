//! Build plans.
//!
//! A build plan is the deterministic contract between the control plane and
//! BuildKit: base image, cache mounts, user build commands, and the runtime
//! entrypoint. It is intentionally a pure function so it can be snapshot-tested.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildRuntime {
    LaravelRust { rust_version: String, node_version: String },
    LaravelPhp { php_version: String, node_version: String },
}

impl BuildRuntime {
    pub fn laravel_rust() -> Self {
        Self::LaravelRust {
            rust_version: "1.100".to_string(),
            node_version: "22".to_string(),
        }
    }

    pub fn laravel_php(php_version: impl Into<String>) -> Self {
        Self::LaravelPhp {
            php_version: php_version.into(),
            node_version: "22".to_string(),
        }
    }

    pub fn base_image(&self) -> String {
        match self {
            Self::LaravelRust { rust_version, .. } => {
                format!("ghcr.io/stratus/rust:{rust_version}-bookworm")
            }
            Self::LaravelPhp { php_version, .. } => {
                format!("ghcr.io/stratus/php:{php_version}-fpm-bookworm")
            }
        }
    }

    pub fn node_version(&self) -> &str {
        match self {
            Self::LaravelRust { node_version, .. } => node_version,
            Self::LaravelPhp { node_version, .. } => node_version,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildSpec {
    pub runtime: BuildRuntime,
    pub workdir: String,
    pub binary: String,
    pub port: u16,
    pub build_commands: Vec<String>,
    pub cargo_cache: bool,
    pub composer_cache: bool,
    pub npm_cache: bool,
}

impl BuildSpec {
    /// The default Laravel Rust plan, matching Siren's production build.
    pub fn laravel_rust(binary: impl Into<String>) -> Self {
        Self {
            runtime: BuildRuntime::laravel_rust(),
            workdir: "/workspace".to_string(),
            binary: binary.into(),
            port: 8080,
            build_commands: vec![
                "npm ci".to_string(),
                "npm run build".to_string(),
                "cargo build --release".to_string(),
            ],
            cargo_cache: true,
            composer_cache: false,
            npm_cache: true,
        }
    }

    /// The default Laravel PHP plan (PHP 8.5, Nginx + PHP-FPM entrypoint).
    pub fn laravel_php(php_version: impl Into<String>) -> Self {
        Self {
            runtime: BuildRuntime::laravel_php(php_version),
            workdir: "/workspace".to_string(),
            binary: "php-entrypoint".to_string(),
            port: 8080,
            build_commands: vec![
                "composer install --no-dev --no-interaction --prefer-dist --optimize-autoloader".to_string(),
                "npm ci".to_string(),
                "npm run build".to_string(),
            ],
            cargo_cache: false,
            composer_cache: true,
            npm_cache: true,
        }
    }

    /// Select the default plan for a runtime identifier.
    pub fn for_runtime(runtime: crate::RuntimeKind, binary: impl Into<String>) -> Self {
        match runtime {
            crate::RuntimeKind::LaravelRust => Self::laravel_rust(binary),
            crate::RuntimeKind::LaravelPhp => Self::laravel_php("8.5"),
        }
    }

    pub fn binary_path(&self) -> String {
        match &self.runtime {
            BuildRuntime::LaravelRust { .. } => {
                format!("{}/target/release/{}", self.workdir, self.binary)
            }
            BuildRuntime::LaravelPhp { .. } => self.install_path(),
        }
    }

    /// Where the generated image installs the binary.
    pub fn install_path(&self) -> String {
        format!("/usr/local/bin/{}", self.binary)
    }

    /// The default command run once before the new image takes traffic.
    pub fn deploy_command(&self) -> String {
        match &self.runtime {
            BuildRuntime::LaravelRust { .. } => format!("{} migrate --force", self.install_path()),
            BuildRuntime::LaravelPhp { .. } => "php artisan migrate --force".to_string(),
        }
    }

    /// The default container entrypoint.
    pub fn start_command(&self) -> String {
        match &self.runtime {
            BuildRuntime::LaravelRust { .. } => self.install_path(),
            BuildRuntime::LaravelPhp { .. } => self.install_path(),
        }
    }
}

/// Render a modern Dockerfile. Commands are joined into one `RUN` so the
/// generated image has a single layer and cache mounts apply to the build.
pub fn render_dockerfile(spec: &BuildSpec) -> String {
    render_dockerfile_with_base(spec, &spec.runtime.base_image())
}

/// Render the same Dockerfile against an explicit base image.
///
/// The control plane uses this for local/private builders whose base image is
/// hosted somewhere other than the default registry.
pub fn render_dockerfile_with_base(spec: &BuildSpec, base_image: &str) -> String {
    match &spec.runtime {
        BuildRuntime::LaravelRust { .. } => render_rust_dockerfile(spec, base_image),
        BuildRuntime::LaravelPhp { .. } => render_php_dockerfile(spec, base_image),
    }
}

fn render_rust_dockerfile(spec: &BuildSpec, base_image: &str) -> String {
    let mut dockerfile = String::new();

    dockerfile.push_str(&format!("FROM {base_image}\n"));
    dockerfile.push_str(&format!("WORKDIR {}\n", spec.workdir));
    dockerfile.push_str(&format!("COPY . {}\n", spec.workdir));

    let mut mounts = Vec::new();
    if spec.npm_cache {
        mounts.push("--mount=type=cache,target=/root/.npm".to_string());
    }
    if spec.cargo_cache {
        mounts.push("--mount=type=cache,target=/usr/local/cargo/registry".to_string());
        mounts.push("--mount=type=cache,target=/usr/local/cargo/git".to_string());
        mounts.push(format!("--mount=type=cache,target={}/target", spec.workdir));
    }

    let commands = spec.build_commands.join(" && ");
    dockerfile.push_str("RUN");
    for mount in mounts {
        dockerfile.push_str(&format!(" \\\n    {mount}"));
    }
    dockerfile.push_str(&format!(
        " \\\n    {commands} \\\n    && cp {} /usr/local/bin/{} \\\n    && useradd --create-home --uid 1000 app \\\n    && chown 1000:1000 /workspace\n",
        spec.binary_path(),
        spec.binary
    ));

    dockerfile.push_str("ENV SERVER_HOST=0.0.0.0\n");
    dockerfile.push_str(&format!("ENV SERVER_PORT={}\n", spec.port));
    dockerfile.push_str("RUN chown -R 1000:1000 /workspace\n");
    dockerfile.push_str("USER 1000:1000\n");
    dockerfile.push_str(&format!("EXPOSE {}\n", spec.port));
    dockerfile.push_str(&format!("CMD [\"/usr/local/bin/{}\"]\n", spec.binary));

    dockerfile
}

fn render_php_dockerfile(spec: &BuildSpec, base_image: &str) -> String {
    let mut dockerfile = String::new();

    dockerfile.push_str(&format!("FROM {base_image}\n"));
    dockerfile.push_str(&format!("WORKDIR {}\n", spec.workdir));
    dockerfile.push_str(&format!("COPY . {}\n", spec.workdir));

    let mut mounts = Vec::new();
    if spec.composer_cache {
        mounts.push("--mount=type=cache,target=/root/.cache/composer".to_string());
    }
    if spec.npm_cache {
        mounts.push("--mount=type=cache,target=/root/.npm".to_string());
    }

    let commands = spec.build_commands.join(" && ");
    dockerfile.push_str("RUN");
    for mount in mounts {
        dockerfile.push_str(&format!(" \\\n    {mount}"));
    }
    dockerfile.push_str(&format!(
        " \\\n    {commands} \\\n    && mkdir -p storage bootstrap/cache \\\n    && chown -R 1000:1000 {}\n",
        spec.workdir
    ));

    dockerfile.push_str("ENV APP_ENV=production\n");
    dockerfile.push_str("ENV APP_DEBUG=false\n");
    dockerfile.push_str(&format!("ENV SERVER_PORT={}\n", spec.port));
    dockerfile.push_str("ENV HTTPS=on\n");
    dockerfile.push_str("USER 1000:1000\n");
    dockerfile.push_str(&format!("EXPOSE {}\n", spec.port));
    dockerfile.push_str(&format!("CMD [\"{}\"]\n", spec.start_command()));

    dockerfile
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laravel_rust_plan_has_the_expected_commands() {
        let spec = BuildSpec::laravel_rust("siren");

        assert_eq!(spec.runtime.base_image(), "ghcr.io/stratus/rust:1.100-bookworm");
        assert_eq!(spec.binary_path(), "/workspace/target/release/siren");
        assert_eq!(spec.install_path(), "/usr/local/bin/siren");
        assert_eq!(spec.deploy_command(), "/usr/local/bin/siren migrate --force");
        assert_eq!(spec.start_command(), "/usr/local/bin/siren");
        assert_eq!(spec.port, 8080);
        assert_eq!(
            spec.build_commands,
            ["npm ci", "npm run build", "cargo build --release"]
        );
    }

    #[test]
    fn dockerfile_contains_cache_mounts_and_entrypoint() {
        let dockerfile = render_dockerfile(&BuildSpec::laravel_rust("siren"));

        assert!(dockerfile.contains("FROM ghcr.io/stratus/rust:1.100-bookworm"));
        assert!(dockerfile.contains("--mount=type=cache,target=/root/.npm"));
        assert!(dockerfile.contains("target=/workspace/target"));
        assert!(dockerfile.contains("npm ci && npm run build && cargo build --release"));
        assert!(dockerfile.contains("cp /workspace/target/release/siren /usr/local/bin/siren"));
        assert!(dockerfile.contains("ENV SERVER_HOST=0.0.0.0"));
        assert!(dockerfile.contains("ENV SERVER_PORT=8080"));
        assert!(dockerfile.contains("RUN chown -R 1000:1000 /workspace"));
        assert!(dockerfile.contains("USER 1000:1000"));
        assert!(dockerfile.contains("EXPOSE 8080"));
        assert!(dockerfile.contains("CMD [\"/usr/local/bin/siren\"]"));
    }

    #[test]
    fn custom_base_image_replaces_the_default() {
        let dockerfile = render_dockerfile_with_base(&BuildSpec::laravel_rust("siren"), "example.test/base:1");

        assert!(dockerfile.starts_with("FROM example.test/base:1\n"));
        assert!(dockerfile.contains("cargo build --release"));
    }

    #[test]
    fn cache_mounts_can_be_disabled() {
        let mut spec = BuildSpec::laravel_rust("siren");
        spec.cargo_cache = false;
        spec.npm_cache = false;

        let dockerfile = render_dockerfile(&spec);

        assert!(!dockerfile.contains("--mount=type=cache"));
    }

    #[test]
    fn user_commands_are_preserved_in_order() {
        let mut spec = BuildSpec::laravel_rust("siren");
        spec.build_commands = vec![
            "npm ci".to_string(),
            "npm run build".to_string(),
            "cargo build --release --locked".to_string(),
        ];

        let dockerfile = render_dockerfile(&spec);

        assert!(dockerfile.contains("npm ci && npm run build && cargo build --release --locked"));
    }

    #[test]
    fn laravel_php_plan_has_the_expected_commands() {
        let spec = BuildSpec::laravel_php("8.5");

        assert_eq!(spec.runtime.base_image(), "ghcr.io/stratus/php:8.5-fpm-bookworm");
        assert_eq!(spec.binary, "php-entrypoint");
        assert_eq!(spec.binary_path(), "/usr/local/bin/php-entrypoint");
        assert_eq!(spec.deploy_command(), "php artisan migrate --force");
        assert_eq!(spec.start_command(), "/usr/local/bin/php-entrypoint");
        assert!(spec.composer_cache);
        assert!(!spec.cargo_cache);
        assert_eq!(
            spec.build_commands,
            [
                "composer install --no-dev --no-interaction --prefer-dist --optimize-autoloader",
                "npm ci",
                "npm run build"
            ]
        );
    }

    #[test]
    fn php_dockerfile_uses_composer_and_npm_cache_mounts() {
        let dockerfile = render_dockerfile(&BuildSpec::laravel_php("8.5"));

        assert!(dockerfile.starts_with("FROM ghcr.io/stratus/php:8.5-fpm-bookworm\n"));
        assert!(dockerfile.contains("--mount=type=cache,target=/root/.cache/composer"));
        assert!(dockerfile.contains("--mount=type=cache,target=/root/.npm"));
        assert!(!dockerfile.contains("target=/workspace/target"));
        assert!(dockerfile.contains("composer install --no-dev"));
        assert!(!dockerfile.contains("cargo build"));
        assert!(dockerfile.contains("ENV APP_ENV=production"));
        assert!(dockerfile.contains("ENV SERVER_PORT=8080"));
        assert!(dockerfile.contains("ENV HTTPS=on"));
        assert!(dockerfile.contains("chown -R 1000:1000 /workspace"));
        assert!(dockerfile.contains("USER 1000:1000"));
        assert!(dockerfile.contains("CMD [\"/usr/local/bin/php-entrypoint\"]"));
    }

    #[test]
    fn runtime_selection_dispatches_to_php_without_changing_rust() {
        let php = BuildSpec::for_runtime(crate::RuntimeKind::LaravelPhp, "ignored");
        let rust = BuildSpec::for_runtime(crate::RuntimeKind::LaravelRust, "siren");

        assert!(render_dockerfile(&php).contains("ghcr.io/stratus/php:8.5-fpm-bookworm"));
        assert_eq!(rust.binary, "siren");
        assert!(render_dockerfile(&rust).contains("cargo build --release"));
    }

    #[test]
    fn php_image_matrix_uses_the_supported_php_versions() {
        for version in ["8.5", "8.6"] {
            let spec = BuildSpec::laravel_php(version);
            let expected = format!("ghcr.io/stratus/php:{version}-fpm-bookworm");

            assert_eq!(spec.runtime.base_image(), expected);
            assert!(render_dockerfile(&spec).starts_with(&format!("FROM {expected}\n")));
        }
    }
}
