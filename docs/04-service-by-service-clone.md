# Cloning Laravel Cloud, service by service (infrastructure)

> The goal is not to reimplement AWS. It is to reimplement **Laravel Cloud's platform services** on top of portable open-source primitives. Clone the contract and the behavior, not the vendor.
>
> **v0.1 scope note:** implement the Laravel Rust path only (see `docs/05-dogfood-siren.md`). The PHP/Node/Python/Ruby/Go services in this catalog are later phases.

---

## 0. Ground rules

### 0.1 What "clone" means

Three levels of fidelity. Pick one per service; don't accidentally promise L3.

| Level | Definition | Example |
|---|---|---|
| **L1 — Behavioral** | Same API/UX semantics and outputs, different internals | `POST /deployments` returns a queued deployment when resources are provisioning |
| **L2 — Operational** | Same failure and recovery guarantees | Zero-downtime deploy, PITR, backup/restore, isolation |
| **L3 — Scale** | Same multi-tenant economics and scale | Account sharding, CRIU sub-500 ms wake, custom operators, 10k clusters |

An open-source clone should target **L1 + L2**. L3 is a multi-year infrastructure program and only matters at Laravel Cloud's scale.

### 0.2 What counts as a "service"

A deployable component with its own responsibility, state, API, failure modes, and SLO. Some are control-plane modules, some are data-plane operators, some are thin adapters.

### 0.3 The prime directive

**Never run customer build code on the control plane.** Everything else can be iterated; a build escape is fatal. See ADR-0003.

---

## 1. Service map

```mermaid
flowchart TB
  subgraph Clients
    UI[Dashboard]
    CLI[CLI]
    API[API/SDK]
    MCP[MCP]
  end

  subgraph Control["Control plane"]
    ID[Identity & RBAC]
    SRC[Source control]
    REG[App/Env registry]
    DEP[Deploy orchestrator]
    BLD[Build service]
    SEC[Secrets]
    NET[Domains/TLS]
    RES[Resource manager]
    Q[Queue service]
    SCH[Scheduler]
    OBS[Observability]
    MET[Metering]
    NOT[Notifications]
  end

  subgraph Data["Data plane"]
    OP[Runtime operator]
    GW[Gateway]
    BKT[BuildKit]
    REGY[Registry]
    PG[(Postgres/CNPG)]
    MY[(MySQL)]
    VK[(Valkey)]
    S3[(S3-compatible)]
    RV[Reverb]
  end

  UI --> ID
  CLI --> ID
  API --> ID
  MCP --> API
  ID --> SRC
  ID --> REG
  REG --> DEP
  DEP --> BLD
  BLD --> BKT
  BKT --> REGY
  DEP --> OP
  OP --> PG
  OP --> MY
  OP --> VK
  OP --> RV
  RES --> PG
  RES --> MY
  RES --> VK
  RES --> S3
  GW --> OP
  NET --> GW
  Q --> OP
  SCH --> OP
  OP --> OBS
  GW --> OBS
  OBS --> MET
  DEP --> NOT
```

---

## 2. The service catalog

