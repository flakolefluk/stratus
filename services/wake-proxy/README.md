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

The image is `FROM scratch` with a statically linked musl binary. Build it
from the repository root (the `Images` workflow publishes
`ghcr.io/flakolefluk/stratus/wake-proxy`):

```sh
docker build -f services/wake-proxy/Dockerfile -t stratus-wake-proxy:local .
```

Do not add a TCP readiness probe on the proxy port: the kubelet probe would
connect every few seconds, reset the idle timer, and keep the workload awake.
