# Local smoke-test image built from a prebuilt release binary.
# Stage `stratus-control-plane`, `database`, `views`, and `public` next to this
# Dockerfile (scripts/install-local-release.sh does it) and build that directory.
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && apt-get install -y --no-install-recommends ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY stratus-control-plane /usr/local/bin/stratus-control-plane
COPY database /app/database
COPY views /app/resources/views
COPY public /app/public

USER 1000:1000
EXPOSE 8000
CMD ["stratus-control-plane"]