| # | Service | Laravel Cloud does | Clone implementation | Interface | Effort (eng-wks) |
|---|---|---|---|---|---|
| 1 | **Identity & RBAC** | Orgs, members, roles, SSO, API tokens with scopes | Laravel Fortify/Sanctum + policies; OIDC/SAML adapter | REST + session | 4 |
| 2 | **Source control** | GitHub App, GitLab, Bitbucket; webhooks; short-lived tokens | GitHub App + OAuth; webhook receiver; token broker | REST + webhooks | 4 |
| 3 | **App/Env registry** | Apps, environments, staged settings, branches | Laravel domain models + JSONB settings; stage/diff/deploy | JSON:API | 3 |
| 4 | **Deploy orchestrator** | Build → deploy → health → switch → post-deploy; queue, cancel, rollback | Laravel state machine + queue; operator commands | JSON:API + events | 8 |
| 5 | **Build service** | Base images, build commands, add-ons, ECR | BuildKit rootless; generated Dockerfile; Zot/ECR | gRPC/HTTP | 6 |
| 6 | **Runtime operator** | App Operator reconcile, Deployments, cloud-init, autoscaling | Go operator + CRDs; K8s Deployments/Services/HPA | K8s API | 8 |
| 7 | **Gateway** | Cloudflare edge, routing, TLS, cache, WAF, rate limit | Envoy Gateway/Caddy + cert-manager + optional Cloudflare | K8s Gateway API | 5 |
| 8 | **Scheduler** | Cron, `schedule:list`, wake sleeping envs | Control-plane cron + K8s Jobs; wake via operator | Internal API | 3 |
| 9 | **Secrets** | Org secrets, libsodium sealed box, KMS | libsodium + envelope encryption; KMS/Vault/age | JSON:API | 2 |
| 10 | **Domains/TLS** | Custom domains, ACME, wildcard, verification | cert-manager + external-dns; DNS-01; verification jobs | JSON:API | 4 |
| 11 | **Postgres service** | Neon serverless, autoscaling, PITR, pgbouncer | CloudNativePG; external Neon/RDS adapter | CRD + JSON:API | 3 |
| 12 | **MySQL service** | Own operator, EBS, snapshots, scale-to-zero | Percona XtraDB Operator / MySQL Operator; external RDS first | CRD + JSON:API | 6 |
| 13 | **Valkey service** | Own managed Valkey, scale-to-zero snapshot, auto-upsize | Valkey Helm/Operator; PVC; snapshot to S3 | CRD + JSON:API | 3 |
| 14 | **Object storage** | Cloudflare R2, CORS, keys, disk names | External S3/R2; optional SeaweedFS | JSON:API + S3 | 2 |
| 15 | **Managed queues** | SQS + poller fleet + workers; FIFO, failed jobs | Redis/Valkey queue + autoscaler; optional SQS adapter | CRD + JSON:API | 6 |
| 16 | **WebSockets** | Reverb clusters, apps, capacity split | Reverb Deployment/StatefulSet; inject Pusher vars | CRD + JSON:API | 2 |
| 17 | **Observability** | Metrics, logs, requests, issues, notifications | Prometheus/Loki/Tempo optional; built-in lightweight | JSON:API + OTLP | 6 |
| 18 | **Metering** | Per-second compute, per-op queues, storage, bandwidth | Event ingestion + rollups; no invoicing | Internal + API | 3 |
| 19 | **CLI / SDK / MCP** | `cloud` CLI, OpenAPI, MCP server | TypeScript CLI + generated clients + MCP | OpenAPI/MCP | 5 |
| 20 | **Previews** | PR automation, replication, cleanup | Webhook → env clone → deploy → comment → destroy | REST + webhooks | 4 |
| 21 | **Backup/restore** | Daily/manual snapshots, PITR, restore to new cluster | CNPG/Percona/Valkey backups to S3; restore job | Internal + API | 3 |
| 22 | **Audit/compliance** | Audit log, SSO, SOC2 controls | Append-only audit log; policy checks | Internal | 2 |

Total: **~90 engineer-weeks** of focused work for L1/L2, plus integration/testing. With 3 engineers and overhead, **10–14 months** to a credible v1.0. That matches the earlier estimate.

---

## 3. Build order (dependency graph)

```
Phase 0 — Foundations (6 wks)
  Identity → App/Env registry → Target/Agent → Gateway routing → Build → Deploy → Operator

Phase 1 — Real environment (8 wks)
  Secrets → Postgres → Valkey → Object storage → Scheduler → Health checks → Rollback

Phase 2 — Background work (6 wks)
  Managed queues → Worker autoscaling → Previews → Webhooks → Notifications

Phase 3 — Operability (6 wks)
  Observability → Metering → RBAC → Audit → CLI/SDK/MCP

Phase 4 — Fidelity (8 wks)
  MySQL operator → Backups/PITR → Domain automation → Scale-to-zero → Importers

Phase 5 — Scale (long)
  Multi-cluster → Managed adapters (RDS/ElastiCache/SQS/Neon/R2) → SSO → CRIU
```

