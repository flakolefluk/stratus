# Base images

v0.1 builds Laravel Rust apps on a Rust base image with Node for assets.

Planned images:

| Image | Contents |
|---|---|
| `ghcr.io/stratus/rust:1.100-bookworm` | Rust 1.100, cargo, Node 22, npm, git, ca-certificates |
| `ghcr.io/stratus/php:8.5-fpm-bookworm` | Post-v0.1 (PHP runtime) |
| `ghcr.io/stratus/node:26-bookworm` | Post-v0.1 |
| `ghcr.io/stratus/python:3.14-bookworm` | Post-v0.1 |
| `ghcr.io/stratus/ruby:4.0-bookworm` | Post-v0.1 |
| `ghcr.io/stratus/go:1.27-bookworm` | Post-v0.1 |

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
