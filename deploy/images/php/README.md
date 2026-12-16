# PHP base image

Laravel PHP runtime base: Debian bookworm, PHP-FPM, Nginx, Composer, Node,
and the Laravel extension set (`docs/37-laravel-php-runtime-plan.md`, Phase 1).
Images are multi-arch (`linux/amd64`, `linux/arm64`) and run as `1000:1000` in
`/workspace`.

| Tag | PHP | Node |
|---|---|---|
| `ghcr.io/stratus/php:8.5-fpm-bookworm` | 8.5 | 22 |
| `ghcr.io/stratus/php:8.6-fpm-bookworm` | 8.6 | 22 |

`NODE_VERSION=24` is supported through the build arg for custom builds.

## Build

```sh
docker build --build-arg PHP_VERSION=8.5 --build-arg NODE_VERSION=22 \
  -t stratus/php:8.5-fpm-bookworm deploy/images/php
```

Multi-arch builds are defined in `.github/workflows/images.yml`. Local dev
uses `scripts/build-php-image.sh`, which builds the image and can push it to
the dev Zot registry and/or load it into kind:

```sh
scripts/build-php-image.sh --push 8.5          # build + push 127.0.0.1:5050/stratus/php:8.5-fpm-bookworm
scripts/build-php-image.sh --push --load-kind 8.5 8.6
```

Then point the control plane at the local image tag instead of `ghcr.io`:

```sh
STRATUS_BUILD_BASE_IMAGE_PHP=host.docker.internal:5050/stratus/php:8.5-fpm-bookworm
```

The Laravel Rust base image still uses `STRATUS_BUILD_BASE_IMAGE`; the two
overrides are separate so a dev stack serving both runtimes never substitutes
the Rust base image into a PHP build. The build-plan endpoint also reflects
the override.

## Smoke check

```sh
docker run --rm stratus/php:8.5-fpm-bookworm php-entrypoint --check
```

The entrypoint is a Phase 1 stub that validates PHP, Composer, Node, Nginx,
PHP-FPM, and the required extensions, then supervises Nginx (port 8080) +
PHP-FPM. Phase 3 replaces the runtime behavior (`.env` rendering, resource
env aliases, worker sizing, graceful drain).

## Labels

Every image carries:

- `org.opencontainers.image.title`, `description`, `source`, `licenses`,
  `base.name`
- `dev.stratus.runtime=php-laravel`
- `dev.stratus.php.version=<PHP_VERSION>`
- `dev.stratus.node.version=<NODE_VERSION>`
- `dev.stratus.user=1000:1000`

`scripts/test-php-image.py` checks the Dockerfile, runtime spec, workflow
matrix, entrypoint syntax, and tag/label snapshot against
`fixtures/expected-images.json`.
