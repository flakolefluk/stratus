# Laravel PHP runtime support — plan

> **Status: fresh-host acceptance on published v0.2.0 passed (loop 868, temporary
> Hetzner cpx32) with three findings to fix before v0.3 support: build-time
> `.env` values with spaces are unquoted; failed-jobs API exec fails on
> multi-container managed DB pods / `pods/exec` RBAC on Kubernetes 1.37;
> `helm --wait` blocks on the tenant `WaitForFirstConsumer` build-cache PVC.
> Still in development for v0.3 (second runtime). Owner enabled PHP
> development on 2026-12-16 ahead of the real-host Rust install (ADR-0011).
> Phase 0 (runtime abstraction) shipped in loop 780: `php-laravel.yaml`,
> `RuntimeKind`/`BuildRuntime::LaravelPhp` with a PHP Dockerfile seam,
> application create/update/import validation, Laravel detection, build-plan
> selection, doctor dispatch, and CLI/MCP/OpenAPI/dashboard runtime surfaces.
> Phase 1 (base image matrix) shipped in loop 782: `deploy/images/php` PHP
> 8.5/8.6 FPM + Nginx + Composer + Node 24/26 matrix (26 default) with labels/extension
> checks, `scripts/build-php-image.sh` local build/Zot/kind path,
> `STRATUS_BUILD_BASE_IMAGE_PHP`, workflow SBOM/scan steps, and fixture
> snapshot checks.
> **Base image OS (2026-12-20, loop 851):** current base image tags use
> Debian trixie (`...-fpm-trixie`, `...-octane-trixie`, and
> `rust:1.100-trixie`). Historical loop notes below keep the `-bookworm` tags
> that were current when those runs were recorded.
 Phase 2 (PHP Dockerfile/build plan) shipped in loop 783:
> Composer/npm commands, cache mounts, temporary non-secret build `.env`,
> optional BuildKit secrets (`composer_auth`, `npm_token`), runtime config-cache
> decision (`STRATUS_CONFIG_CACHE=runtime`, `STRATUS_PHP_CONFIG_CACHE=build`
> opt-in), `build-plan?environment=` hydration, and Dockerfile snapshots.
> Loop 812 gated the default Node steps on `package.json` so Composer-only
> Laravel apps build. Loop 813 made them script- and lockfile-aware: `npm ci`
> runs only when `package-lock.json` exists and `npm run build` only when
> `package.json` declares `scripts.build`; added the committed
> `fixtures/node-no-lock` fixture and verified Composer-only, lockfile-less,
> and stock Node/Vite fixtures live. Loop 814 added a deploy-time **422**
> preflight for missing `APP_KEY` (sharing the doctor's `missing_app_key`
> guidance and checking applied env + the environment Secret before
> enqueueing). Loop 815 extended both doctor and deploy preflight to
> organization/attached-resource `envFrom` secrets and pending staged env
> edits using the operator's Secret injection order.
> Phase 3 (runtime entrypoint/container) shipped in loop 784: real
> `php-entrypoint` renders `/workspace/.env` from runtime env (0600, uid 1000,
> atomic), prepares storage/bootstrap dirs, runs `php artisan optimize` only
> for `STRATUS_CONFIG_CACHE=runtime`, computes PHP-FPM workers from the
> container memory limit (`PHP_FPM_MAX_CHILDREN` override), supervises Nginx
> 8080 + PHP-FPM with log forwarding and graceful SIGTERM/SIGQUIT drain, and
> sets `STOPSIGNAL SIGTERM`.
> Phase 4 (deploy lifecycle wiring + PHP version setting + resource
> `DB_*`/`REDIS_*`/`REVERB_*` env aliases) shipped in loop 785:
> `PHP_VERSION` resolves `8.5`/`8.6` into the base image (unsupported values
> are 422 on build-plan/deploy), PHP environments default to `/up` with 10s
> initial delay / 5s period, the migrate default stays `php artisan migrate
> --force`, and managed/external Database/Cache secrets emit Laravel `DB_*`
> and `REDIS_*` aliases alongside `DATABASE_URL`/`REDIS_URL` (preview database
> branches sync aliases while preserving explicit overrides).
> Phase 5 (deploy lifecycle fixture, zero-downtime/rollback/wake) shipped in
> loop 786: committed Laravel-contract fixture app
> (`deploy/images/php/fixtures/laravel-app`, `artisan` migrate/optimize,
> `/up`/`/env`/`/log` front controller, snapshot checks), git-built and
> deployed through the control plane with the default `php artisan migrate
> --force`, `/up` probes, runtime `.env` with `DB_*`/`REDIS_*` aliases from
> external resources, config cache after `.env`, log forwarding, zero-downtime
> v1->v2 redeploy and rollback, and scale-to-zero wake; gateway now skips
> idle scale-down while a wake rollout is in flight.
> Phase 6 (queues/Horizon, scheduler, worker sizing) shipped in loop 787:
> PHP environments default to `php artisan schedule:run` and the dashboard/API
> run and list actions dispatch `php artisan schedule:run`/`schedule:list`;
> new queues default to `php artisan queue:work --queue=<name>` (explicit
> commands such as `php artisan horizon` still win), and queue worker pods
> inherit the environment CPU/memory sizing with a 90 s termination grace.
> Phase 7 (Octane/FrankenPHP mode + worker sizing/override) shipped in loop
> 788: `PHP_RUNTIME=fpm|octane` selects Nginx + PHP-FPM (default) or
> `php artisan octane:start --server=frankenphp --host=0.0.0.0 --port=8080
> --workers=<n>` on the `-octane-bookworm` FrankenPHP base variant
> (`deploy/images/php/Dockerfile.octane`); `OCTANE_WORKERS` (and the Laravel
> Cloud alias `LARAVEL_CLOUD_OCTANE_WORKERS`) overrides the default of one
> third of the FPM worker count; unsupported `PHP_RUNTIME`/worker values are
> 422 on build-plan/deploy. Phase 8 (per-runtime doctor rules + dashboard/CLI/
> MCP surfacing) shipped in loop 789: PHP doctor checks for `PHP_RUNTIME`/
> Octane worker validation, prebuilt deploy command, composer/package lockfiles,
> PHP requirement constraints, base-image extensions, Octane/Reverb packages,
> and queue-worker/schedule guidance with best-effort GitHub repository facts;
> doctor responses now include an effective `runtime` summary (version, server
> mode, Octane workers/source, schedule/queue/deploy defaults, health timings,
> worker sizing) shown on the dashboard environment page and CLI doctor and
> returned by MCP `environment_doctor`. Phase 9 (fixture E2E, previews,
> scale-to-zero/queue/scheduler live verification, docs/roadmap/support-matrix
> updates) shipped in loop 790: git-built fixture deploy with default migrate,
> queue worker + one-off job, scheduler run/list, preview PR branch database
> copy/refresh/drop with isolated branch build, scale-to-zero wake, and
> preview database branching now resolves resource/env-secret `DATABASE_URL`
> (explicit sealed env first, then `envFrom` priority). The follow-up
> deploy-time `schedule:list` wake capture shipped in loop 791: PHP deploys run
> `php artisan schedule:list` after rollout, parse UTC cron expressions
> (`stratus_domain::parse_schedule_list`) and store them on the Environment CR
> as `scheduleWakeTimes`; the operator wakes a sleeping scale-to-zero
> environment (`replicas: 0`) when a captured expression is due, and doctor
> schedule guidance notes the capture plus the `onOneServer()` caveat. Wake
> time observability shipped in loop 792: environment status returns the
> captured `schedule_wake_times` and `schedule_wake_count` (OpenAPI + Rust
> client), the dashboard Scaling and scheduler section lists them, and CLI
> `env-status` prints `scheduled wakes: ...` (or `none`). Loop 793 added the
> next scheduled wake timestamp: `stratus_domain::next_cron_occurrence` +
> `format_utc` compute the earliest next UTC wake across captured expressions,
> exposed as `schedule_next_wake_at` in environment status/OpenAPI/Rust
> client, dashboard, and CLI `env-status`; MCP returns it through the API.**
> Loop 794 wired managed Reverb into the PHP fixture: control-plane Reverb
> attachment runs `php artisan reverb:start` for `php-laravel` (Rust keeps the
> app binary), the fixture renders `REVERB_*`/`PUSHER_*`/`VITE_REVERB_*` in its
> `.env` and reports them on `/env`, and `artisan reverb:start` serves the
> Pusher WebSocket handshake so gateway WebSocket routing is verified end to
> end. Loop 795 extended the fixture server to concurrent WebSocket + HTTP
> handling with channel subscriptions, ping/pong, and Pusher HTTP publish
> (`POST /apps/<id>/events` / `/batch_events`) so gateway fan-out across two
> Reverb replicas delivers events to subscribed WebSocket clients. Loop 796
> added monorepo `root_directory` support and a committed subdirectory fixture.
> Loop 797 added committed negative doctor fixtures
> (`fixtures/negative/unsupported-app`, `fixtures/negative/incomplete-app`)
> with Rust and Python snapshot checks, actionable fix wording on the PHP
> blocker/warning messages, and live API/CLI/MCP verification of the negative
> checks (including repository facts through a local GitHub stub). Loop 800
> added the committed stock Laravel 13 fixture
> (`deploy/images/php/fixtures/stock-laravel`) and verified it live: in-cluster
> build, default migrate, `/up`/`/`/`/fixture`, queue job, scheduler capture and
> CronJob, zero-downtime v1->v2 redeploy, and rollback; the operator now defers
> the scheduler CronJob until a deployed image exists. Loop 801 added Laravel
> Octane to the stock fixture (`laravel/octane` ^2.28, published
> `config/octane.php` and `public/frankenphp-worker.php`) and verified
> `PHP_RUNTIME=octane` live on kind with the Octane/FrankenPHP base image:
> default 5 and `OCTANE_WORKERS=7` workers, `/up` + `/` + `/fixture`, 250/250
> zero-downtime `/up` samples across redeploy, and a 12.12s scale-to-zero wake.
> Loop 803 added Laravel Horizon to the stock fixture (`laravel/horizon` ^5.52,
> published `config/horizon.php`) and verified the Horizon worker deployment,
> job processing, failed-job list/retry, and queue autoscaling live against
> external Valkey; Stratus now resolves queue/failed-job URLs from attached
> resource secrets and understands Laravel PHP's prefixed Redis queue keys.
> Loop 805 verified the same Horizon path against a bundled operator-managed
> `Cache` with secret `REDIS_URL`/`REDIS_*` aliases and fixed failed-job pod
> host FQDN matching for managed resources. Loop 808 promoted **PHP 8.6 to the
> default**: both base-image variants were built and pushed to Zot
> (`8.6-fpm-bookworm`, `8.6-octane-bookworm`; PHP 8.6 images dropped PEAR/PECL
> and omit `mbstring`, so the Dockerfiles install `libonig-dev` + `mbstring`
> and build `phpredis` 6.4.0RC3 from source when `pecl` is absent), the
> runtime spec / control-plane / domain defaults moved to `8.6`, and the
> committed `stock-laravel` fixture passed live on PHP 8.6.0 (ZTS): build from
> Git, default migrate, `/up` HTTP+HTTPS 200, `/fixture` Laravel 13.48 /
> `php: 8.6.0` / `db_ok` / migrations 4 / scheduler events / config cache /
> writable storage, and cleanup. The deploy wait now ignores a stale
> `ProgressDeadlineExceeded` condition from an earlier failed rollout (unit
> test), so retrying a deployment no longer reports `health_failed` while the
> new rollout succeeds. Loop 809 verified the Octane fixture on that 8.6
> default: deployment 353 on `stratus/php:8.6-octane-bookworm` served PHP 8.6.0
> (ZTS) with `mbstring`/`redis`, 5 memory-derived workers, `/up` HTTP+HTTPS
> 200, `/fixture` db_ok/migrations 4, and a 12s scale-to-zero wake. Loop 810
> rebuilt/imported the dev gateway image with the loop-786 `waking` fix and
> proved `sleepTimeoutSeconds: 5` scale-to-zero wake on both Octane and FPM
> (12-13s). Loop 811 fixed the doctor `prebuilt_deploy_command` warning to
> resolve image provenance from the matching deployment digest, so git-built
> environments no longer warn and the runtime summary shows the effective
> default deploy command.
> v0.1 remains Laravel Rust only
> (`docs/05-dogfood-siren.md`, `docs/30-support-matrix.md`) and its launch
> checklist is unchanged. Nothing here changes the v0.1 scope or acceptance
> checklist.
>
> This document is the implementation contract for adding **Laravel PHP** on
> the same control plane, API, operator, gateway, CLI, and MCP surfaces. It
> builds on the PHP/Laravel compatibility contract already written in
> `docs/00-laravel-cloud-teardown.md`, `docs/02-deploying-to-your-own-cloud.md`,
> and `docs/04-service-by-service-clone.md`.

