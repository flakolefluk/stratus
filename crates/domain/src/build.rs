//! Build plans.
//!
//! A build plan is the deterministic contract between the control plane and
//! BuildKit: base image, cache mounts, user build commands, and the runtime
//! entrypoint. It is intentionally a pure function so it can be snapshot-tested.

use std::collections::BTreeMap;

/// PHP HTTP server mode. FPM (Nginx + PHP-FPM) is the default; Octane runs the
/// app on the FrankenPHP base variant with `php artisan octane:start`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhpServer {
    Fpm,
    Octane,
}

impl PhpServer {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fpm => "fpm",
            Self::Octane => "octane",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "fpm" => Some(Self::Fpm),
            "octane" => Some(Self::Octane),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildRuntime {
    LaravelRust {
        rust_version: String,
        node_version: String,
    },
    LaravelPhp {
        php_version: String,
        node_version: String,
        server: PhpServer,
    },
    LaravelGo {
        go_version: String,
        node_version: String,
    },
}

impl BuildRuntime {
    pub fn laravel_rust() -> Self {
        Self::LaravelRust {
            rust_version: "1.100".to_string(),
            node_version: "26".to_string(),
        }
    }

    pub fn laravel_php(php_version: impl Into<String>) -> Self {
        Self::laravel_php_with(php_version, PhpServer::Fpm)
    }

    pub fn laravel_php_with(php_version: impl Into<String>, server: PhpServer) -> Self {
        Self::LaravelPhp {
            php_version: php_version.into(),
            node_version: "26".to_string(),
            server,
        }
    }

    pub fn laravel_go() -> Self {
        Self::laravel_go_with("1.27")
    }

    pub fn laravel_go_with(go_version: impl Into<String>) -> Self {
        Self::LaravelGo {
            go_version: go_version.into(),
            node_version: "26".to_string(),
        }
    }

    pub fn php_server(&self) -> Option<PhpServer> {
        match self {
            Self::LaravelPhp { server, .. } => Some(*server),
            Self::LaravelRust { .. } | Self::LaravelGo { .. } => None,
        }
    }

    pub fn base_image(&self) -> String {
        match self {
            Self::LaravelRust { rust_version, .. } => {
                format!("ghcr.io/flakolefluk/stratus/rust:{rust_version}-trixie")
            }
            Self::LaravelPhp {
                php_version, server, ..
            } => {
                format!(
                    "ghcr.io/flakolefluk/stratus/php:{php_version}-{}-trixie",
                    server.as_str()
                )
            }
            Self::LaravelGo { go_version, .. } => {
                format!("ghcr.io/flakolefluk/stratus/go:{go_version}-trixie")
            }
        }
    }

