#!/usr/bin/env python3
"""Offline checks for the Laravel PHP base image matrix (deploy/images/php).

Verifies the tag/label snapshot fixture against the runtime spec, Dockerfile,
CI workflow, local build script, and entrypoint syntax. No Docker daemon or
network access is required.
"""

import json
import pathlib
import re
import stat
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
IMAGE_DIR = ROOT / "deploy" / "images" / "php"
DOCKERFILE = IMAGE_DIR / "Dockerfile"
ENTRYPOINT = IMAGE_DIR / "php-entrypoint"
BUILD_SCRIPT = ROOT / "scripts" / "build-php-image.sh"
RUNTIME_SPEC = ROOT / "packages" / "runtime-specs" / "php-laravel.yaml"
WORKFLOW = ROOT / ".github" / "workflows" / "images.yml"
CI_LOCAL = ROOT / "scripts" / "ci-local.sh"
CI_WORKFLOW = ROOT / ".github" / "workflows" / "ci.yml"

EXPECTED_COMPILED_EXTENSIONS = {
    "bcmath",
    "exif",
    "gd",
    "intl",
    "pcntl",
    "pdo_mysql",
    "pdo_pgsql",
    "pgsql",
    "zip",
}


def check(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def executable(path: pathlib.Path) -> bool:
    return bool(path.stat().st_mode & stat.S_IXUSR)


def main() -> int:
    fixture = json.loads((IMAGE_DIR / "fixtures" / "expected-images.json").read_text())
    dockerfile = DOCKERFILE.read_text()
    spec = RUNTIME_SPEC.read_text()
    workflow = WORKFLOW.read_text()
    ci_local = CI_LOCAL.read_text()
    ci_workflow = CI_WORKFLOW.read_text()

    check(fixture["runtime"] == "php-laravel", "fixture runtime should be php-laravel")
    check(fixture["workdir"] == "/workspace", "fixture workdir")
    check(fixture["port"] == 8080, "fixture port")
    check(fixture["user"] == "1000:1000", "fixture user")
    check(fixture["entrypoint"] == "/usr/local/bin/php-entrypoint", "fixture entrypoint")

    # Runtime spec matches the snapshot.
    check('supported: ["8.5", "8.6"]' in spec, "runtime spec should list PHP 8.5/8.6")
    check('default: "8.6"' in spec, "runtime spec default PHP version")
    check('node: ["24", "26"]' in spec, "runtime spec should list Node 24/26 (26 default)")
    check("workdir: /workspace" in spec, "runtime spec workdir")
    check("port: 8080" in spec, "runtime spec port")
    check('user: "1000:1000"' in spec, "runtime spec user")
    check('base_image: "ghcr.io/flakolefluk/stratus/php:{php_version}-fpm-bookworm"' in spec, "runtime spec base image template")
    check('octane_base_image: "ghcr.io/flakolefluk/stratus/php:{php_version}-octane-bookworm"' in spec, "runtime spec octane base image template")
    check('base_image_manifest_key: "php-{php_version}-{server}"' in spec, "runtime spec base image manifest key")
    check("STRATUS_BASE_IMAGE_MANIFEST" in spec, "runtime spec documents base image manifest pin")
    check("env: PHP_RUNTIME" in spec, "runtime spec runtime toggle")
    check("OCTANE_WORKERS" in spec and "LARAVEL_CLOUD_OCTANE_WORKERS" in spec, "runtime spec octane worker overrides")
    check('command: "php artisan reverb:start"' in spec, "runtime spec Reverb command")
    check('default: "/usr/local/bin/php-entrypoint"' in spec, "runtime spec entrypoint")
    check("composer_auth" in spec and "npm_token" in spec, "runtime spec build secrets")
    check("config_cache: runtime" in spec, "runtime spec config cache decision")
    check('if [ -f package-lock.json ]; then npm ci; fi' in spec, "runtime spec gates npm ci on package-lock.json")
    check("s.build ? 0 : 1" in spec, "runtime spec gates npm run build on scripts.build")

    # Dockerfile matrix and build arguments.
    check("ARG NODE_VERSION=26" in dockerfile, "Dockerfile default NODE_VERSION")
    check(f"ARG PHP_VERSION={fixture['default_php_version']}" in dockerfile, "fixture default PHP matches Dockerfile")
    check(f"ARG NODE_VERSION={fixture['default_node_version']}" in dockerfile, "fixture default Node matches Dockerfile")
    check("FROM php:${PHP_VERSION}-fpm-bookworm" in dockerfile, "Dockerfile base FROM")
    check("docker.io/library/php:${PHP_VERSION}-fpm-bookworm" in dockerfile, "base image label")
    check('dev.stratus.runtime="php-laravel"' in dockerfile, "runtime label")
    check('dev.stratus.php.version="${PHP_VERSION}"' in dockerfile, "PHP version label")
    check('dev.stratus.node.version="${NODE_VERSION}"' in dockerfile, "Node version label")
    check('dev.stratus.user="1000:1000"' in dockerfile, "user label")
    check("org.opencontainers.image.licenses=" in dockerfile, "license label")
    check("org.opencontainers.image.source=" in dockerfile, "source label")
    check("ENV PHP_RUNTIME=fpm" in dockerfile, "FPM image defaults PHP_RUNTIME=fpm")

    # Octane/FrankenPHP base variant (Phase 7).
    octane_dockerfile = (IMAGE_DIR / "Dockerfile.octane").read_text()
    check("ARG PHP_VERSION=8.6" in octane_dockerfile, "Octane Dockerfile default PHP_VERSION")
    check("ARG PHP_VERSION=8.6" in dockerfile, "Dockerfile default PHP_VERSION")
    check("redis-6.4.0RC3" in dockerfile and "redis-6.4.0RC3" in octane_dockerfile, "Dockerfiles build phpredis on PHP 8.6")
    check("docker-php-ext-install mbstring" in dockerfile and "docker-php-ext-install mbstring" in octane_dockerfile, "Dockerfiles install mbstring when PHP 8.6 omits it")
    check("libonig-dev" in dockerfile and "libonig-dev" in octane_dockerfile, "Dockerfiles install oniguruma for mbstring on PHP 8.6")
    check("FROM dunglas/frankenphp:1-php${PHP_VERSION}-bookworm" in octane_dockerfile, "octane Dockerfile base FROM")
    check("docker.io/dunglas/frankenphp:1-php${PHP_VERSION}-bookworm" in octane_dockerfile, "octane base image label")
    check('dev.stratus.php.server="octane"' in octane_dockerfile, "octane server label")
    check("install-php-extensions" in octane_dockerfile, "octane installs PHP extensions")
    check("COPY php-entrypoint /usr/local/bin/php-entrypoint" in octane_dockerfile, "octane entrypoint copy")
    check("USER 1000:1000" in octane_dockerfile, "octane user")
    check("EXPOSE 8080" in octane_dockerfile, "octane expose")
    check("STOPSIGNAL SIGTERM" in octane_dockerfile, "octane stop signal")
    check("ENV PHP_RUNTIME=octane" in octane_dockerfile, "octane image defaults PHP_RUNTIME=octane")
    check("ENV OCTANE_SERVER=frankenphp" in octane_dockerfile, "octane default server")

    # Packages and toolchain.
    check("nginx" in dockerfile, "Dockerfile installs nginx")
    check("setup_${NODE_VERSION}.x" in dockerfile, "Dockerfile installs Node from version arg")
    check("COPY --from=composer:2 /usr/bin/composer /usr/local/bin/composer" in dockerfile, "Dockerfile installs Composer 2")
    check("default-mysql-client" in dockerfile, "MySQL client tools")
    check("postgresql-client" in dockerfile, "Postgres client tools")

    # Extensions: only non-default ones are compiled, plus pecl redis; the
    # build-time php -r check must cover every fixture extension.
    compiled_block = re.search(r'docker-php-ext-install -j"\$\(nproc\)"(.*?);', dockerfile, re.S)
    check(compiled_block is not None, "docker-php-ext-install block not found")
    compiled = {word for word in compiled_block.group(1).split() if word != "\\"}
    check(compiled == EXPECTED_COMPILED_EXTENSIONS, f"compiled extensions changed: {sorted(compiled)}")
    check("pecl install redis" in dockerfile, "redis pecl install")
    check("docker-php-ext-enable redis" in dockerfile, "redis extension enable")
    required_block = re.search(r'php -r \'foreach \(\[(.*?)\] as \$e\)', dockerfile, re.S)
    check(required_block is not None, "build-time extension check not found")
    required = set(re.findall(r'"([^"]+)"', required_block.group(1)))
    check(required == set(fixture["extensions"]), f"extension check mismatch: {sorted(required ^ set(fixture['extensions']))}")

    # User, workspace, config files, and entrypoint.
    check("groupadd --gid 1000 app" in dockerfile, "app group uid 1000")
    check("useradd --uid 1000 --gid 1000" in dockerfile, "app user uid 1000")
    check("chown -R 1000:1000 /workspace" in dockerfile, "workspace ownership")
    check("mkdir -p /workspace/storage /workspace/bootstrap/cache" in dockerfile, "writable Laravel dirs")
    check("COPY nginx.conf /etc/nginx/nginx.conf" in dockerfile, "nginx config copy")
    check("COPY php-fpm.conf /usr/local/etc/php-fpm.d/zz-stratus.conf" in dockerfile, "php-fpm config copy")
    check("COPY php.ini /usr/local/etc/php/conf.d/zz-stratus.ini" in dockerfile, "php.ini copy")
    check("COPY php-entrypoint /usr/local/bin/php-entrypoint" in dockerfile, "entrypoint copy")
    check("chmod 0755 /usr/local/bin/php-entrypoint" in dockerfile, "entrypoint mode")
    check("WORKDIR /workspace" in dockerfile, "Dockerfile WORKDIR")
    check("USER 1000:1000" in dockerfile, "Dockerfile USER")
    check("EXPOSE 8080" in dockerfile, "Dockerfile EXPOSE")
    check('CMD ["/usr/local/bin/php-entrypoint"]' in dockerfile, "Dockerfile CMD")

    # Phase 3 runtime entrypoint behavior contracts.
    entrypoint_src = ENTRYPOINT.read_text()
    check('WORKDIR=/workspace' in entrypoint_src, "entrypoint workdir")
    check('ENV_FILE="$WORKDIR/.env"' in entrypoint_src, "entrypoint .env path")
    check("render_env" in entrypoint_src, "entrypoint renders .env")
    check("chmod 0600" in entrypoint_src, "entrypoint .env mode 0600")
    check('mv -f "$tmp" "$ENV_FILE"' in entrypoint_src, "entrypoint .env atomic replace")
    check('"STRATUS_CONFIG_CACHE"' in entrypoint_src, "entrypoint filters internal config-cache flag")
    check("_SERVICE_(HOST|PORT)" in entrypoint_src, "entrypoint filters Kubernetes service-link env")
    check("[ \"${STRATUS_CONFIG_CACHE:-}\" = \"runtime\" ]" in entrypoint_src, "entrypoint optimizes only for runtime config cache")
    check("php artisan optimize" in entrypoint_src, "entrypoint runs artisan optimize")
    check("PHP_FPM_MAX_CHILDREN" in entrypoint_src, "entrypoint worker override")
    check("/sys/fs/cgroup/memory.max" in entrypoint_src, "entrypoint reads cgroup v2 memory limit")
    check("/sys/fs/cgroup/memory/memory.limit_in_bytes" in entrypoint_src, "entrypoint reads cgroup v1 memory limit")
    check("memory / 30" in entrypoint_src, "entrypoint sizes workers from memory/30")
    check("storage/framework/sessions" in entrypoint_src, "entrypoint creates Laravel dirs")
    check("bootstrap/cache" in entrypoint_src, "entrypoint creates bootstrap cache dir")
    check('php-fpm -F -y "$RUNTIME_DIR/php-fpm.conf"' in entrypoint_src, "entrypoint runs php-fpm foreground with runtime config")
    check("nginx -g 'daemon off;'" in entrypoint_src, "entrypoint runs nginx foreground")
    check("STOPSIGNAL SIGTERM" in dockerfile, "Dockerfile overrides php-fpm STOPSIGNAL to SIGTERM")
    check("trap on_signal TERM INT QUIT" in entrypoint_src, "entrypoint traps TERM/INT/QUIT")
    check("kill -QUIT" in entrypoint_src, "entrypoint drains gracefully with SIGQUIT")
    check("STRATUS_PHP_SHUTDOWN_TIMEOUT" in entrypoint_src, "entrypoint drain timeout")
    check('tail -n 0 -F "$log_file"' in entrypoint_src, "entrypoint forwards laravel log fallback")
    check("storage/logs/laravel.log" in entrypoint_src, "entrypoint tails laravel.log")

    # Phase 7 Octane mode and worker sizing.
    check("PHP_RUNTIME" in entrypoint_src, "entrypoint reads PHP_RUNTIME")
    check("php_runtime_mode" in entrypoint_src, "entrypoint resolves runtime mode")
    check("php artisan octane:start" in entrypoint_src, "entrypoint starts Laravel Octane")
    check('--server="${OCTANE_SERVER:-frankenphp}"' in entrypoint_src, "entrypoint passes Octane server")
    check('--workers="$OCTANE_WORKERS_EFFECTIVE"' in entrypoint_src, "entrypoint passes Octane workers")
    check("OCTANE_WORKERS" in entrypoint_src, "entrypoint worker override")
    check("LARAVEL_CLOUD_OCTANE_WORKERS" in entrypoint_src, "entrypoint worker alias")
    check("render_octane_config" in entrypoint_src, "entrypoint computes Octane workers")
    check('"PHP_RUNTIME", "OCTANE_WORKERS", "LARAVEL_CLOUD_OCTANE_WORKERS"' in entrypoint_src, "entrypoint filters internal Octane knobs from .env")
    check('octane_pid' in entrypoint_src and 'reason="octane exited"' in entrypoint_src, "entrypoint supervises Octane")
    check("frankenphp binary missing" in entrypoint_src, "entrypoint octane check validates frankenphp")

    # Published tags match the fixture and the runtime spec template.
    for tag in fixture["tags"]:
        php_version = tag["php_version"]
        server = tag.get("server", "fpm")
        published = tag["published"]
        check(published.endswith(f":{php_version}-{server}-bookworm"), f"published tag format: {published}")
        spec_key = 'base_image: "' if server == "fpm" else 'octane_base_image: "'
        expected = spec.split(spec_key, 1)[1].split('"', 1)[0].replace("{php_version}", php_version)
        check(published == expected, f"runtime spec base image mismatch for {php_version}-{server}: {published} != {expected}")
        if server == "fpm":
            check(tag["base_image"].endswith(f"php:{php_version}-fpm-bookworm"), f"base image tag: {tag['base_image']}")
        else:
            check(
                tag["base_image"].endswith(f"frankenphp:1-php{php_version}-bookworm"),
                f"octane base image tag: {tag['base_image']}",
            )
        check(
            '"php_version": "8.5"' in workflow and '"php_version": "8.6"' in workflow,
            "workflow matrix missing PHP 8.5/8.6 entries",
        )
        check(
            f'"tag": "{php_version}-{server}-bookworm"' in workflow,
            f"workflow matrix missing tag {php_version}-{server}-bookworm",
        )
    check(f'"node_version": "{fixture["default_node_version"]}"' in workflow, "workflow matrix missing default Node")

    # Workflow wiring: paths, buildx, SBOM, secret scan.
    check('"deploy/images/**"' in workflow, "images workflow should trigger on deploy/images changes")
    check('"packages/runtime-specs/**"' in workflow, "images workflow should trigger on runtime spec changes")
    check("php-base:" in workflow, "php-base workflow job")
    check("changes:" in workflow and "has_php_base" in workflow, "workflow detects changed images")
    check("deploy/images/php" in workflow, "workflow builds deploy/images/php")
    check("--build-arg PHP_VERSION=" in workflow, "workflow passes PHP_VERSION")
    check("--build-arg NODE_VERSION=" in workflow, "workflow passes NODE_VERSION")
    check("scripts/sbom.py --check" in workflow, "workflow SBOM step")
    check("scripts/secret-scan.py" in workflow, "workflow secret scan step")

    # Local dev script, CI hooks, docs, and permissions.
    check(executable(BUILD_SCRIPT), "scripts/build-php-image.sh should be executable")
    check(executable(ENTRYPOINT), "deploy/images/php/php-entrypoint should be executable")
    subprocess.run(["bash", "-n", str(BUILD_SCRIPT)], check=True)
    subprocess.run(["sh", "-n", str(ENTRYPOINT)], check=True)
    check("test-php-image.py" in ci_local, "ci-local.sh should run test-php-image.py")
    check("test-php-image.py" in ci_workflow, "ci.yml should run test-php-image.py")
    check("build-php-image.sh" in ci_local, "ci-local.sh should syntax-check build-php-image.sh")
    build_script = BUILD_SCRIPT.read_text()
    check("--server" in build_script and "Dockerfile.octane" in build_script, "build script supports the Octane variant")

    readme = (IMAGE_DIR / "README.md").read_text()
    images_readme = (ROOT / "deploy" / "images" / "README.md").read_text()
    check("STRATUS_BUILD_BASE_IMAGE_PHP" in readme, "image README documents PHP base image override")
    check("scripts/build-php-image.sh" in readme, "image README documents local build script")
    check("php-entrypoint" in readme and "Phase 3" in readme, "image README documents Phase 3 entrypoint")
    check("PHP_FPM_MAX_CHILDREN" in readme, "image README documents worker override")
    check("STRATUS_CONFIG_CACHE" in readme, "image README documents config cache")
    check("STRATUS_PHP_FORWARD_LOGS" in readme, "image README documents log forwarding")
    check("Dockerfile.octane" in readme and "PHP_RUNTIME" in readme, "image README documents Octane variant")
    check("OCTANE_WORKERS" in readme and "LARAVEL_CLOUD_OCTANE_WORKERS" in readme, "image README documents Octane workers")
    check("8.5-fpm-bookworm" in images_readme and "8.6-fpm-bookworm" in images_readme, "deploy/images README matrix")
    check("8.5-octane-bookworm" in images_readme, "deploy/images README documents Octane matrix")
    check("deploy/images/php" in images_readme, "deploy/images README points at php image")

    # Phase 5 deploy-lifecycle fixture app snapshot.
    app_dir = IMAGE_DIR / "fixtures" / "laravel-app"
    composer = json.loads((app_dir / "composer.json").read_text())
    artisan = (app_dir / "artisan").read_text()
    front = (app_dir / "public" / "index.php").read_text()
    check(executable(app_dir / "artisan"), "fixture artisan should be executable")
    check(composer["require"]["php"] == "^8.5", "fixture composer requires PHP 8.5")
    check(composer["name"] == "stratus/php-laravel-fixture", "fixture composer name")
    check("fixture optimize ok" in artisan, "fixture artisan supports optimize")
    check("fixture migrate ok" in artisan, "fixture artisan supports migrate")
    check("DB_HOST" in artisan and "DB_DATABASE" in artisan, "fixture migrate reads DB_* aliases")
    check("CREATE TABLE IF NOT EXISTS stratus_fixture_migrations" in artisan, "fixture migrate is idempotent")
    check("schedule:list" in artisan, "fixture artisan supports schedule:list")
    check("schedule:run" in artisan and "fixture schedule:run ok" in artisan, "fixture artisan supports schedule:run")
    check(
        "queue:work" in artisan and "fixture queue:work ok" in artisan,
        "fixture artisan supports queue:work",
    )
    check("stratus_fixture_jobs" in artisan, "fixture queue worker records processed jobs")
    check("octane:start" in artisan and "fixture octane:start" in artisan, "fixture artisan supports octane:start")
    check("pcntl_exec" in artisan, "fixture octane server execs php -S")
    check("reverb:start" in artisan and "fixture reverb:start listening" in artisan, "fixture artisan supports reverb:start")
    check("pusher:connection_established" in artisan, "fixture reverb server speaks the Pusher handshake")
    check("pusher_internal:subscription_succeeded" in artisan, "fixture reverb server acknowledges channel subscriptions")
    check("batch_events" in artisan and "fixture reverb:start published" in artisan, "fixture reverb server publishes and fans out Pusher events")
    check("pusher:ping" in artisan and "pusher:pong" in artisan, "fixture reverb server answers Pusher pings")
    check("$path === '/up'" in front, "fixture exposes /up")
    check("$path === '/env'" in front, "fixture exposes /env")
    check("$path === '/log'" in front, "fixture exposes /log")
    check("storage/logs/laravel.log" in front, "fixture writes the Laravel log path")
    check("bootstrap/cache/config.php" in front, "fixture reports runtime config cache")
    check("db_aliases" in front and "redis_aliases" in front, "fixture reports resource env aliases")
    check("REDIS_CACHE_DB" in front and "REDIS_DB" in front, "fixture checks redis aliases")
    check("reverb_aliases" in front and "reverb_configured" in front, "fixture reports reverb env aliases")
    check("PUSHER_HOST" in front and "REVERB_HOST" in front, "fixture checks reverb/pusher aliases")
    check("env_file_mode" in front and "env_file_owner" in front, "fixture reports rendered .env metadata")
    check("php_runtime" in front and "octane_workers" in front, "fixture reports PHP runtime mode and Octane workers")
    check(not (app_dir / "package.json").exists(), "fixture laravel-app stays Composer-only (no package.json)")

    # Lockfile-less Node fixture: package.json defines scripts.build but no lockfile.
    no_lock_dir = IMAGE_DIR / "fixtures" / "node-no-lock"
    no_lock_composer = json.loads((no_lock_dir / "composer.json").read_text())
    check(no_lock_composer["name"] == "stratus/php-node-no-lock-fixture", "node-no-lock fixture composer name")
    check(executable(no_lock_dir / "artisan"), "node-no-lock fixture artisan should be executable")
    check((no_lock_dir / "public" / "index.php").is_file(), "node-no-lock fixture exposes public/index.php")
    no_lock_package = json.loads((no_lock_dir / "package.json").read_text())
    check("build" in no_lock_package["scripts"], "node-no-lock fixture defines a build script")
    for lock in ("package-lock.json", "pnpm-lock.yaml", "yarn.lock"):
        check(not (no_lock_dir / lock).exists(), f"node-no-lock fixture should omit {lock}")

    # Monorepo root-directory fixture (docs/37 §7 item 6).
    monorepo_dir = IMAGE_DIR / "fixtures" / "monorepo" / "apps" / "shop"
    monorepo_composer = json.loads((monorepo_dir / "composer.json").read_text())
    check(monorepo_composer["name"] == "stratus/php-laravel-fixture", "monorepo fixture composer name")
    check(executable(monorepo_dir / "artisan"), "monorepo fixture artisan should be executable")
    check((monorepo_dir / "public" / "index.php").is_file(), "monorepo fixture exposes public/index.php")
    check(not (IMAGE_DIR / "fixtures" / "monorepo" / "composer.json").exists(), "monorepo fixture has no root composer.json")

    # Negative doctor fixtures (docs/37 §7 item 8): each manifest keeps the
    # incompatible requirement it is meant to trigger in the PHP doctor.
    negative_dir = IMAGE_DIR / "fixtures" / "negative"
    unsupported_dir = negative_dir / "unsupported-app"
    unsupported = json.loads((unsupported_dir / "composer.json").read_text())
    check(unsupported["name"] == "stratus/php-negative-unsupported", "unsupported fixture composer name")
    check(unsupported["require"]["php"] == "^8.2", "unsupported fixture requires legacy PHP")
    check(unsupported["require"]["ext-imagick"] == "*", "unsupported fixture requires a missing extension")
    check(unsupported["require"]["ext-mbstring"] == "*", "unsupported fixture requires a base extension")
    check(not (unsupported_dir / "composer.lock").exists(), "unsupported fixture should omit composer.lock")
    incomplete_dir = negative_dir / "incomplete-app"
    incomplete = json.loads((incomplete_dir / "composer.json").read_text())
    check(incomplete["name"] == "stratus/php-negative-incomplete", "incomplete fixture composer name")
    check(incomplete["require"]["php"] == "^8.5", "incomplete fixture requires supported PHP")
    check("ext-" not in json.dumps(incomplete["require"]), "incomplete fixture should not require extra extensions")
    check(not (incomplete_dir / "composer.lock").exists(), "incomplete fixture should omit composer.lock")
    incomplete_package = json.loads((incomplete_dir / "package.json").read_text())
    check("vite" in incomplete_package["devDependencies"], "incomplete fixture package.json has a build dependency")
    for lock in ("package-lock.json", "pnpm-lock.yaml", "yarn.lock"):
        check(not (incomplete_dir / lock).exists(), f"incomplete fixture should omit {lock}")

    # Private Composer fixture (docs/37 §7 item 7): requires a package from a
    # token-protected Composer repository supplied via the composer_auth secret.
    private_dir = IMAGE_DIR / "fixtures" / "private-composer"
    private_composer = json.loads((private_dir / "composer.json").read_text())
    check(private_composer["name"] == "stratus/php-private-fixture", "private fixture composer name")
    check(private_composer["require"]["acme/private-lib"] == "^1.0", "private fixture requires the private package")
    check(
        private_composer["repositories"][0]["url"] == "http://host.docker.internal:8765",
        "private fixture points at the local private Composer repository",
    )
    check(private_composer["config"]["secure-http"] is False, "private fixture permits the local HTTP repository")
    check(executable(private_dir / "artisan"), "private fixture artisan should be executable")
    check((private_dir / "public" / "index.php").is_file(), "private fixture exposes public/index.php")

    # Private npm fixture: installs a scoped package from a token-protected
    # registry supplied via the npm_token secret and builds assets with it.
    npm_dir = IMAGE_DIR / "fixtures" / "private-npm"
    check(
        (npm_dir / ".npmrc").read_text().strip() == "registry=http://host.docker.internal:8766/",
        "private npm fixture points npm at the local token-protected registry",
    )
    npm_package = json.loads((npm_dir / "package.json").read_text())
    check(npm_package["dependencies"]["@acme/private-ui"] == "1.0.0", "private npm fixture requires the private package")
    check("build" in npm_package["scripts"], "private npm fixture defines a build script")
    npm_lock = json.loads((npm_dir / "package-lock.json").read_text())
    npm_entry = npm_lock["packages"]["node_modules/@acme/private-ui"]
    check(npm_entry["version"] == "1.0.0", "private npm lock pins the private package")
    check(
        npm_entry["resolved"] == "http://host.docker.internal:8766/@acme/private-ui/-/private-ui-1.0.0.tgz",
        "private npm lock resolves the token-protected tarball",
    )
    check(executable(npm_dir / "artisan"), "private npm fixture artisan should be executable")
    check((npm_dir / "public" / "index.php").is_file(), "private npm fixture exposes public/index.php")

    # Stock Laravel framework fixture (docs/37 §7 item 1): a real Laravel
    # skeleton built by Composer/npm with the default Laravel PHP build plan.
    stock_dir = IMAGE_DIR / "fixtures" / "stock-laravel"
    stock_composer = json.loads((stock_dir / "composer.json").read_text())
    check(stock_composer["name"] == "laravel/laravel", "stock fixture is the upstream Laravel skeleton")
    check(stock_composer["require"]["php"] == "^8.3", "stock fixture PHP constraint")
    check(stock_composer["require"]["laravel/framework"].startswith("^13"), "stock fixture requires Laravel 13")
    check(stock_composer["require"].get("laravel/octane", "").startswith("^2."), "stock fixture requires Laravel Octane")
    check(stock_composer["require"].get("laravel/horizon", "").startswith("^5."), "stock fixture requires Laravel Horizon")
    stock_lock = json.loads((stock_dir / "composer.lock").read_text())
    stock_framework = next(package for package in stock_lock["packages"] if package["name"] == "laravel/framework")
    check(stock_framework["version"].startswith("v13."), "stock fixture composer.lock pins Laravel 13")
    stock_octane = next(package for package in stock_lock["packages"] if package["name"] == "laravel/octane")
    check(stock_octane["version"].startswith("v2."), "stock fixture composer.lock pins Laravel Octane 2")
    stock_horizon = next(package for package in stock_lock["packages"] if package["name"] == "laravel/horizon")
    check(stock_horizon["version"].startswith("v5."), "stock fixture composer.lock pins Laravel Horizon 5")
    stock_horizon_config = (stock_dir / "config" / "horizon.php").read_text()
    check("'connection' => 'redis'" in stock_horizon_config, "stock fixture Horizon supervisor uses the redis queue")
    check(
        "HORIZON_MAX_PROCESSES" in stock_horizon_config and "'minProcesses' => 1" in stock_horizon_config,
        "stock fixture Horizon process count comes from HORIZON_MAX_PROCESSES with a floor of one",
    )
    check(
        "frankenphp" in (stock_dir / "config" / "octane.php").read_text()
        and "OCTANE_SERVER" in (stock_dir / "config" / "octane.php").read_text(),
        "stock fixture publishes the Octane config with FrankenPHP support",
    )
    check(
        (stock_dir / "public" / "frankenphp-worker.php").is_file(),
        "stock fixture exposes the FrankenPHP Octane worker",
    )
    stock_package = json.loads((stock_dir / "package.json").read_text())
    check("vite build" in stock_package["scripts"].get("build", ""), "stock fixture builds Vite assets")
    check((stock_dir / "package-lock.json").is_file(), "stock fixture commits package-lock.json for npm ci")
    check(executable(stock_dir / "artisan"), "stock fixture artisan should be executable")
    check("health: '/up'" in (stock_dir / "bootstrap" / "app.php").read_text(), "stock fixture keeps the Laravel /up route")
    stock_web = (stock_dir / "routes" / "web.php").read_text()
    check("'/fixture'" in stock_web and "fixture_events" in stock_web, "stock fixture exposes /fixture with DB state")
    stock_console = (stock_dir / "routes" / "console.php").read_text()
    check("fixture:event" in stock_console and "Schedule::command" in stock_console, "stock fixture schedules a real artisan task")
    check("fixture:queue" in stock_console, "stock fixture dispatches a queued job")
    check(
        "--count" in stock_console and "--sleep" in stock_console,
        "stock fixture queue command can dispatch a backlog of slow jobs",
    )
    check("fixture:fail" in stock_console and "FailFixtureEvent" in stock_console, "stock fixture dispatches a failing job")
    check("ShouldQueue" in (stock_dir / "app" / "Jobs" / "RecordFixtureEvent.php").read_text(), "stock fixture job is queued")
    stock_fail_job = (stock_dir / "app" / "Jobs" / "FailFixtureEvent.php").read_text()
    check(
        "ShouldQueue" in stock_fail_job and "fixture job failed on first attempt" in stock_fail_job,
        "stock fixture failing job is queued and fails once for retry tests",
    )
    check(
        "failed_jobs" in stock_web and "queue_connection" in stock_web and "Horizon::class" in stock_web,
        "stock fixture /fixture reports queue connection, failed jobs, and Horizon availability",
    )
    check(
        "fixture_events" in (stock_dir / "database" / "migrations" / "2026_12_17_000000_create_fixture_events_table.php").read_text(),
        "stock fixture migration creates fixture_events",
    )
    for excluded in (".env", "vendor", "node_modules", "database/database.sqlite", "bootstrap/cache/config.php"):
        check(not (stock_dir / excluded).exists(), f"stock fixture should not commit {excluded}")

    print(
        "ok: php base image matrix ({} tags, {} extensions) matches fixture, runtime spec, workflow, local path, Phase 3/7 entrypoint, Phase 5-7 fixture app, monorepo fixture, negative doctor fixtures, private Composer fixture, private npm fixture, and stock Laravel fixture".format(
            len(fixture["tags"]), len(fixture["extensions"])
        )
    )
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except AssertionError as error:
        print(f"FAIL: {error}", file=sys.stderr)
        sys.exit(1)