## 1. Goal and scope

**Goal:** deploy a standard Laravel PHP application (Laravel 12/13 on PHP
8.5 and 8.6; optional legacy 8.3/8.4 only for apps pinned there) from Git with
the same Stratus experience as Laravel Rust:

- zero-downtime deploy, rollback, previews, scale-to-zero, autoscaling;
- managed Postgres/MySQL/Valkey/queues/buckets/Reverb and their injected env;
- `php artisan migrate --force` pre-rollout, queue workers, scheduler, Octane,
  Horizon and Reverb support;
- dashboard/API/CLI/MCP/doctor surfaces that name the runtime instead of
  assuming Laravel Rust.

**Compatibility contract:** L0 (no changes) and L1 (env/config only) must work
for stock Laravel apps; L2 changes (S3 disk for uploads, Octane/Reverb
packages, custom `/up`, trusted proxies) are documented; L3 (SQLite in
production, persistent local disk, host daemons, unsupported extensions) fails
loudly with a clear fix. This is the same contract as `docs/02`.

**First scope:** Laravel PHP on the stock **Nginx + PHP-FPM** model. Octane
(FrankenPHP/Caddy), Horizon, and other PHP frameworks (Symfony, plain PHP) are
phases in the same runtime, not a second runtime. Laravel Rust stays untouched
and supported.

**Non-goals for this plan:** PHP shared-hosting emulation, running PHP code on
the control plane, a generic Docker/Compose builder, or changing the
agent-first/security model. Builds and tenant commands still run only inside
isolated Kubernetes Jobs (ADR-0003).

## 2. Current state — what is hardcoded today

Runtime support is not yet a data-driven engine; Laravel Rust assumptions live
in several places:

