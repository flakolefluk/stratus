# First install on a real host

The v0.1 acceptance target is Siren running at `https://app.example.com` on a
2 vCPU / 4 GB Linux host. This runbook is the shortest verified path; it has
not yet been executed on a host outside the development Mac, so treat it as the
current contract and report deviations.

Replace `example.com` and the host names with your own.

## 1. Prerequisites

- A Linux host with at least 2 vCPU / 4 GB RAM / 20 GB disk.
- A DNS provider where you can point `console.apps.example.com`,
  `*.apps.example.com` (application hosts), and `*.preview.apps.example.com`
  (preview hosts) at the host.
- Inbound TCP 80/443 reachable from the internet.
- `kubectl`, `helm` 3.14+, and the Stratus repository checked out.

## 2. Install k3s

```sh
curl -sfL https://get.k3s.io | sh -s - \
  --write-kubeconfig-mode 644 \
  --kubelet-arg pod-max-pids=512
export KUBECONFIG=/etc/rancher/k3s/k3s.yaml
kubectl get nodes
```

k3s bundles Traefik (the ingress class) and a default `local-path` StorageClass.
`pod-max-pids=512` caps how many processes/threads a tenant pod can create so a
fork bomb cannot exhaust the node. To add it to an existing k3s install, put:

```yaml
kubelet-arg:
  - pod-max-pids=512
```

in `/etc/rancher/k3s/config.yaml` and restart k3s (`systemctl restart k3s`).

## 3. Install CloudNativePG (bundled Postgres)

The chart's `postgres.mode=bundled` renders a CNPG `Cluster`. Install the
operator first:

```sh
kubectl apply --server-side -f \
  https://github.com/cloudnative-pg/cloudnative-pg/releases/download/v1.25.1/cnpg-1.25.1.yaml
kubectl -n cnpg-system rollout status deploy/cnpg-controller-manager
```

To use an external Postgres instead, skip this and set `postgres.mode=external`
with `postgres.url`.

## 4. Install cert-manager (console TLS)

```sh
kubectl apply -f \
  https://github.com/cert-manager/cert-manager/releases/download/v1.17.1/cert-manager.yaml
kubectl -n cert-manager rollout status deploy/cert-manager-webhook
```

The gateway can also serve application hosts from the built-in local CA for a
lab install; use a real issuer for public traffic.

## 5. Preflight

```sh
make preflight
```

It checks the cluster, nodes, storage, ingress, CNPG, cert-manager, RBAC, and
each node's kubelet `podPidsLimit` (warning if it is unlimited). Warnings name
the optional prerequisites; `STRATUS_PREFLIGHT_STRICT=1` makes them fatal.

## 6. One-command install (optional)

After k3s, `deploy/install/k3s.sh` installs CNPG, cert-manager, runs preflight,
and installs the chart:

```sh
STRATUS_DOMAIN=apps.example.com \
STRATUS_DASHBOARD_PASSWORD='choose-a-long-password' \
STRATUS_IMAGE_REPOSITORY=registry.example.com/stratus/control-plane \
STRATUS_OPERATOR_IMAGE_REPOSITORY=registry.example.com/stratus/operator \
STRATUS_GATEWAY_IMAGE_REPOSITORY=registry.example.com/stratus/gateway \
STRATUS_WAKE_PROXY_IMAGE_REPOSITORY=registry.example.com/stratus/wake-proxy \
STRATUS_IMAGE_TAG=0.1.0 \
  ./deploy/install/k3s.sh
```

`./deploy/install/k3s.sh --check` runs only the preflight. The password is
required; an empty value would disable the console login.

## 7. Install the chart

Images are not published yet. Build them on the host (or push them to a
registry you control) and point the chart at them:

