# First install on a real host

The v0.1 acceptance target is Siren running at `https://app.example.com` on a
2 vCPU / 4 GB Linux host (8 GB recommended for cold Rust builds; a 4 GB host
may need swap). This runbook is the shortest verified path; it has been
executed on a fresh Hetzner CX23 Ubuntu 24.04 host (loop 856).

Replace `example.com` and the host names with your own.

## 1. Prerequisites

- A Linux host with at least 2 vCPU / 4 GB RAM / 20 GB disk (8 GB RAM
  recommended for cold Rust builds; 4 GB hosts should add swap).
- A DNS provider where you can point `console.apps.example.com`,
  `*.apps.example.com` (application hosts and default `pr-<n>.apps.example.com`
  preview hosts; add a separate wildcard if you set
  `STRATUS_PREVIEW_HOST_SUFFIX`) at the host.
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
fork bomb cannot exhaust the node. For the bundled Zot registry (plain HTTP on
`stratus-registry.stratus-system.svc.cluster.local:5000`), configure a k3s
containerd mirror before installing (the `deploy/install/k3s.sh` script does
this automatically when run as root):

```yaml
# /etc/rancher/k3s/registries.yaml
# The bundled Zot Service is a NodePort (30500 by default); containerd cannot
# resolve cluster-DNS names for mirror endpoints.
mirrors:
  "stratus-registry.stratus-system.svc.cluster.local:5000":
    endpoint:
      - "http://<node-ip>:30500"
```

Then restart k3s so containerd picks it up. To add it to an existing k3s
install, put:

```yaml
kubelet-arg:
  - pod-max-pids=512
```

in `/etc/rancher/k3s/config.yaml` and restart k3s (`systemctl restart k3s`).

## 3. Install CloudNativePG (bundled Postgres)

The chart's `postgres.mode=bundled` renders a CNPG `Cluster`. Install the
operator first:

```sh
kubectl apply --server-side --force-conflicts -f \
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

The chart creates a self-signed `Issuer` and `Certificate` for the console
Ingress by default, so a lab install gets a working TLS secret (browsers warn
until it is trusted). For publicly trusted console/application certificates,
enable the chart ACME issuer (`gateway.tls.acme.enabled=true` with an email and
`solver=http01`/`dns01` for your DNS provider); the console Ingress and the
control plane then use the release ACME ClusterIssuer. The gateway can also
serve application hosts from the built-in local CA for a lab install; use a
real issuer for public traffic.

## 5. Preflight

```sh
make preflight
```

It checks the cluster, nodes, storage, ingress, CNPG, cert-manager, RBAC, and
each node's kubelet `podPidsLimit` (warning if it is unlimited). Warnings name
the optional prerequisites; `STRATUS_PREFLIGHT_STRICT=1` makes them fatal.

## 6. One-command install (optional)

After k3s, `deploy/install/k3s.sh` installs CNPG, cert-manager, runs preflight,
and installs the chart. The installer defaults to the published GHCR images
(`ghcr.io/flakolefluk/stratus/{control-plane,operator,gateway,wake-proxy,mcp}`);
the chart's default tag is `0.5.0` for the v0.5.0 release; for development
`main` builds pass a `sha-<full commit SHA>` tag or the five digest env vars
(`STRATUS_IMAGE_DIGEST`,
`STRATUS_OPERATOR_IMAGE_DIGEST`, `STRATUS_GATEWAY_IMAGE_DIGEST`,
`STRATUS_WAKE_PROXY_IMAGE_DIGEST`, `STRATUS_MCP_IMAGE_DIGEST`). Set the
repository overrides to install from a mirror:

```sh
STRATUS_DOMAIN=apps.example.com \
STRATUS_DASHBOARD_PASSWORD='choose-a-long-password' \
STRATUS_IMAGE_TAG=sha-<full-commit-sha> \
  ./deploy/install/k3s.sh
