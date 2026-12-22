# Base images

v0.1 builds Laravel Rust apps on a Rust base image with Node for assets.

Images published from the public repository to GHCR by
`.github/workflows/images.yml`:

| Image | Contents |
|---|---|
| `ghcr.io/flakolefluk/stratus/rust:1.100-trixie` | Rust 1.100, cargo, Node 26, npm, git, ca-certificates |
| `ghcr.io/flakolefluk/stratus/php:8.5-fpm-trixie` | PHP 8.5 FPM, Nginx, Composer, Node 26, Laravel extensions (`php/`, v0.3) |
| `ghcr.io/flakolefluk/stratus/php:8.6-fpm-trixie` | PHP 8.6 FPM (default), Nginx, Composer, Node 26, Laravel extensions (`php/`, v0.3) |
| `ghcr.io/flakolefluk/stratus/php:8.5-octane-trixie` | PHP 8.5 FrankenPHP/Caddy Octane variant, Composer, Node 26, Laravel extensions (`php/`, v0.3) |
| `ghcr.io/flakolefluk/stratus/php:8.6-octane-trixie` | PHP 8.6 FrankenPHP/Caddy Octane variant (default), Composer, Node 26, Laravel extensions (`php/`, v0.3) |
| `ghcr.io/flakolefluk/stratus/go:1.27-trixie` | Go 1.27, Node 26, git, ca-certificates, tzdata on Debian trixie (`go/`, v0.4) |
| `ghcr.io/flakolefluk/stratus/node:26-trixie` | Post-v0.4 |
| `ghcr.io/flakolefluk/stratus/python:3.14-trixie` | Post-v0.4 |
| `ghcr.io/flakolefluk/stratus/ruby:4.0-trixie` | Post-v0.4 |

Rules:

- Multi-arch (`linux/amd64`, `linux/arm64`).
- Pin by digest in runtime specs.
- Rebuild weekly; publish SBOM and cosign signature.
- Never run as root.

Build the Rust base locally:

```sh
docker build -t stratus/rust:1.100-trixie deploy/images/rust
docker tag stratus/rust:1.100-trixie localhost:5000/stratus/rust:1.100-trixie
docker push localhost:5000/stratus/rust:1.100-trixie
```

A local builder can then use
`STRATUS_BUILD_BASE_IMAGE=host.docker.internal:5000/stratus/rust:1.100-trixie`.

Build the PHP base image from `deploy/images/php` locally (or push to the
dev Zot and load into kind):

```sh
scripts/build-php-image.sh --push 8.6
```

Then set `STRATUS_BUILD_BASE_IMAGE_PHP=host.docker.internal:5050/stratus/php:8.6-fpm-trixie`
(or `8.5`). PHP 8.6 is the default runtime-spec version. Add `--server octane`
to build the FrankenPHP variant (`8.6-octane-trixie`). See `php/README.md`
for labels, smoke checks, and the Node 24 build arg.

Build the Go base image from `deploy/images/go` locally (or push to the dev
Zot and load into kind):

```sh
scripts/build-go-image.sh --push
```

Then set `STRATUS_BUILD_BASE_IMAGE_GO=host.docker.internal:5050/stratus/go:1.27-trixie`.
See `go/README.md` for labels, toolchain details, and the Node 24 build arg.
