# Build from the repository root:
#   docker build -f services/wake-proxy/Dockerfile -t stratus/wake-proxy .

FROM rust:1.100-alpine AS builder
RUN apk add --no-cache build-base
WORKDIR /app
COPY services/wake-proxy/Cargo.toml services/wake-proxy/Cargo.lock ./
COPY services/wake-proxy/src ./src
RUN cargo build --release

FROM scratch
COPY --from=builder /app/target/release/stratus-wake-proxy /stratus-wake-proxy
USER 65532:65532
ENTRYPOINT ["/stratus-wake-proxy"]