```

Override repositories for a mirror or a local registry:

```sh
STRATUS_IMAGE_REPOSITORY=registry.example.com/stratus/control-plane \
STRATUS_OPERATOR_IMAGE_REPOSITORY=registry.example.com/stratus/operator \
STRATUS_GATEWAY_IMAGE_REPOSITORY=registry.example.com/stratus/gateway \
STRATUS_WAKE_PROXY_IMAGE_REPOSITORY=registry.example.com/stratus/wake-proxy \
STRATUS_MCP_IMAGE_REPOSITORY=registry.example.com/stratus/mcp \
  ./deploy/install/k3s.sh
```

For an immutable install, set `STRATUS_IMAGE_DIGEST`,
`STRATUS_OPERATOR_IMAGE_DIGEST`, `STRATUS_GATEWAY_IMAGE_DIGEST`,
`STRATUS_WAKE_PROXY_IMAGE_DIGEST`, and `STRATUS_MCP_IMAGE_DIGEST`
(`sha256:<64 hex>`) instead of `STRATUS_IMAGE_TAG`; each takes precedence over
its component's tag.
`./deploy/install/k3s.sh --check` runs only the preflight. The password is
required; an empty value would disable the console login.

## 7. Install the chart

Official images are published by the `Images` workflow to
`ghcr.io/flakolefluk/stratus/{control-plane,operator,gateway,wake-proxy,mcp}`
(tags: moving dev alias `main` and immutable `sha-<full commit SHA>`; version
tags such as `0.5.0` are reserved for tagged releases published by the tag
`Release` workflow) along with the base images
`ghcr.io/flakolefluk/stratus/rust:1.100-trixie` and
`ghcr.io/flakolefluk/stratus/php:{8.5,8.6}-{fpm,octane}-trixie` and
`ghcr.io/flakolefluk/stratus/go:1.27-trixie` (Laravel Go 1.27 + Node 26). The chart
defaults to these repositories; override the tag/digest for a mirror, a
private registry, or a local build.

For a local build or mirror, build and push the five images and point the
chart at them:

```sh
docker build -f apps/control-plane/Dockerfile -t registry.example.com/stratus/control-plane:0.5.0 .
docker build -f services/operator/Dockerfile    -t registry.example.com/stratus/operator:0.5.0 .
docker build -f services/gateway/Dockerfile     -t registry.example.com/stratus/gateway:0.5.0 .
docker build -f services/wake-proxy/Dockerfile  -t registry.example.com/stratus/wake-proxy:0.5.0 .
docker build -f apps/mcp/Dockerfile             -t registry.example.com/stratus/mcp:0.5.0 .
docker push registry.example.com/stratus/control-plane:0.5.0
# ...push the other four
```

Record the published manifest digests (one per image) and pin them in the
chart. This is the recommended form: `*.digest` takes precedence over `*.tag`,
renders `repository@sha256:...`, and makes upgrades reproducible:

```sh
docker buildx imagetools inspect ghcr.io/flakolefluk/stratus/control-plane:sha-<full-commit-sha>
# ...repeat for operator, gateway, wake-proxy (or inspect registry.example.com/...)
```

Then install (or use `make chart-publish` / `helm install oci://...` once the
chart is in your registry):

```sh
helm upgrade --install stratus deploy/helm/stratus \
  --namespace stratus-system --create-namespace \
  --set domain=apps.example.com \
  --set ingress.host=console.apps.example.com \
  --set image.repository=ghcr.io/flakolefluk/stratus/control-plane \
  --set image.digest=sha256:<control-plane-hex> \
  --set operator.image.repository=ghcr.io/flakolefluk/stratus/operator \
  --set operator.image.digest=sha256:<operator-hex> \
  --set gateway.image.repository=ghcr.io/flakolefluk/stratus/gateway \
  --set gateway.image.digest=sha256:<gateway-hex> \
  --set operator.wakeProxyImage.repository=ghcr.io/flakolefluk/stratus/wake-proxy \
  --set operator.wakeProxyImage.digest=sha256:<wake-proxy-hex> \
  --set mcp.image.repository=ghcr.io/flakolefluk/stratus/mcp \
  --set mcp.image.digest=sha256:<mcp-hex> \
  --set secrets.dashboardPassword='choose-a-long-password' \
  --set gateway.tls.enabled=true \
  --set gateway.tls.secretName=stratus-console-tls
```