    pub fn node_version(&self) -> &str {
        match self {
            Self::LaravelRust { node_version, .. } => node_version,
            Self::LaravelPhp { node_version, .. } => node_version,
            Self::LaravelGo { node_version, .. } => node_version,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildSpec {
    pub runtime: BuildRuntime,
    pub workdir: String,
    pub binary: String,
    /// Optional subdirectory inside the repository that holds the application.
    pub root_directory: Option<String>,
    pub port: u16,
    pub build_commands: Vec<String>,
    pub cargo_cache: bool,
    pub composer_cache: bool,
    pub go_cache: bool,
    pub npm_cache: bool,
    /// BuildKit secret mount ids available to the build (`composer_auth`,
    /// `npm_token`). Mounted under `/run/secrets/<id>`, never baked into layers.
    pub build_secrets: Vec<String>,
    /// Non-secret build environment rendered into a temporary `.env` for the
    /// build step and removed before the layer is committed.
    pub build_env: BTreeMap<String, String>,
    /// Whether config caching runs at build time (`php artisan optimize`).
    /// Default is `false`: Laravel PHP renders `.env` from runtime env at
    /// container start (Phase 3 entrypoint) and caches config there.
    pub config_cache: bool,
}

/// Build environment keys that must never be rendered into a build `.env`.
/// Mirrors the control plane's `sensitive_key` contract with a few extra
/// credential shapes (access keys, auth blobs).
pub fn sensitive_build_env_key(key: &str) -> bool {
    let key = key.to_ascii_uppercase();

    key.ends_with("_KEY")
        || key.contains("SECRET")
        || key.contains("TOKEN")
        || key.contains("PASSWORD")
        || key.contains("PRIVATE")
        || key.contains("CREDENTIAL")
        || key.contains("ACCESS_KEY")
        || key.contains("AUTH")
}

fn valid_build_env_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 255
        && !key.chars().next().is_some_and(|character| character.is_ascii_digit())
        && key
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

fn has_embedded_credentials(value: &str) -> bool {
    let Some((_, rest)) = value.split_once("://") else {
        return false;
    };
    let Some((authority, _)) = rest.split_once('@') else {
        return false;
    };
    authority.contains(':')
}

fn valid_build_env_value(value: &str) -> bool {
    value.len() <= 4096 && !value.chars().any(char::is_control) && !has_embedded_credentials(value)
}

/// Keep only non-secret build variables that are safe to render into a
/// temporary build `.env`. Runtime secrets and credential-bearing URLs are
/// dropped even if a caller passes them by mistake.
pub fn non_secret_build_env(variables: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    variables
        .iter()
        .filter(|(key, value)| {
            valid_build_env_key(key) && !sensitive_build_env_key(key) && valid_build_env_value(value)
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn shell_single_quote(value: &str) -> String {
    value.replace('\'', "'\\''")
}

/// Quote a dotenv value so values with spaces, quotes, or backslashes parse
/// correctly in Laravel's `.env` parser (and survive the shell `printf`).
fn dotenv_quote(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// Normalize an application's repository root directory.
///
/// The path is relative to the repository clone and is interpolated into the
/// generated Dockerfile, so only safe path components are accepted. Empty,
/// `.`, and `./` mean the repository root (`None`).
pub fn normalize_root_directory(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == "./" {
        return Ok(None);
    }
    if trimmed.len() > 255 {
        return Err("root directory must be at most 255 characters".to_string());
    }
    if trimmed.starts_with('/') || trimmed.contains('\\') {
        return Err(format!(
            "root directory `{raw}` must be a relative path inside the repository"
        ));
    }
    let mut parts = Vec::new();
    for part in trimmed.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(format!("root directory `{raw}` must not contain `..`"));
        }
        if !part
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.'))
        {
            return Err(format!("root directory `{raw}` contains unsupported characters"));
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return Ok(None);
    }
    Ok(Some(parts.join("/")))
}

impl BuildSpec {
    /// The default Laravel Rust plan, matching Siren's production build.
    pub fn laravel_rust(binary: impl Into<String>) -> Self {
        Self {
            runtime: BuildRuntime::laravel_rust(),
            workdir: "/workspace".to_string(),
            binary: binary.into(),
            root_directory: None,
            port: 8080,
            build_commands: vec![
                "npm ci".to_string(),
                "npm run build".to_string(),
                "cargo build --release".to_string(),
            ],
            cargo_cache: true,
            composer_cache: false,
            go_cache: false,
            npm_cache: true,
            build_secrets: Vec::new(),
            build_env: BTreeMap::new(),
            config_cache: false,
        }
    }

    /// The default Laravel PHP plan (PHP 8.6, Nginx + PHP-FPM entrypoint).
    pub fn laravel_php(php_version: impl Into<String>) -> Self {
        Self::laravel_php_with(php_version, PhpServer::Fpm)
    }

    /// A Laravel PHP plan using the Octane/FrankenPHP base variant.
    pub fn laravel_php_octane(php_version: impl Into<String>) -> Self {
        Self::laravel_php_with(php_version, PhpServer::Octane)
    }

    /// A Laravel PHP plan with an explicit server mode.
    pub fn laravel_php_with(php_version: impl Into<String>, server: PhpServer) -> Self {
        Self {
            runtime: BuildRuntime::laravel_php_with(php_version, server),
            workdir: "/workspace".to_string(),
            binary: "php-entrypoint".to_string(),
            root_directory: None,
            port: 8080,
            build_commands: vec![
                "composer install --no-dev --no-interaction --prefer-dist --optimize-autoloader".to_string(),
                // Gate each Node step independently: install only with a
                // lockfile, build only when package.json declares a build script.
                "if [ -f package.json ]; then if [ -f package-lock.json ]; then npm ci; fi; if node -e \"const s=require('./package.json').scripts||{}; process.exit(s.build ? 0 : 1)\"; then npm run build; fi; fi".to_string(),
            ],
            cargo_cache: false,
            composer_cache: true,
            go_cache: false,
            npm_cache: true,
            build_secrets: vec!["composer_auth".to_string(), "npm_token".to_string()],
            build_env: BTreeMap::new(),
            config_cache: false,
        }
    }

    /// The default Laravel Go plan (Go 1.27, single binary `app`).
    pub fn laravel_go() -> Self {
        Self {
            runtime: BuildRuntime::laravel_go(),
            workdir: "/workspace".to_string(),
            binary: "app".to_string(),
            root_directory: None,
            port: 8080,
            build_commands: vec![
                "if [ -f package.json ]; then if [ -f package-lock.json ]; then npm ci; fi; if node -e \"const s=require('./package.json').scripts||{}; process.exit(s.build ? 0 : 1)\"; then npm run build; fi; fi".to_string(),
                "CGO_ENABLED=0 go build -o app .".to_string(),
            ],
            cargo_cache: false,
            composer_cache: false,
            go_cache: true,
            npm_cache: true,
            build_secrets: vec!["npm_token".to_string()],
            build_env: BTreeMap::new(),
            config_cache: false,
        }
    }

    /// Select the default plan for a runtime identifier.
    pub fn for_runtime(runtime: crate::RuntimeKind, binary: impl Into<String>) -> Self {
        match runtime {
            crate::RuntimeKind::LaravelRust => Self::laravel_rust(binary),
            crate::RuntimeKind::LaravelPhp => Self::laravel_php("8.6"),
            crate::RuntimeKind::LaravelGo => Self::laravel_go(),
        }
    }

    pub fn binary_path(&self) -> String {
        match &self.runtime {
            BuildRuntime::LaravelRust { .. } => {
                format!("{}/target/release/{}", self.workdir, self.binary)
            }
            BuildRuntime::LaravelPhp { .. } | BuildRuntime::LaravelGo { .. } => self.install_path(),
        }
    }

    /// Where the generated image installs the binary.
    pub fn install_path(&self) -> String {
        format!("/usr/local/bin/{}", self.binary)
    }

    /// The default command run once before the new image takes traffic.
    pub fn deploy_command(&self) -> String {
        match &self.runtime {
            BuildRuntime::LaravelRust { .. } | BuildRuntime::LaravelGo { .. } => {
                format!("{} migrate --force", self.install_path())
            }
            BuildRuntime::LaravelPhp { .. } => "php artisan migrate --force".to_string(),
        }
    }

    /// The default container entrypoint.
    pub fn start_command(&self) -> String {
        match &self.runtime {
            BuildRuntime::LaravelRust { .. } => self.install_path(),
            BuildRuntime::LaravelPhp { .. } | BuildRuntime::LaravelGo { .. } => self.install_path(),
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
        BuildRuntime::LaravelGo { .. } => render_go_dockerfile(spec, base_image),
    }
}

fn render_rust_dockerfile(spec: &BuildSpec, base_image: &str) -> String {
    let mut dockerfile = String::new();

    dockerfile.push_str(&format!("FROM {base_image}\n"));
    dockerfile.push_str(&format!("WORKDIR {}\n", spec.workdir));
    dockerfile.push_str(&format!(
        "COPY {} {}\n",
        spec.root_directory.as_deref().unwrap_or("."),
        spec.workdir
    ));

    let mut mounts = Vec::new();
    if spec.npm_cache {
        mounts.push("--mount=type=cache,target=/root/.npm".to_string());
    }
    if spec.cargo_cache {
        mounts.push("--mount=type=cache,target=/usr/local/cargo/registry".to_string());
        mounts.push("--mount=type=cache,target=/usr/local/cargo/git".to_string());
        // Laravel Rust apps point Cargo's `build-dir` at
        // `{cargo-cache-home}/build/laravel-rust` (CARGO_HOME is
        // /usr/local/cargo in the base image), so compiled dependencies live
        // here rather than in `/workspace/target`. Cache it too or every
        // source change recompiles the whole dependency graph.
        mounts.push("--mount=type=cache,target=/usr/local/cargo/build".to_string());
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

fn filtered_build_secrets(spec: &BuildSpec) -> Vec<&str> {
    spec.build_secrets
        .iter()
        .map(String::as_str)
        .filter(|id| {
            !id.is_empty()
                && id
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.'))
        })
        .collect()
}

fn push_secret_mounts(mounts: &mut Vec<String>, secrets: &[&str]) {
    for id in secrets {
        // `mode=0444` lets the non-root (uid 1000) base image read the mounted
        // secret; missing secrets are optional so public builds still work.
        mounts.push(format!("--mount=type=secret,id={id},required=false,mode=0444"));
    }
}

fn push_secret_scripts(script: &mut Vec<String>, secrets: &[&str]) {
    if secrets.contains(&"composer_auth") {
        script.push(
            "if [ -s /run/secrets/composer_auth ]; then export COMPOSER_AUTH=\"$(cat /run/secrets/composer_auth)\"; fi"
                .to_string(),
        );
    }
    if secrets.contains(&"npm_token") {
        // Authenticate against the repository's effective npm registry (the
        // base-image default is registry.npmjs.org) rather than hardcoding the
        // public registry, so private registries set via `.npmrc` work.
        script.push(
            "if [ -s /run/secrets/npm_token ]; then npm_registry=\"$(npm config get registry 2>/dev/null | head -n 1 || true)\"; npm_registry=\"${npm_registry#http://}\"; npm_registry=\"${npm_registry#https://}\"; npm_registry=\"${npm_registry%%/}\"; [ -n \"$npm_registry\" ] || npm_registry=\"registry.npmjs.org\"; printf '//%s/:_authToken=%s\\n' \"$npm_registry\" \"$(cat /run/secrets/npm_token)\" > /tmp/stratus-npmrc; export NPM_CONFIG_USERCONFIG=/tmp/stratus-npmrc; fi"
                .to_string(),
        );
    }
}

fn push_build_env_script(script: &mut Vec<String>, spec: &BuildSpec) {
    let build_env = non_secret_build_env(&spec.build_env);
    if build_env.is_empty() {
        return;
    }
    let entries = build_env
        .iter()
        .map(|(key, value)| format!("'{}'", shell_single_quote(&format!("{key}={}", dotenv_quote(value)))))
        .collect::<Vec<_>>()
        .join(" ");
    script.push(format!("printf '%s\\n' {entries} > {}/.env", spec.workdir));
}

fn render_php_dockerfile(spec: &BuildSpec, base_image: &str) -> String {
    let mut dockerfile = String::new();

    dockerfile.push_str(&format!("FROM {base_image}\n"));
    dockerfile.push_str(&format!("WORKDIR {}\n", spec.workdir));
    // The PHP base image runs as uid 1000, so COPY must chown the workspace;
    // a later `chown -R` as non-root would fail.
    dockerfile.push_str(&format!(
        "COPY --chown=1000:1000 {} {}\n",
        spec.root_directory.as_deref().unwrap_or("."),
        spec.workdir
    ));

    let mut mounts = Vec::new();
    if spec.composer_cache {
        mounts.push("--mount=type=cache,target=/root/.cache/composer".to_string());
    }
    if spec.npm_cache {
        mounts.push("--mount=type=cache,target=/root/.npm".to_string());
    }
    let secrets = filtered_build_secrets(spec);
    push_secret_mounts(&mut mounts, &secrets);

    let mut script = vec!["set -eu".to_string()];
    push_secret_scripts(&mut script, &secrets);
    push_build_env_script(&mut script, spec);
    let mut commands = spec.build_commands.join(" && ");
    if spec.config_cache {
        commands.push_str(" && php artisan optimize");
    }
    // Fail the layer even though cleanup steps follow the command chain;
    // `set -e` does not exit on a failed command inside an `&&` list.
    script.push(format!("{commands} || exit 1"));
    script.push(format!("rm -f {}/.env /tmp/stratus-npmrc", spec.workdir));
    script.push("mkdir -p storage bootstrap/cache".to_string());

    dockerfile.push_str("RUN");
    for mount in mounts {
        dockerfile.push_str(&format!(" \\\n    {mount}"));
    }
    dockerfile.push_str(&format!(" \\\n    {}\n", script.join("; \\\n    ")));

    dockerfile.push_str("ENV APP_ENV=production\n");
    dockerfile.push_str("ENV APP_DEBUG=false\n");
    dockerfile.push_str(&format!("ENV SERVER_PORT={}\n", spec.port));
    dockerfile.push_str("ENV HTTPS=on\n");
    let server = spec.runtime.php_server().unwrap_or(PhpServer::Fpm);
    dockerfile.push_str(&format!("ENV PHP_RUNTIME={}\n", server.as_str()));
    dockerfile.push_str(&format!(
        "# Config cache runs after runtime .env rendering: {}\n",
        if spec.config_cache { "build" } else { "runtime" }
    ));
    dockerfile.push_str(&format!(
        "ENV STRATUS_CONFIG_CACHE={}\n",
        if spec.config_cache { "build" } else { "runtime" }
    ));
    dockerfile.push_str("USER 1000:1000\n");
    dockerfile.push_str(&format!("EXPOSE {}\n", spec.port));
    dockerfile.push_str(&format!("CMD [\"{}\"]\n", spec.start_command()));

    dockerfile
}

fn render_go_dockerfile(spec: &BuildSpec, base_image: &str) -> String {
    let mut dockerfile = String::new();

    // Build stage: compile the Go binary and frontend assets as uid 1000 with
    // cache mounts and optional private npm auth. The runtime stage starts
    // fresh from the base image and copies only the binary and runtime dirs.
    dockerfile.push_str(&format!("FROM {base_image} AS build\n"));
    dockerfile.push_str(&format!("WORKDIR {}\n", spec.workdir));
    dockerfile.push_str(&format!(
        "COPY --chown=1000:1000 {} {}\n",
        spec.root_directory.as_deref().unwrap_or("."),
        spec.workdir
    ));

    let mut mounts = Vec::new();
    if spec.go_cache {
        mounts.push("--mount=type=cache,target=/go/pkg/mod,uid=1000,gid=1000".to_string());
        mounts.push("--mount=type=cache,target=/tmp/go-build,uid=1000,gid=1000".to_string());
    }
    if spec.npm_cache {
        mounts.push("--mount=type=cache,target=/home/app/.npm,uid=1000,gid=1000".to_string());
    }
    let secrets = filtered_build_secrets(spec);
    push_secret_mounts(&mut mounts, &secrets);

    let mut script = vec!["set -eu".to_string()];
    push_secret_scripts(&mut script, &secrets);
    push_build_env_script(&mut script, spec);
    let commands = spec.build_commands.join(" && ");
    // `set -e` does not exit on a failed command inside an `&&` list.
    script.push(format!("{commands} || exit 1"));
    script.push(format!("rm -f {}/.env /tmp/stratus-npmrc", spec.workdir));
    script.push(format!("mkdir -p {}/public {}/storage", spec.workdir, spec.workdir));

    dockerfile.push_str("RUN");
    for mount in mounts {
        dockerfile.push_str(&format!(" \\\n    {mount}"));
    }
    dockerfile.push_str(&format!(" \\\n    {}\n", script.join("; \\\n    ")));

    dockerfile.push_str(&format!("FROM {base_image} AS runtime\n"));
    dockerfile.push_str(&format!("WORKDIR {}\n", spec.workdir));
    dockerfile.push_str(&format!(
        "COPY --from=build --chown=1000:1000 {}/{} {}\n",
        spec.workdir,
        spec.binary,
        spec.install_path()
    ));
    dockerfile.push_str(&format!(
        "COPY --from=build --chown=1000:1000 {workdir}/public {workdir}/public\n",
        workdir = spec.workdir
    ));
    dockerfile.push_str(&format!(
        "COPY --from=build --chown=1000:1000 {workdir}/storage {workdir}/storage\n",
        workdir = spec.workdir
    ));
    dockerfile.push_str("ENV APP_ENV=production\n");
    dockerfile.push_str("ENV APP_DEBUG=false\n");
    dockerfile.push_str("ENV SERVER_HOST=0.0.0.0\n");
    dockerfile.push_str(&format!("ENV SERVER_PORT={}\n", spec.port));
    dockerfile.push_str(&format!("ENV APP_BASE_PATH={}\n", spec.workdir));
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

        assert_eq!(
            spec.runtime.base_image(),
            "ghcr.io/flakolefluk/stratus/rust:1.100-trixie"
        );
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

        assert!(dockerfile.contains("FROM ghcr.io/flakolefluk/stratus/rust:1.100-trixie"));
        assert!(dockerfile.contains("--mount=type=cache,target=/root/.npm"));
        assert!(dockerfile.contains("--mount=type=cache,target=/usr/local/cargo/build"));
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

        assert_eq!(
            spec.runtime.base_image(),
            "ghcr.io/flakolefluk/stratus/php:8.5-fpm-trixie"
        );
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
                "if [ -f package.json ]; then if [ -f package-lock.json ]; then npm ci; fi; if node -e \"const s=require('./package.json').scripts||{}; process.exit(s.build ? 0 : 1)\"; then npm run build; fi; fi"
            ]
        );
    }

    #[test]
    fn php_dockerfile_uses_composer_and_npm_cache_mounts() {
        let dockerfile = render_dockerfile(&BuildSpec::laravel_php("8.5"));

        assert!(dockerfile.starts_with("FROM ghcr.io/flakolefluk/stratus/php:8.5-fpm-trixie\n"));
        assert!(dockerfile.contains("--mount=type=cache,target=/root/.cache/composer"));
        assert!(dockerfile.contains("--mount=type=cache,target=/root/.npm"));
        assert!(!dockerfile.contains("target=/workspace/target"));
        assert!(dockerfile.contains("composer install --no-dev"));
        assert!(!dockerfile.contains("cargo build"));
        assert!(dockerfile.contains("if [ -f package.json ]; then if [ -f package-lock.json ]; then npm ci; fi; if node -e \"const s=require('./package.json').scripts||{}; process.exit(s.build ? 0 : 1)\"; then npm run build; fi; fi"));
        assert!(dockerfile.contains("ENV APP_ENV=production"));
        assert!(dockerfile.contains("ENV SERVER_PORT=8080"));
        assert!(dockerfile.contains("ENV HTTPS=on"));
        assert!(dockerfile.contains("COPY --chown=1000:1000 . /workspace"));
        assert!(!dockerfile.contains("chown -R 1000:1000 /workspace"));
        assert!(dockerfile.contains("USER 1000:1000"));
        assert!(dockerfile.contains("CMD [\"/usr/local/bin/php-entrypoint\"]"));
    }

    #[test]
    fn runtime_selection_dispatches_to_php_without_changing_rust() {
        let php = BuildSpec::for_runtime(crate::RuntimeKind::LaravelPhp, "ignored");
        let rust = BuildSpec::for_runtime(crate::RuntimeKind::LaravelRust, "siren");

        assert!(render_dockerfile(&php).contains("ghcr.io/flakolefluk/stratus/php:8.6-fpm-trixie"));
        assert_eq!(rust.binary, "siren");
        assert!(render_dockerfile(&rust).contains("cargo build --release"));
    }

    #[test]
    fn laravel_go_plan_has_the_expected_commands() {
        let spec = BuildSpec::laravel_go();

        assert_eq!(spec.runtime.base_image(), "ghcr.io/flakolefluk/stratus/go:1.27-trixie");
        assert_eq!(spec.binary, "app");
        assert_eq!(spec.binary_path(), "/usr/local/bin/app");
        assert_eq!(spec.deploy_command(), "/usr/local/bin/app migrate --force");
        assert_eq!(spec.start_command(), "/usr/local/bin/app");
        assert!(!spec.cargo_cache);
        assert!(!spec.composer_cache);
        assert!(spec.go_cache);
        assert!(spec.npm_cache);
        assert_eq!(spec.build_secrets, ["npm_token"]);
        assert_eq!(
            spec.build_commands,
            [
                "if [ -f package.json ]; then if [ -f package-lock.json ]; then npm ci; fi; if node -e \"const s=require('./package.json').scripts||{}; process.exit(s.build ? 0 : 1)\"; then npm run build; fi; fi",
                "CGO_ENABLED=0 go build -o app ."
            ]
        );
    }

    #[test]
    fn go_dockerfile_matches_snapshot() {
        assert_eq!(
            render_dockerfile(&BuildSpec::laravel_go()),
            include_str!("../tests/fixtures/go-dockerfile.txt")
        );
    }

    #[test]
    fn go_build_env_is_temporary_secret_filtered_and_snapshotted() {
        let mut spec = BuildSpec::laravel_go();
        spec.build_env = BTreeMap::from([
            ("VITE_APP_NAME".to_string(), "Probe O'Reilly".to_string()),
            ("APP_URL".to_string(), "https://go.example.test".to_string()),
            ("APP_KEY".to_string(), "base64:secret-key".to_string()),
            (
                "DATABASE_URL".to_string(),
                "postgres://user:pass@db:5432/app".to_string(),
            ),
            ("NPM_TOKEN".to_string(), "npm-secret-token".to_string()),
        ]);

        let dockerfile = render_dockerfile(&spec);

        assert_eq!(
            dockerfile,
            include_str!("../tests/fixtures/go-dockerfile-build-env.txt")
        );
        assert!(!dockerfile.contains("base64:secret-key"));
        assert!(!dockerfile.contains("postgres://user:pass@db:5432/app"));
        assert!(!dockerfile.contains("npm-secret-token"));
        assert!(!dockerfile.contains("COPY .env"));
        assert!(dockerfile.contains("VITE_APP_NAME=\"Probe O'\\''Reilly\""));
        let build = dockerfile.find("printf '%s\\n' 'APP_URL=").expect("build .env step");
        let commands = dockerfile.find("CGO_ENABLED=0 go build").expect("build commands");
        let cleanup = dockerfile.find("rm -f /workspace/.env").expect("build cleanup");
        let runtime = dockerfile
            .find("FROM ghcr.io/flakolefluk/stratus/go:1.27-trixie AS runtime")
            .expect("runtime stage");
        assert!(build < commands);
        assert!(commands < cleanup);
        assert!(cleanup < runtime);
    }

    #[test]
    fn go_dockerfile_is_multi_stage_with_caches_and_secrets() {
        let dockerfile = render_dockerfile(&BuildSpec::laravel_go());

        assert!(dockerfile.starts_with("FROM ghcr.io/flakolefluk/stratus/go:1.27-trixie AS build\n"));
        assert!(dockerfile.contains("FROM ghcr.io/flakolefluk/stratus/go:1.27-trixie AS runtime\n"));
        assert!(dockerfile.contains("COPY --chown=1000:1000 . /workspace"));
        assert!(dockerfile.contains("--mount=type=cache,target=/go/pkg/mod,uid=1000,gid=1000"));
        assert!(dockerfile.contains("--mount=type=cache,target=/tmp/go-build,uid=1000,gid=1000"));
        assert!(dockerfile.contains("--mount=type=cache,target=/home/app/.npm,uid=1000,gid=1000"));
        assert!(dockerfile.contains("--mount=type=secret,id=npm_token,required=false,mode=0444"));
        assert!(dockerfile.contains("npm config get registry"));
        assert!(!dockerfile.contains("cargo build"));
        assert!(dockerfile.contains("CGO_ENABLED=0 go build -o app ."));
        assert!(dockerfile.contains("COPY --from=build --chown=1000:1000 /workspace/app /usr/local/bin/app"));
        assert!(dockerfile.contains("COPY --from=build --chown=1000:1000 /workspace/public /workspace/public"));
        assert!(dockerfile.contains("COPY --from=build --chown=1000:1000 /workspace/storage /workspace/storage"));
        assert!(dockerfile.contains("ENV APP_ENV=production"));
        assert!(dockerfile.contains("ENV SERVER_HOST=0.0.0.0"));
        assert!(dockerfile.contains("ENV SERVER_PORT=8080"));
        assert!(dockerfile.contains("ENV APP_BASE_PATH=/workspace"));
        assert!(dockerfile.contains("USER 1000:1000"));
        assert!(dockerfile.contains("CMD [\"/usr/local/bin/app\"]"));
    }

    #[test]
    fn runtime_selection_dispatches_to_go_without_changing_rust() {
        let go = BuildSpec::for_runtime(crate::RuntimeKind::LaravelGo, "ignored");
        let dockerfile = render_dockerfile(&go);

        assert!(dockerfile.starts_with("FROM ghcr.io/flakolefluk/stratus/go:1.27-trixie AS build\n"));
        assert!(dockerfile.contains("--mount=type=cache,target=/go/pkg/mod"));
        assert!(!dockerfile.contains("cargo build"));
        assert!(dockerfile.contains("CGO_ENABLED=0 go build -o app ."));
        assert!(dockerfile.contains("ENV APP_ENV=production"));
        assert!(dockerfile.contains("ENV SERVER_HOST=0.0.0.0"));
        assert!(dockerfile.contains("ENV SERVER_PORT=8080"));
        assert!(dockerfile.contains("ENV APP_BASE_PATH=/workspace"));
        assert!(dockerfile.contains("USER 1000:1000"));
        assert!(dockerfile.contains("CMD [\"/usr/local/bin/app\"]"));
    }

    #[test]
    fn root_directory_selects_the_subdirectory_for_copy() {
        assert_eq!(normalize_root_directory("").unwrap(), None);
        assert_eq!(normalize_root_directory(" . ").unwrap(), None);
        assert_eq!(
            normalize_root_directory(" ./apps/shop/ ").unwrap(),
            Some("apps/shop".to_string())
        );

        let mut php = BuildSpec::laravel_php("8.5");
        php.root_directory = normalize_root_directory("apps/shop").unwrap();
        let dockerfile = render_dockerfile(&php);
        assert!(dockerfile.contains("COPY --chown=1000:1000 apps/shop /workspace"));
        assert!(dockerfile.contains("WORKDIR /workspace"));
        assert!(dockerfile.contains("rm -f /workspace/.env"));

        let mut rust = BuildSpec::laravel_rust("siren");
        rust.root_directory = normalize_root_directory("apps/api").unwrap();
        let dockerfile = render_dockerfile(&rust);
        assert!(dockerfile.contains("COPY apps/api /workspace"));
        assert!(dockerfile.contains("cp /workspace/target/release/siren"));
    }

    #[test]
    fn invalid_root_directory_is_rejected() {
        for raw in [
            "/apps/shop",
            "../apps",
            "apps/../shop",
            "apps\\shop",
            "apps/shop;rm",
            "apps/\nshop",
        ] {
            assert!(
                normalize_root_directory(raw).is_err(),
                "expected `{raw}` to be rejected"
            );
        }
        assert!(normalize_root_directory(&"a".repeat(256)).is_err());
    }

    #[test]
    fn php_image_matrix_uses_the_supported_php_versions() {
        for version in ["8.5", "8.6"] {
            let spec = BuildSpec::laravel_php(version);
            let expected = format!("ghcr.io/flakolefluk/stratus/php:{version}-fpm-trixie");

            assert_eq!(spec.runtime.base_image(), expected);
            assert!(render_dockerfile(&spec).starts_with(&format!("FROM {expected}\n")));
        }
    }

    #[test]
    fn php_dockerfile_matches_snapshot() {
        assert_eq!(
            render_dockerfile(&BuildSpec::laravel_php("8.5")),
            include_str!("../tests/fixtures/php-dockerfile.txt")
        );
    }

    #[test]
    fn php_octane_plan_selects_the_frankenphp_base_variant() {
        let spec = BuildSpec::laravel_php_octane("8.5");
        assert_eq!(
            spec.runtime.base_image(),
            "ghcr.io/flakolefluk/stratus/php:8.5-octane-trixie"
        );
        assert_eq!(spec.runtime.php_server(), Some(PhpServer::Octane));
        assert_eq!(spec.deploy_command(), "php artisan migrate --force");
        assert_eq!(spec.start_command(), "/usr/local/bin/php-entrypoint");
        assert_eq!(
            render_dockerfile(&spec),
            include_str!("../tests/fixtures/php-dockerfile-octane.txt")
        );
        assert!(render_dockerfile(&spec).contains("ENV PHP_RUNTIME=octane"));
        assert!(render_dockerfile(&BuildSpec::laravel_php("8.6")).contains("ENV PHP_RUNTIME=fpm"));
        assert_eq!(PhpServer::parse(" Octane "), Some(PhpServer::Octane));
        assert_eq!(PhpServer::parse("fpm"), Some(PhpServer::Fpm));
        assert_eq!(PhpServer::parse("swoole"), None);
    }

    #[test]
    fn php_plan_declares_buildkit_secrets_and_runtime_config_cache() {
        let spec = BuildSpec::laravel_php("8.5");
        assert_eq!(spec.build_secrets, ["composer_auth", "npm_token"]);
        assert!(!spec.config_cache);

        let dockerfile = render_dockerfile(&spec);
        assert!(dockerfile.contains("--mount=type=secret,id=composer_auth,required=false,mode=0444"));
        assert!(dockerfile.contains("--mount=type=secret,id=npm_token,required=false,mode=0444"));
        assert!(dockerfile.contains("npm config get registry"));
        assert!(dockerfile.contains("if [ -f package.json ]; then if [ -f package-lock.json ]; then npm ci; fi; if node -e \"const s=require('./package.json').scripts||{}; process.exit(s.build ? 0 : 1)\"; then npm run build; fi; fi || exit 1"));
        assert!(dockerfile.contains("printf '//%s/:_authToken=%s\\n'"));
        assert!(!dockerfile.contains("//registry.npmjs.org/:_authToken"));
        assert!(!dockerfile.contains("ARG "));
        assert!(dockerfile.contains("ENV STRATUS_CONFIG_CACHE=runtime"));
        assert!(!dockerfile.contains("php artisan optimize"));
        assert!(!dockerfile.contains("config:cache"));
    }

    #[test]
    fn php_build_env_is_temporary_secret_filtered_and_snapshotted() {
        let mut spec = BuildSpec::laravel_php("8.5");
        spec.build_env = BTreeMap::from([
            ("APP_NAME".to_string(), "Probe O'Reilly".to_string()),
            ("ASSET_URL".to_string(), "https://cdn.example.test".to_string()),
            ("APP_KEY".to_string(), "base64:secret-key".to_string()),
            (
                "DATABASE_URL".to_string(),
                "postgres://user:pass@db:5432/app".to_string(),
            ),
            ("STRIPE_SECRET".to_string(), "sk_live_secret".to_string()),
            ("NPM_TOKEN".to_string(), "npm-secret-token".to_string()),
            ("DB_PASSWORD".to_string(), "hunter2".to_string()),
            ("BAD-KEY".to_string(), "invalid-key".to_string()),
            ("NEWLINE".to_string(), "a\nb".to_string()),
        ]);

        let dockerfile = render_dockerfile(&spec);

        assert_eq!(
            dockerfile,
            include_str!("../tests/fixtures/php-dockerfile-build-env.txt")
        );
        assert!(!dockerfile.contains("base64:secret-key"));
        assert!(!dockerfile.contains("postgres://user:pass@db:5432/app"));
        assert!(!dockerfile.contains("sk_live_secret"));
        assert!(!dockerfile.contains("npm-secret-token"));
        assert!(!dockerfile.contains("hunter2"));
        assert!(!dockerfile.contains("BAD-KEY"));
        assert!(!dockerfile.contains("COPY .env"));

        let build = dockerfile.find("printf '%s\\n' 'APP_NAME=").expect("build .env step");
        assert!(dockerfile.contains("APP_NAME=\"Probe O'\\''Reilly\""));
        let commands = dockerfile.find("composer install").expect("build commands");
        let cleanup = dockerfile.find("rm -f /workspace/.env").expect("build cleanup");
        let env = dockerfile.find("\nENV APP_ENV=production").expect("runtime env");
        assert!(build < commands);
        assert!(commands < cleanup);
        assert!(cleanup < env);
    }

    #[test]
    fn non_secret_build_env_filters_runtime_secrets_and_credentials() {
        let variables = BTreeMap::from([
            ("APP_NAME".to_string(), "Siren".to_string()),
            ("APP_URL".to_string(), "https://siren.example.test".to_string()),
            ("DATABASE_URL".to_string(), "postgres://app:secret@db/siren".to_string()),
            ("REDIS_URL".to_string(), "redis://cache:6379".to_string()),
            ("APP_KEY".to_string(), "base64:abc".to_string()),
            ("GITHUB_TOKEN".to_string(), "ghp_abc".to_string()),
            ("AWS_ACCESS_KEY_ID".to_string(), "AKIA".to_string()),
            ("COMPOSER_AUTH".to_string(), "{}".to_string()),
            ("1BAD".to_string(), "x".to_string()),
            ("MULTILINE".to_string(), "a\nb".to_string()),
        ]);

        let filtered = non_secret_build_env(&variables);

        assert_eq!(
            filtered.keys().cloned().collect::<Vec<_>>(),
            ["APP_NAME", "APP_URL", "REDIS_URL"]
        );
        assert_eq!(filtered["APP_URL"], "https://siren.example.test");
        assert_eq!(filtered["REDIS_URL"], "redis://cache:6379");
    }

    #[test]
    fn php_config_cache_can_be_built_into_the_image() {
        let mut spec = BuildSpec::laravel_php("8.5");
        spec.config_cache = true;

        let dockerfile = render_dockerfile(&spec);

        assert!(dockerfile.contains("then npm run build; fi; fi && php artisan optimize"));
        assert!(dockerfile.contains("ENV STRATUS_CONFIG_CACHE=build"));
        assert!(dockerfile.contains("# Config cache runs after runtime .env rendering: build"));
    }

    #[test]
    fn php_custom_build_commands_override_the_defaults() {
        let mut spec = BuildSpec::laravel_php("8.5");
        spec.build_commands = vec!["composer install --no-scripts".to_string()];

        let dockerfile = render_dockerfile(&spec);

        assert!(dockerfile.contains("composer install --no-scripts || exit 1;"));
        assert!(!dockerfile.contains("npm ci"));
        assert!(dockerfile.contains("rm -f /workspace/.env /tmp/stratus-npmrc"));
    }

    #[test]
    fn rust_dockerfile_has_no_php_secret_mounts_or_build_env() {
        let mut spec = BuildSpec::laravel_rust("siren");
        spec.build_env = BTreeMap::from([("APP_NAME".to_string(), "ignored".to_string())]);

        let dockerfile = render_dockerfile(&spec);

        assert!(!dockerfile.contains("type=secret"));
        assert!(!dockerfile.contains("STRATUS_CONFIG_CACHE"));
        assert!(!dockerfile.contains(".env"));
        assert!(!dockerfile.contains("APP_NAME"));
    }
}
