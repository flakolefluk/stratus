# Build from the repository root:
#   docker build -f apps/control-plane/Dockerfile -t stratus/control-plane .

FROM node:22-bookworm AS assets
WORKDIR /app
COPY apps/control-plane/package.json apps/control-plane/package-lock.json* ./
RUN npm ci
COPY apps/control-plane/resources ./resources
COPY apps/control-plane/vite.config.ts apps/control-plane/tsconfig.json ./
RUN npm run build

FROM rust:1.100-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY crates/domain /app/crates/domain
COPY crates/secrets /app/crates/secrets
COPY packages/api/openapi.yaml /app/packages/api/openapi.yaml
COPY apps/control-plane /app/apps/control-plane
WORKDIR /app/apps/control-plane
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && apt-get install -y --no-install-recommends ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /app/apps/control-plane/target/release/stratus-control-plane /usr/local/bin/stratus-control-plane
COPY --from=builder /app/apps/control-plane/database /app/database
COPY --from=builder /app/apps/control-plane/resources/views /app/resources/views
COPY --from=assets /app/public /app/public

USER 1000:1000
EXPOSE 8000
CMD ["stratus-control-plane"]
