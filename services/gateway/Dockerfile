# syntax=docker/dockerfile:1.7
# Build from the repository root:
#   docker build -f services/gateway/Dockerfile -t gateway:linux .

FROM rust:1.100-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY crates/domain /app/crates/domain
COPY services/gateway /app/services/gateway
WORKDIR /app/services/gateway
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/services/gateway/target \
    cargo build --release \
    && cp target/release/stratus-gateway /stratus-gateway

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /stratus-gateway /usr/local/bin/stratus-gateway
USER 1000:1000
EXPOSE 8080
CMD ["stratus-gateway"]
