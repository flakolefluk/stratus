# Under the hood: what Laravel Cloud actually runs, and how to make it portable

> The short answer: **Laravel Cloud is a hybrid.** It uses managed AWS/external services for commodity infrastructure and writes its own Kubernetes operators for the parts that define the product. It does **not** use ElastiCache or RDS for its default MySQL/Valkey; it runs MySQL and Valkey itself. Postgres is the exception: it's Neon.

---

## 1. The actual stack

| Capability | What Laravel Cloud uses | Managed or self-packaged? | Notes |
|---|---|---|---|
| **Compute** | EKS + EC2 (Graviton) | Managed AWS + own operators | One EKS cluster per AWS account; account sharding |
| **Container runtime** | containerd on EKS + a custom checkpoint/restore runtime | Managed + self-packaged | CRIU-based wake |
| **App/worker scheduling** | Kubernetes Deployments, reconciled by a Go "App Operator" | Self-packaged | Operator polls an internal API for desired state |
| **Builds** | Go operator clones, runs build commands, bakes image, pushes to ECR | Self-packaged + managed registry | No Lambda |
| **Control-plane queue** | SQS FIFO | Managed AWS | Deploy jobs go through SQS FIFO |
| **Managed queues** | SQS standard + FIFO, a shared poller fleet, worker pods | Managed AWS + self-packaged | Cloud owns the queue driver; `QUEUE_CONNECTION=cloud` |
| **Scale-to-zero** | CRIU checkpoint/restore of the app container; a central scheduler wakes apps for cron | Self-packaged | Wakes in hundreds of ms; DB/cache wake on TCP |
| **MySQL** | **Own MySQL Operator** on Kubernetes, EBS volumes, snapshots | Self-packaged + EBS | Not RDS |
| **Postgres** | **Neon** Serverless Postgres | Managed external | Not self-hosted |
| **Valkey** | **Own managed Valkey** (operated by Laravel) | Self-packaged | Not ElastiCache by default; ElastiCache is Private Cloud only |
| **Object storage** | **Cloudflare R2** | Managed external | S3-compatible |
| **WebSockets** | **Laravel Reverb** clusters | Self-packaged OSS | Pusher protocol |
| **Edge / CDN / WAF** | **Cloudflare** (Tunnel origin) | Managed external | 335 cities |
| **Routing** | Cloudflare Tunnel → internal Nginx router → app (Nginx or Caddy) | Managed + self-packaged | They deleted their homegrown NLB/Nginx/KV layer |
| **Registry** | ECR | Managed AWS | |
| **Secrets** | AWS KMS for org key material | Managed AWS | Client-side libsodium sealing |
| **Email** | Resend | Managed external | |
| **Error tracking** | Native Laravel packages + internal pipeline | Self-packaged | Issues (beta) |
| **DNS / domains** | Cloudflare + registrar partner | Managed external | |
| **Networking** | VPC in a separate account, shared via RAM; IPv6; TGW/peering | Managed AWS | |
| **Node packing / HA** | Karpenter, `MostAllocated`, custom PDB operator | Managed + self-packaged | Zero-downtime node drains |
| **Private Cloud** | Dedicated AWS account, VPC, EKS, RDS, ElastiCache, static egress | Managed AWS | The "bring your own account" tier |

Read the pattern:

- **Managed for commodities:** EKS, EC2, EBS, ECR, SQS, KMS, VPC, Cloudflare, R2, Neon, Resend.
- **Self-packaged for the product:** app operator, MySQL operator, Valkey, scale-to-zero runtime, Reverb clusters, routing, queue poller fleet.
- **Not used by default:** RDS, ElastiCache, Lambda. RDS/ElastiCache exist only for Private Cloud; Lambda was explicitly rejected.

---

## 2. Why the hybrid

Three rules seem to drive the choices:

1. **Buy the undifferentiated heavy lifting.** They don't want to operate a container orchestrator, a registry, a message broker, a CDN, or an object store. EKS/ECR/SQS/Cloudflare/R2 are cheaper than building them and better than a small team can run.
2. **Own the parts that shape the developer experience.** The deploy state machine, the MySQL lifecycle, the Valkey wake behavior, and scale-to-zero are product features. If they outsourced those, they'd inherit someone else's limits (e.g., RDS can't scale to zero; ElastiCache can't snapshot/restore into a sleeping cache; Lambda can't run long jobs).
3. **Prefer an operator when the primitive doesn't exist.** MySQL scale-to-zero with per-cluster EBS, storage auto-upsizing, credential rotation, and a proxy isn't an off-the-shelf AWS product. So they wrote an operator. Same for the app lifecycle and the CRIU runtime.

This is the key lesson for an OSS clone: **portability is not "use the same managed services." It is "offer the same primitives with pluggable implementations."**

---

## 3. The portability problem

If we copied Laravel Cloud's stack literally, the "self-hosted" version would require:

- an AWS account (EKS, ECR, SQS, EBS, KMS),
- a Cloudflare account (Tunnel, edge, R2),
- a Neon account (Postgres),
- a Resend account (email),
- and a CRIU-capable container runtime.

That is not "anywhere." It is "AWS + four SaaS vendors."

So the OSS design must invert the defaults:

- **Default:** open-source primitives running inside the user's Kubernetes cluster.
- **Optional:** managed adapters for users who already have AWS/Cloudflare/Neon/Resend and want to use them.

Every capability becomes an interface with at least two implementations.

---

## 4. The OSS mapping

| Capability | Laravel Cloud | OSS default (in-cluster) | Optional managed adapter |
|---|---|---|---|
| **Orchestration** | EKS | **k3s / any conformant Kubernetes** | EKS, GKE, AKS |
| **Build** | App Operator + ECR | **BuildKit** (rootless) + **Zot/Harbor/Distribution** | ECR, GHCR, ACR |
| **Control-plane queue** | SQS FIFO | **Postgres or Valkey** (Laravel queue) | SQS |
| **Managed queues** | SQS + poller fleet | **Redis/Valkey queue + worker autoscaler** (v1); **NATS JetStream** later | SQS |
| **Scale-to-zero** | CRIU checkpoint/restore | **Gateway wake proxy + K8s scale-to-0** (no CRIU in v1); optional CRIU later | Knative, Cloud Run |
| **MySQL** | Own operator + EBS | **Percona XtraDB Cluster Operator** or **MySQL Operator**; single-node for dev | RDS/Aurora |
| **Postgres** | Neon | **CloudNativePG** (HA, PITR, PgBouncer) | Neon, RDS |
| **Valkey** | Own managed Valkey | **Valkey Helm/Operator + PVC**, snapshot before sleep | ElastiCache |
| **Object storage** | R2 | **External S3-compatible** (R2/S3/MinIO); optional **SeaweedFS** | S3, R2 |
| **WebSockets** | Reverb | **Laravel Reverb** | Pusher, Ably |
| **Edge / TLS** | Cloudflare | **Caddy / Envoy Gateway / Traefik + cert-manager**; optional Cloudflare | Cloudflare |
| **DNS** | Cloudflare | **external-dns** (Cloudflare, Route53, RFC2136) | — |
| **Secrets** | KMS | **K8s Secrets + External Secrets/SealedSecrets + age/Vault** | KMS, Vault |
| **Registry** | ECR | **Zot** (small, OCI-native) or Harbor | ECR, GHCR |
| **Observability** | Internal | **Prometheus + Loki + Tempo + Grafana** (optional bundle) | Datadog, Better Stack |
| **Email** | Resend | **SMTP** or **Resend** | SES, Postmark |
| **Error tracking** | Native | **GlitchTip** integration; native later | Sentry |

Two rules for the mapping:

- **Never bundle stateful infrastructure you can't operate well.** Bundling Postgres via CloudNativePG is reasonable. Bundling object storage or a message broker is not; make it external by default.
- **Make every bundled component optional.** The Helm chart should support "bring your own Postgres/MySQL/Valkey/S3/registry" from day one.

---

## 5. Reference architecture: the whole thing on Kubernetes

This is the "anywhere we can run the whole thing" install.

### 5.1 Namespaces

```
stratus-system
├─ control-plane (web, worker, scheduler)
├─ operator (reconciles App/Environment/Release/Domain/Database/Cache/Queue)
├─ gateway (Envoy Gateway or Caddy) + cert-manager + external-dns
├─ buildkit (rootless) + zot (registry)
├─ cloudnative-pg operator + Postgres cluster (control DB + tenant DBs)
├─ valkey (operator/StatefulSet)
├─ seaweedfs (optional; S3-compatible)
└─ observability (Prometheus, Loki, Grafana — optional)

stratus-tenants (or per-org/env namespaces)
├─ app Deployments + Services
├─ PVCs (only for stateful resources)
├─ NetworkPolicies
├─ ResourceQuotas + LimitRanges
└─ PodSecurity: restricted
```

### 5.2 CRDs (data-plane API)

```
App            repo, branch, rootDir, build/start, envRefs, port
Environment    appRef, settings, targetRef, resources
Release        image digest, env snapshot, status
Domain         hostname, TLS, verification
Database       engine, version, size, storage, backup policy
Cache          size, eviction, sleep policy
Queue          name, FIFO, workers, autoscaling
Preview        PR ref, parent environment
```

The **control plane is the source of truth**; CRDs are a projection. The operator watches CRDs and reports status. This gives `kubectl`/GitOps visibility without duplicating state.

### 5.3 Install

```
# single VPS
curl -sfL https://get.k3s.io | sh -
helm install stratus oci://ghcr.io/flakolefluk/stratus/charts/stratus \
  --namespace stratus-system --create-namespace \
  --set domain=apps.example.com \
  --set postgres.mode=bundled \
  --set registry.mode=bundled
```

```
# managed K8s
helm install stratus ... \
  --set postgres.mode=external \
  --set postgres.host=... \
  --set storage.mode=external \
  --set storage.bucket=...
```

This is the "batteries-included" path. Every bundled dependency has an external mode.

### 5.4 What the chart installs

| Component | Bundled default | External option |
|---|---|---|
| Control plane | ✅ | ✅ (point at external DB/Valkey) |
| Operator | ✅ | — |
| Gateway | Envoy Gateway or Caddy | Cloudflare / existing ingress |
| cert-manager + external-dns | ✅ | Existing |
| BuildKit | ✅ rootless | External BuildKit |
| Registry | Zot | ECR/GHCR/Harbor |
| Postgres | CloudNativePG | Neon/RDS/external |
| MySQL | Percona/MySQL Operator (optional) | RDS/external |
| Valkey | ✅ | ElastiCache/external |
| Object storage | ❌ (external by default) | SeaweedFS optional |
| Reverb | ✅ (as a managed app) | Pusher/Ably |
| Observability | Optional bundle | Datadog/etc. |

---

## 6. Honest constraints of the OSS path

### 6.1 Scale-to-zero

Laravel Cloud's <500 ms wake comes from **CRIU checkpoint/restore**: they snapshot the app's memory pages and file descriptors to the node's disk, and the runtime restores the process instead of cold-booting. That is a deep piece of engineering.

Our v1 should **not** promise that. Realistic plan:

1. **Gateway holds the request** while the Deployment scales from 0 → 1.
2. **Warm image on the node** (pre-pulled by a DaemonSet or image cache).
3. **Pod start + framework boot** = roughly 1–3 s for a small Laravel app.
4. **Optional pre-warm pool** for latency-sensitive apps (a sleeping pod that is paused, not deleted).
5. **CRIU later** as an advanced runtime class, if demand justifies it.

Publish per-runtime SLOs. Don't claim 500 ms until measured.

Also: Laravel Cloud's scheduler runs **outside** the customer workload and wakes apps for cron. We need the same: a central scheduler in the control plane that calls `wake()` ahead of a due task, not a cron inside a sleeping pod.

### 6.2 Managed queues

Laravel Cloud owns the queue: SQS + a shared poller fleet + worker pods. That's why they can show depth and scale workers without trusting the app.

OSS options, in order:

1. **v1: autoscaled worker Deployments over Redis/Valkey or the database queue.** Read depth from Redis (`LLEN`, streams `XLEN`) or the `jobs` table; scale with KEDA or a custom autoscaler. Failed jobs UI reads `failed_jobs`/Horizon. This is compatible with stock Laravel and requires no app changes.
2. **v1.1: Redis Streams consumer groups** for per-queue isolation and at-least-once delivery with visibility timeouts.
3. **v2: NATS JetStream** adapter for FIFO/fair-queue semantics.
4. **Optional: SQS adapter** for AWS users who want the same semantics as Laravel Cloud.

Don't build a broker. Build the autoscaler, the UI, and the adapter layer.

### 6.3 Managed data services

- **Postgres:** CloudNativePG is the right default. It gives HA, failover, PITR to S3, PgBouncer, and declarative backups. Don't hand-roll a Postgres operator.
- **MySQL:** Percona XtraDB Cluster Operator (HA, Galera) or the MySQL Operator. This is heavier than Postgres; for v0.1, consider **external MySQL only** and bundle Postgres first. Laravel Cloud wrote its own operator because it needed scale-to-zero and per-cluster EBS; we can start with "bring your own MySQL" and add a bundled operator at v0.3.
- **Valkey:** a StatefulSet/Helm chart with a PVC is enough for v1. Snapshot to object storage before sleep. HA via Sentinel or the Valkey operator; don't pretend it's ElastiCache.
- **Object storage:** external S3-compatible by default. Bundling SeaweedFS/MinIO adds a storage system to operate; only offer it for dev/single-node.
- **Scale-to-zero for DB/cache:** the app wakes on HTTP, then opens a TCP connection, which wakes the DB/cache. For Postgres, CloudNativePG can scale to zero? It has a "hibernation" feature in recent versions. For MySQL/Valkey, a proxy that holds the connection is needed. This is a v0.3+ feature; don't block v0.1 on it.

### 6.4 Builds and registry

- BuildKit rootless in-cluster, one buildkitd per tenant namespace or a shared build service with isolation.
- Registry: Zot is small and OCI-native; Harbor is heavier but has UI/scanning; Distribution is the reference. Bundled Zot is fine for single-cluster; external ECR/GHCR for production.
- Build isolation is still the #1 security problem. K8s helps (PodSecurity, NetworkPolicy, resource limits), but a build pod can still attack the node. Use gVisor/Kata for untrusted builds, or a dedicated build node pool.

### 6.5 Edge and TLS

- **Caddy** is the simplest: automatic HTTPS, on-demand TLS, admin API. Good for single-cluster.
- **Envoy Gateway** is the portable, Kubernetes-native choice (Gateway API), better for multi-tenant routing and policy.
- **cert-manager** for certificates; **external-dns** for records; wildcard via DNS-01.
- **Cloudflare** optional in front for CDN/WAF/DDoS. Don't build an edge network.

---

## 7. What this means for the plan

### 7.1 Substrate: Kubernetes-first, k3s default

The original plan said "Docker first, Kubernetes later." Given the requirement — **"anywhere we can run the whole thing"** — Kubernetes-first is the better fit:

- One data plane to build, test, and secure, not two.
- k3s on a single VPS covers the low end; EKS/GKE covers the high end.
- The operator model matches the problem (reconciliation, isolation, autoscaling).
- Managed resources have mature operators (CloudNativePG, Percona, Valkey).
- It avoids maintaining a parallel Docker runtime and a separate agent protocol for v0.1.

Cost: Kubernetes is heavier to install and operate than `docker compose`. Mitigate with a one-command k3s installer and a batteries-included Helm chart. The "single VPS" story becomes "k3s on a VPS," which is still one command.

This supersedes the Docker-first default in ADR-0002. See **ADR-0004** (proposed).

### 7.2 What to bundle vs require

| Bundle in v0.1 | Require external in v0.1 |
|---|---|
| Control plane, operator, gateway | Object storage (S3/R2) |
| Postgres (CloudNativePG) for control + tenant DBs | MySQL (offer external first) |
| Valkey | Email (SMTP/Resend) |
| BuildKit + Zot | DNS provider credentials |
| cert-manager + external-dns | Cloud account (optional) |
| Reverb | — |

This keeps the install self-contained without pretending we can operate every stateful system on day one.

### 7.3 Revised milestones

- **v0.1:** k3s + Helm; control plane, operator, gateway, BuildKit, Zot, Postgres (CNPG), Valkey; deploy a Laravel app; logs; CLI.
- **v0.2:** MySQL external adapter; queues via Redis + autoscaler; scheduler; previews; secrets; health checks.
- **v0.3:** bundled MySQL operator; scale-to-zero (gateway + K8s); metrics; RBAC; API/MCP.
- **v1.0:** external adapters (RDS/ElastiCache/SQS/Neon/R2), multi-cluster targets, SSO, importers; optional CRIU runtime experiment.

---

## 8. Bottom line

- **Does Laravel Cloud use managed services?** Yes, for commodities: EKS, EC2, EBS, ECR, SQS, KMS, Cloudflare, R2, Neon, Resend.
- **Does it package its own?** Yes, for the product-defining parts: app operator, MySQL operator, Valkey, scale-to-zero/CRIU, Reverb, routing, queue pollers.
- **Is it ElastiCache/RDS?** No, not by default. ElastiCache and RDS are Private Cloud options. Default MySQL and Valkey are Laravel-operated; Postgres is Neon.
- **Can we run "the whole thing" on our own K8s?** Yes — if we invert the defaults: OSS primitives in-cluster, managed services as optional adapters.
- **What's the honest tradeoff?** K8s gives portability but makes you the operator of Postgres/MySQL/Valkey. Bundle what you can operate well (Postgres, Valkey), require external for what you can't (object storage, MySQL in v0.1), and publish honest SLOs (especially for scale-to-zero).

## 9. Implementation status (loop 464)

The portable stack in this document is now mostly implemented on kind:

- **Control plane** — Laravel Rust with Inertia/React, JSON:API, CLI, MCP, and a
  generated Rust client.
- **Data plane** — the operator reconciles Environment/Reverb/Preview/Database/
  Cache/Queue CRDs; the gateway does host routing, TLS, wake, cache purge,
  blocked path prefixes, and request body limits; the wake proxy sleeps and
  wakes databases/caches.
- **Builds** — per-deployment git Jobs with a generated Dockerfile, an ephemeral
  rootless BuildKit, a shared cache PVC with quota, and an optional
  per-application remote BuildKit address.
- **Identity** — password/2FA sessions, OIDC SSO with PKCE and group→role,
  scoped API tokens, and sign-out-everywhere.
- **Secrets** — K8s Secrets for staged values; release snapshots, CR env, and
  staged Postgres settings sealed with AES-256-GCM and rotatable.
- **Integrations** — GitHub/GitLab/Bitbucket token + OAuth connection and
  PR/MR webhooks, Forge/Heroku/Laravel Cloud import, S3 object storage, log
  sinks and drains, Slack/email/HMAC notifications, Sentry/OTLP.
- **Not yet** — first install on a real host, published multi-arch images,
  bundled MySQL, SQS, and multi-node/HA validation.
