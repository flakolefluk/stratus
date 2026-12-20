# PHP base image

Laravel PHP runtime base: Debian bookworm, PHP-FPM, Nginx, Composer, Node,
and the Laravel extension set (`docs/37-laravel-php-runtime-plan.md`, Phase 1).
Images are multi-arch (`linux/amd64`, `linux/arm64`) and run as `1000:1000` in
`/workspace`.

| Tag | PHP | Node | Server |
|---|---|---|---|
| `ghcr.io/flakolefluk/stratus/php:8.5-fpm-bookworm` | 8.5 | 26 | Nginx + PHP-FPM |
| `ghcr.io/flakolefluk/stratus/php:8.6-fpm-bookworm` | 8.6 | 26 | Nginx + PHP-FPM |
| `ghcr.io/flakolefluk/stratus/php:8.5-octane-bookworm` | 8.5 | 26 | FrankenPHP/Caddy (Octane) |
| `ghcr.io/flakolefluk/stratus/php:8.6-octane-bookworm` | 8.6 | 26 | FrankenPHP/Caddy (Octane) |

Node 24 is the minimum supported and Node 26 is the default; pass `--build-arg NODE_VERSION=24` for a custom Node 24 build. The
Octane variant is `Dockerfile.octane` (based on the official FrankenPHP image);
build it with `scripts/build-php-image.sh --server octane 8.6`.

**PHP 8.6 is the default** (`packages/runtime-specs/php-laravel.yaml`); PHP
8.5 remains supported for apps pinned to it. Official `php:8.6` images dropped
PEAR/PECL and omit `mbstring`, so the Dockerfiles install `libonig-dev` and
compile `mbstring` when missing, and build `phpredis` 6.4.0RC3 from source when
`pecl` is unavailable.

## Build

```sh
docker build --build-arg PHP_VERSION=8.6 --build-arg NODE_VERSION=26 \
  -t stratus/php:8.6-fpm-bookworm deploy/images/php
```

Multi-arch builds are defined in `.github/workflows/images.yml`. Local dev
uses `scripts/build-php-image.sh`, which builds the image and can push it to
the dev Zot registry and/or load it into kind:

```sh
scripts/build-php-image.sh --push 8.6          # build + push 127.0.0.1:5050/stratus/php:8.6-fpm-bookworm
scripts/build-php-image.sh --push --load-kind 8.5 8.6
```

Then point the control plane at the local image tag instead of `ghcr.io`:

```sh
STRATUS_BUILD_BASE_IMAGE_PHP=host.docker.internal:5050/stratus/php:8.6-fpm-bookworm
```

The Laravel Rust base image still uses `STRATUS_BUILD_BASE_IMAGE`; the two
overrides are separate so a dev stack serving both runtimes never substitutes
the Rust base image into a PHP build. The build-plan endpoint also reflects
the override.

## Runtime behavior (Phase 3)

`php-entrypoint` is PID 1 for Laravel PHP deployments and the base image's
`--check` mode:

1. Creates writable `storage/` and `bootstrap/cache/` directories.
2. Renders `/workspace/.env` atomically (mode `0600`, owned by uid 1000) from
   the container's runtime environment. Values are double-quoted with escapes
   for `\\`, `"`, `$`, and control whitespace; internal container variables
   (PATH/HOME/HOSTNAME/`PHP_*` base-image defaults, Kubernetes service-link
   variables, and `STRATUS_PHP_*`) are skipped. Nothing is copied from a baked
   image, and values are never logged.
3. Runs `php artisan optimize` after the `.env` render only when
   `STRATUS_CONFIG_CACHE=runtime` (the default set by the PHP Dockerfile
   renderer). `build`/unset skips it.
4. Sizes PHP-FPM dynamically from the container memory limit
   (`floor(memory_mb / 30)`, clamped 2-512, default 4 when unlimited), with
   `PHP_FPM_MAX_CHILDREN=<n>` as an explicit override. The computed pool is
   written under `/tmp/stratus/php-fpm.conf` and `php-fpm -F -y` runs it.