Critical path: **Deploy orchestrator → Operator → Build → Gateway**. If any of those is wrong, nothing else matters.

---

## 4. Deep dives: the six hard services

### 4.1 Deploy orchestrator

**Responsibility:** own the lifecycle of a release from trigger to live, with exactly-once traffic switching and no mutation of the live release on failure.

**State machine:**

```
queued → building → build_failed
                 ↘ deploying → deploy_failed
                             ↘ health_checking → health_failed
                                             ↘ live → post_deploying → succeeded
                                                                   ↘ post_deploy_failed
any → cancelled
live → superseded
```

**Rules to clone:**

- One active deployment per environment (advisory lock or DB constraint).
- If resources are provisioning, return **202 + queued deployment + `Content-Location`**.
- Build timeout 15 min; deploy timeout 15 min; post-deploy failure never rolls back.
- Health checks gate traffic switch; old release stays until new is ready.
- Graceful shutdown: `SIGTERM`, wait 30 s, then `SIGKILL`.
- A new deployment cancels a running post-deploy and marks it failed.
- Rolling back replays the image digest + the **env snapshot** from that release (secrets included, as they were).
- Emit `deployment.live`, `deployment.succeeded`, `deployment.failed`, `deployment.post_deploy_failed`.
- Idempotency key on the API; duplicate requests return the same deployment.

**Data:** `deployments`, `deployment_steps`, `releases`, `deploy_hooks`, `webhook_deliveries`.

**Clone implementation:** Laravel action classes + a queue job per step; the operator reports progress via status callbacks. Use a saga with compensating actions rather than a distributed transaction.

**Acceptance tests:**

- Kill the build mid-way → old release serves, deployment failed.
- Fail readiness → no traffic switch, deployment failed.
- Fail post-deploy → deployment live, marked post-deploy failed, webhook fired.
- Cancel mid-build → build pod terminated, old release untouched.
- Two deploys at once → second is rejected or queued, never concurrent.
- Rollback → previous digest + env snapshot restored.

**Effort:** 8 eng-weeks (state machine, cancellation, rollback, webhooks, tests).

---

### 4.2 Build service

**Responsibility:** turn a commit into a runnable OCI image with the right runtime, dependencies, and build-time config — safely.

**Contract:**

```
input:  repo, commit, root_dir, runtime_spec, build_commands, env(build), addons, secrets
output: image digest, build log, cache key, sbom
limits: 15 min wall clock, CPU/mem/disk, no host mounts, no runtime socket
```

**Clone implementation:**

1. Resolve a runtime spec (`packages/runtime-specs/*.yaml`): base image, version, workdir, port, user, default commands.
2. Generate a Dockerfile:
   ```dockerfile
   FROM ghcr.io/flakolefluk/stratus/php:8.4-fpm-bookworm
   WORKDIR /workspace
   COPY . /workspace
   RUN --mount=type=cache,target=/root/.composer \
       --mount=type=secret,id=composer_auth \
       composer install --no-dev --no-interaction --prefer-dist
   RUN npm ci && npm run build
   ```
3. Build with rootless BuildKit in a dedicated build pod/node pool.
4. Push to Zot (bundled) or ECR/GHCR; record digest.
5. Optional: syft SBOM, Trivy scan, cosign sign.

**Isolation:** no `/var/run/docker.sock`, no hostPath, `allowPrivilegeEscalation: false`, seccomp, read-only root where possible, egress allowlist, metadata endpoint blocked, gVisor/Kata option.