The default Traefik edge routing (`gateway.edgeRouting.enabled=true` and
`gateway.service.type=ClusterIP`) sends application/preview/custom hosts to
the gateway on :80 and passes TLS through on :443 while the exact console host
stays on the console Ingress. For a public trusted issuer add
`--set gateway.tls.acme.enabled=true --set gateway.tls.acme.email=ops@example.com
--set gateway.tls.acme.http01.ingressClass=traefik` (or point
`ingress.clusterIssuer` and `gateway.tls.certManagerIssuer` at an existing
ClusterIssuer). For a non-Traefik ingress or direct cloud load balancer, set
`gateway.edgeRouting.enabled=false` and `gateway.service.type=LoadBalancer`.

The chart deploys the remote MCP server (`stratus-mcp`, Streamable HTTP) at
`https://<ingress.host>/mcp` through the console ingress and sets
`STRATUS_MCP_URL` on the control plane so `GET /llms.txt` and
`stratus mcp-config` advertise it. `mcp.profile` (`admin` default, `deploy`,
`read`) curates the tool catalog; `mcp.allowedOrigins` sets browser Origin
checks; `mcp.enabled=false` omits the deployment, route, and MCP URL.

The `Images` workflow also publishes the Helm chart to
`oci://ghcr.io/flakolefluk/stratus/charts/stratus` on chart/release changes
(or `workflow_dispatch`) as a unique dev prerelease
`<chart-version>-dev.g<full commit SHA>` (for example
`0.5.0-dev.g<sha>`), signing it keyless with cosign. Version `0.5.0` is the
current release; for a development chart use the unique dev prerelease.
Or publish your own copy with `make chart-publish` (after
`helm registry login ghcr.io` with `packages:write`) and install it with its
version or digest:

```sh
make chart-publish
helm upgrade --install stratus oci://ghcr.io/flakolefluk/stratus/charts/stratus \
  --version 0.5.0-dev.g<full-commit-sha> --namespace stratus-system --create-namespace ...
```

Verify keyless signatures before installing. The `Images` workflow signs every
image and chart digest and verifies them with this identity; operators use the
same command (or `scripts/cosign-release.sh verify <repo>@sha256:...`; the same script's
`verify-sbom` checks the attached CycloneDX SBOM attestation):

```sh
cosign verify ghcr.io/flakolefluk/stratus/control-plane@sha256:<digest> \
  --certificate-identity-regexp '^https://github\.com/flakolefluk/stratus/\.github/workflows/images\.yml@refs/heads/main$' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
cosign verify ghcr.io/flakolefluk/stratus/charts/stratus@sha256:<chart-digest> \
  --certificate-identity-regexp '^https://github\.com/flakolefluk/stratus/\.github/workflows/images\.yml@refs/heads/main$' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

The chart job writes the pushed manifest digest to `dist/chart-digest.txt` and
uploads `release-chart` (chart, versioned docs site, SBOM, secret scan,
manifest, `SHA256SUMS`, and release bundle) as a workflow artifact.
`chart-publish.sh` honors `STRATUS_CHART_VERSION` for the dev prerelease
override; `rehearse-ghcr-install.sh` accepts `STRATUS_CHART_VERSION` and
`STRATUS_IMAGE_TAG` (or the digest overrides) for dev chart/tag pairs. See
[`docs/38-releasing-and-publishing.md`](38-releasing-and-publishing.md) for the
complete publishing and release runbook (no releases exist yet).

### Application registry: bundled Zot or external

Platform images (control plane, operator, gateway, wake proxy, base images)
come from GHCR. **Tenant app images built by Stratus from Git** go to the
application registry chosen at install time (ADR-0012):

| Mode | Chart values | Good for | Limits |
|---|---|---|---|
| **Bundled Zot (default)** | `registry.enabled=true`, `buildkit.enabled=true` (defaults) | Single-host/quickstart installs; no extra registry account | Single-cluster/single-node; RWO PVC; non-HA; images lost if the cluster/PVC is lost (rebuild from Git) |
| **External registry** | `--set registry.enabled=false --set registry.url=<registry> --set buildkit.enabled=false --set buildkit.addr=<addr>` | Multi-node/HA, multi-cluster, durable/shared registry (ECR/Harbor/GHCR/OCIR/central Zot) | Requires TLS/credentials and image pull secrets; node/build network access; operator owns registry HA/backups |

The chart renders the bundled Zot Deployment/PVC and rootless BuildKit only
when enabled; external mode wires `STRATUS_REGISTRY`, `STRATUS_REGISTRY_URL`,
`STRATUS_REGISTRY_INSECURE`, and optional `registry.credentials.*` /
`registry.caCert` into the control plane.

- **External registry values:** `--set registry.enabled=false --set
  registry.url=registry.example.com:5000 --set
  registry.credentials.username=robot --set
  registry.credentials.password=... --set registry.caCert="$(cat ca.pem)"`
  (use `registry.insecure=true` for plain HTTP or an untrusted cert, and
  `registry.apiUrl=http://...` when the retention API is not
  `https://<url>`).
