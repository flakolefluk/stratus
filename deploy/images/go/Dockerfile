# syntax=docker/dockerfile:1
# Stratus Laravel Go base image: Go 1.27 + Node, Debian trixie.
#
# Build args:
#   GO_VERSION    1.27 (default) -> ghcr.io/flakolefluk/stratus/go:1.27-trixie
#   NODE_VERSION  26 (default) or 24 (minimum)
#
# The final stage is a slim Debian runtime carrying the Go toolchain and Node
# from the builder stage, so generated app builds can run `go build` and
# `npm run build` in one place. See deploy/images/go/README.md and
# docs/39-laravel-go-runtime-plan.md.

ARG GO_VERSION=1.27
ARG NODE_VERSION=26

FROM golang:${GO_VERSION}-trixie AS builder

ARG GO_VERSION
ARG NODE_VERSION

ENV DEBIAN_FRONTEND=noninteractive

RUN set -eux; \
    apt-get update; \
    apt-get upgrade -y --no-install-recommends; \
    apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
        git \
        gnupg; \
    curl -fsSL "https://deb.nodesource.com/setup_${NODE_VERSION}.x" | bash -; \
    apt-get install -y --no-install-recommends nodejs; \
    npm install -g npm@12.2.3; \
    npm cache clean --force; \
    rm -rf /var/lib/apt/lists/*; \
    go version; \
    node --version; \
    npm --version

FROM debian:trixie-slim AS runtime

ARG GO_VERSION
ARG NODE_VERSION

LABEL org.opencontainers.image.title="Stratus Go base image" \
      org.opencontainers.image.description="Go 1.27 + Node Laravel Go build/runtime base" \
      org.opencontainers.image.source="https://github.com/flakolefluk/stratus" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.base.name="docker.io/library/debian:trixie-slim" \
      dev.stratus.runtime="laravel-go" \
      dev.stratus.go.version="${GO_VERSION}" \
      dev.stratus.node.version="${NODE_VERSION}" \
      dev.stratus.user="1000:1000"

ENV DEBIAN_FRONTEND=noninteractive

RUN set -eux; \
    apt-get update; \
    apt-get upgrade -y --no-install-recommends; \
    apt-get install -y --no-install-recommends \
        ca-certificates \
        git \
        libatomic1 \
        libstdc++6 \
        tzdata; \
    rm -rf /var/lib/apt/lists/*

COPY --from=builder /usr/local/go /usr/local/go
COPY --from=builder /usr/bin/node /usr/bin/node
COPY --from=builder /usr/lib/node_modules /usr/lib/node_modules

# COPY dereferences symlinks from the builder stage, so recreate the npm/npx
# entry points as symlinks into the copied node_modules tree.
RUN ln -sf ../lib/node_modules/npm/bin/npm-cli.js /usr/bin/npm \
    && ln -sf ../lib/node_modules/npm/bin/npx-cli.js /usr/bin/npx

RUN groupadd --gid 1000 app \
    && useradd --uid 1000 --gid 1000 --create-home --home-dir /home/app --shell /bin/bash app \
    && mkdir -p /workspace/public /workspace/storage /go \
    && chown -R 1000:1000 /workspace /home/app /go

ENV PATH=/usr/local/go/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    GOTOOLCHAIN=local \
    GOPATH=/go \
    GOCACHE=/tmp/go-build \
    CGO_ENABLED=0 \
    APP_ENV=production \
    APP_DEBUG=false \
    SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8080 \
    APP_BASE_PATH=/workspace

WORKDIR /workspace
USER 1000:1000
EXPOSE 8080
STOPSIGNAL SIGTERM
CMD ["/usr/local/bin/app"]