**Base image matrix:** PHP 8.2–8.5; Node 22/24/26; Bun 1.3/1.4; Deno 2.9; Go 1.25–1.27; Python 3.10–3.14; Ruby 3.3/3.4/4.0; Rust stable. Build add-ons: FFmpeg, Chromium, LibreOffice, ImageMagick, etc. (install into the image, cached).

**Acceptance tests:** stock Laravel, Laravel + Octane, private Composer repo, monorepo root, Node build, Python venv, Rails assets, Go binary, Rust release; malicious fixture (socket mount, metadata fetch, fork bomb) must fail closed.

**Effort:** 6 eng-weeks (specs + images + BuildKit + cache + isolation + tests).

---

### 4.3 Runtime operator

**Responsibility:** reconcile desired state (environment, release, resources) into Kubernetes objects, and report status.

**CRDs:**

```
App          repo, branch, rootDir, build/start, envRefs, port
Environment  appRef, targetRef, settings, resources
Release      image digest, env snapshot hash, status
Domain       hostname, TLS, verification
Database     engine, version, size, storage, backup
Cache        size, eviction, sleep
Queue        name, FIFO, workers, autoscaling
Preview      PR ref, parent env
```

**Reconcile loop:**

1. Watch CRDs + owned objects.
2. Fetch the full desired state from the control plane (or read it from the CRD spec).
3. Diff against the cluster (Deployments, Services, PVCs, NetworkPolicies).
4. Apply the minimum changes; use server-side apply.
5. Report conditions/status back; emit events.
6. Garbage-collect orphaned objects (owner refs).

**Details that matter:**

- `cloud-init` equivalent: a small init process that renders env (`.env` for PHP, process env otherwise), runs the start command, supervises background processes, and forwards logs.
- Pod template annotations must include the release digest so a config-only change triggers a rollout.
- PDBs per environment: `minAvailable: 1` for single-replica apps (so node drains are zero-downtime), `maxUnavailable: 1` otherwise.
- Topology spread across zones; `MostAllocated` scheduling for packing.
- NetworkPolicy per environment; no cross-env traffic.
- ResourceQuota + LimitRange per namespace.

**Acceptance tests:** create/update/delete env; config-only rollout; node drain with a single replica; operator restart mid-reconcile; CRD drift correction; orphan cleanup.

**Effort:** 8 eng-weeks.

---

### 4.4 Gateway

**Responsibility:** be the only public listener; route host → environment; terminate TLS; hold requests during wake; cache static assets; enforce basic security.

**Clone implementation:** Envoy Gateway (Gateway API) or Caddy. Recommend Envoy Gateway for multi-tenant policy and HTTPRoute; Caddy for a simpler single-cluster install.

**Responsibilities:**

- **TLS:** cert-manager + ACME (HTTP-01/DNS-01); wildcard via DNS-01; per-host certs.
- **Routing:** `Host` → HTTPRoute → Service; path/prefix rules; WebSocket passthrough for Reverb.
- **Wake proxy:** if the env is asleep, hold the request, call `wake(env)`, wait for readiness, proxy; timeout with 503 + `Retry-After`.
- **Cache:** static extensions, TTL by status (200/206/301 120 min; 302/303 20 min; 404/410 3 min), respect `Cache-Control`/`Expires`, skip `Set-Cookie` and `Authorization` (unless public/s-maxage), purge on deploy.
- **Security headers:** `X-Frame-Options`, `X-Content-Type-Options`, optional HSTS.
- **Rate limit:** per-IP basic (100/min) and advanced rules.
- **Path blocking:** dotfiles, `.env`, `.git`, secrets, logs, infra files, scanner probes; PHP probes except plain PHP.
- **Metrics:** request count, latency, status, in-flight per env.

**Acceptance tests:** custom domain + wildcard; cert renewal; cache hit/miss/purge; wake storm (100 concurrent cold requests, no dropped requests); rate-limit challenge; path-block 404 before compute; WebSocket echo.