| Area | Current code | PHP gap |
|---|---|---|
| Domain build contract | `crates/domain/src/build.rs`: `BuildRuntime::LaravelRust`, `BuildSpec::laravel_rust(binary)`, `render_dockerfile` copies `target/release/{binary}` to `/usr/local/bin` | Needs a PHP build runtime/spec and a PHP Dockerfile renderer without forking the control plane |
| Build planning | `apps/control-plane/src/services/build.rs` always calls `BuildSpec::laravel_rust(binary)` | Select runtime from the application; base image by PHP version; composer/npm caches and build secrets |
| Detection | `services/github.rs` maps `composer.json` → `("php", false)`; `Cargo.toml` → `("laravel-rust", true)` | Detect `composer.json` + Laravel framework; return a supported PHP runtime |
| Runtime spec | `packages/runtime-specs/laravel-rust.yaml` documents the contract but is not loaded as an executable spec | Add `packages/runtime-specs/php-laravel.yaml` and make runtime selection/doctor/build consult the same fields (or keep YAML as generated reference and enforce tests) |
| Doctor | `services/doctor.rs` contains Laravel Rust/APP_KEY/queue rules; `docs/30` says "Rust doctor rules today" | Per-runtime rule sets for PHP (extensions, composer.lock, SQLite, disk, cache/session drivers, queues, Octane/Reverb, etc.) |
| Resource env injection | Operator injects `DATABASE_URL` / `REDIS_URL` secrets (`services/operator/src/resources.rs`); `services/env_file.rs` only imports/exports `.env` for the dashboard | PHP expects `DB_*` and `REDIS_HOST/PORT/PASSWORD`, plus a runtime `.env` rendered from injected env (never baked secrets) |
| Base images | `deploy/images/` has `rust/` and `local/` only; `BuildSpec` points at `ghcr.io/flakolefluk/stratus/rust:1.100-bookworm` | Add multi-arch `deploy/images/php` matrix (PHP 8.5 + 8.6 primary) with Nginx, PHP-FPM, Composer, Node, and extensions |
| Scheduler/commands | `http/handlers/commands.rs` reads an optional `schedulerCommand` but the build/runtime spec is Rust-shaped; queue command is runtime-spec text | PHP `schedule:run` / `schedule:work` + `schedule:list` introspection; `queue:work` / Horizon; runtime-aware default commands |
| Application/UI/API | `runtime` is a free string defaulting to `laravel-rust`; export/import, OpenAPI, CLI/MCP docs assume Rust runtime | Add `php-laravel` (or `php`) to runtime values, validation, docs, and generated clients; keep unknown values rejected or clearly unsupported |
| Dev harness | Local install loads Rust/control/gateway binaries and local base image paths | Load/build the PHP base image into the dev Zot registry/kind, or document the dev-only override (`STRATUS_BUILD_BASE_IMAGE` equivalent) |

## 3. Runtime spec: `packages/runtime-specs/php-laravel.yaml`

The spec should be the single place for runtime defaults, with the control
plane and domain crate validated against it.

```yaml
name: php-laravel
language: php
status: v0.3

detect:
  files:
    - composer.json
  composer_requires:
    - laravel/framework
  framework: laravel-php

versions:
  php:
    supported: ["8.5", "8.6"]
    legacy: ["8.3", "8.4"]     # security-supported only; add for pinned apps
    default: "8.6"             # promoted loop 808 after stock Laravel 13 fixture passed
    source: composer.json config.platform.php / require.php / app setting
  node: ["24", "26"]

base_image: "ghcr.io/flakolefluk/stratus/php:{php_version}-fpm-trixie"
workdir: /workspace
port: 8080
user: "1000:1000"

build:
  default: |
    composer install --no-dev --no-interaction --prefer-dist --optimize-autoloader
    if [ -f package.json ]; then if [ -f package-lock.json ]; then npm ci; fi; if node -e "const s=require('./package.json').scripts||{}; process.exit(s.build ? 0 : 1)"; then npm run build; fi; fi # install with a lockfile, build only with a scripts.build entry
  caches:
    - /root/.cache/composer
    - /root/.npm
  secrets:
    - composer_auth
    - npm_token
  env:
    # Non-secret build env (see .env note below); never bake runtime secrets.
  timeout_seconds: 1800

deploy:
  default: "php artisan migrate --force"
  timeout_seconds: 900

start:
  default: "/usr/local/bin/php-entrypoint"   # Nginx + PHP-FPM; port 8080
  env:
    APP_ENV: production
    APP_DEBUG: "false"
    SERVER_PORT: "8080"
    HTTPS: "on"

health:
  startup: { path: /up, interval_seconds: 2, tries: 90, timeout_seconds: 2 }
  readiness: { path: /up, interval_seconds: 5, tries: 6, timeout_seconds: 2 }
  liveness: { path: /up, interval_seconds: 10, tries: 3, timeout_seconds: 2 }

queue:
  default_command: "php artisan queue:work --queue={queues}"
  horizon_command: "php artisan horizon"
  supports: [database, redis, sqs]
  notes:
    - "Durable workflows and Horizon supervisors must stay awake; never scale them to zero."
    - "Finish the current job on SIGTERM; 90s minimum grace."

scheduler:
  commands:
    run: "php artisan schedule:run"
    work: "php artisan schedule:work"
    list: "php artisan schedule:list"
  notes:
    - "Capture schedule list at deploy time for sleeping-environment wake times, like Laravel Cloud."
    - "Use schedule:work on an always-on worker or schedule:run on a one-minute CronJob."
```

Defaults: **PHP 8.6** (promoted in loop 808 after the stock Laravel 13 fixture
passed live on 8.6), with **PHP 8.5** still supported in the same image
matrix. PHP 8.4 is not the starting point: its active support ends
**2026-12-31** (still security-supported to 2028-12-31, so keep it as an
optional legacy tag for pinned apps). PHP versions and support windows as of
2026-12-16:

| Branch | Released | Active support until | Security support until | Plan |
|---|---|---|---|---|
| 8.6 | 2026-11-19 | 2028-12-31 | 2030-12-31 | Supported; **default** (loop 808) |
| 8.5 | 2025-11-20 | 2027-12-31 | 2029-12-31 | Supported; previous default |
| 8.4 | 2024-11-21 | **2026-12-31** | 2028-12-31 | Optional legacy tag only |
| 8.3 | 2023-11-23 | 2025-12-31 | 2027-12-31 | Optional legacy tag only |
| 8.2 | 2022-12-08 | 2024-12-31 | 2026-12-31 | Not planned (EOL) |

A PHP version setting (`PHP_VERSION` or an application setting resolved into
the build plan) chooses the base image; detection falls back to
`composer.json`.

## 4. Base image and build pipeline

### 4.1 Base images (`deploy/images/php/`)

Add one Debian-based PHP image matrix, built multi-arch
(`linux/amd64`, `linux/arm64`) and published through the same image workflow:

- PHP 8.5 and 8.6 FPM images, Debian bookworm (first slice 8.5, then 8.6;
  optional legacy 8.3/8.4 tags only for pinned apps).
- Nginx (or Caddy/FrankenPHP variant later), Composer, Node 24/26 + npm/yarn,
  git/curl/certs, `libpq`/MySQL clients.
- Extensions: `bcmath`, `ctype`, `curl`, `dom`, `exif`, `fileinfo`, `gd`,
  `intl`, `mbstring`, `openssl`, `pcntl`, `pdo_pgsql`, `pdo_mysql`, `pgsql`,
  `redis`, `sodium`, `xml`, `zip`, `opcache`, plus the Laravel common set.
- Optional add-ons later: ImageMagick, Ghostscript/Poppler, FFmpeg, Chromium
  (same add-on mechanism as other runtimes).
- Non-root runtime user `1000:1000`; `/workspace` owned appropriately,
  `storage/` and `bootstrap/cache/` writable.
- Image labels/SBOM/secret-scan cover the new images.

### 4.2 Build plan (`stratus-domain` + control-plane build service)

- Extend `BuildRuntime` with a PHP variant (e.g. `LaravelPhp { php_version,
  node_version, octane }`), rather than adding runtime-specific branches in
  handlers.
- PHP Dockerfile renderer: `FROM <php base>`, COPY workspace, Composer cache
  mount (`/root/.cache/composer`), npm cache mount, optional BuildKit secret
  mounts for `composer_auth`/`npm_token` (never build args/layers), install
  dependencies and build assets, set permissions, copy the entrypoint, expose
  8080, `CMD ["/usr/local/bin/php-entrypoint"]`.
- Default build commands from the runtime spec; per-application
  `build_commands` override already exists and must keep working.
