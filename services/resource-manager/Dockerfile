# Build from the repository root:
#   docker build -f services/resource-manager/Dockerfile -t stratus/resource-manager .

FROM rust:1.100-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY crates/domain /app/crates/domain
COPY services/resource-manager /app/services/resource-manager
WORKDIR /app/services/resource-manager
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/services/resource-manager/target/release/stratus-resource-manager /usr/local/bin/stratus-resource-manager
USER 1000:1000
CMD ["stratus-resource-manager"]