**Effort:** 5 eng-weeks.

---

### 4.5 Managed queues

**Responsibility:** run background jobs on isolated workers, scale with depth, expose failed jobs, support FIFO where needed.

Laravel Cloud uses **SQS + a shared poller fleet**. The clone should not build a broker; it should build the **worker autoscaler + UI + adapter**.

**Default implementation (v1):**

- Broker: Redis/Valkey list or Streams. Laravel's `redis` queue driver works out of the box; Streams add consumer groups and visibility timeouts.
- Workers: one Deployment per queue; `php artisan queue:work --queue=<name>`.
- Autoscaling: read depth (`LLEN`, `XLEN`, or `jobs` table count) every 15 s; scale between min/max; scale to zero when idle.
- Failed jobs: read Laravel's `failed_jobs` table or a `failed_jobs` stream; UI lists, retries, deletes.
- Pause/resume: scale to zero and stop the poller; jobs remain.
- Purge: delete the queue keys; in-flight jobs continue.

**SQS adapter (optional, for parity):**

- Use SQS standard/FIFO; implement visibility timeout extension; map `.fifo` suffix; fair queues via message groups.
- The adapter must expose the same control-plane API; the UI doesn't know which broker is used.

**Semantics to clone:**

- At-least-once; workers must be idempotent.
- Standard: best-effort order, 15 min max delay. FIFO: ordered, dedup, no delay.
- Visibility timeout extended while running (3 min increments in LC).
- Graceful shutdown: 90 s Flex, 1 h Pro.
- One queue name per managed queue; first is the default.
- `QUEUE_CONNECTION=cloud` for Laravel; SDK for Symfony/Rails/Rust/Go.

**Acceptance tests:** 10k jobs drain at target rate; worker crash redelivers; failed job retry; FIFO ordering per group; pause keeps jobs; purge empties; scale-to-zero on idle.

**Effort:** 6 eng-weeks (autoscaler + UI + adapters + tests).

---

### 4.6 Database and cache service

**Postgres (bundle):**

- CloudNativePG cluster per tenant DB (or shared cluster with separate databases for small plans).
- HA: 3 instances; synchronous replication; automatic failover.
- Backups: continuous WAL to S3 + daily base backup; PITR 0–30 days.
- Pooling: PgBouncer (CNPG Pooler) up to 10k connections.
- Credentials: generated, stored encrypted; rotation staged.
- Metrics: CPU, memory, storage, connections, replication lag.

**MySQL (external first):**

- v0.1: adapter to an external MySQL/RDS; inject `DB_*`.
- v0.3: Percona XtraDB Cluster Operator or MySQL Operator; PVC per cluster; XtraBackup to S3; restore to a new cluster.
- Clone LC semantics: storage grows only, auto-upsize at 90% (+50%, max once/6h), connection limit ≈ RAM/10, binlog cleanup, maintenance window.

**Valkey:**

- StatefulSet/Operator + PVC; TLS; 10k connections; eviction policies.
- Snapshot to S3 before sleep; restore on wake.
- Auto-upsize on memory/command limits (or alert + manual at first).
- Injects `REDIS_*` (PHP) / `REDIS_URL` (others).

**Scale-to-zero (DB/cache):**

- App wakes on HTTP, then opens a TCP connection; the connection wakes the DB/cache. A proxy holds the connection during resume.
- Postgres: CNPG hibernation (if available) or a proxy + pause.
- MySQL/Valkey: proxy + pause/resume; snapshot cache to disk.
- Don't block v0.1 on this; it's v0.3+.

**Acceptance tests:** provision → connect → migrate; kill primary → failover; restore PITR to a new cluster; rotate credentials with zero downtime; fill disk → auto-upsize; cache snapshot/restore across sleep.

**Effort:** Postgres 3, MySQL 6, Valkey 3, backups 3 = 15 eng-weeks.

---