- **Builds and pulls:** the control plane writes a short-lived per-Job
  `config.json` Secret, mounts it at `/run/stratus-registry` with
  `DOCKER_CONFIG` so BuildKit pushes with those credentials, and writes the
  optional CA into buildkitd config for the push/base-image hosts. On rollout
  it idempotently creates `stratus-registry-pull`
  (`kubernetes.io/dockerconfigjson`) in the namespace and attaches it to
  environment `imagePullSecrets` and deploy/schedule command Jobs; existing
  environment pull secrets are preserved. The control plane retention API
  uses the same username/password plus `STRATUS_REGISTRY_URL` and optional
  `STRATUS_REGISTRY_CA_CERT`.
- **Installer:** `STRATUS_REGISTRY_MODE=external` requires
  `STRATUS_REGISTRY_URL`; optional `STRATUS_REGISTRY_API_URL`,
  `STRATUS_REGISTRY_USERNAME` + `STRATUS_REGISTRY_PASSWORD`,
  `STRATUS_REGISTRY_INSECURE=true`, and `STRATUS_REGISTRY_CA_FILE` (PEM path)
  map to the values above. `STRATUS_BUILDKIT_MODE=external` +
  `STRATUS_BUILDKIT_ADDR` (or just the address) disables bundled BuildKit.
  Private-registry TLS still needs node trust (e.g. k3s `registries.yaml`)
  for kubelet pulls; `imagePullSecrets` carries credentials, not a CA bundle.
- **Migration:** switching modes does not copy existing images;
  rebuild/redeploy existing environments after switching.

> Live authenticated build/push/pull end-to-end validation against a private
> registry was verified on kind in loop 845 (authenticated Zot, pushed PHP
> fixture image, generated `stratus-registry-pull`, `/up` + `/fixture` through
> the gateway; see `docs/07`). The bundled-Zot default remains the supported
> single-host path for the first cold install.

Rehearse the published release on a local kind cluster before installing on a
real host: `scripts/rehearse-ghcr-install.sh` (`make ghcr-rehearsal`) resolves
the chart and four image digests from GHCR, verifies the chart (and image)
keyless signatures with cosign, installs the signed OCI chart pinned by digest
(`oci://ghcr.io/flakolefluk/stratus/charts/stratus@sha256:...`) into a
throwaway namespace, checks `/up`, `/api/health`, and the gateway, smoke-runs
the published operator and wake-proxy images, then removes the release,
namespace, and database. Set `STRATUS_COSIGN` if cosign is not on `PATH`;
`STRATUS_REHEARSAL_VERIFY_IMAGES=0` skips per-image signatures only while
rehearsing pre-signing digests (the chart is always verified).

Leave a digest empty to fall back to its `tag`. Keep `controlPlane.replicas=1`
until the first install finishes: the migration runs in an init container, so
two starting pods would race it.

