# Build Siren for the Stratus dev cluster.
# Context: ../laravel-rust/siren
#   docker build -f deploy/dev/kind/siren.Dockerfile -t siren:local ../laravel-rust/siren

FROM node:26-bookworm AS assets
WORKDIR /app
COPY package.json package-lock.json vite.config.ts tsconfig.json ./
RUN npm ci
COPY resources ./resources
RUN npm run build

FROM rust:1.100-bookworm AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY database ./database
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && apt-get install -y --no-install-recommends ca-certificates libssl3 tzdata \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /app/target/release/siren ./siren
COPY --from=builder /app/database ./database
COPY --from=assets /app/public ./public
COPY resources/views ./resources/views

RUN mkdir -p storage/logs storage/framework/cache storage/framework/sessions storage/framework/views storage/app

ENV SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8080 \
    APP_ENV=production \
    APP_DEBUG=false

EXPOSE 8080
CMD ["./siren"]