- PHP-specific build behavior:
  - **Build-time `.env`:** Laravel builds may need non-secret env (e.g.
    `APP_ENV`, `ASSET_URL`) for Composer scripts/config; render a temporary
    `.env` in the build workspace from non-secret build env only, never
    commit or bake runtime secrets. `COMPOSER_AUTH`/private repo tokens come
    from BuildKit secrets.
  - **BuildKit secret delivery (settled loop 798):** the in-cluster build Job
    reads declared secret ids (`composer_auth` <- `COMPOSER_AUTH`,
    `npm_token` <- `NPM_TOKEN`) from the effective environment view (applied
    plus staged pending env), writes them to a short-lived Kubernetes Secret
    mounted read-only at `/run/stratus-secrets`, passes `buildctl --secret`
    per id, deletes the Secret with the Job, and redacts raw/JSON leaf secret
    values from build logs and failure reasons. The `npm_token` snippet
    authenticates the repository's effective npm registry (`npm config get
    registry`, honoring a committed `.npmrc`; defaults to
    `registry.npmjs.org`). Generated build command chains end with `|| exit 1`
    so a failed install command fails the layer even though clean-up steps
    follow (settled loop 799).
  - **Config cache (settled loop 783):** build-time config caching is skipped
    by default (`ENV STRATUS_CONFIG_CACHE=runtime`); the Phase 3 entrypoint
    runs `php artisan optimize` after rendering `.env` from runtime env.
    `STRATUS_PHP_CONFIG_CACHE=build` opts into `php artisan optimize` in the
    image build for apps whose build/runtime env matches.
- BuildKit in-cluster Job already runs the generated Dockerfile; keep
  rootless BuildKit, gVisor plumbing, egress policy, timeout, and cleanup
  unchanged. Verify build-time secrets are absent from logs/image.

## 5. Runtime container and Laravel semantics

### 5.1 Entrypoint / process model

One container, `php-entrypoint` (PID 1 helper):

1. Render `/workspace/.env` from the container's injected env (runtime env
   only; file mode 0600, owner 1000) — equivalent of Laravel Cloud writing
   `.env` for PHP. Never bake secrets in image layers.
2. Ensure `storage/` and `bootstrap/cache/` permissions; optionally clear
   stale config cache if env references changed.
3. Start **Nginx** (listening on 8080, document root `public/`, front
   controller `index.php`, deny dotfiles/env/logs) and **PHP-FPM**; `HTTPS=on`
   and `X-Forwarded-*` are set for TLS terminated at the gateway.
4. Forward Nginx/PHP-FPM/Laravel logs to stdout/stderr; recommend
   `LOG_CHANNEL=stderr` in `docs`, and capture `storage/logs/laravel.log` as a
   fallback (matching Laravel Cloud's log capture).
5. Handle `SIGTERM` gracefully (stop accepting, drain Nginx/PHP-FPM, exit);
   respect the runtime's deployment grace period.

**Worker sizing:** compute PHP-FPM children from the container memory request
(`workers = floor(memory_mb / 30)` as in `docs/00`), with an env/setting
override (`PHP_FPM_MAX_CHILDREN` or app resource setting). `requests_per_replica
= floor(workers * 0.7)` is the planning model for capacity docs; verify against
real RSS in the fixture. Implemented in loop 784: cgroup v2/v1 memory limit,
clamped 2-512, default 4 when unlimited, override wins; the generated pool
config runs under `/tmp/stratus/php-fpm.conf`.

**Entrypoint shipped in loop 784:** renders `/workspace/.env` from the runtime
environment (double-quoted with escapes; internal/base-image/Kubernetes
service-link variables filtered; atomic 0600 file owned by uid 1000, never
logged), creates Laravel dirs, runs `php artisan optimize` only when
`STRATUS_CONFIG_CACHE=runtime`, tails `storage/logs/laravel.log` to stdout as a
fallback (`STRATUS_PHP_FORWARD_LOGS=0` disables), and drains Nginx + PHP-FPM
gracefully on `SIGTERM`/`SIGINT`/`SIGQUIT` (up to
`STRATUS_PHP_SHUTDOWN_TIMEOUT` seconds). The Dockerfile sets `STOPSIGNAL
SIGTERM` because the upstream PHP-FPM image inherits `SIGQUIT`.

**Octane (shipped loop 788):** the environment variable `PHP_RUNTIME` toggles
the server mode (`fpm` default, `octane`); unsupported values are rejected with
422 on build-plan/deploy and fail fast in the entrypoint. Octane selects the
FrankenPHP/Caddy base variant (`ghcr.io/flakolefluk/stratus/php:{php_version}-octane-trixie`,
built from `deploy/images/php/Dockerfile.octane`) and runs `php artisan
octane:start --server="${OCTANE_SERVER:-frankenphp}" --host=0.0.0.0
--port="${SERVER_PORT:-8080}" --workers=<n>` in place of Nginx + PHP-FPM. The
entrypoint supervises Octane directly, shares `.env` rendering/optimize/log
forwarding/graceful `SIGTERM` drain with FPM mode, and skips Nginx/FPM.

Default Octane workers = one third of the runtime FPM pool
(`floor(memory_mb / 30)` clamped 2..512, divided by 3, minimum 1; 512Mi -> 5),
with `OCTANE_WORKERS` or the Laravel Cloud alias
`LARAVEL_CLOUD_OCTANE_WORKERS` as an override (validated 1..512;
`OCTANE_WORKERS` wins when both are set). `OCTANE_SERVER` overrides the
`--server` flag. Internal knobs are filtered out of the rendered `.env`. The
`-fpm-trixie` variant remains the default for PHP builds.

### 5.2 Env injection and resources

PHP/Laravel expects `.env` and Laravel variable names; non-PHP runtimes in
Stratus use `DATABASE_URL`/`REDIS_URL`. The plan:

- Inject runtime-given env and secrets as today (staged config, sealed
  snapshots, org secrets, `APP_KEY` secret handling).
- In the runtime entrypoint (or operator env generation), derive PHP-friendly
  aliases from managed resources:
  - Database: `DB_CONNECTION=mysql|pgsql|sqlite?` (reject SQLite for
    production), `DB_HOST`, `DB_PORT`, `DB_DATABASE`, `DB_USERNAME`,
    `DB_PASSWORD` from the resource; keep `DATABASE_URL` for compatibility.
  - Cache/queue/session: `REDIS_HOST`, `REDIS_PORT`, `REDIS_PASSWORD`,
    `REDIS_DB`, `REDIS_CACHE_DB` (and `REDIS_URL` if needed); document
    `CACHE_STORE=redis`, `SESSION_DRIVER=redis` for multi-replica apps.
  - Queue: `QUEUE_CONNECTION` + worker command default; managed SQS adapter
    support maps to Laravel's `sqs` connection.
  - Reverb/Pusher: `REVERB_APP_ID`, `REVERB_APP_KEY`, `REVERB_APP_SECRET`,
    `REVERB_HOST`, `REVERB_PORT`, `REVERB_SCHEME`, and `PUSHER_*` aliases
    where documented; browser `VITE_REVERB_*` only if the app needs it.
  - HTTP: `APP_ENV=production`, `APP_DEBUG=false`, `APP_URL` from the primary
    domain, `HTTPS=on`, `SERVER_PORT=8080`, `LOG_CHANNEL=stderr` default.
  - `APP_KEY`: reuse the platform's sealed app-key handling; a stock Laravel
    app without one must fail the deploy with a blocker or receive a generated
    key per the existing secret contract (decide in onboarding loop).
- **Resource aliases (shipped loop 785):** managed Database/Cache env secrets
  and external attachments emit both `DATABASE_URL`/`REDIS_URL` and Laravel's
  `DB_CONNECTION`/`DB_HOST`/`DB_PORT`/`DB_DATABASE`/`DB_USERNAME`/
  `DB_PASSWORD` and `REDIS_HOST`/`REDIS_PORT`/`REDIS_PASSWORD`/`REDIS_DB`/
  `REDIS_CACHE_DB` (`REDIS_CACHE_DB=1` for the default DB). Preview database
  branches rewrite `DATABASE_URL` and derived aliases, preserving explicit
  user overrides. Reverb already injects both `REVERB_*` and `PUSHER_*`.
- **PHP version setting (shipped loop 785; default 8.6 loop 808):** the
  environment variable `PHP_VERSION` (`8.5` or `8.6`, patch forms like
  `8.5.13` normalize to `8.5`) selects the base image; default is `8.6`
  (promoted after the stock Laravel 13 fixture passed live on PHP 8.6.0).
  Unsupported values return 422 on build-plan and deploy.
  `STRATUS_BUILD_BASE_IMAGE_PHP` still overrides the full base image for
  local/dev builds.
- **Health defaults (shipped loop 785):** PHP environments created without an
  explicit probe override get `healthInitialDelaySeconds=10` and
  `healthPeriodSeconds=5` against `/up`.
- `.env` is generated at container start from env, not stored in Git or the
  image; `APP_KEY` and other secrets remain in Kubernetes Secrets/sealed
  storage.

### 5.3 Deploy, zero-downtime and health

- Default pre-rollout command: `php artisan migrate --force`; post-deploy
  hooks remain available. Document the standard Laravel zero-downtime rule:
  migrations must be backward-compatible with the old release during rollout.
- Health: Laravel 11+ `/up` (HTTP 200/OK) is the default startup/readiness/
  liveness endpoint; startup tries are higher than Rust because PHP-FPM and
  Nginx warm-up differ, but a stock app should pass in a few seconds.
- Rollback/retry/cancel/canary, scaled-to-zero wake, and wake-on-scheduler
  reuse the existing deployment pipeline; only runtime command defaults and
  health/worker behavior differ.
- File uploads/local disk: images are ephemeral; doctor warns on `local`/
  `public` disk usage and points to S3-compatible buckets. `storage:link` is a
  build/deploy step only when needed for public assets.

### 5.4 Queues, Horizon and scheduler

- Default worker: one Deployment per queue with `php artisan queue:work
  --queue=<name> --max-time=...` (existing worker/autoscaling surfaces apply).
- Horizon opt-in (phase 2): if `laravel/horizon` is installed and enabled, the
  worker command is `php artisan horizon` with a supervisor config; route
  queue autoscaling through the existing queue-depth metrics or documented
  process config; never scale durable workflows/Horizon to zero.
- Scheduler: default CronJob `php artisan schedule:run` every minute, or
  `schedule:work` on an always-on worker. At deploy time capture
  `php artisan schedule:list` output to compute wake times for sleeping
  environments (matching Laravel Cloud's introspection model), preserving
  existing scheduler APIs/UI/CLI/MCP; leave `onOneServer()` caveats in the
  doctor.
- **Phase 6 shipped (loop 787):** control-plane runtime command defaults
  (`services/runtime_commands.rs`): `php-laravel` environments get
  `schedulerCommand: ["php","artisan","schedule:run"]` on create unless
  overridden, the scheduler API runs the configured command (or
  `php artisan schedule:run`) and `schedule:list` uses
  `php artisan schedule:list`; new `php-laravel` queues default to
  `["php","artisan","queue:work","--queue=<name>"]` with explicit `command`
  overrides preserved (Horizon opt-in uses
  `command: ["php","artisan","horizon"]` and must stay awake — do not pause
  or scale Horizon/durable workers to zero). Queue worker Deployments inherit
  the environment CPU/memory requests/limits (`worker sizing`), run non-root
  with no privilege escalation, and have a 90 s termination grace so the
  current job can finish on SIGTERM. The fixture artisan now supports
  `schedule:run` and `queue:work` (`--once`/`--stop-when-empty` records a job
  row). **Loop 791:** deploy-time schedule capture is live. After a PHP
  rollout, the deploy target runs `php artisan schedule:list` as a one-shot
  Job, parses unique 5-field UTC cron expressions from its output (Laravel
  table or plain rows), and patches `spec.scheduleWakeTimes` on the
  `Environment` CR (best-effort; capture failure never fails a deploy). The
  operator evaluates those expressions each UTC minute and wakes a sleeping
  `scaleToZero` environment (`replicas: 0`, not paused, outside an asleep
  awake window) by patching `replicas: 1`, with a 15s requeue while wake
  times are stored. Existing scheduler APIs/dashboard/CLI/MCP are unchanged,
  and the doctor schedule guidance keeps the `onOneServer()` caveat. The
  fixture supports `FIXTURE_SCHEDULE_CRON`/`FIXTURE_SCHEDULE_TASK` for
  deterministic capture tests.
- **Horizon fixture (loop 803):** `stock-laravel` requires `laravel/horizon`
  `^5.47` (lock pins v5.52.0), publishes `config/horizon.php` with
  `connection: redis`, one `supervisor-1` process per worker pod by default
  (`HORIZON_MAX_PROCESSES`, floor `minProcesses: 1`), a `fixture:fail` job that
  fails once for failed-job/retry verification, and `fixture:queue --count/--sleep`
  for backlog tests. Production queues opt in with explicit
  `command: ["php","artisan","horizon"]`; Stratus reads/clears both Laravel PHP
  prefixed `queues:name` keys and Laravel Rust `queues:{name}` keys for depth,
  purge, autoscale, and failed-job retry, resolving `DATABASE_URL`/`REDIS_URL`
  from explicit env or attached `<resource>-env` secrets. Queue worker
  autoscaling maps one Horizon process per pod; keep `minWorkers >= 1` because
  durable Horizon workers must never scale to zero.

## 6. Control plane, doctor and interface work

1. **Runtime selection** — add a `php-laravel` runtime value/identifier;
   validate supported values in application create/update/import/export;
   keep `runtime` in API/OpenAPI/CLI/MCP/Terraform client docs. Resolve PHP
   version from the app setting or `composer.json`.
2. **Repository detection/onboarding** — `composer.json` requiring
   `laravel/framework` (or a Laravel skeleton) selects `php-laravel` with
   `supported: true`; non-Laravel PHP returns an explicit unsupported
   message until generic PHP ships. Monorepo `root_directory` support reuses
   the existing root-directory flow (detect `composer.json` in the configured
   root). **Loop 796:** `root_directory` is normalized and validated into the
   generated Dockerfile `COPY` from the subdirectory, exposed on `BuildPlan`,
   used by build-plan/deploy, and honored by GitHub detection
   (`?root_directory=`) and doctor repository facts.
3. **Per-runtime doctor** — move rules into runtime-aware modules driven by
   the spec; PHP blockers/warnings:
   - committed `composer.lock` / `package-lock.json` (or lockfile policy);
   - PHP version supported by the base image matrix; unsupported `require.php`;
   - missing `APP_KEY`; `APP_DEBUG=true` in production; missing `/up`;
   - SQLite usage or `DB_CONNECTION=sqlite` in production;
   - `local`/`public` filesystem disk use in a stateless app;
   - `file` cache/session with >1 replica (`CACHE_STORE`, `SESSION_DRIVER`);
   - queue driver without a worker (and `onOneServer()` with >1 replica);
   - Octane/Reverb enabled but package/config missing; missing required PHP
     extensions/binaries from the base image;
   - build/deploy command presence, worker memory sizing guidance, and
     trusted-proxy note.
4. **Scheduler/commands/queues** — runtime-aware default commands and
   `schedulerCommand` handling in `services/commands.rs`,
   `http/handlers/commands.rs`, and the operator; PHP `schedule:list` capture
   and worker process defaults; no Rust binary/path assumptions.
5. **Build plan/runtime spec** — connect `packages/runtime-specs/php-laravel.yaml`
   with the domain `BuildSpec`/renderer and detection; add snapshot tests for
   the PHP Dockerfile, build commands, cache/secret mounts, and entrypoint.
6. **Previews, resources, multi-cluster** — mostly runtime-agnostic; verify
   preview branch DB env aliases (`DB_*`), per-preview build reuse, Reverb
   credentials, subdomain routing, and cleanup. Managed resource env injection
   must emit both URL and PHP-native names consistently for previews/import.
7. **Dev harness/base images** — add a PHP base-image build/load path for the
   local-image harness (`deploy/images/php`), and document local overrides
   (`STRATUS_BUILD_BASE_IMAGE`-style) so kind can build a PHP fixture without
   requiring published images. Keep published-image work gated on the
   registry/Actions decisions in `docs/23`.
8. **Agent/docs surfaces** — update `docs/30-support-matrix.md`,
   `docs/31-roadmap.md`, `docs/02` examples/doctor list, `docs/05`? (Siren is
   Rust; add a PHP fixture doc), `docs/16`/OpenAPI/CLI/MCP runtime docs,
   `docs/17` env notes for PHP aliases, and `.agents/skills` docs pointers if
   runtime semantics change. Do not weaken the "no untrusted code on the
   control plane" rule.

## 7. Test and acceptance plan

**Fixtures (real Git repos, built in-cluster by BuildKit):**

1. ~~Stock Laravel app (Laravel 12/13, PHP 8.5 first, then 8.6):
   `.env`/env injection, `/up`,
   `php artisan migrate --force`, storage/logs, queue job processed, scheduler
   run, zero-downtime redeploy/rollback.~~ (shipped loop 800: committed
   `fixtures/stock-laravel` (real Laravel 13.48 skeleton with Composer/npm
   locks, real migrations, `/fixture`, a queued job, and a scheduled
   `fixture:event scheduler` task); live kind build/deploy verified `/up`,
   `/`, `/fixture`, migrate output, queue job, scheduler run/CronJob capture,
   zero-downtime v1->v2 redeploy, rollback, and cleanup; also fixed the
   operator creating the scheduler CronJob before the first image existed.
   Loop 808 verified the same fixture live on **PHP 8.6.0** (ZTS) and promoted
   8.6 to the default runtime version)
2. ~~Laravel + Octane (FrankenPHP/Caddy): toggle on, workers sizing, health,
   zero-downtime, wake latency.~~ (shipped loop 801: stock fixture requires
   `laravel/octane` ^2.28 and publishes `config/octane.php` +
   `public/frankenphp-worker.php`; live on kind with
   `STRATUS_BUILD_BASE_IMAGE_PHP=...stratus/php:8.5-octane-trixie`,
   `PHP_RUNTIME=octane`: default `workers=5 (memory 512MB)`,
   `OCTANE_WORKERS=7` -> `workers=7 (override)`, `/up` HTTP+HTTPS 200, `/`
   200, `/fixture` db_ok/migrate, 250/250 `/up` samples 200 across rollout,
   and scale-to-zero wake in 12.12s; loop 809 repeated the fixture live on the
   default PHP 8.6 Octane base image: deployment 353 succeeded, PHP 8.6.0
   (ZTS) with `mbstring`/`redis`, `workers=5 (memory 512MB)`, `/up`
   HTTP+HTTPS 200, `/fixture` 8.6.0/db_ok/migrations 4, and a 12s
   scale-to-zero wake; details in `docs/07` and the loop 801/809 handoff
   entries)
3. ~~Laravel + Horizon + managed Redis queue: worker deployment, job processed,
   failed-job surfacing, queue autoscaling.~~ (shipped loop 803: stock fixture
   gains `laravel/horizon` + `config/horizon.php`, `fixture:fail`/backlog
   commands; live on kind against external Valkey with
   `command: ["php","artisan","horizon"]`: worker Deployment/pod, job processed,
   failed-job API/CLI list + retry, and autoscale 1->3->1 with 60 slow jobs;
   fixed resource-secret env resolution and Laravel PHP Redis queue key/prefix
   handling for queue depth, purge, autoscale, and failed-job retry; loop 805
   repeated the Horizon acceptance against a bundled operator-managed `Cache`
   (`<cache>-env` `REDIS_URL` + `REDIS_*` aliases, worker/job/failed-job
   retry/depth 58/autoscale 1->3->1 on managed Valkey) and fixed failed-job
   pod lookup to strip the managed service FQDN; loop 806 routes queue
   depth/purge/autoscale through the environment's attached `REDIS_URL` and
   the matching cache pod with no host port-forward)
4. ~~Laravel + Reverb / Inertia live props or private-channel auth: managed
   Reverb CR injection (`REVERB_*`/`PUSHER_*`), gateway WebSocket routing.~~
   (shipped loops 794-795: PHP `reverb:start` CR command, rendered `.env`
   aliases, fixture Pusher handshake, fixture concurrent publish server with
   channel subscribe/ping and `/apps/<id>/events` + `/batch_events` fan-out,
   live gateway WebSocket upgrade + 2-replica publish/fan-out receive verified)
5. ~~Preview fixture: PR branch DB + preview env `.env`, isolated build, cleanup.~~
   (shipped loop 802: live PR branch database copy/refresh/drop, preview
   `.env`, isolated build from `preview-branch`, host routing, and cleanup on
   the committed `fixtures/stock-laravel`; fixed operator previews to inherit
   base environment secrets with rotation/removal sync and GC)
6. ~~Monorepo root directory fixture with `composer.json` in a subdirectory.~~
   (shipped loop 796: committed `fixtures/monorepo/apps/shop`, `root_directory`
   Dockerfile `COPY`/build-plan/deploy and root-aware detection; live
   in-cluster build + default migrate deploy verified on kind)
7. ~~Private Composer and npm authentication via BuildKit secrets (no token
   in image, layers, or logs).~~ (shipped loops 798-799: staged
   `COMPOSER_AUTH`/`NPM_TOKEN` reach the in-cluster build Job via a short-lived
   Secret + `buildctl --secret`, logs redacted, committed
   `fixtures/private-composer` and `fixtures/private-npm`; live 401 without
   auth then authenticated builds/deploys with tokens absent from 49 image
   layers, config env, and logs)
8. ~~Negative/doctor fixtures: SQLite production, missing `composer.lock`,
   missing `APP_KEY`, local disk uploads, file session with replicas >1,
   unsupported PHP version, missing extension; every blocker must fail loudly
   with a clear fix.~~ (shipped loop 797: committed `fixtures/negative/`
   manifests read by control-plane tests and `scripts/test-php-image.py`,
   explicit fix wording on the doctor messages, live API/CLI/MCP verification
   of the env blockers/warnings and repository facts via a local GitHub stub;
   the missing `laravel/reverb` package check was live-verified via the local
   GitHub stub in loop 820; loop 814 made missing `APP_KEY` reject deploys with
   a 422 before enqueueing, and loop 815 extended both doctor and deploy
   preflight to organization/attached-resource `envFrom` secrets and pending
   staged env changes)
9. ~~Lockfile-less Node fixture: `package.json` with a build script and no
   lockfile builds without `npm ci`.~~ (shipped loop 813: committed
   `fixtures/node-no-lock`; live kind deploy verified npm ci skipped and
   `npm run build` ran; Composer-only and stock Node/Vite fixtures regressed
   green)

**E2E acceptance:** on kind (and later a real-host run if available), create
the app from the fixture repo, connect domains/TLS (custom domain + local-CA
HTTPS verified live in loop 821; per-environment `forceHttps` redirect verified
in loop 822), deploy with the default
runtime spec, assert HTTP 200 + `/up`, logs, env/db/redis/reverb injection,
migration, worker job, scheduler run, preview deploy, rollback, scale-to-zero
wake, and capacity-plan accounting. Wire the fixture into CI when Actions
billing is restored or a local CI target is available. Keep Siren/Laravel Rust
acceptance untouched. **Real-host run completed in loop 868** on published
v0.2.0 (Hetzner cpx32): Let's Encrypt console/app/preview TLS, managed
Postgres/Valkey + Horizon, scheduler, FPM + Octane zero-downtime deploys,
rollback, scale-to-zero wake (11.82s), preview + DB branch refresh/delete,
Reverb env injection, logs/usage; findings and fixes listed at the top.

## 8. Work breakdown (loop-sized slices)

Phases proceed in order from Phase 0 (owner enabled PHP development on
2026-12-16; the earlier real-host-install gate was removed by ADR-0011). A
rough estimate is **~20–30 loops**; the first slice is PHP 8.5 (+8.6) + FPM,
not every legacy version or Octane at once.

| Phase | Slice | Est. loops |
|---|---|---:|
| 0 | ~~Runtime abstraction~~ (shipped loop 780): `php-laravel.yaml`, PHP runtime value/detection/validation, doctor dispatch, build-plan selection tests | 3–5 |
| 1 | ~~PHP base image~~ (shipped loop 782): `deploy/images/php` 8.5 + 8.6 matrix, Nginx/PHP-FPM/Composer/Node/extensions, `scripts/build-php-image.sh` Zot/kind path, `STRATUS_BUILD_BASE_IMAGE_PHP`, workflow SBOM/scan, fixture snapshot tests | 2–3 |
| 2 | ~~PHP Dockerfile/build plan~~ (shipped loop 783): Composer/npm commands, cache mounts, temporary non-secret build `.env`, BuildKit secrets `composer_auth`/`npm_token`, runtime config-cache decision, env-filtered build plan, snapshot tests | 2–3 |
| 3 | ~~Runtime entrypoint/container~~ (shipped loop 784): Nginx + PHP-FPM, `.env` renderer, logs, worker sizing, health, graceful stop, `STOPSIGNAL SIGTERM`; resource env aliases moved to Phase 4 | 3–4 |
| 4 | ~~Deploy lifecycle wiring + PHP version setting + resource `DB_*`/`REDIS_*`/`REVERB_*` env aliases + import/export/detection/onboarding~~ (shipped loop 785): `PHP_VERSION` 8.5/8.6 base-image selection with 422 on unsupported versions, PHP `/up` probe defaults (10s/5s), migrate default verified, Database/Cache `DB_*`/`REDIS_*` aliases in operator + external attachments + preview branch sync | 2–3 |
| 5 | ~~Deploy lifecycle: migrate default, config/optimize behavior, zero-downtime fixture, rollback/wake~~ (shipped loop 786): fixture app committed under `deploy/images/php/fixtures/laravel-app`, live git build + default migrate, `/up` probes, resource aliases in rendered `.env`, config cache, forwarded logs, zero-downtime redeploy/rollback, scale-to-zero wake; gateway skips idle scale-down during an in-flight wake | 1–2 |
| 6 | ~~Queues/Horizon + scheduler + worker sizing~~ (shipped loop 787): PHP `schedule:run` default, runtime-aware scheduler run/list commands, `queue:work --queue=<name>` default with explicit/Horizon override, worker pod env sizing/security/90 s grace, fixture `schedule:run`/`queue:work`; deploy-time `schedule:list` wake capture remains follow-up | 2–3 |
| 7 | ~~Octane/FrankenPHP mode + worker sizing/override~~ (shipped loop 788): `PHP_RUNTIME=fpm|octane` toggle + 422 guard, `-octane-bookworm` FrankenPHP base variant (`Dockerfile.octane`, workflow matrix, build script `--server octane`, snapshot fixtures), entrypoint Octane start/supervision/drain, memory-derived workers with `OCTANE_WORKERS`/`LARAVEL_CLOUD_OCTANE_WORKERS` override, build-plan snapshot tests, live fixture deploy/override/health/scale-to-zero wake | 2–3 |
| 8 | ~~Per-runtime doctor rules + dashboard/CLI/MCP surfacing~~ (shipped loop 789): PHP `PHP_RUNTIME`/Octane worker/prebuilt command checks, lockfile/PHP-constraint/base-extension/Octane+Reverb package rules via best-effort repository facts, queue/schedule guidance, and effective `runtime` summary in doctor API/dashboard/CLI/MCP; Rust rules unchanged | 1–2 |
| 9 | ~~E2E fixtures, previews/scale-to-zero, live verification, docs/roadmap/support-matrix updates~~ (shipped loop 790): git-built fixture E2E, queue/scheduler, preview branch DB copy/refresh/drop + resource env secret resolution, scale-to-zero wake, support matrix/roadmap docs; deploy-time `schedule:list` wake capture remains follow-up | 2–3 |
| 10 | ~~Managed Reverb fixture injection and gateway WebSocket routing~~ (shipped loop 794): runtime-aware `php artisan reverb:start` CR command, fixture `/env` `reverb_aliases` + `reverb_configured`, fixture Pusher WebSocket handshake, live gateway upgrade verified; Rust Reverb unchanged | 1–2 |
| 11 | ~~Managed Reverb fixture publish/fan-out~~ (shipped loop 795): concurrent fixture server (`stream_select`), channel subscribe + ping/pong, `POST /apps/<id>/events` + `/batch_events` publish, live 2-replica gateway fan-out publish with WebSocket receive verified; Rust Reverb unchanged | 1 |
| 12 | ~~Stock Laravel 13 fixture~~ (shipped loop 800): committed real Laravel skeleton (`fixtures/stock-laravel`) with Composer/npm locks, real Artisan migrations, `/fixture`, queued job, scheduled task; live kind build/deploy (`/up`, `/`, migrate, queue, scheduler, `/fixture`), zero-downtime redeploy, rollback, cleanup; operator defers scheduler CronJob until an image exists | 1 |
| 13 | ~~Octane/FrankenPHP fixture on stock Laravel~~ (shipped loop 801): added `laravel/octane` ^2.28 + published `config/octane.php` + `public/frankenphp-worker.php` to `stock-laravel`, snapshot checks; live `PHP_RUNTIME=octane` deploy on the Octane base image, default/override worker sizing, `/up`/`/`/`/fixture`, 250/250 zero-downtime samples, 12.12s scale-to-zero wake | 1 |
| 14 | ~~Stock fixture preview fixture acceptance~~ (shipped loop 802): live PR branch DB copy/refresh/drop, preview `.env`, isolated branch build, host routing, and cleanup on `stock-laravel`; operator preview secret inheritance (base env secrets -> `<preview>-secrets`, rotation/removal sync, preview overrides preserved, ownership GC), 2 unit tests | 1 |
| 15 | ~~Laravel Horizon + external Valkey fixture~~ (shipped loop 803): `laravel/horizon` ^5.52 + `config/horizon.php` + failing/backlog fixture jobs; live worker deployment, job processed, failed-job surface/retry, queue autoscale 1->3->1; resource-secret env resolution and Laravel PHP Redis prefix/queue keys fixed | 1 |
| 16 | ~~Laravel Horizon + bundled managed Cache acceptance~~ (shipped loop 805): operator-managed Cache `<cache>-env` `REDIS_URL`/`REDIS_*` aliases, live Horizon deploy/job/failed-job retry, queue depth 58 and autoscale 1->3->1 on managed Valkey; failed-job pod lookup strips managed service FQDN | 1 |
| 17 | ~~PHP 8.6 fixture acceptance + default promotion~~ (shipped loop 808): PHP 8.6 FPM/Octane Dockerfiles (phpredis 6.4.0RC3 source build + mbstring fallback for images without PECL), both 8.6 tags built/pushed to Zot, live `stock-laravel` deploy on PHP 8.6.0 with `/up`/`/fixture`/migrate/scheduler verified, default moved to 8.6 across runtime spec/control plane/domain, stale `ProgressDeadlineExceeded` retry fix | 1 |
| 18 | ~~Octane fixture on PHP 8.6 default~~ (shipped loop 809): stock fixture live on `stratus/php:8.6-octane-bookworm` with PHP 8.6.0 ZTS, `mbstring`/`redis`, 5 memory-derived workers, `/up`/`/fixture`, migrations 4, 12s scale-to-zero wake | 1 |
| 19 | ~~Gateway wake fix roll-out + short-timeout wake proof~~ (shipped loop 810): dev gateway image rebuilt/imported with the loop-786 `waking` fix; `sleepTimeoutSeconds: 5` wake verified on Octane and FPM stock fixtures | 1 |
| 20 | ~~Doctor image provenance for git-built envs~~ (shipped loop 811): prebuilt-warning decision from matching deployment digest, runtime summary exposes effective deploy command, live git-built/prebuilt probes | 1 |
| 21 | ~~Composer-only build plan~~ (shipped loop 812): default PHP Dockerfile gates Node steps on `package.json`, runtime spec/snapshots updated, live minimal `laravel-app` deploy and stock Node/Vite regression on kind | 1 |
| 22 | ~~Script/lockfile-aware Node steps~~ (shipped loop 813): PHP build plan runs `npm ci` only with `package-lock.json` and `npm run build` only with `scripts.build`; `fixtures/node-no-lock` fixture, snapshots/spec/doctor-independent checks, live Composer-only/lockfile-less/stock Node deploys | 1 |
| 23 | ~~Missing-`APP_KEY` deploy preflight~~ (shipped loop 814): shared doctor/deploy message + `resolve_php_app_key`; `php-laravel` deploy returns 422 before enqueueing when `APP_KEY` is absent from applied env and the environment Secret; live throwaway env checks for missing/Secret/env sources and cleanup | 1 |
| 24 | ~~`APP_KEY` from `envFrom` secrets and pending changes~~ (shipped loop 815): organization/resource/environment secret key collection in operator order + effective pending env for doctor and deploy preflight; live org-secret/resource-secret/pending-add/pending-removal probes | 1 |
| 25 | ~~PHP 8.5 stock fixture regression after 8.6 default promotion~~ (shipped loop 817): live in-cluster build/deploy of `stock-laravel` on `stratus/php:8.5-fpm-bookworm`, PHP 8.5.13, Composer + Node/Vite, migrations 4, `/up` HTTP/HTTPS 200, `/fixture` healthy, scheduler wake captured; cleanup and override restored | 1 |
| 26 | ~~PHP 8.5 Octane stock fixture regression after 8.6 default promotion~~ (shipped loop 819): live in-cluster build/deploy of `stock-laravel` on `stratus/php:8.5-octane-bookworm`, PHP 8.5.13 ZTS with `mbstring`/`redis`, 5 memory-derived Octane workers, Composer + Node/Vite, migrations 4, `/up` HTTP/HTTPS 200, `/fixture` healthy, scheduler wake captured; 8.5/8.6 × FPM/Octane matrix complete; cleanup and override restored | 1 |
| 27 | ~~PHP doctor repository-fact proof for missing `laravel/reverb`~~ (shipped loop 820): local GitHub stub via `STRATUS_GITHUB_API_URL`, Reverb attached via API with unique hosts, API/CLI/MCP doctor reports `reverb_package_missing` only for the repo lacking `laravel/reverb`; cleanup and normal control-plane launcher restored | 1 |
| 28 | ~~PHP fixture custom domain + local-CA TLS~~ (shipped loop 821): `stock-laravel` fixture deployed with custom host `loop821.php.test`, cert-manager `stratus-ca` certificate issued (SAN/CA verified over HTTPS), route table/CLI show `tls.state: ok`; fixed cert-manager target-Secret cleanup on domain delete and certificate removal in app delete cascade | 1 |
| 29 | ~~PHP fixture custom-domain `forceHttps` redirect~~ (shipped loop 822): `loop822.php.test` on `stock-laravel` with cert-manager `stratus-ca` TLS; `force_https=true` returned 308 `https://loop822.php.test/...` for HTTP, honored `X-Forwarded-Proto: https`, HTTPS 200 and `/fixture` healthy, followed redirect 200 in one hop; disabling restored HTTP 200; full cleanup | 1 |
| 30 | ~~Custom-domain `www.`→apex plus `forceHttps` single-hop redirect~~ (shipped loop 823): gateway `www_redirect` promotes HTTP `www.<apex>` straight to `https://<apex>` when the apex route or global gateway forces HTTPS; gateway test added (49 total); gateway image rebuilt/imported/rolled (`sha256:32e3de03…`), live `loop823.php.test` `curl -L` one redirect to 200, HTTPS `/fixture` healthy; full cleanup | 1 |
| 31 | ~~HTTPS `www.<apex>` custom-domain certificates~~ (shipped loop 825): apex certificates include the `www.<apex>` SAN in local-CA and cert-manager paths, and gateway SNI serves the apex cert for `www.<apex>` before the default; control plane **373** / gateway **50** tests; rebuilt/restarted control plane and rolled gateway (`sha256:d35d3292…`), live throwaway cert SAN/CA verified with HTTPS www **308** to apex and `curl -L` **200** in one redirect; full cleanup | 1 |