```sh
docker build -f apps/control-plane/Dockerfile -t registry.example.com/stratus/control-plane:0.1.0 .
docker build -f services/operator/Dockerfile    -t registry.example.com/stratus/operator:0.1.0 .
docker build -f services/gateway/Dockerfile     -t registry.example.com/stratus/gateway:0.1.0 .
docker build -f services/wake-proxy/Dockerfile  -t registry.example.com/stratus/wake-proxy:0.1.0 .
docker push registry.example.com/stratus/control-plane:0.1.0
# ...push the other three
```

Then install (or use `make chart-publish` / `helm install oci://...` once the
chart is in your registry):

```sh
helm upgrade --install stratus deploy/helm/stratus \
  --namespace stratus-system --create-namespace \
  --set domain=apps.example.com \
  --set ingress.host=console.apps.example.com \
  --set image.repository=registry.example.com/stratus/control-plane \
  --set image.tag=0.1.0 \
  --set operator.image.repository=registry.example.com/stratus/operator \
  --set operator.image.tag=0.1.0 \
  --set gateway.image.repository=registry.example.com/stratus/gateway \
  --set gateway.image.tag=0.1.0 \
  --set operator.wakeProxyImage.repository=registry.example.com/stratus/wake-proxy \
  --set operator.wakeProxyImage.tag=0.1.0 \
  --set secrets.dashboardPassword='choose-a-long-password' \
  --set gateway.tls.certManagerIssuer=letsencrypt-prod
```

Keep `controlPlane.replicas=1` until the first install finishes: the migration
runs in an init container, so two starting pods would race it.

For private images, create the pull secret and set
`imagePullSecrets` through the environment registry API after the console is up,
or add the secret to the default ServiceAccount before installing.

## 8. Verify

```sh
kubectl -n stratus-system get pods
kubectl -n stratus-system logs deploy/stratus-control-plane -c migrate   # "N migrations ran"
kubectl -n stratus-system port-forward svc/stratus-control-plane 18000:80
curl -s http://127.0.0.1:18000/up
```

Open `https://console.apps.example.com`, sign in with the dashboard password
from the `stratus-secrets` Secret (`STRATUS_DASHBOARD_PASSWORD`), create the
organization, connect the repository, and deploy Siren.

## 9. Back up and restore the control plane

The control-plane Postgres holds every application, deployment, sealed secret,
token, and audit row. Back it up together with the sealing key:

```sh
./scripts/backup-control-plane.sh backup
# backups/control-plane-stratus-<timestamp>.sql (+ .sha256), mode 0600
```

By default the script runs `pg_dump` inside the cluster's Postgres
(`deploy/stratus-postgres` in namespace `default`, or a CNPG pod). Pass
`--pod <pod>` for a CNPG/bundled install in another namespace/release, or
`--url postgres://user:pass@host:5432/stratus` (or
`STRATUS_CONTROL_PLANE_DATABASE_URL`) to use a local `pg_dump`/`psql` against
an external database. It writes a plain SQL dump with `--clean --if-exists`,
so it can be restored into a fresh database or over an existing one.

Rehearse a restore into a scratch database, compare a few row counts, and drop
it:

```sh
./scripts/backup-control-plane.sh restore backups/control-plane-stratus-*.sql \
  --database stratus_restore_check
kubectl -n default exec deploy/stratus-postgres -- \
  psql -U postgres -d stratus_restore_check -tAc \
  "select count(*) from information_schema.tables where table_schema = 'public'"
kubectl -n default exec deploy/stratus-postgres -- \
  psql -U postgres -d postgres -c 'drop database stratus_restore_check'
```

The script refuses to overwrite an existing database unless `--force` is
passed (stop the control plane before restoring over `stratus`). Keep the
sealing key (`STRATUS_SECRET_KEY_FILE` or `STRATUS_SECRET_KEY`) with the
backup; sealed secrets are unreadable without it. See `docs/27` for the full
backup and restore order.

## 10. Upgrade and roll back

```sh
helm upgrade stratus deploy/helm/stratus -n stratus-system -f my-values.yaml
helm history stratus -n stratus-system
helm rollback stratus <revision> -n stratus-system
```

