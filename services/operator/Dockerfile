# Build from the repository root:
#   docker build -f services/operator/Dockerfile -t stratus/operator .

FROM rust:1.100-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY crates/domain /app/crates/domain
COPY crates/secrets /app/crates/secrets
COPY services/operator /app/services/operator
WORKDIR /app/services/operator
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/services/operator/target/release/stratus-operator /usr/local/bin/stratus-operator
USER 1000:1000
CMD ["stratus-operator"]