## 9. Decisions and risks to settle before/while building

- **PHP version matrix (resolved loop 808):** PHP 8.6 is the default and
  passed the stock Laravel 13 fixture live; PHP 8.5 remains supported in the
  same image matrix and was re-verified live on the fixture in loop 817
  (FPM, PHP 8.5.13) and loop 819 (Octane, PHP 8.5.13 ZTS), completing the
  8.5/8.6 × FPM/Octane stock-fixture matrix. Do not default to 8.4
  (active support ends 2026-12-31);
  optional legacy 8.3/8.4 tags only for apps pinned there, and no 8.2 (EOL
  2026-12-31). Base images are multi-arch. `PHP_VERSION` is the environment
  setting (with composer.json detection fallback).
- **Config cache vs runtime env:** Laravel's `config:cache` bakes env; decide
  "no config cache by default, run `optimize` at start after env render" vs
  "build-time env matches runtime" — prefer correctness first and document
  performance trade-off.
- **Build-time `.env`:** some Composer/Laravel build scripts want a `.env`;
  render non-secret build env only, never runtime secrets, and ensure the
  generated file never enters image layers or logs.
- **Scheduler model:** `schedule:run` CronJob every minute vs `schedule:work`
  long-running worker; wake-time introspection from `schedule:list` must be
  deterministic and stored at deploy time (Laravel Cloud model). Horizon and
  queue worker sizing must be documented in capacity docs.