`make chart-publish` also writes the release supply-chain artifacts next to the
chart package in `dist/` (`sbom.cdx.json`, `secret-scan.json`,
`release-manifest.json`, `SHA256SUMS`, and
`stratus-<version>-release.tar.gz`); verify them with
`cd dist && shasum -a 256 -c SHA256SUMS` before installing. The chart README
lists each file and how to consume it.

For private images, create the pull secret and set
`imagePullSecrets` through the environment registry API after the console is up,
or add the secret to the default ServiceAccount before installing.

The tenant `stratus-build-cache` PVC is a `WaitForFirstConsumer` claim that
stays `Pending` until the first build Job mounts it. The chart creates it as a
`pre-install,pre-upgrade` hook with `helm.sh/resource-policy: keep`, so
`helm install --wait` does not block on it; the claim persists across upgrades
and uninstalls, and a missing claim is recreated on the next `helm upgrade`
(delete it manually to drop the build cache).

### External databases and caches

Attach an existing server with `external: true` and a connection URL
(`url`). Optional `provider` presets validate the URL and apply safe TLS
defaults while storing `spec.externalProvider`:

- Databases: `generic` (unchanged), `aws-rds`, `aws-aurora`, `neon`
  (`postgres://`/`postgresql://`), `planetscale` (`mysql://`),
  `azure-flexible-server`, `gcp-cloud-sql`, and `digitalocean` (Postgres or
  MySQL). Non-generic presets default `sslmode=require` for Postgres and
  `ssl-mode=REQUIRED` for MySQL, and reject plaintext (`disable`/`DISABLED`)
  URLs.
- Caches: `generic`, `aws-elasticache` (`redis://` or `rediss://`), `upstash`
  and `azure-redis` (require `rediss://`), `gcp-memorystore`, and
  `digitalocean` (`redis://` or `rediss://`).

The normalized URL is written to the resource's `<name>-env` Secret alongside
the Laravel `DB_*`/`REDIS_*` aliases. Example:

```sh
stratus database-create siren --name siren-db --external \
  --provider neon --url 'postgres://user:pass@ep-example.neon.tech/siren'
stratus cache-create siren --name siren-cache --external \
  --provider upstash --url 'rediss://:pass@example.upstash.io:6379/0'
```

### Gateway rate limits

The gateway enforces a global per-host + client-IP token bucket configured by
the chart values `gateway.rateLimit.rps` (default `50`) and
`gateway.rateLimit.burst` (default `100`). Per-environment
`rateLimitPerSecond` / `rateLimitBurst` (`env-update
--rate-limit-per-second/--rate-limit-burst`) only **tighten** that ceiling:
the effective limit is the lower of the two. Raising the per-environment value
above the gateway global limit has no effect; raise `gateway.rateLimit` at
install/upgrade time when an environment needs a higher global ceiling.

### Prebuilt images and deploy commands

Platform-built images fall back to the runtime default deploy command
(migrations) on every deploy. Prebuilt image deploys (`env-create --image` or
`deploy --image`) are opt-in because their binary layout is unknown: they
**do not inherit** the runtime default. Set the environment's deploy command
explicitly (`env-update <env> --deploy-command '...'` or `env-create
--deploy-command '...'`) when the image needs migrations; doctor and the
deploy API/CLI return a warning when a prebuilt image has no deploy command.

### External SQS queues

Queue workers can attach to an existing SQS queue instead of the managed
Valkey queue (Stratus does not provision SQS):

```sh
stratus queue-create siren --name siren-sqs-worker --environment production \
  --backend sqs \
  --queue-url 'https://sqs.us-east-1.amazonaws.com/123456789012/siren-jobs' \
  --region us-east-1 \
  --access-key-id "$AWS_ACCESS_KEY_ID" \
  --secret-access-key "$AWS_SECRET_ACCESS_KEY"
```

Optional `--endpoint` targets a compatible API such as LocalStack. The
credentials are stored in the `<queue>-sqs` Secret; the operator injects
`SQS_QUEUE_URL`, `SQS_REGION`, `QUEUE_BACKEND=sqs`, `AWS_ACCESS_KEY_ID`, and
`AWS_SECRET_ACCESS_KEY` into the worker Deployment. Queue depth, history,
autoscaling, and alerts use the SQS API for SQS-backed queues.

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

