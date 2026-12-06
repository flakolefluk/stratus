# Stratus wake proxy

A small TCP proxy that lets managed databases and caches sleep when idle.

The operator creates one `<name>-wake` Deployment per resource with
`sleepAfterSeconds` set, and points the resource's Service at it:

```
client → Service <name> → wake proxy → Service <name>-direct → Postgres/Valkey Pod
```

On a TCP connection the proxy:

1. reads its target Deployment and scales it to 1 if it is at 0 (clearing the
   `stratus.dev/asleep` annotation);
2. waits for a ready endpoint on `<name>-direct`;
3. splices bytes in both directions.

After `WAKE_SLEEP_AFTER_SECONDS` with no active connection it sets
`stratus.dev/asleep=true` and scales the target Deployment to 0. The operator
preserves that replica count and reports `status.sleeping`.

## Configuration

| Variable | Meaning |
|---|---|
| `WAKE_PROXY_LISTEN` | Address to listen on, e.g. `0.0.0.0:5432` |
| `WAKE_TARGET_DEPLOYMENT` | Deployment to scale, e.g. `siren-db` |
| `WAKE_TARGET_NAMESPACE` | Namespace of the Deployment and Services |
| `WAKE_TARGET_SERVICE` | Direct Service with the workload endpoints, e.g. `siren-db-direct` |
| `WAKE_TARGET_PORT` | Workload port (`5432` Postgres, `6379` Valkey) |
| `WAKE_SLEEP_AFTER_SECONDS` | Idle seconds before scaling to zero; 0 disables |
| `WAKE_TIMEOUT_SECONDS` | How long a connection waits for a ready endpoint (default 90) |

The proxy runs with the shared `stratus-wake-proxy` ServiceAccount. Its
namespaced Role may `get`/`patch` Deployments and `get`/`list`/`watch` Endpoints
and Pods.

## Image

The binary is statically linked and the image is `FROM scratch`:

```sh
RUSTFLAGS="-C linker=rust-lld" \
  cargo build --target aarch64-unknown-linux-musl \
  --manifest-path services/wake-proxy/Cargo.toml

cp target/aarch64-unknown-linux-musl/debug/stratus-wake-proxy services/wake-proxy/
docker build -t stratus-wake-proxy:local services/wake-proxy
```

Cross-compiling `ring` needs a musl C compiler; on macOS, point
`CC_aarch64_unknown_linux_musl` at a `zig cc -target aarch64-linux-musl`
wrapper. Import the image into kind with `docker save` → `docker cp` →
`ctr -n k8s.io images import`.

Do not add a TCP readiness probe on the proxy port: the kubelet probe would
connect every few seconds, reset the idle timer, and keep the workload awake.