- **Laravel Cloud env compatibility:** standard Laravel/PHP names (`DB_*`,
  `REDIS_*`, `APP_*`, `REVERB_*`) are required. Decided in loop 788: honor the
  `LARAVEL_CLOUD_OCTANE_WORKERS` alias alongside `OCTANE_WORKERS` (explicit
  `OCTANE_WORKERS` wins) and expose the equivalent `PHP_RUNTIME` toggle.
- **Private Composer/npm auth:** BuildKit secrets only; Composer (`composer_auth`,
  loop 798) and npm (`npm_token` against the repository's effective registry,
  loop 799) are both proven live with no token in logs or images.
- **Base-image distribution:** resolved in loop 826 — the repository is public
  and official images publish to GHCR under
  `ghcr.io/flakolefluk/stratus/*` (`rust:1.100-trixie`,
  `php:{8.5,8.6}-{fpm,octane}-trixie`, and the four runtime images) via the
  `Images` workflow; the dev harness can still use local Zot overrides via
  `STRATUS_BUILD_BASE_IMAGE` / `STRATUS_BUILD_BASE_IMAGE_PHP`.
- **Existing blockers vs PHP:** v0.1 real-host acceptance, registry
  publishing, Actions billing, DNS-01, keyless cosign and multi-node HA
  remain tracked in `docs/23` and `docs/08`, but PHP development is enabled
  now from Phase 0 by owner decision (ADR-0011). Reverb stays single-process
  upstream (`laravel-rust-reverb` has no Redis
  presence), so PHP Reverb uses the same per-environment `Reverb` CR and
  sticky-routing caveat as Rust (ADR-0006).

## 10. Guardrails

- Keep the control plane runtime-agnostic: runtime-specific behavior belongs
  in `packages/runtime-specs/`, base images, and the generated runtime
  container — not forks in API handlers or operator resources.
- Builds and commands run only in isolated Jobs with build isolation, egress
  policy, admission image policy, and secret hygiene intact.
- Keep vendor lock-in out of the Go/PHP ecosystem: no proprietary Laravel Cloud
  PHP package is required; standard Laravel `artisan`/Composer contracts are
  the compatibility target.
- Update the compatibility matrix, doctor rules, support matrix, roadmap, and
  release notes whenever a PHP slice ships; keep v0.1 Laravel Rust wording
  intact until v0.3 work starts.