The new control-plane pod runs `migrate --force` before serving; config and
secret checksums roll the pod when values change. Database rollback is manual:
take a control-plane backup (section 9) before a major upgrade.

## 11. Teardown

```sh
helm uninstall stratus -n stratus-system
kubectl delete namespace stratus-system
```

CRDs and their data are cluster-scoped; delete them only when the cluster is
being retired.

## Known gaps

- Images and the chart are not published to a public registry yet.
- Public ACME/DNS automation is not wired; point records manually or use
  cert-manager with a DNS solver you configure.
- Bundled MySQL, SQS, and multi-node HA are not available in v0.1.
- `make preflight` is the fastest way to catch a missing prerequisite before
  the first `helm install`.

## Local install smoke test

Before touching a real host, `make install-local` installs a second release from
locally built images into the current kind cluster. It builds
`stratus/{control-plane,operator,gateway,wake-proxy}:local` from prebuilt Linux
binaries (`deploy/images/local`), loads them with `kind load`, and installs
against external Postgres/Valkey with CNPG, Zot, and BuildKit disabled by
default.

```sh
# Build the Linux binaries once (macOS binaries do not run in the image):
docker run --rm -v "$PWD":/src -v /tmp/stratus-linux-target:/target \
  -w /src rust:1.100-bookworm \
  cargo build --release --manifest-path apps/control-plane/Cargo.toml --bin stratus-control-plane
# …repeat for operator, gateway, wake-proxy, then:
STRATUS_BIN_DIR=/tmp/stratus-linux-bin make install-local
```

The script health-checks `/api/health` with the release host as `Host` (the app
rejects other hosts with 400) and prints the cleanup commands.

`STRATUS_INSTALL_POSTGRES=bundled` installs CloudNativePG and uses the chart's
bundled Postgres (`Cluster`) instead of the external database. The images are
pulled on the host and loaded into kind because in-node pulls can stall.
`STRATUS_INSTALL_REGISTRY=1` loads the local Zot image into kind and enables
the chart registry; it waits for the Deployment and probes `/v2/_catalog`
(`STRATUS_INSTALL_REGISTRY_IMAGE`/`STRATUS_INSTALL_REGISTRY_PORT` override the
image and health-check port). `STRATUS_INSTALL_BUILDKIT=1` enables the chart
BuildKit Deployment (reusing the kind-node image or loading it via
`STRATUS_INSTALL_BUILDKIT_IMAGE`) and runs `buildctl debug workers` when
`buildctl` is installed (`STRATUS_INSTALL_BUILDKIT_PORT` overrides the
port-forward port). A fresh node is still outside this smoke test.

## Browser access on the dev machine

The dev gateway answers by `Host` header, so a browser needs the names in
`/etc/hosts`:

```sh
make hosts        # appends siren.local + staging/pr-7/ws and flushes DNS (sudo)
make hosts-check  # report missing entries without changing anything
```

Then:

- http://siren.local:18084/siren
- http://staging.siren.local:18084/siren
- http://pr-7.siren.local:18084/siren
- Control plane: http://127.0.0.1:8000/login (`stratus-dev` in the dev script)

HTTPS on `:18443` uses the internal CA, so browsers warn until it is trusted;
use HTTP for local browsing.

## Agent fleet setup

After the first install:

1. Read `docs/13-agent-quickstart.md` and `/llms.txt` on the control plane.
2. Create a scoped token (`stratus token-create --name ... --scopes deploy --application ... --actor agent --budget 500 --allowed-clients 'stratus-cli/*'`).
3. Point agents at `stratus mcp-config claude` (or codex/cursor/opencode/json) for MCP, or the CLI with `STRATUS_TOKEN`.
4. Set the organization `notification_url` (Organizations page) and use `stratus org-webhook-test <org>`; approvals, budget warnings, usage spikes, and token-expiry alerts then retry through the delivery log.
5. Keep destructive actions behind approvals with `--require-approval`; humans decide with `stratus approval-decide` or the signed email link, and can bulk-decide in the dashboard.