### Automatic PR previews and deploy-on-push

The chart generates and preserves `GITHUB_WEBHOOK_SECRET` automatically, so
there is no manual secret to create. After install:

1. Connect GitHub once under **Organizations → GitHub** (or
   `stratus github-connect <org> --token <pat>`). Use a PAT with repo read
   access and webhook administration (classic `repo`, or `admin:repo_hook` plus
   repo read).
2. Create/update an application with a GitHub repository (`owner/name` or a
   GitHub clone URL), or pick one with the GitHub repository selector. Stratus
   automatically creates/updates the repository webhook for **Pull requests**
   and **Pushes** at `https://<console host>/api/webhooks/github`. Connecting
   GitHub also backfills webhooks for existing applications in the org.
3. Check or repair it any time with `stratus previews-setup <application>` (API:
   `POST /api/applications/{application}/previews/webhook`).
4. Optional PR comments: add `secrets.githubToken` (PAT with Issues/Pull
   requests write) to the Helm values and run `helm upgrade`.

Full behavior, manual webhook fallback, and environment knobs are in
`docs/11-github-previews.md`.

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
backup and restore order, and run `make dr-rehearsal`
(`scripts/rehearse-disaster-recovery.sh`) to rehearse a second-cluster restore
with a real registry end to end.

## 10. Upgrade and roll back

v0.1 upgrades are in place with `helm upgrade`; keep the release values in
`my-values.yaml` (with all five image digests pinned from section 7) so the
same config and images can be re-applied or rolled back to.

```sh
# 1. Back up the control plane and sealing key; record current values/digests.
./scripts/backup-control-plane.sh backup
helm get values stratus -n stratus-system -a > /tmp/stratus-values-prev.yaml
kubectl -n stratus-system get deploy \
  -o custom-columns=NAME:.metadata.name,IMAGE:.spec.template.spec.containers[0].image

# 2. Apply any CRD changes first (helm upgrade does not touch crds/), update the
#    image digests in my-values.yaml, keep one control-plane replica, and
#    upgrade. --atomic (newer Helm: --rollback-on-failure) rolls the release
#    back if the rollout fails.
kubectl apply --server-side --force-conflicts \
  -f deploy/helm/stratus/crds/stratus.yaml
helm upgrade stratus deploy/helm/stratus -n stratus-system -f my-values.yaml \
  --atomic --timeout 10m

# 3. Verify the migration init container and the rollout.
kubectl -n stratus-system logs deploy/stratus-control-plane -c migrate --tail=20
kubectl -n stratus-system rollout status deploy/stratus-control-plane
helm history stratus -n stratus-system
```

- **Config:** config and secret checksums roll the control-plane and operator
  pods when values change; re-run `stratus mcp-config` for clients if new
  tools/resources appear. Keep `controlPlane.replicas=1` during the migration
  and scale out only after the new pod is ready.
- **Migrations:** the `migrate` init container runs `stratus-control-plane
  migrate --force` before the app starts. Migrations are forward-only; set
  `controlPlane.migrations.enabled=false` only when running them yourself.
- **Rollback:** `helm rollback stratus <revision> -n stratus-system` or
  `helm upgrade ... -f` with the previous values/digests is safe only when no
  new migration ran. If a migration ran, roll forward with a fix instead. To
  restore the database, stop the control plane, restore the section 9 backup,
  and reinstall the old chart revision. Operator and gateway roll back to their
  old images against current CRs unless the CRD schema changed.
- **Compatibility and client upgrades:** see `docs/28-upgrade-guide.md` for the
  full pre-upgrade checklist, compatibility notes, and post-upgrade checks.

### High availability

A multi-node install needs at least three schedulable nodes. For API/etcd
redundancy use k3s embedded etcd with three server nodes (`--cluster-init` on
the first server, then join additional `server` nodes; agent-only workers do
not add API/etcd redundancy). On top of the chart defaults:

```sh
helm upgrade stratus deploy/helm/stratus -n stratus-system -f my-values.yaml \
  --set postgres.instances=3 \
  --set controlPlane.replicas=2 \
  --set gateway.replicas=2 \
  --set operator.replicas=2 \
  --set mcp.replicas=2
kubectl -n cnpg-system scale deployment/cnpg-controller-manager --replicas=2
```

- `operator.leaderElection` (default `true`) uses the `<release>-operator`
  Lease so only one operator replica reconciles; a standby takes over if the
  leader stops renewing.
- The control-plane scheduler sidecar runs in each replica and uses database
  cache locks (`on_one_runner` + `without_overlapping`) so due tasks run once
  per minute.
- Scale `cnpg-controller-manager` to 2 replicas so Postgres failover does not
  depend on a single operator pod. Bundled Valkey remains a single replica;
  Reverb presence is pinned to one pod (use external managed Redis/Valkey for
  cache HA).
- Keep `controlPlane.replicas=1` during a migration rollout, then scale out.
  Multi-node/HA failure drills are recorded in `docs/07` (loop 866); see the
  chart README for the full values.

## 11. Teardown

```sh
helm uninstall stratus -n stratus-system
kubectl delete namespace stratus-system
```

CRDs and their data are cluster-scoped; delete them only when the cluster is
being retired.

## Versioned docs site

Build and inspect the documentation for the chart version locally:

```sh
make docs-site     # writes dist/docs/0.4.0/ and dist/stratus-docs-0.4.0.tar.gz
make docs-check    # offline tests + link/anchor/determinism check
python3 -m http.server 8090 --bind 127.0.0.1 -d dist/docs
# open http://127.0.0.1:8090/0.4.0/ and /0.4.0/changelog.html
```

`chart-publish.sh` builds the same archive and attaches it to the release
manifest, `SHA256SUMS`, and release bundle. The archive extracts to the site
root (`index.html` version picker, `versions.json`, and `<version>/...`), so it
can be dropped onto any static host.

## Known gaps

- Public ACME/DNS-01 against a real provider is unverified; point records
  manually or configure cert-manager with a DNS solver and provider secret.
- Shared Reverb presence across nodes, real-cloud metadata denial, and the
  Terraform provider release/registry listing remain open. Real-host install
  and multi-node/HA validation (3-node embedded-etcd k3s + CNPG 3 instances +
  operator leader election) are done (loops 855-861, 865-866).
- `make preflight` is the fastest way to catch a missing prerequisite before
  the first `helm install`.

## Fresh-host VM rehearsal

Before a real cloud host is available, the one-command installer can be
rehearsed on a fresh Ubuntu 24.04 Linux VM using the published GHCR images.
The loop-854 rehearsal used a 4 vCPU / 6 GiB / 40 GiB Lima VM with k3s,
installed `helm`, cloned the repository, and ran `./deploy/install/k3s.sh`
with `STRATUS_DOMAIN`, `STRATUS_DASHBOARD_PASSWORD`, `STRATUS_IMAGE_TAG=main`,
and the five `STRATUS_*_IMAGE_DIGEST` overrides resolved from GHCR. It
validated preflight (0 warnings), CNPG, cert-manager, bundled Zot/BuildKit,
control-plane migrations, console TLS, Traefik edge routing to the gateway,
MCP 401, and console login. This de-risks the installer/chart but does not
replace real-host public DNS/ACME acceptance; see `docs/07` loop 854.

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
  -w /src rust:1.100-trixie \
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
3. Point agents at `stratus mcp-config claude` (or codex/cursor/opencode/json) for `https://<console host>/mcp`, or the CLI with `STRATUS_TOKEN`. The chart-managed MCP server validates each request's bearer token against the control plane.
4. Set the organization `notification_url` (Organizations page) and use `stratus org-webhook-test <org>`; approvals, budget warnings, usage spikes, and token-expiry alerts then retry through the delivery log.
5. Keep destructive actions behind approvals with `--require-approval`; humans decide with `stratus approval-decide` or the signed email link, and can bulk-decide in the dashboard.
