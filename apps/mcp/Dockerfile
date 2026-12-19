# Build from the repository root:
#   docker build -f apps/mcp/Dockerfile -t stratus/mcp .

FROM rust:1.100-bookworm AS builder
WORKDIR /app
COPY apps/mcp/Cargo.toml apps/mcp/Cargo.lock* ./
COPY apps/mcp/src ./src
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/target/release/stratus-mcp /usr/local/bin/stratus-mcp
RUN chmod 0755 /usr/local/bin/stratus-mcp
USER 1000:1000
EXPOSE 8080
CMD ["stratus-mcp", "--http", "0.0.0.0:8080"]