### 4.7 Scale-to-zero

**Responsibility:** stop compute when idle, wake on demand without dropping requests.

**Clone implementation (v1):**

1. Gateway tracks last request per env.
2. Idle > `sleep_timeout` → operator scales Deployment to 0 (keep Services, PVCs, secrets).
3. Inbound request → gateway marks `waking`, holds the request, calls `wake(env)`.
4. Operator scales to 1; readiness probe passes; gateway proxies the held request.
5. Concurrent requests queue behind the same wake (single-flight).
6. Scheduled task due → control-plane scheduler calls `wake()` ahead of time.

**Honest performance:**

- Warm image on node + pod start + framework boot: **1–3 s** for a small Laravel app.
- Pre-warm pool (paused pod) can get **< 1 s**.
- CRIU checkpoint/restore (Laravel Cloud's approach) is **post-1.0 research**, not a v1 promise.

**Acceptance tests:** 100 concurrent requests during cold start → all succeed, none dropped; wake storm single-flight; sleep after timeout; scheduled task wakes app; health checks answered while asleep; DB/cache wake on first query.

**Effort:** 5 eng-weeks (gateway + operator + scheduler + tests); CRIU +12 eng-weeks research.

---

### 4.8 Metering

**Responsibility:** record usage accurately enough for quotas, alerts, and cost visibility (not invoicing).

**Events:**

```
compute_seconds     {env, cluster, replica, size, seconds}
build_seconds       {env, deployment, seconds}
bandwidth_bytes     {env, direction, bytes}
db_compute_seconds  {resource, seconds}
db_storage_bytes    {resource, bytes}
cache_seconds       {resource, seconds}
queue_worker_seconds{queue, seconds}
queue_operations    {queue, count}
bucket_operations   {bucket, class, count}
reverb_messages     {app, count}
```

**Pipeline:** agent/operator emits events → control-plane ingestion (batched) → hourly rollups → monthly aggregates. Store raw for 7–30 days; aggregates forever.

**Quotas:** plan limits (replicas, queues, CU, storage) enforced at admission, not billing. Spending limit is an alert/shutdown hook.

**Acceptance tests:** 1 replica for 1 hour = 3600 s; cap at 28 days; bandwidth allowance accrual; queue op counting; late/duplicate events idempotent.

**Effort:** 3 eng-weeks.

---

## 5. Cross-cutting contracts to clone exactly

These are the behaviors users feel. Get them right even if the internals differ.

| Contract | Behavior |
|---|---|
| **Staged config** | Any setting change marks the env as changed; deploy applies all at once |
| **Env precedence** | custom > linked secret > injected resource var |
| **Reference resolution** | `${NAME}` / `$NAME`; only prior vars + injected; unknown → empty; secrets not referenceable |
| **Delivery** | PHP/Symfony → `.env`; others → process env; `${REF}` resolved by platform for non-PHP |
| **Health checks** | startup/readiness/liveness; 2xx/3xx pass; startup ≤600 s; liveness window ≤295 s |
| **Zero downtime** | switch only after readiness; old release stays until new is healthy |
| **Deploy hooks** | `POST` with optional `commit_hash`; CI doesn't need to build |
| **Deployment webhooks** | HMAC-signed; 4 events; 50 deliveries; retries |
| **Secrets** | client-side sealed; write-once; masked; per-release snapshot |
| **Domains** | platform domain + custom; verification states; wildcard; www redirect; edge rules only on custom |
| **Scale-to-zero** | queues don't wake the app; scheduled tasks do; health checks answered while asleep |
| **Filesystem** | ephemeral; 512 MB per GB RAM; `/workspace`; port 8080 (PHP) or `PORT` (others, bind `::`) |
| **API** | JSON:API; 202 + queued deployment; idempotency keys; token scopes |
| **CLI** | `.stratus` repo config ships (`env`, `api_url`); JSON output; destructive commands require `--force` in CI |

---

## 6. What not to clone

| Don't build | Use instead | Why |
|---|---|---|
| Container orchestrator | Kubernetes | Solved |
| Container runtime | containerd / CRIU (later) | Solved |
| Image registry | Zot / Harbor / ECR / GHCR | Commodity |
| Object storage | S3 / R2 / SeaweedFS | Storage is hard |
| Message broker | Redis / NATS / SQS | Commodity |
| CDN / WAF | Cloudflare / Coraza | Network effects |
| Postgres operator | CloudNativePG | Mature |
| MySQL HA | Percona / Vitess | Mature |
| Error tracking | GlitchTip / Sentry | Mature |
| Observability backend | Prometheus / Loki / Grafana | Mature |
| Billing/invoicing | Stripe / Lago | Regulated |
| Email delivery | Resend / SES / Postmark | Deliverability |

The clone is: **control plane, deploy state machine, operator, gateway, resource lifecycle, queue autoscaler, metering, DX**. That's already a lot.

---

## 7. Team shape and schedule

| Role | Count | Focus |
|---|---|---|
| Laravel/full-stack | 2 | Control plane, API, UI, deploy orchestrator, CLI |
| Go/infra | 1–2 | Operator, gateway, build service, resource managers |
| Design/DX (part-time) | 0.5 | Dashboard, docs, onboarding |
| Security (part-time) | 0.5 | Threat model, build isolation, pen test |

**L1/L2 v1.0:** ~10–14 months with 3 engineers. **Usable v0.1:** ~8 weeks.

Milestone mapping:

| Milestone | Services completed |
|---|---|
| M0 | Identity skeleton, registry schema, CRDs, runtime spec, threat model |
| M1 | Identity, source control, registry, deploy, build, operator, gateway (walking skeleton) |
| M2 | Secrets, Postgres, Valkey, scheduler, health, rollback, object storage (external) |
| M3 | Queues, worker autoscaling, previews, webhooks, notifications |
| M4 | Observability, metering, RBAC, audit, CLI/SDK/MCP |
| M5 | MySQL operator, backups/PITR, domain automation, importers |
| M6 | Scale-to-zero, multi-cluster, managed adapters, SSO |

---

## 8. Risks by service

| Service | Risk | Mitigation |
|---|---|---|
| Build | Host compromise via build code | Isolated build pods, gVisor/Kata, no sockets, egress allowlist, escape tests |
| Deploy | Split-brain traffic switch | Single active deployment lock; readiness gate; idempotent steps |
| Operator | Reconcile loops / drift | Server-side apply, owner refs, conditions, chaos tests |
| Gateway | Dropped requests on wake/rollout | Hold + single-flight wake; graceful drain; load tests |
| Queues | Job loss / duplicate side effects | At-least-once contract, visibility timeout, idempotency docs, DLQ |
| Postgres | Data loss | CNPG HA, PITR, restore drills, never delete without snapshot |
| MySQL | HA complexity | External first; Percona only when tested; backups before operator |
| Valkey | Data loss on sleep | Snapshot to S3 before pause; restore verification |
| Metering | Billing disputes | Idempotent events, raw retention, reconciliation job |
| Scale-to-zero | Latency promises | Publish per-runtime SLOs; pre-warm; CRIU only when proven |

---

## 9. The shortest credible path

If you want to clone Laravel Cloud "service by service" but ship something real, do it in this order:

1. **Deploy orchestrator + operator + build + gateway** — the walking skeleton.
2. **Postgres + Valkey + secrets + scheduler** — a real environment.
3. **Queues + previews** — the features people switch for.
4. **Observability + metering + CLI/API/MCP** — the operability layer.
5. **MySQL + backups + scale-to-zero + importers** — parity.
6. **Managed adapters + multi-cluster + SSO** — enterprise.

Everything else is polish. The six deep-dive services are where the engineering lives; the rest is CRUD, glue, and docs.
