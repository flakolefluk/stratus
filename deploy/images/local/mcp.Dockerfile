# Local image for the install smoke test; the binary is built on the host.
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get upgrade -y --no-install-recommends \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --chmod=0755 stratus-mcp /usr/local/bin/stratus-mcp
USER 1000:1000
EXPOSE 8080
CMD ["stratus-mcp", "--http", "0.0.0.0:8080"]