5. Starts Nginx in the foreground on port 8080 (`/workspace/public`,
   `/up` friendly) and PHP-FPM on `127.0.0.1:9000`, forwarding Nginx/PHP-FPM
   logs to stdout/stderr. If `storage/logs/laravel.log` is writable it is
   tailed to stdout as a fallback (`STRATUS_PHP_FORWARD_LOGS=0` disables).
6. On `SIGTERM`/`SIGINT`/`SIGQUIT` sends `SIGQUIT` to Nginx and PHP-FPM for a
   graceful drain, waits up to `STRATUS_PHP_SHUTDOWN_TIMEOUT` seconds
   (default 30), then escalates to `SIGTERM`/`SIGKILL`. The image sets
   `STOPSIGNAL SIGTERM` so Docker/Kubernetes do not stop it on the inherited
   PHP-FPM `SIGQUIT` before the shell trap.

For TLS terminated at the gateway, `HTTPS=on` / `X-Forwarded-*` handling and
resource `DB_*`/`REDIS_*`/`REVERB_*` aliases land with the runtime env
generation phase. Set `LOG_CHANNEL=stderr` (recommended) so Laravel writes
directly to the container log stream.

## Octane mode (Phase 7)

`PHP_RUNTIME=octane` (an environment variable, surfaced as `PHP_RUNTIME` in the
runtime spec and baked into the `-octane-bookworm` image) switches `php-entrypoint`
from Nginx + PHP-FPM to:

```sh
php artisan octane:start --server="${OCTANE_SERVER:-frankenphp}" \
  --host=0.0.0.0 --port="${SERVER_PORT:-8080}" --workers=<n>
```

- **Workers:** `OCTANE_WORKERS` (or the Laravel Cloud alias
  `LARAVEL_CLOUD_OCTANE_WORKERS`) overrides the count, clamped 1..512.
  Otherwise it is one third of the runtime PHP-FPM pool
  (`floor(memory_mb / 30)`, clamped 2..512), minimum 1 (512Mi -> 5 workers).
- **Lifecycle:** Octane is supervised directly; log forwarding, `.env` render,
  optional runtime `optimize`, and the graceful `SIGTERM` drain/escalation-timeout
  behavior are shared with FPM mode. `--check` in Octane mode validates the
  `frankenphp` binary and prints the effective worker count.
- **Default:** FPM. Invalid `PHP_RUNTIME` values are rejected with 422 by the
  control plane (build-plan/deploy) and by the entrypoint.
- Internal knobs (`PHP_RUNTIME`, `OCTANE_WORKERS`, `OCTANE_SERVER`,
  `LARAVEL_CLOUD_OCTANE_WORKERS`) are not written into `/workspace/.env`.

## Smoke check

```sh
docker run --rm stratus/php:8.6-fpm-bookworm php-entrypoint --check
```

The check validates PHP, Composer, Node, Nginx, the generated PHP-FPM pool
config, and the required extensions, then prints the runtime summary.

## Labels

Every image carries:

- `org.opencontainers.image.title`, `description`, `source`, `licenses`,
  `base.name`
- `dev.stratus.runtime=php-laravel`
- `dev.stratus.php.server=fpm|octane` (`octane` on `Dockerfile.octane`)
- `dev.stratus.php.version=<PHP_VERSION>`
- `dev.stratus.node.version=<NODE_VERSION>`
- `dev.stratus.user=1000:1000`

`scripts/test-php-image.py` checks the Dockerfile, runtime spec, workflow
matrix, entrypoint syntax, the Laravel fixture apps, and the tag/label
snapshot against `fixtures/expected-images.json`.

## Fixtures

- `fixtures/laravel-app/` — minimal Laravel-contract fixture app at the
  repository root (migrate, optimize, queue, schedule, Reverb).
- `fixtures/monorepo/apps/shop/` — the same fixture under a monorepo
  subdirectory; set the application `root_directory` to `apps/shop` and the
  generated Dockerfile copies that subdirectory into `/workspace`.
