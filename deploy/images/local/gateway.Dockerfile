# Local smoke-test image built from a prebuilt release binary.
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY stratus-gateway /usr/local/bin/stratus-gateway
USER 1000:1000
EXPOSE 8080 8443 9090
CMD ["stratus-gateway"]
