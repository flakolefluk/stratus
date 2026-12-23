# Stratus Helm chart

Installs the Stratus control plane, operator, gateway, Postgres (CloudNativePG),
Valkey, Zot registry, and rootless BuildKit.

## Prerequisites

- Kubernetes 1.30+ (k3s, EKS, GKE, AKS, on-prem)
- [CloudNativePG](https://cloudnative-pg.io/) operator (for bundled Postgres)
- [cert-manager](https://cert-manager.io/) (for console TLS)
- A default StorageClass
- An ingress controller (Traefik is bundled with k3s). With the default
  `gateway.edgeRouting.enabled=true`, the chart renders Traefik
  `IngressRoute`/`IngressRouteTCP` catch-alls to the gateway; for other
  ingress controllers or a cloud load balancer, set
  `gateway.edgeRouting.enabled=false` and `gateway.service.type=LoadBalancer`.

## Install

```sh
helm upgrade --install stratus deploy/helm/stratus \
  --namespace stratus-system \
  --create-namespace \
  --set domain=apps.example.com \
  --set ingress.host=console.apps.example.com \
  --set secrets.dashboardPassword='choose-a-long-password' \
  --set gateway.tls.enabled=true \
  --set gateway.tls.secretName=stratus-console-tls
```

The last two settings terminate application-host HTTPS in the gateway using
the console ingress TLS secret as its default certificate; the control plane
then issues per-domain certificates (local CA or configured ACME issuer) into
the gateway's SNI secret and rolls it. The console Ingress itself uses the
chart-managed self-signed Issuer by default, or the configured cluster issuer
when ACME/`gateway.tls.certManagerIssuer`/`ingress.clusterIssuer` is set.

## Image digests

Every first-party image — control plane (including the `migrate` init
container), operator, gateway, and wake proxy — can be pinned by digest:

```sh
helm upgrade --install stratus deploy/helm/stratus \
  --namespace stratus-system \
  --set image.repository=registry.example.com/stratus/control-plane \
  --set image.digest=sha256:<64 hex> \
  --set operator.image.repository=registry.example.com/stratus/operator \
  --set operator.image.digest=sha256:<64 hex> \
  --set gateway.image.repository=registry.example.com/stratus/gateway \
  --set gateway.image.digest=sha256:<64 hex> \
  --set operator.wakeProxyImage.repository=registry.example.com/stratus/wake-proxy \
  --set operator.wakeProxyImage.digest=sha256:<64 hex> \
  --set secrets.dashboardPassword='choose-a-long-password'
```

`digest` takes precedence over `tag` and renders `repository@sha256:...`;
leave it empty to keep tag-based pulls. The digest must be
`sha256:<64 hex characters>` (validated by the schema and template), and
`make chart-check` renders and verifies all four components with distinct
digests. Record the digests in `my-values.yaml` before an upgrade so the same
exact images can be reinstalled or rolled back to.

## Certificates

The console `Ingress` uses a cert-manager issuer selected in this order:
`ingress.clusterIssuer`, then `gateway.tls.certManagerIssuer`, then the
chart's ACME ClusterIssuer when `gateway.tls.acme.enabled=true`, and otherwise
a chart-managed self-signed `Issuer` (`<release>-console`) for lab installs.
Enable `gateway.tls.enabled=true` (with `gateway.tls.secretName` pointing at
the console TLS secret, e.g. `stratus-console-tls`) to terminate application
host HTTPS in the gateway. Traefik keeps the exact console host TLS route and
passes every other SNI hostname through to the gateway.

Per-domain certificates for application hosts come from the built-in local CA
by default. To issue through ACME (Let's Encrypt or any RFC 8555 server) with
cert-manager, enable the bundled ClusterIssuer:

```sh
helm upgrade --install stratus deploy/helm/stratus \
  --namespace stratus-system \
  --set domain=apps.example.com \
  --set ingress.host=console.apps.example.com \
  --set secrets.dashboardPassword='choose-a-long-password' \
  --set gateway.tls.enabled=true \
  --set gateway.tls.secretName=stratus-console-tls \
  --set gateway.tls.acme.enabled=true \
  --set gateway.tls.acme.email=ops@example.com \
  --set gateway.tls.acme.http01.ingressClass=traefik
```

This renders a `<release>-acme` ClusterIssuer, uses it for the console
Ingress, and sets `STRATUS_CERT_MANAGER_ISSUER` to it, so the control plane
creates one cert-manager `Certificate` per application host and copies the
result into the gateway's SNI secret. Use `gateway.tls.certManagerIssuer` (or
`ingress.clusterIssuer`) to use an existing issuer instead.

For wildcard certificates or split-horizon DNS, use DNS-01 instead:

```sh
  --set gateway.tls.acme.solver=dns01 \
  --set gateway.tls.acme.dns01.provider=route53 \
  --set gateway.tls.acme.dns01.secretRef=acme-dns-creds
```

The referenced Secret lives in the **cert-manager** namespace and must hold
`access-key-id`/`secret-access-key` (Route53) or `api-token` (Cloudflare).
HTTP-01 requires the challenge host to resolve to your ingress from outside
the cluster; NAT loopback or split-horizon setups can fail cert-manager's
self-check even though the ACME server would succeed.

## Image admission policy

Tenant pods (application, canary, preview, build, command, deploy-command,
and post-deploy) can be constrained at admission time with a Kubernetes
`ValidatingAdmissionPolicy` (GA in Kubernetes 1.30). Enable it explicitly:

```sh
helm upgrade --install stratus deploy/helm/stratus \
  --namespace stratus-system \
  --set domain=apps.example.com \
  --set ingress.host=console.apps.example.com \
  --set secrets.dashboardPassword='choose-a-long-password' \
  --set isolation.imagePolicy.enabled=true \
  --set 'isolation.imagePolicy.allowedPrefixes={ghcr.io/flakolefluk/stratus/,registry.example.com/team/}'
```

Add `--set isolation.imagePolicy.requireDigest=true` to reject tag-only
images (`image@sha256:<64 hex>` is required). At least one of
`requireDigest` or `allowedPrefixes` must be set; an empty enabled policy is
rejected at render time. The policy checks every container, init container,
and ephemeral container, fails closed (`failurePolicy: Fail`), and only
matches pods carrying Stratus tenant labels, so unlabelled system pods are
untouched. The policy is evaluated on pod creation/update; existing pods are
not re-admitted.

## Publishing

Package and push the chart to an OCI registry, then read it back:

```sh
make chart-publish
STRATUS_CHART_REGISTRY=127.0.0.1:5050/stratus make chart-publish
```

The default registry is `ghcr.io/flakolefluk/stratus/charts`. `--plain-http` is applied
automatically for `127.0.0.1`/`localhost` and can be forced with
`STRATUS_CHART_PLAIN_HTTP=1`. The target packages, pushes, and verifies the
published tag; it does not log in to a registry, so credentials remain an
operator decision.

The `Images` workflow publishes the chart when `deploy/helm/stratus/**` or the
chart/release scripts change (and on `workflow_dispatch`), then signs and
verifies the pushed digest keyless with cosign. Running it locally also writes
`dist/chart-digest.txt` with the pushed manifest digest so CI and operators can
sign or pin it.

`make chart-publish` writes the release supply-chain artifacts into `dist/`

- `dist/stratus-<version>.tgz` — the Helm chart package.
- `dist/sbom.cdx.json` — CycloneDX 1.5 SBOM from `scripts/sbom.py` (every
  `Cargo.lock` plus the provider's `go.sum`).
- `dist/secret-scan.json` — scan report from `scripts/secret-scan.py` with
  redacted previews; `status` must be `clean`.
- `dist/release-manifest.json` — version, SBOM/scan summaries, and sizes and
  SHA-256 digests of every artifact.
- `dist/SHA256SUMS` — checksums over the artifacts and manifest.
- `dist/stratus-<version>-release.tar.gz` — the chart, SBOM, scan report,
  manifest, and checksums in one tarball.

Verify a downloaded release directory and feed the SBOM to a scanner:

```sh
cd dist && shasum -a 256 -c SHA256SUMS   # or sha256sum -c SHA256SUMS
python3 -c 'import json; d=json.load(open("sbom.cdx.json")); print(d["bomFormat"], len(d["components"]))'
tar -xzf stratus-0.5.0-release.tar.gz -C /tmp/stratus-release
```

The Terraform provider release workflow uses the same
`scripts/release-artifacts.py` packaging and attaches the SBOM, secret scan,
manifest, checksums, and release tarball to its draft GitHub release.

## Signing

`make chart-sign` signs the published tag with a local cosign key or keyless:

```sh
COSIGN_PASSWORD=... cosign generate-key-pair --output-key-prefix dist/keys/cosign
STRATUS_CHART_REGISTRY=127.0.0.1:5050/stratus \
STRATUS_COSIGN_KEY=dist/keys/cosign.key \
STRATUS_COSIGN_PASSWORD=... make chart-sign
STRATUS_COSIGN_KEYLESS=1 make chart-sign   # ambient OIDC identity
```

The Images workflow signs every pushed image and chart digest keyless with
GitHub Actions OIDC and verifies each signature immediately. Verify a published
artifact yourself with `scripts/cosign-release.sh verify <repo>@sha256:...`, or
run cosign directly:

```sh
cosign verify ghcr.io/flakolefluk/stratus/charts/stratus@sha256:<digest> \
  --certificate-identity-regexp '^https://github\.com/flakolefluk/stratus/\.github/workflows/images\.yml@refs/heads/main$' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

Keys live under `dist/` (gitignored). Key signing stays local (`--tlog-upload=false`
with `--insecure-ignore-tlog=true` on verify); keyless signing records the
signature in the public Rekor transparency log. The expected signer can be
overridden with `STRATUS_COSIGN_IDENTITY_REGEXP` / `STRATUS_COSIGN_OIDC_ISSUER`.

## Multiple releases

Resource names default to `stratus-*`. A release with another name renders
`<release>-*` instead, so a second install can live in the same cluster (and,
with distinct namespaces, side by side with the first). CRDs and their group
are cluster-wide and shared; both releases use the same API version.

```sh
helm install staging deploy/helm/stratus -n staging --create-namespace \
  --set domain=staging.apps.example.com
```

## Upgrades

The control-plane pod runs `stratus-control-plane migrate --force` in a
`migrate` init container before the app starts, so `helm upgrade` applies new
migrations on the same rollout that replaces the pods. Migrations are
idempotent; set `controlPlane.migrations.enabled=false` only if you run them
yourself (for example from a pre-deploy Job).

```sh
# 1. Back up Postgres and the sealing key, and record the current digests.
./scripts/backup-control-plane.sh backup
helm get values stratus -n stratus-system -a > /tmp/stratus-values-current.yaml
kubectl -n stratus-system get deploy \
  -o custom-columns=NAME:.metadata.name,IMAGE:.spec.template.spec.containers[0].image

# 2. Pin the new image digests in my-values.yaml, keep one control-plane
#    replica, and upgrade in place.
helm upgrade stratus deploy/helm/stratus -n stratus-system -f my-values.yaml \
  --atomic --timeout 10m

# 3. Verify health, migrations, and a Siren deploy.
kubectl -n stratus-system logs deploy/stratus-control-plane -c migrate --tail=20
kubectl -n stratus-system rollout status deploy/stratus-control-plane
```

Upgrade order is control plane, then operator(s), then gateway; `--atomic`
rolls the release back on a failed pod rollout but does **not** undo database
migrations. Migrations are forward-only: roll back with
`helm rollback stratus <revision> -n stratus-system` only when no new migration
ran, otherwise roll forward with a fix. Keep `controlPlane.replicas=1` until
the new pod is ready so two pods do not race the migration, then scale out.
The complete compatibility and rollback checklist lives in `docs/28`.

```sh
helm history stratus -n stratus-system
helm rollback stratus <revision> -n stratus-system
```

## High availability

Run at least three schedulable nodes with the bundled CloudNativePG operator
and scale the stateless components:

```sh
helm upgrade stratus deploy/helm/stratus -n stratus-system -f my-values.yaml \
  --set postgres.instances=3 \
  --set controlPlane.replicas=2 \
  --set gateway.replicas=2 \
  --set operator.replicas=2 \
  --set mcp.replicas=2
```

- **Postgres:** CNPG runs three instances (one primary, two standbys) and
  fails over automatically. Place nodes in separate failure domains or use
  `topologySpreadConstraints` so instances do not share a node. Scale the
  CloudNativePG operator to 2 replicas
  (`kubectl -n cnpg-system scale deployment/cnpg-controller-manager --replicas=2`)
  so Postgres failover does not depend on a single operator pod; CNPG uses its
  own leader Lease.
- **Nodes:** use three k3s server nodes with embedded etcd (`--cluster-init`
  on the first server, then join additional `server` nodes) for API/etcd
  redundancy. Agent-only workers do not add control-plane redundancy.
- **Operator:** replicas coordinate through a `coordination.k8s.io/v1` Lease
  (`<release>-operator` in the release namespace). Only the leader reconciles;
  a standby takes over when the lease expires. Keep `operator.leaderElection`
  enabled.
- **Control plane:** the scheduler sidecar runs in each replica and uses
  database cache locks (`on_one_runner` + `without_overlapping`) so due tasks
  run once per minute. Run migrations with `controlPlane.replicas=1` first,
  then scale out (the chart keeps `APP_KEY`/`STRATUS_SECRET_KEY` stable).
- **Limitations:** bundled Valkey is a single replica, and Reverb presence is
  pinned to one pod until upstream Redis-backed presence lands. Use an external
  managed Redis/Valkey for cache HA.

## External dependencies

Every bundled stateful dependency can be replaced:

```sh
helm upgrade --install stratus deploy/helm/stratus \
  --set postgres.mode=external \
  --set postgres.host=my-postgres.example.com \
  --set valkey.enabled=false
```

Object storage is always external (S3/R2) in v0.1.

## Values

| Key | Default | Notes |
|---|---|---|
| `domain` | `apps.example.com` | Base domain for platform hostnames |
| `namespace` | release namespace | Override the namespace templates use |
| `image.repository` / `image.tag` / `image.digest` | control-plane / `0.5.0` / `""` | Control-plane and migrate init-container image; a `sha256:<64 hex>` digest overrides `tag` |
| `gateway.image.digest` | `""` | Pin the gateway image by digest instead of its tag |
| `operator.image.digest` | `""` | Pin the operator image by digest instead of its tag |
| `operator.wakeProxyImage.digest` | `""` | Pin the wake-proxy image by digest instead of its tag |
| `createNamespace` | `false` | Render a Namespace resource (install also supports `--create-namespace`) |
| `operator.enabled` | `true` | Disable when another operator already reconciles the cluster |
| `operator.leaderElection` | `true` | Lease-based leader election so only one operator replica reconciles at a time |
| `controlPlane.migrations.enabled` | `true` | Run `migrate --force` in a `migrate` init container before the app starts |
| `postgres.mode` | `bundled` | `bundled` or `external` |
| `postgres.instances` | `1` | CNPG instances; use `3` across nodes for Postgres HA |
| `postgres.storage` | `10Gi` | CNPG volume size |
| `valkey.enabled` | `true` | Bundled Valkey |
| `secrets.dashboardPassword` | required | Dashboard login password; an empty value would disable the gate |
| `secrets.kms.url` | `""` | Vault address used to unwrap `vault:v1:` key material |
| `secrets.kms.transitKey` | `""` | Vault Transit key name (`vault write transit/keys/<name>`) |
| `secrets.kms.token` | `""` | Vault token, stored in the chart Secret |
| `secrets.keyFile.secretName` | `""` | Mount a pre-existing Secret and read the sealing key from `secrets.keyFile.path` (KMS/CSI or external-secrets) |
| `scim.enabled` | `false` | SCIM 2.0 user/group provisioning at `/scim/v2` |
| `saml.enabled` | `false` | SAML 2.0 SP login at `/auth/saml` |
| `registry.enabled` | `true` | Bundled Zot registry |
| `buildkit.enabled` | `true` | Bundled rootless BuildKit |
| `ingress.enabled` | `true` | Console ingress |
| `ingress.className` | `traefik` | Ingress class |
| `ingress.host` | `console.apps.example.com` | Console hostname |
| `ingress.clusterIssuer` | `""` | ClusterIssuer for console TLS; falls back to `gateway.tls.certManagerIssuer`, the chart ACME issuer, then a self-signed Issuer |
| `gateway.service.type` | `ClusterIP` | Gateway Service type; use `LoadBalancer`/`NodePort` with `gateway.edgeRouting.enabled=false` for a direct cloud LB/external proxy |
| `gateway.rateLimit.rps` / `gateway.rateLimit.burst` | `50` / `100` | Gateway global per-host + client-IP token bucket; a hard ceiling that per-environment limits can only tighten |
| `gateway.edgeRouting.enabled` | `true` | Render Traefik HTTP catch-all and TLS passthrough catch-all to the gateway when `ingress.enabled` is true |
| `gateway.edgeRouting.httpEntryPoint` | `web` | Traefik HTTP entrypoint for the gateway catch-all |
| `gateway.edgeRouting.httpsEntryPoint` | `websecure` | Traefik HTTPS entrypoint for TLS passthrough |
| `gateway.tls.enabled` | `false` | Terminate application-host HTTPS in the gateway (`GATEWAY_TLS_ADDR`/cert mounts); the k3s installer enables it |
| `gateway.tls.secretName` | `""` | Default gateway certificate Secret (keys `tls.crt`/`tls.key`); empty uses `<release>-gateway-tls`; the installer sets `<release>-console-tls` |
| `security.apiRateLimitPerMinute` | `600` | Per-token API requests per minute; `0` disables |
| `isolation.buildRuntimeClass` | `""` | RuntimeClass for build Jobs (e.g. `gvisor`, validated with an in-cluster BuildKit build); install the runtime separately |
| `isolation.tenantRuntimeClass` | `""` | RuntimeClass for app pods and command/scheduler Jobs (gVisor/Kata) |
| `isolation.build.*` | 500m/1Gi/2Gi requests, 2/4Gi/10Gi limits | CPU, memory, and ephemeral-storage caps for build Jobs; the memory and disk limits are enforced (OOM kill, eviction) |
| `isolation.commands.*` | 100m/128Mi/512Mi requests, 1/1Gi/5Gi limits | Caps for one-off environment commands |
| `isolation.egress.blockMetadata` | `false` | NetworkPolicies that allow DNS and all egress except `169.254.0.0/16` (cloud metadata) for tenant pods and build/command Jobs; needs a CNI that enforces policy (Calico, Cilium) |
| `isolation.imagePolicy.enabled` | `false` | Render a `ValidatingAdmissionPolicy` for Stratus tenant pods; requires `requireDigest` or `allowedPrefixes` |
| `isolation.imagePolicy.requireDigest` | `false` | Require every tenant image to be pinned by digest (`@sha256:<64 hex>`) |
| `isolation.imagePolicy.allowedPrefixes` | `[]` | Allowed image-name prefixes, e.g. `ghcr.io/flakolefluk/stratus/`; empty allows any registry (subject to digest pinning) |
| `metrics.token` | `""` | Require this bearer token on `/metrics`; empty leaves the in-cluster endpoint open |
| `metrics.serviceMonitor.enabled` | `false` | Render a Prometheus Operator ServiceMonitor (needs the CRDs) |
| `metrics.prometheusRule.enabled` | `false` | Render alerts for control-plane down, 5xx ratio, stale audit checkpoints, and stale deploys |
| `podDisruptionBudgets.enabled` | `true` | Render PDBs when control plane, gateway, or operator has more than one replica |
| `networkPolicy.enabled` | `false` | Restrict inbound control-plane traffic to the namespace, ingress, and monitoring namespaces |
| `networkPolicy.ingressNamespace` | `ingress-nginx` | Namespace label allowed to reach the control plane |
| `networkPolicy.monitoringNamespace` | `monitoring` | Namespace allowed to scrape `/metrics` |
| `autoscaling.controlPlane.enabled` | `false` | Render a CPU HPA for the control plane |
| `topologySpreadConstraints` | `[]` | Applied to the control plane, gateway, and operator pods |
| `common.priorityClassName` | `""` | PriorityClass for the control plane, gateway, and operator |
| `common.nodeSelector` | `{}` | Node selector for those pods |
| `common.tolerations` | `[]` | Tolerations for those pods |
| `gateway.tls.certManagerIssuer` | `""` | Issue through an existing cert-manager ClusterIssuer instead of the local CA |
| `gateway.tls.acme.enabled` | `false` | Render an ACME ClusterIssuer and point the control plane at it |
| `gateway.tls.acme.name` | `""` | Issuer name; defaults to `<release>-acme` |
| `gateway.tls.acme.email` | `""` | ACME account email (required when enabled) |
| `gateway.tls.acme.server` | Let's Encrypt production | ACME directory URL |
| `gateway.tls.acme.solver` | `http01` | `http01` or `dns01` |
| `gateway.tls.acme.http01.ingressClass` | `nginx` | Ingress class for the HTTP-01 solver |
| `gateway.tls.acme.dns01.provider` | `""` | `route53` or `cloudflare` |
| `gateway.tls.acme.dns01.secretRef` | `""` | Credentials Secret in the cert-manager namespace |
| `gateway.resources` / `operator.resources` | `{}` | Container resource requests/limits |
| `metrics.dashboard.enabled` | `false` | Render a Grafana dashboard ConfigMap (`grafana_dashboard=1`) |
| `metrics.prometheusRule.queueDepthThreshold` | `100` | Queue-depth alert threshold |
| `metrics.prometheusRule.postgresConnectionSaturationThreshold` | `"0.8"` | Alert when Postgres connections / `max_connections` exceeds this ratio |
| `metrics.dashboard.labels` | `grafana_dashboard: "1"` | Labels on the dashboard ConfigMap for the Grafana sidecar |

The tenant `stratus-build-cache` PVC is created as a `pre-install,pre-upgrade`
hook with `helm.sh/resource-policy: keep`, so `helm install --wait` does not
block on its `WaitForFirstConsumer` binding; it persists across upgrades and
uninstalls, and a missing claim is recreated on the next `helm upgrade`
(delete it manually to clear the build cache).

Run `make chart-check` (lint plus render variants, including digest-pinned
first-party images and malformed-digest rejection) before changing the chart;
it runs in CI as well.
