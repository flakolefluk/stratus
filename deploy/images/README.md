# Base images

v0.1 builds Laravel Rust apps on a Rust base image with Node for assets.

Images published from the public repository to GHCR by
`.github/workflows/images.yml`:

| Image | Contents |
|---|---|
| `ghcr.io/flakolefluk/stratus/rust:1.100-bookworm` | Rust 1.100, cargo, Node 26, npm, git, ca-certificates |
| `ghcr.io/flakolefluk/stratus/php:8.5-fpm-bookworm` | PHP 8.5 FPM, Nginx, Composer, Node 26, Laravel extensions (`php/`, v0.3) |
| `ghcr.io/flakolefluk/stratus/php:8.6-fpm-bookworm` | PHP 8.6 FPM (default), Nginx, Composer, Node 26, Laravel extensions (`php/`, v0.3) |
| `ghcr.io/flakolefluk/stratus/php:8.5-octane-bookworm` | PHP 8.5 FrankenPHP/Caddy Octane variant, Composer, Node 26, Laravel extensions (`php/`, v0.3) |
| `ghcr.io/flakolefluk/stratus/php:8.6-octane-bookworm` | PHP 8.6 FrankenPHP/Caddy Octane variant (default), Composer, Node 26, Laravel extensions (`php/`, v0.3) |
| `ghcr.io/flakolefluk/stratus/node:26-bookworm` | Post-v0.1 |
| `ghcr.io/flakolefluk/stratus/python:3.14-bookworm` | Post-v0.1 |
| `ghcr.io/flakolefluk/stratus/ruby:4.0-bookworm` | Post-v0.1 |
| `ghcr.io/flakolefluk/stratus/go:1.27-bookworm` | Post-v0.1 |

Rules:

- Multi-arch (`linux/amd64`, `linux/arm64`).
- Pin by digest in runtime specs.
- Rebuild weekly; publish SBOM and cosign signature.
- Never run as root.

Build the Rust base locally:

```sh
docker build -t stratus/rust:1.100-bookworm deploy/images/rust
docker tag stratus/rust:1.100-bookworm localhost:5000/stratus/rust:1.100-bookworm
docker push localhost:5000/stratus/rust:1.100-bookworm
```

A local builder can then use
`STRATUS_BUILD_BASE_IMAGE=host.docker.internal:5000/stratus/rust:1.100-bookworm`.

Build the PHP base image from `deploy/images/php` locally (or push to the
dev Zot and load into kind):

```sh
scripts/build-php-image.sh --push 8.6
```

Then set `STRATUS_BUILD_BASE_IMAGE_PHP=host.docker.internal:5050/stratus/php:8.6-fpm-bookworm`
(or `8.5`). PHP 8.6 is the default runtime-spec version. Add `--server octane`
to build the FrankenPHP variant (`8.6-octane-bookworm`). See `php/README.md`
for labels, smoke checks, and the Node 24 build arg.
