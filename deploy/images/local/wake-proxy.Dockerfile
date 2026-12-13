# Local smoke-test image built from a prebuilt release binary.
FROM scratch
COPY stratus-wake-proxy /stratus-wake-proxy
USER 65532:65532
ENTRYPOINT ["/stratus-wake-proxy"]
