# Local smoke-test image built from a prebuilt release binary.
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY stratus-operator /usr/local/bin/stratus-operator
USER 1000:1000
CMD ["stratus-operator"]
