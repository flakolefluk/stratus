# Stratus — an open-source Laravel Cloud

> Working name: **Stratus** (cloud genus; check trademark before launch). Repo: `laravel-oc`.
>
> Goal: the Laravel Cloud developer experience — environments, previews, managed resources, scale-to-zero, first-class CLI/API/MCP — running on infrastructure you own, under Apache-2.0.

---

## 0. The one-liner

**Push a Laravel Rust app, get a production environment with TLS, a database, a cache, queues, a scheduler, and a CLI — on your own servers or your own Kubernetes cluster.**

Not a Docker control panel. Not a Forge clone. A Laravel-native application platform.

---

## 1. Principles

1. **Environment-first.** The unit is an environment, not a container. Apps have environments; environments have compute, resources, domains, and deployments.
2. **Deploy is the transaction.** Config is staged; a deploy applies code + config + resources atomically and is reproducible.
3. **Laravel-native, polyglot-capable.** Laravel gets the magic (env, Octane, Horizon, scheduler, queues, Reverb). Other frameworks get correct defaults through the same runtime spec.
4. **Runs anywhere.** Kubernetes is the substrate: k3s on a single VPS, managed K8s at scale, on-prem where needed. One control plane, one API. A Docker adapter may come later, but it is not a second data plane we maintain.
5. **No lock-in.** Apache-2.0 core, standard OCI images, standard Postgres/MySQL/Valkey/S3, export everything.
6. **Secure by default.** Builds are untrusted; tenants are untrusted; private compute; encrypted secrets; least privilege.
7. **Boring infrastructure, excellent glue.** Reuse BuildKit, Postgres, Valkey, Reverb, CloudNativePG, OpenTelemetry. Write the state machine, not the database.
8. **Automation is a first-class client.** CLI, API, and MCP are not afterthoughts; the dashboard is one client among them.
9. **Small core, pluggable edges.** Runtime providers, build providers, DNS providers, object storage, and secret backends are interfaces.
10. **Ship a walking skeleton before a platform.** One real deploy end-to-end beats ten half-features.

---

## 2. Goals and non-goals

### Goals (v1.0)

- Deploy Laravel Rust apps from GitHub/GitLab/Bitbucket with zero downtime.
- **Deploy to infrastructure you own** — one VPS, several servers, your Kubernetes cluster, or (later) your own cloud account — without changing the application: same repo, build commands, deploy commands, and env keys.
- **Compatibility contract:** if an app runs on Laravel Cloud, it runs on Stratus at change level L0/L1 (no code changes). L2 changes are documented; L3 is rejected with a clear fix.
- Environment model with app + worker clusters, managed queues, scheduler, background processes.
- Managed MySQL, Postgres, Valkey, and S3-compatible object storage (bundled or bring-your-own).
- Custom domains with automatic TLS, wildcard support, and edge caching.
- Preview environments per pull request with isolated resources.
- Scale-to-zero for app compute (target: p95 wake < 2 s on a warm host; < 500 ms aspirational on K8s).
- Autoscaling on CPU, memory, and in-flight requests.
- Env vars with injected resource credentials, `${REF}` resolution, org secrets.
- Logs, metrics, request analytics, health checks, notifications.
- RBAC, audit log, API tokens with scopes.
- CLI with parity for the common flows; OpenAPI; MCP server.
- Single-command install on k3s (one VPS) and a Helm chart for any conformant Kubernetes.
- Migration importer from Laravel Cloud, Forge, Heroku, and plain Docker.

### Non-goals (explicitly)

- A 300-app one-click catalog (Coolify owns that).
- A general-purpose Docker/Compose panel.
- A CI system (we run builds; we don't replace GitHub Actions).
- A billing/invoicing product. We meter usage; we don't charge.
- A CDN/WAF company. We integrate Coraza/Cloudflare; we don't build an edge network.
- A managed Postgres company. We wrap CloudNativePG; we don't reimplement Neon.
- Multi-cloud provisioning of customer AWS accounts in v1 (that's Private Cloud territory; later).
- Windows containers, GPU workloads, arbitrary Kubernetes manifests (v1).

---

## 3. Users and jobs to be done

| Persona | Job | What they need |
|---|---|---|
| **Solo Laravel dev** | Ship a side project without $50/mo PaaS | One VPS, one command, scale-to-zero, cheap |
| **Agency** | Run 20 client apps with staging + previews | Orgs, isolation, custom domains, per-app access |
| **Platform team** | Standardize deploys across teams | API/CLI, RBAC, audit, SSO, self-hosted |
| **Regulated team** | Keep data in their VPC | Kubernetes install, private networking, BYO DB/S3 |
| **AI agent** | Deploy/debug through tools | MCP, idempotent API, structured errors |

Primary beachhead: **Laravel developers paying for Laravel Cloud/Forge/Vapor who want self-hosted or cheaper.** Secondary: agencies. Tertiary: platform teams.

---

## 4. Competitive landscape

| Tool | Model | Strength | Gap we exploit |
|---|---|---|---|
| **Laravel Cloud** | Managed SaaS | Best Laravel DX, scale-to-zero, managed resources | Not self-hosted; per-usage cost; AWS-only |
| **Laravel Forge** | Server panel | Mature, cheap, Laravel-aware | No environments/resources/previews; server-centric |
| **Laravel Vapor** | AWS serverless | Scales, AWS-native | Lambda limits; AWS lock-in; not containers |
| **Coolify** | Self-hosted Docker panel | Huge catalog, community, Apache-2.0 | Generic; no Laravel semantics; no scale-to-zero; weaker env model |
| **Dokploy** | Self-hosted Swarm panel | Modern UI, Swarm | Pre-1.0; licence split; generic |
| **Kamal** | CLI deploy | Simple, no control plane | No UI/resources/previews; terminal-only |
| **Railway/Render** | Managed PaaS | Great DX | SaaS; per-seat/usage cost |

**Positioning:** "The open-source Laravel Cloud." Win on Laravel semantics + environment model + scale-to-zero + CLI/API/MCP, not on catalog size.

---

## 5. Scope by release

### v0.1 — Walking skeleton (6–8 weeks, 2 engineers)

**One command to deploy a Laravel Rust app to a k3s cluster on one server.**

- Control plane built in Laravel Rust + Inertia/React, with auth, org, app, environment.
- GitHub connect (OAuth app), repo/branch selection, Laravel Rust framework detection.
- Kubernetes operator + CRDs; Build with BuildKit: base image + build commands → OCI image.
- Deploy one Deployment with env vars, health check, gateway route, automatic TLS.
- Custom domain + platform subdomain.
- Postgres 17 + pgvector, Valkey, and Reverb.
- Logs (stream + last N), basic CPU/memory metrics.
- CLI (Rust): `stratus auth`, `stratus ship`, `stratus deploy`, `stratus logs`.
- One-command k3s installer + batteries-included Helm chart (control plane, operator, gateway, BuildKit, Zot, CloudNativePG, Valkey, cert-manager, external-dns).
- **Acceptance:** Siren deploys from GitHub to `https://app.example.com` on a 2 vCPU / 4 GB VPS in < 10 min, redeploy is zero-downtime, logs work, CLI works. Siren runs migrations, `/up`, the public status page, pgvector search, a worker, and Reverb.

### v0.2 — Real environment (6 weeks)

- Worker clusters + background processes (Horizon, custom).
- Scheduler toggle; `schedule:list` capture; wake-on-schedule.
- Postgres (CloudNativePG) + Valkey as managed resources; MySQL external adapter first, bundled operator at v0.3.
- Env var injection + `${REF}` + staged changes + org secrets (libsodium).
- Object storage: attach external S3/R2; optional bundled SeaweedFS/MinIO.
- Health checks (startup/readiness/liveness) + rollback.
- Deploy hooks + deployment webhooks.
- Preview environments (GitHub first).
- **Acceptance:** a Laravel Rust app with DB + cache + queue + scheduler + previews runs on one cluster; backup/restore works.

### v0.3 — Scale and polish (6 weeks)

- Autoscaling (CPU/memory/in-flight) + scale-to-zero + manual wake.
- Managed queues with failed-job UI.
- Metrics dashboard (traffic, requests, queue, DB, cache) + log search + retention.
- RBAC roles + API tokens with scopes + audit log.
- OpenAPI + generated client + MCP server.
- Notifications (email/Slack).
- **Acceptance:** a small SaaS runs with autoscaling and scale-to-zero; API/MCP can deploy and debug.

### v1.0 — Multi-target (8–10 weeks)

- Multi-cluster targets (k3s, EKS, GKE, on-prem) behind one control plane.
- HA Postgres (CloudNativePG), PITR, connection pooling; bundled MySQL operator.
- External adapters: RDS, ElastiCache, SQS, Neon, R2, ECR.
- SSO (SAML/OIDC), custom roles, app/env scoping.
- Migration importers (Laravel Cloud API, Forge, Heroku).
- Terraform provider + GitHub Action.
- Security hardening: gVisor/Kata builds, cosign/SBOM, audit.
- **Acceptance:** install on k3s/EKS; deploy across clusters; survive node loss; import a Laravel Cloud app.

### Post-1.0

- Firecracker/microVM build isolation.
- Edge network integrations (Cloudflare Tunnel, custom WAF rules).
- Dedicated/private mode (one control plane per tenant).
- Marketplace of templates (Laravel starters, Reverb, MinIO, etc.).
- Usage metering exports (Prometheus, OpenCost).
- Mobile/PWA dashboard? No. Resist.

---

## 6. Architecture

### 6.1 System diagram

```mermaid
flowchart TB
  subgraph Clients
    UI[Dashboard<br/>Inertia + React]
    CLI[CLI<br/>Rust]
    API[API consumers]
    MCP[MCP server]
  end

  subgraph ControlPlane[Control plane]
    WEB[Laravel Rust app<br/>HTTP + UI + API]
    JOBS[Queue workers<br/>Laravel jobs]
    SCHED[Scheduler<br/>deploy, backups, certs, usage]
    DB[(Postgres<br/>control DB)]
    REDIS[(Valkey<br/>queues/cache)]
  end

  subgraph BuildPlane[Build plane]
    BUILDER[BuildKit<br/>rootless / isolated]
    REG[(OCI registry)]
  end

  subgraph DataPlane[Data plane — per target]
    AGENT[Operator / remote agent]
    GW[Gateway<br/>Rust + wake proxy]
    APPS[App/worker containers]
    RES[MySQL / Postgres / Valkey<br/>volumes]
    LOGS[Log/metric collector]
  end

  UI --> WEB
  CLI --> WEB
  API --> WEB
  MCP --> WEB
  WEB --> DB
  WEB --> REDIS
  WEB --> JOBS
  SCHED --> JOBS
  JOBS -->|gRPC/WS outbound| AGENT
  AGENT --> BUILDER
  BUILDER --> REG
  AGENT --> APPS
  AGENT --> RES
  AGENT --> LOGS
  GW --> APPS
  AGENT --> GW
  USER((Users)) --> GW
```

Key decision: **the control plane talks to a Kubernetes target through an operator and CRDs, or to a remote agent that connects outbound.** No inbound management ports; works behind NAT and across cloud accounts.

### 6.2 Components

| Component | Language | Responsibility |
|---|---|---|
| `control-plane` | Rust (Laravel Rust) | Orgs, apps, envs, resources, deployments, domains, billing meter, API, UI, webhooks, auth |
| `worker` | Rust (Laravel queue) | Orchestration jobs: deploy, build, provision, backup, destroy, verify |
| `scheduler` | Rust (Laravel schedule) | Cron: previews cleanup, cert checks, usage rollups, backups, reconcile |
| `agent` | Rust | Remote target agent: build, run, stop, exec, logs, metrics, resource containers |
| `gateway` | Rust (`axum`/`hyper`) | TLS/ACME, host routing, load balancing, wake proxy, cache, security headers |
| `builder` | BuildKit | Reproducible image builds from generated Dockerfile + build context |
| `resource-manager` | Rust | MySQL/Postgres/Valkey lifecycle, volumes, backups, restore, credentials |
| `operator` | Rust (`kube-rs`) | Kubernetes CRDs: Environment, Release, Resource, Domain; reconcile |
| `cli` | Rust (`clap`) | `stratus` commands, config, JSON output |
| `mcp` | Rust | MCP tools over the API |

### 6.3 Control plane (Laravel Rust)

Why Laravel Rust:

- **One language, one toolchain.** The control plane, CLI, MCP server, operator, and gateway are all Rust.
- **Dogfooding.** The platform is built with the same framework it deploys; Siren and the control plane share conventions, skills, and debugging tools.
- **Laravel batteries in Rust.** Auth, sessions, policies, validation, queues, durable workflows, scheduling, mail/notifications, Inertia, and testing are already there.
- **Runtime economics and correctness.** One static binary, low memory, strong typing for the deploy state machine and tenant isolation.
- **The ecosystem is the audience.** Laravel Rust developers can extend the platform with the same patterns they use in their apps.

Risks and guardrails:

- Laravel Rust is beta (`0.1.x`). Pin the exact version, run a contract suite on every upgrade, and keep framework calls behind domain modules.
- Fewer off-the-shelf admin packages; the dashboard is bespoke Inertia + React.
- Keep the HTTP/API contract independent of framework internals; a fallback to plain Axum must remain possible without changing clients.

Structure (Laravel Rust conventions):

```
apps/control-plane/
├─ src/
│  ├─ app.rs                 # Application::configure(), routing, middleware, migrations
│  ├─ models/                # models + enums + policies + factories, grouped by domain
│  ├─ actions/               # domain operations: deploy, provision, rotate, destroy
│  ├─ jobs/                  # queued orchestration
│  ├─ workflows/             # durable deploy/backup/preview workflows
│  ├─ http/handlers/         # resource-oriented handlers (index/show/store/update/...)
│  ├─ http/middleware/       # auth, tenancy, Inertia shared props
│  ├─ console/               # commands + schedule
│  ├─ services/              # Kubernetes, build, registry, DNS, crypto clients
│  └─ support/               # runtime specs, env resolver, errors
├─ database/migrations/      # forward-only
├─ resources/js/pages/       # Inertia + React + TS
└─ tests/                    # feature + direct tests
```

Use **action functions** for every state change; handlers, jobs, and workflows call actions. This keeps the state machine testable and the API/CLI/dashboard consistent.

### 6.4 Agent protocol

- Outbound **gRPC** (`tonic`) or WebSocket + JSON. Recommend gRPC for streaming logs/exec/metrics, with a WebSocket fallback for restrictive networks.
- Agent registers with a one-time join token, receives a mTLS cert, heartbeats every 10 s.
- Control plane sends desired-state commands; agent reconciles locally and reports status.
- The operator (or remote agent) is the only component with cluster/container access. It never trusts the control plane blindly: it validates signatures/permissions and enforces quotas.
- Agent capabilities: `Build`, `Deploy`, `Scale`, `Stop`, `Start`, `Exec`, `Logs`, `Metrics`, `ApplyResource`, `Backup`, `Restore`, `Health`.

### 6.5 Gateway

A single **Rust gateway** (`axum`/`hyper`) runs in the cluster (or on a remote target):

- Terminates TLS (rustls) or sits behind the cluster's TLS listener; certificates are issued by cert-manager.
- Maps `Host` → environment/Service.
- Checks if the env is asleep.
- Holds the request while waking (single-flight; 503 + `Retry-After` only on timeout).
- Streams the response and tracks last-request time for idle detection.
- Load-balances across replicas (least connections / round-robin).

Why not Caddy/Envoy as the core:

- The wake proxy, request accounting, and per-environment policy are product logic, not a plugin.
- cert-manager already solves ACME; we don't need a second TLS stack.
- A Rust gateway keeps the stack to one language and shares types with the operator/control plane.

Gateway responsibilities:

- TLS termination + certificate wiring (cert-manager).
- Host routing to the right environment/Service.
- Load balancing (least connections / round-robin).
- Wake proxy for scale-to-zero.
- Static asset cache (optional, per-env config) with purge API; preserve `ETag`/304.
- Security headers, path blocking, basic rate limiting.
- Request metrics (count, latency, status, in-flight).
- WebSocket passthrough (Reverb).

Deployment: gateway runs as a Deployment (or DaemonSet for per-node edge) in the cluster; a remote target runs the same gateway. Config is pushed by the control plane, not edited by hand.

### 6.6 Builder

**Build strategy: generated Dockerfile + BuildKit.**

Why not buildpacks:

- Laravel Cloud's model is *base image + your build commands*, not auto-detection magic. It's predictable and debuggable.
- Buildpacks hide the filesystem and make "run this exact command" hard.
- A generated Dockerfile is inspectable; users can override with their own `Dockerfile`.

Flow:

1. Resolve runtime spec (base image, workdir, user, port, default build/start).
2. Generate:

```dockerfile
FROM ghcr.io/flakolefluk/stratus/rust:1.100-bookworm
WORKDIR /workspace
COPY . /workspace
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/workspace/target \
    cargo build --release
RUN npm ci && npm run build
```

3. Build with BuildKit (`buildctl`), cache mounts, secret mounts for private Cargo/npm tokens.
4. Tag `registry/app:commit-sha` + `:latest`; push; record digest.
5. Optional: SBOM (syft), scan (Trivy), sign (cosign).

Isolation:

- BuildKit rootless in a dedicated namespace/VM.
- No Docker socket in build containers.
- CPU/mem/disk/time limits; egress policy; no host mounts.
- v1: gVisor or Kata runtime class option; post-1.0: Firecracker.

Escape hatch: if repo has a `Dockerfile`, use it (with a warning that build commands are ignored). Support `dockerfile_path` and `root_directory`.

### 6.7 Runtime provider abstraction

This is the most important interface. Kubernetes is the only implementation in v0.1; the interface is the seam for future substrates (Docker, Nomad) without rewriting the domain.

```rust
#[async_trait::async_trait]
pub trait RuntimeProvider: Send + Sync {
    async fn provision(&self, env: &Environment) -> Result<()>;
    async fn deploy(&self, env: &Environment, release: &Release) -> Result<DeploymentResult>;
    async fn scale(&self, env: &Environment, replicas: u32) -> Result<()>;
    async fn stop(&self, env: &Environment) -> Result<()>;
    async fn start(&self, env: &Environment) -> Result<()>;
    async fn exec(&self, env: &Environment, command: &[String], cluster: Option<&str>) -> Result<ExecResult>;
    async fn logs(&self, env: &Environment, query: LogQuery) -> Result<LogStream>;
    async fn metrics(&self, env: &Environment, period: Period) -> Result<Metrics>;
    async fn health(&self, env: &Environment) -> Result<HealthStatus>;
}
```

Implementations:

- `KubernetesRuntime` — CRDs + operator, Deployments/Services/Ingress, HPA/KEDA.
- `DockerRuntime` — future/optional, one host, Docker API via agent, gateway upstreams.
- `NomadRuntime` — later, if demand.

Resource providers similarly:

```rust
#[async_trait::async_trait]
pub trait ResourceProvider: Send + Sync {
    async fn create(&self, spec: &ResourceSpec) -> Result<Resource>;
    async fn delete(&self, resource: &Resource) -> Result<()>;
    async fn backup(&self, resource: &Resource) -> Result<Backup>;
    async fn restore(&self, resource: &Resource, backup: &Backup) -> Result<Resource>;
    async fn credentials(&self, resource: &Resource) -> Result<Credentials>;
    async fn metrics(&self, resource: &Resource) -> Result<Metrics>;
}
```

Implementations: `CloudNativePG`, `PerconaMySQL`, `ValkeyOperator`, `ExternalS3`, `SeaweedFS`, `Reverb`. Docker variants (`DockerMySQL`, `DockerPostgres`, `DockerValkey`) only if a Docker data plane is added later.

### 6.8 Deployment topologies

> **Revision (ADR-0004):** the default is now **Kubernetes-first with k3s**. The Docker topologies below are retained as a future/optional adapter, not the v0.1 path. The Kubernetes topology is the primary one.

**A. Single node (k3s) — default v0.1–v1.0**

```
VPS (k3s)
├─ stratus-system: control plane (Laravel Rust) + worker + scheduler
├─ stratus-system: operator, gateway (Rust), BuildKit, Zot
├─ stratus-system: CloudNativePG (control + tenant Postgres), Valkey
├─ per-org/env namespaces: Deployments, Services, PVCs, NetworkPolicies
└─ cert-manager + external-dns
```

- One installer: `k3s` + `helm install stratus`.
- Suitable for ~1–50 small apps; vertical scaling first.
- Backups: control DB + PVC snapshots + object storage.
- This is the "whole thing on one box" path.

**B. Multi-node Kubernetes (v1.0)**

```
k3s / EKS / GKE / on-prem
├─ stratus-system: control plane, operator, gateway, BuildKit, registry
├─ system node pool: control plane + operators
├─ app node pool: tenant web/worker workloads
├─ data node pool: Postgres/MySQL/Valkey PVCs
└─ build node pool: isolated builds (gVisor/Kata optional)
```

- Node pools isolate build, control, app, and data workloads.
- Operator reconciles CRDs; control plane is the source of truth.
- HPA/KEDA for autoscaling; gateway wake proxy for scale-to-zero.
- Topology spread + PDBs for availability.

**C. Docker (optional, future)**

- A Docker data plane may be added later as a `RuntimeProvider` implementation for users who refuse Kubernetes.
- It is **not** a v0.1 target and not a second maintained data plane.
- If it ships, it uses an outbound agent and the same control plane/API; workloads remain OCI images.

**D. Dedicated/private (post-1.0)**

- One control plane per tenant, or control plane in the customer's VPC.
- Static egress IPs, private networking, BYO IAM, BYO cloud account.

### 6.9 Targets and "bring your own cloud"

A **Target** is a place workloads can run. Every environment is pinned to exactly one target at creation; the domain never silently moves workloads between targets.

```
Target
├── id, org_id, name
├── provider: docker | kubernetes | aws | gcp | azure | on_prem
├── mode: agent | managed_cluster | byo_account
├── region
├── capabilities: [scale_to_zero, autoscaling, volumes, private_networking, ...]
├── agent_ids / cluster_ref
└── status
```

Three modes, in delivery order:

1. **In-cluster mode (v0.1–v1.0).** You install Stratus into Kubernetes you already have (k3s, EKS, GKE, on-prem) with one Helm chart. The control plane and operator run in the cluster; the operator reconciles CRDs. This is the "deploy to my own cloud" path for most users.
2. **Remote-target mode (v0.3–v1.0).** The control plane runs elsewhere (a VPS, a hosted instance) and manages one or more Kubernetes targets through an outbound agent/operator. Useful for multiple clusters and hybrid setups.
3. **BYO cloud account (post-1.0).** The control plane assumes a cross-account IAM role and provisions the data plane into *your* AWS/GCP/Azure account: VPC, node groups, managed DBs, buckets, egress IPs. This is the Laravel Private Cloud analogue. It requires Terraform/Pulumi, IAM, networking, quotas, and a much longer security review.

The important architectural consequence: **the control plane and the data plane are separable.** An operator/agent connects outbound, so the control plane can live on a laptop, a VPS, or a vendor while workloads run in your cloud account. Do not assume they are co-located.

See [`02-deploying-to-your-own-cloud.md`](02-deploying-to-your-own-cloud.md) for the full model and the no-app-changes contract.

---

## 7. Core flows

### 7.1 First deploy

```mermaid
sequenceDiagram
  participant U as User
  participant CP as Control plane
  participant A as Operator
  participant B as BuildKit
  participant G as Gateway
  U->>CP: Create app (repo, region)
  CP->>CP: Detect framework, create env, defaults
  U->>CP: Deploy
  CP->>CP: Create deployment (queued)
  CP->>A: Build(repo, commit, spec)
  A->>B: Build image
  B-->>A: Image digest
  A-->>CP: Build complete
  CP->>A: Deploy(release, env)
  A->>A: Run deploy commands (one-off Job)
  A->>A: Create/update Deployment
  A->>G: Register Service endpoints
  A-->>CP: Health OK
  CP->>G: Switch traffic
  CP->>A: Post-deploy commands
  CP->>U: deployment.live + URL
```

### 7.2 Zero-downtime redeploy

1. New deployment record; old release stays.
2. Build new image (cache hit where possible).
3. Run deploy commands on a one-off container (new image, env).
4. Start new replicas with startup/readiness probes.
5. Only when all new replicas are ready: add to gateway, remove old.
6. Send `SIGTERM`, wait `graceful_shutdown` (30 s default), then `SIGKILL`.
7. Run post-deploy on a short-lived instance.
8. If anything fails before traffic switch, old release untouched; mark failed; notify.

Edge cases:

- Deployment cancelled mid-build → kill build, keep old.
- New deployment while post-deploy runs → cancel post-deploy, mark failed.
- Health check fails → rollback (no switch), alert.
- Env resource provisioning → queue deployment; return 202.

### 7.3 Scale to zero

```
request → gateway
  ├─ env awake? → proxy
  └─ asleep? → mark waking, hold request
       ├─ agent.start(env)
       ├─ wait readiness (poll)
       ├─ proxy request
       └─ reset idle timer
idle > sleep_timeout → agent.scale(0), keep volumes, snapshot cache if needed
```

- Gateway answers health checks for sleeping envs.
- Scheduled task due → scheduler calls `agent.wake(env)` ahead of time.
- Queue jobs do **not** wake the app; managed queues have their own workers.
- DB/cache wake on first connection; gateway doesn't wait for them (app readiness handles it).
- Cold start budget: image warm + container start + framework boot. Measure per runtime; publish SLOs.

### 7.4 Preview environment

1. GitHub webhook `pull_request.opened|reopened|synchronize`.
2. Match automation (branch filter, repo).
3. Create env `pr-123` from target env with replication policy:
   - compute: isolated, scale-to-zero, sized down;
   - DB: new database on same cluster, or new cluster (configurable); never share by default;
   - cache: new with prefix, or new instance;
   - bucket: new bucket or prefix;
   - env vars: automation's own set (never inherit secrets by default);
   - domains: `pr-123.apps.example.com` + comment on PR.
4. Deploy; post URL as PR comment; update on push.
5. On merge/close: destroy env + resources (unless disabled).

Cost guardrails: scale-to-zero by default, max previews per app, TTL, "no database" option.

### 7.5 Managed database provision + backup

1. User creates cluster (engine, size, storage, region).
2. Control plane creates `Resource` record; agent pulls image, creates volume, starts container, creates DB/user, waits for readiness.
3. Injects credentials into attached envs; deploy required.
4. Backup schedule: `pg_dump`/`mysqldump` (logical) or `pgBackRest`/XtraBackup (physical) → S3; retention; manual snapshot.
5. Restore always to a **new** cluster; user reattaches.
6. Metrics from container + exporter; alerts on disk/CPU/connections.
7. Credential rotation: create new user → stage redeploy → delete old after all envs deploy.

For K8s, delegate to CloudNativePG (Postgres) and Percona/Vitess (MySQL) with the same control-plane API.

---

## 8. Data model

Compact schema (Postgres). All tables have `id` (ULID), `created_at`, `updated_at`; soft deletes where useful.

### Identity

| Table | Key columns |
|---|---|
| `organizations` | name, slug, plan, settings |
| `users` | name, email, password, tfa_secret, email_verified_at |
| `memberships` | org_id, user_id, role_id, scope (org/app/env) |
| `roles` | org_id (nullable = system), name, permissions (jsonb) |
| `role_assignments` | membership_id, scope_type, scope_id |
| `invitations` | org_id, email, role_id, token, expires_at |
| `api_tokens` | org_id, user_id, name, hash, permissions, expires_at, last_used_at |
| `audit_logs` | org_id, actor_id, action, subject_type/id, meta, ip |

### Targets

| Table | Key columns |
|---|---|
| `targets` | org_id, name, provider (docker/kubernetes/aws/gcp/azure/on_prem), mode (agent/managed_cluster/byo_account), region, capabilities (jsonb), status, credentials (encrypted), meta |
| `agents` | target_id, name, host, version, join_token_hash, cert_fingerprint, last_heartbeat_at, status, labels (jsonb), capacity (jsonb) |
| `agent_events` | agent_id, type, payload (jsonb), occurred_at |

### Source & apps

| Table | Key columns |
|---|---|
| `source_connections` | org_id, provider, external_id, credentials (encrypted), meta |
| `repositories` | source_connection_id, external_id, full_name, default_branch, private |
| `applications` | org_id, name, slug, region, repository_id, root_directory, framework, runtime, avatar |
| `environments` | application_id, name, slug, branch, status, is_preview, parent_environment_id, settings (jsonb), vanity_domain, primary_domain_id |
| `environment_variables` | environment_id, key, value (encrypted), source (custom/secret/injected), is_build, is_runtime |
| `secrets` | org_id, key, sealed_value, notes |
| `environment_secret` | environment_id, secret_id |

### Compute

| Table | Key columns |
|---|---|
| `clusters` | environment_id, type (app/worker/queue/websocket), name, size, class (flex/pro), min_replicas, max_replicas, autoscaling (jsonb), scale_to_zero, sleep_timeout, scheduler_enabled, wake_interval, status |
| `background_processes` | cluster_id, type (queue/custom), command, processes, restart_policy |
| `scheduled_commands` | cluster_id, name, command, cron, timezone, enabled, last_run_at |
| `probes` | cluster_id, type (startup/readiness/liveness), path, port, delay, interval, timeout, tries |
| `cluster_scale_schedules` | cluster_id, cron, timezone, min, max, cpu_threshold, mem_threshold, starts_at, ends_at |
| `cluster_replicas` | cluster_id, agent_id, container_id, status, cpu, memory, started_at |

### Deployments

| Table | Key columns |
|---|---|
| `deployments` | environment_id, commit_sha, ref, status, trigger, image, digest, build_log, deploy_log, started_at, finished_at, queued_at, failure_reason |
| `deployment_steps` | deployment_id, name, status, output, started_at, finished_at |
| `releases` | environment_id, deployment_id, image, digest, env_snapshot (encrypted), created_at |
| `deploy_hooks` | environment_id, token_hash, enabled |
| `webhook_endpoints` | environment_id, url, events (jsonb), secret (encrypted), enabled |
| `webhook_deliveries` | endpoint_id, event, payload, response_status, response_body, delivered_at, attempts |

### Networking

| Table | Key columns |
|---|---|
| `domains` | environment_id, hostname, type (platform/custom), is_wildcard, redirect_www, verification_status, ssl_status, dns_records (jsonb), verified_at, last_checked_at |
| `certificates` | domain_id, issuer, serial, expires_at, status |
| `edge_settings` | environment_id, cache_enabled, purge_on_deploy, headers (jsonb), waf (jsonb), rate_limit (jsonb), path_blocking |

### Resources

| Table | Key columns |
|---|---|
| `resources` | org_id, type (mysql/postgres/valkey/bucket/websocket/email), name, region, status, spec (jsonb), credentials (encrypted), agent_id |
| `resource_attachments` | environment_id, resource_id, alias, env_mapping (jsonb), is_default |
| `database_clusters` | resource_id, engine, version, size, storage_gb, max_storage_gb, auto_upsize, backup_retention, maintenance_window |
| `databases` | cluster_id, name |
| `database_users` | cluster_id, username, password (encrypted), permission, database_ids |
| `snapshots` | resource_id, type (auto/manual/pitr), size_bytes, started_at, finished_at, s3_key |
| `caches` | resource_id, size_mb, eviction_policy, scale_to_zero, max_message_size |
| `buckets` | resource_id, jurisdiction, location_hint, visibility, disk_name, cors (jsonb) |
| `bucket_keys` | bucket_id, access_key_id, secret (encrypted), permission |
| `websocket_clusters` | resource_id, max_connections, region |
| `websocket_apps` | cluster_id, name, app_id, key, secret (encrypted), allowed_origins |

### Observability & metering

| Table | Key columns |
|---|---|
| `log_entries` | environment_id, cluster_id, type, level, message, context (jsonb), logged_at (partitioned; or external Loki) |
| `metric_samples` | scope_type/id, metric, value, recorded_at (Timescale/ClickHouse later) |
| `request_samples` | environment_id, method, path, status, duration_ms, bytes, ip_hash, user_agent, occurred_at |
| `issues` | environment_id, fingerprint, class, message, status, first_seen_at, last_seen_at, merged_into_id |
| `issue_occurrences` | issue_id, release_id, user_id, request (jsonb), stack (jsonb), occurred_at |
| `usage_records` | org_id, resource_type, resource_id, metric, quantity, period_start, period_end |
| `notifications` | org_id, user_id, channel, category, payload, read_at |

Indexes: `(environment_id, created_at)` on deployments/logs; `(hostname)` unique on domains; `(org_id, slug)` unique on apps; `(environment_id, key)` unique on env vars; partial index on active deployments.

---

## 9. API design

### Conventions

- Base: `/api/v1`.
- JSON:API media type (`application/vnd.api+json`) with sparse fieldsets, includes, cursor pagination.
- Auth: `Authorization: Bearer <token>`; tokens hashed at rest; scopes + resource scope.
- Idempotency: `Idempotency-Key` on POST/PATCH; store key + response hash for 24 h.
- Rate limits: per token, `X-RateLimit-*` headers, 429 with `Retry-After`.
- Errors: `{ "errors": [{ "status", "code", "title", "detail", "source": { "pointer" } }] }`.
- Async: 202 + `Content-Location` for queued deployments; `GET /deployments/{id}` polls; SSE for logs.
- Webhooks: HMAC-SHA256 signature, timestamp, event id, retries with exponential backoff, 50 recent deliveries.
- OpenAPI 3.1 generated from code; SDKs generated in Rust and TypeScript.

### Resource surface

```
/auth/tokens
/organizations
/organizations/{org}/members
/organizations/{org}/roles
/organizations/{org}/secrets
/organizations/{org}/usage
/applications
/applications/{app}/environments
/environments/{env}
/environments/{env}/deployments
/environments/{env}/deployments/{id}/logs
/environments/{env}/variables
/environments/{env}/secrets
/environments/{env}/domains
/environments/{env}/clusters
/environments/{env}/clusters/{id}/processes
/environments/{env}/clusters/{id}/scheduled-commands
/environments/{env}/webhooks
/environments/{env}/preview-automations
/database-clusters
/database-clusters/{id}/databases
/database-clusters/{id}/users
/database-clusters/{id}/snapshots
/database-restores
/caches
/buckets
/buckets/{id}/keys
/websocket-clusters
/websocket-clusters/{id}/applications
/commands
/regions
/ip-addresses
```

Deliberate compatibility: field names and semantics mirror Laravel Cloud where it costs nothing (`environment`, `instance`/`cluster`, `deployment`, `vanity_domain`, `primary_domain`, `probes`). This makes a migration importer and a compatible CLI feasible.

### CLI surface

```
stratus auth                     # browser or token
stratus ship                     # create app + env + deploy
stratus new                      # starter kit
stratus deploy [--wait|--no-wait] [--push-env]
stratus deploy:monitor
stratus logs [--follow] [--type=app|access|system]
stratus open
stratus env:list|get|create|update|delete
stratus env:variables            # interactive / --json
stratus env:start|stop
stratus cluster:list|get|update
stratus db:list|create|delete|shell|backup|restore
stratus cache:list|create|delete
stratus bucket:list|create|delete
stratus domain:list|add|verify|remove
stratus secret:list|create|update|delete
stratus command:run
stratus tinker [--code|--editor]
stratus metrics [--period=24h]
stratus usage
stratus mcp                      # start MCP server (stdio)
```

Config: `~/.config/stratus/config.json`; repo `.stratus/config.json` (`application_id`, `organization_id`). `STRATUS_TOKEN` env var overrides. JSON output by default in CI; secrets masked unless `--show-sensitive`.

---

## 10. Security model

### Trust boundaries

| Boundary | Trust | Controls |
|---|---|---|
| Browser → control plane | Untrusted | AuthN, CSRF, rate limits, CSP, 2FA/passkeys |
| CLI/API → control plane | Semi-trusted | Bearer tokens, scopes, idempotency, audit |
| Control plane → agent | Mutual TLS | Join tokens, cert rotation, signed commands, least privilege |
| Agent → container runtime | Privileged | Rootless, seccomp, no privileged, read-only rootfs |
| Build → host | **Untrusted code** | Disposable VM/gVisor, no host mounts, no docker socket, quotas, egress policy |
| Tenant → tenant | Untrusted | Per-env network, no shared volumes, resource quotas, namespace isolation |
| Edge → app | Semi-trusted | Private network, no public app ports, WAF/rate limits |

### Build isolation (the non-negotiable)

Customer build commands are arbitrary code execution. Never run them on the control plane or a shared host without isolation.

Layers:

1. **Baseline (K8s, v0.1):** BuildKit rootless in a dedicated build pod/node pool; no container-runtime socket; `--network=none` unless dependencies needed; CPU/mem/pids/disk limits; read-only root where possible; ephemeral workspace; build cache isolated per app.
2. **Hardened mode:** gVisor (`runsc`) or Kata Containers runtime class; seccomp/AppArmor; user namespaces.
3. **Paranoid mode (post-1.0):** Firecracker microVM per build; snapshot/restore for cache.
4. **Network:** allow package registries via proxy/allowlist; block metadata endpoints (`169.254.169.254`), RFC1918, link-local; DNS egress control.
5. **Secrets:** BuildKit secret mounts, never baked into layers; `--secret` for Composer/npm tokens; scrub logs.
6. **Supply chain:** pin base images by digest; SBOM; Trivy scan; cosign sign; policy to block critical CVEs.

### Secrets

- Org keypair (X25519); public key exposed; private key encrypted with a master key.
- Client-side sealing with libsodium `crypto_box_seal` (browser WebCrypto fallback: use libsodium-wrappers).
- Master key: env var for dev; AWS KMS/GCP KMS/Vault/age file for production.
- Envelope encryption for env vars and resource credentials (DEK per org/env, wrapped by KEK).
- Never log values; redact headers/fields; secret values write-only in UI/API.
- Rotation: stage new value, redeploy, revoke old; deployment snapshots keep old values (documented).

### AuthZ

- Policies per model + permission enum (`environment.deploy`, `environment.variables.view`, `database.delete`, …).
- Roles: Admin, Manager, Developer, Finance, Viewer, Restricted; custom roles (v1).
- Scoping: org / application / environment; preview envs inherit parent scope.
- API tokens: endpoint permissions + resource scope; never inherit user role.
- Audit every mutating action with actor, IP, user agent, before/after hash.

### Network

- Private compute network; gateway is the only public listener.
- Per-env network namespace/bridge; no cross-env traffic by default.
- Optional private networking (K8s NetworkPolicy; Docker macvlan/wireguard later).
- Egress: NAT with stable IPs; allowlist/denylist; block cloud metadata.
- TLS: modern ciphers, HSTS optional, OCSP stapling; cert per host.
- DDoS/WAF: document Cloudflare/Coraza integration; don't claim to build it.

---

## 11. Observability

### Built-in (small installs)

- Metrics in Postgres/Timescale: CPU, memory, replicas, requests, latency, queue depth, DB connections, cache hit rate, disk.
- Logs in Postgres partitioned by day, with retention; SSE streaming; full-text search (`tsvector`).
- Request analytics: sampled or aggregated per minute; top paths, status classes, p95.
- Issues: optional; integrate GlitchTip/Sentry first, native later.
- Health: `/healthz` on control plane, agent, gateway; dependency checks; status page JSON.

### Scale-out (optional)

- OpenTelemetry Collector → Prometheus (metrics), Loki (logs), Tempo (traces).
- Grafana dashboards shipped as JSON.
- Log drains: HTTP, syslog, S3, Datadog, Better Stack.
- Alerts: email (SMTP/Resend), Slack, generic webhook.

### SLOs (publish and test)

| Metric | Target |
|---|---|
| Control plane availability | 99.9% |
| API p95 latency | < 300 ms |
| Deploy success rate | > 99% (excluding user build failures) |
| Build p95 (small Laravel Rust app, warm cache) | < 3 min |
| Scale-to-zero wake p95 (K8s, warm image, pod start) | < 3 s (publish per runtime) |
| Scale-to-zero wake p95 (pre-warm pool) | < 1 s |
| Scale-to-zero wake p95 (CRIU, post-1.0 experiment) | < 500 ms aspirational |
| Zero-downtime switch | 0 failed requests during rollout (with graceful drain) |

---

## 12. Tech stack

| Layer | Choice | Why |
|---|---|---|
| Control plane | Rust 1.99+, Laravel Rust (`laravel-rust 0.1.x` pinned) | Dogfood, one language, batteries |
| UI | Inertia 3 + React 19 + TypeScript + Tailwind 4 + shadcn/ui | App-like dashboard; Laravel Rust Inertia support |
| Control DB | Postgres 17 | JSONB, partitioning, pgvector for search |
| Control queue/cache | Valkey | Same primitive we ship; dogfood |
| Auth | Laravel Rust session auth + policies; bearer tokens; passkeys later | Built-in, typed |
| API | JSON:API layer + OpenAPI generation | Predictable, documented |
| Operator | Rust (`kube-rs`) | Kubernetes-native, same language |
| Gateway | Rust (`axum`/`hyper`, rustls) | Routing + wake + cache in one service |
| Build | BuildKit (rootless) | Reproducible, cached, inspectable |
| Registry | Zot (bundled) or GHCR/ECR/Harbor | Standard OCI |
| DB (bundled) | Postgres 17 (CloudNativePG) + pgvector, Valkey 8; MySQL external first | Boring, well-understood |
| Object storage | External S3/R2; bundled SeaweedFS (Apache-2.0) | Avoid AGPL MinIO by default |
| WebSockets | Laravel Reverb (MIT) | Same protocol as Laravel Cloud |
| Errors | GlitchTip (MIT) integration; native later | Don't rebuild Sentry in v1 |
| WAF | Coraza (Apache-2.0) optional; Cloudflare guide | Don't build a WAF |
| CLI | Rust (`clap`) | One binary, one language |
| MCP | Rust (`rmcp`) | Same API client |
| Tests | `cargo test`, `#[laravel::test]`, testcontainers, k3d | Confidence |
| Packaging | OCI images, Helm, Homebrew, cargo-dist | Reach |

---

## 13. Repo layout

```
laravel-oc/
├─ apps/
│  ├─ control-plane/          # Laravel Rust app (HTTP, UI, API, jobs, workflows)
│  ├─ cli/                    # Rust CLI (clap)
│  └─ mcp/                    # Rust MCP server
├─ services/
│  ├─ operator/               # Rust kube-rs operator (primary data plane)
│  ├─ agent/                  # Rust remote-target agent (v0.3+)
│  ├─ gateway/                # Rust axum/hyper gateway + wake
│  └─ resource-manager/       # Rust DB/cache lifecycle + backups
├─ packages/
│  ├─ runtime-specs/          # YAML specs per framework/runtime
│  ├─ api-client/             # generated Rust/TS clients
│  ├─ ui/                     # shared React components
│  └─ proto/                  # control plane <-> agent protobuf
├─ deploy/
│  ├─ helm/                   # primary: Kubernetes chart + CRDs
│  ├─ install/                # k3s one-command installer
│  ├─ compose/                # local dev dependencies (kind/k3d + Postgres/Valkey)
│  └─ images/                 # base images (v0.1: rust; later others)
├─ .agents/skills/            # Laravel Rust skills (copied from Siren)
├─ docs/
│  ├─ adr/                    # architecture decisions
│  ├─ guides/                 # user + operator docs
│  └─ teardown/               # Laravel Cloud research
├─ tests/
│  ├─ e2e/                    # real deploys + HTTP assertions
│  ├─ fixtures/               # sample apps (v0.1: Siren)
│  └─ load/                   # load scenarios
└─ .github/workflows/         # CI: fmt, clippy, test, build, release
```

---

## 14. Milestones and estimates

> **Status:** M0 scaffold is complete (see `docs/06-m0-scaffold.md`). M1 is next: Siren on k3s.

Assumes 2 Rust/full-stack engineers + 1 part-time Kubernetes/infra engineer. Adjust linearly.

| Milestone | Duration | Deliverables | Exit criteria |
|---|---|---|---|
| **M0 — Foundations** | 2 wks | ADRs, repo, CI, kind/k3d dev stack, CRD sketches, data model, API spec, runtime spec, threat model | `make dev` runs control plane + kind cluster; CI green; spec reviewed |
| **M1 — Walking skeleton** | 6 wks | Auth/org/app/env, GitHub connect, Laravel Rust framework detect, operator + CRDs, BuildKit, Helm install, gateway TLS, Postgres+pgvector, Valkey, Reverb, logs, CLI ship/deploy | **Siren (Laravel Rust) live on a 2 vCPU k3s VPS via CLI** |
| **M2 — Environment** | 6 wks | Workers, scheduler, CloudNativePG + Valkey, MySQL external adapter, backups, env vars/secrets, health checks, rollback, deploy hooks, webhooks | App with DB+cache+queue+scheduler; backup/restore drill |
| **M3 — Previews** | 3 wks | Preview automations, replication policies, PR comments, cleanup, cost guards | PR opens → preview URL → merge → destroyed |
| **M4 — Scale** | 5 wks | Autoscaling, scale-to-zero, managed queues, metrics/traffic, log search, RBAC, tokens, audit | Small SaaS with auto-scale + sleep; API token scoped |
| **M5 — Parity** | 5 wks | OpenAPI + SDK, MCP, notifications, issues integration, log drains, importers (Laravel Cloud/Forge/Heroku) | `stratus import` recreates an app; MCP deploys |
| **M6 — Multi-target** | 8 wks | Multi-cluster targets, external adapters (RDS/ElastiCache/SQS/Neon/R2), bundled MySQL operator, HA Postgres/PITR, SSO, custom roles | k3s + EKS install; node loss tolerated; SSO login |
| **v1.0 hardening** | 4 wks | Security review, pen test, docs, upgrade path, release | External audit; 2-week dogfood |

Total: ~9–11 months to a credible v1.0. A usable v0.1 in ~8 weeks.

Critical path: build isolation → deploy state machine → gateway/scale-to-zero → resources → previews. Everything else can slip.

---

## 15. Testing strategy

- **Unit:** actions, env resolver, cron parser, autoscaling math, permission matrix.
- **Integration:** agent ↔ control plane with a fake runtime; build a fixture app per runtime.
- **E2E:** a real kind/k3s cluster deploys Siren (Laravel Rust) and asserts HTTP 200, `/up`, logs, env injection, migrations, pgvector search, worker processing, Reverb, and rollback. Add PHP/Node/Python/Ruby/Go fixtures only when those runtimes ship.
- **Chaos:** kill agent mid-deploy; kill gateway; fill disk; revoke git token; expire cert; verify recovery and no data loss.
- **Load:** k6 for gateway (10k rps), wake storm (100 concurrent cold starts), 1000 envs control plane.
- **Security:** trivy, gosec, semgrep, dependency audit; build escape test suite; secret leakage tests.
- **Upgrade:** install N-1, upgrade to N, verify deployments and data; K8s CRD migration tests.
- **Golden files:** generated Dockerfiles, gateway config, k8s manifests snapshot-tested.

Definition of done for a feature: unit + integration + e2e (or explicit waiver), docs, CLI/API parity, telemetry, and a rollback path.

---

## 16. Licensing, governance, community

- **License:** Apache-2.0 for the core (like Coolify). Permissive, enterprise-friendly, no contributor friction.
- **Trademark:** separate policy; name/logo not licensed for forks' branding.
- **Governance:** BDFL + maintainer team; public roadmap; RFC process (`docs/rfcs`); monthly community call.
- **Contributing:** `good first issue`, dev container, `make dev`, fixture apps, ADR template.
- **Security:** `SECURITY.md`, private disclosure, 90-day disclosure, CVE process, signed releases.
- **Commercial model (optional, not required):** hosted control plane, support/SLA, private-cloud provisioning, training. Keep the core complete; no open-core feature hostage.
- **Sustainability:** GitHub Sponsors/Open Collective; paid support; avoid VC-driven roadmap drift.

---

## 17. Risks and mitigations

| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| Scope explosion (Laravel Cloud is huge) | High | High | Ruthless v0.1; non-goals; ship weekly; say no to catalogs |
| Build escape / host compromise | Medium | Critical | Isolated builds from day one; gVisor/Kata option; pen test; no docker socket |
| Scale-to-zero doesn't hit latency | Medium | High | Measure per runtime; cache warm images; pre-warm pool; publish honest SLOs |
| Managed DB data loss | Low | Critical | Backups tested weekly; restore drills; PITR on K8s; never delete without snapshot |
| Multi-tenant noisy neighbor | Medium | High | cgroups, quotas, per-env networks, admission control, fair scheduling |
| TLS/ACME at scale | Medium | Medium | cert-manager + Rust gateway; wildcard DNS-01; cert storage in DB; rate-limit awareness |
| Docker socket = root | High | Critical | Rootless agent, agent-only access, no tenant socket, seccomp, read-only |
| Contributor burnout | Medium | High | Narrow scope, good docs, paid maintainers, clear RFCs |
| Trademark conflict (name) | Medium | Low | Search before launch; have 2 backups |
| Kubernetes complexity scares users | High | Medium | One-command k3s installer; batteries-included chart; external adapters |
| Importer breaks / provider API changes | Medium | Medium | Versioned importers; fixtures; feature flags; manual fallback |
| Cost of CI/E2E | Medium | Low | Self-hosted runners; nightly matrix; cache images |

---

## 18. Migration and compatibility

- **From Laravel Cloud:** use their API (token) to read apps, envs, vars (values may be hidden), domains, resources; recreate. Secrets cannot be exported by design — prompt for re-entry. Map `instance` → `cluster`, `probes` → `probes`, `vanity_domain` → platform domain.
- **From Forge:** servers → agents; sites → apps; envs → envs; daemons → background processes; scheduled jobs → scheduled commands; databases → resources.
- **From Heroku:** `Procfile` → start command; addons → resources; config vars → env vars; review dyno sizing.
- **From Docker Compose:** one service → one app; map ports, env, volumes, healthcheck; warn on unsupported features.
- **Export:** everything as YAML/JSON (`stratus export`), plus a Terraform provider; no proprietary formats.

Compatibility stance: **API-shaped compatibility, not binary compatibility.** We won't ship their CLI, but we'll accept `.cloud/config.json` and mirror names where sensible.

---

## 19. Decisions needed before coding

| # | Decision | Options | Recommendation |
|---|---|---|---|
| 1 | Default substrate | Kubernetes (k3s) / Docker / both | **Kubernetes-first, k3s default (ADR-0004)** |
| 2 | Control plane language | Laravel Rust / Laravel PHP / Go / TypeScript | **Decided: Laravel Rust (ADR-0005)** |
| 3 | v1 framework scope | Laravel Rust only / PHP+JS / full polyglot | **Decided: Laravel Rust only in v0.1 (Siren); others later** |
| 4 | License | Apache-2.0 / AGPL-3.0 / FSL | **Decided: Apache-2.0** |
| 5 | Name | Stratus / Nimbus / Cirrus / other | **Stratus (working), verify trademark** |
| 6 | Bundled object storage | SeaweedFS / MinIO / external only | **External S3/R2 default; SeaweedFS optional** |
| 7 | Error tracking | Build native / GlitchTip / Sentry | **GlitchTip integration first; native later** |
| 8 | UI stack | Inertia+React / Livewire / separate SPA | **Inertia + React + TS** |
| 9 | Queue backend for control plane | Valkey / Postgres / SQS | **Valkey** (dogfood), Postgres fallback |
| 10 | Managed queues broker | Redis Streams / Postgres / custom SQS-compatible | **Redis Streams first; SQS-compatible later** |
| 11 | "My own cloud" scope | One VPS / multi-host / K8s / BYO AWS account | **VPS → K8s → BYO account post-1.0** |
| 12 | No-app-changes bar | Best effort / formal L0–L3 contract + doctor | **Formal contract + `stratus doctor` + fixture CI** |

If we accept the recommendations, the first commit is M0: ADRs, kind/k3d dev stack, CRDs, schema, runtime spec, and the deploy state machine skeleton.

---

## 20. First two weeks (concrete)

**Week 1**

- [ ] Confirm name/license; create org + repo hygiene (CONTRIBUTING, SECURITY, CODE_OF_CONDUCT).
- [ ] Update ADRs: 0005 (control plane in Laravel Rust), 0002 (runtime provider), 0003 (build isolation), 0004 (Kubernetes-first).
- [ ] Define the `laravel-rust` runtime spec (see `packages/runtime-specs/laravel-rust.yaml`).
- [ ] Define deploy state machine states/transitions and failure semantics.
- [ ] Scaffold `apps/control-plane` (Laravel Rust + Inertia + React), `services/operator` (Rust/kube-rs), `deploy/helm`, `deploy/compose` (dev deps only).
- [ ] `make dev`: kind cluster + control plane + Postgres + Valkey + operator + gateway + BuildKit.
- [ ] CI: `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`, frontend typecheck, image builds, smoke deploy.

**Week 2**

- [ ] Domain schema + migrations for org/app/env/cluster/deployment/domain.
- [ ] Auth + org + app + env CRUD (web + API) using Laravel Rust handlers/policies.
- [ ] GitHub OAuth connect + repo list + Laravel Rust framework detection.
- [ ] BuildKit hello-world build from the Siren repo.
- [ ] Operator: `Build`, `Deploy`, `Logs`, `Stop` over CRDs; fake runtime tests.
- [ ] Rust gateway: host routing + platform domain + cert-manager TLS.
- [ ] Rust CLI skeleton: `auth`, `ship`, `deploy`, `logs`.
- [ ] Deploy Siren end-to-end on a test k3s VPS.

Success = Siren's public status page served at a URL, deployed by `stratus ship`, with logs streaming, a worker running, and a second deploy that doesn't drop requests.

---

## Appendix A — Runtime spec (draft)

The v0.1 spec lives in [`packages/runtime-specs/laravel-rust.yaml`](../packages/runtime-specs/laravel-rust.yaml). Summary:

```yaml
name: laravel-rust
language: rust
detect:
  files: [Cargo.toml]
  cargo_requires: [laravel-rust]
build:
  default: "npm ci && npm run build && cargo build --release"
  output: "target/release/{binary}"
  timeout: 1800
deploy:
  default: "./{binary} migrate --force"
start:
  default: "./{binary}"
  env: { SERVER_HOST: "0.0.0.0", SERVER_PORT: "8080" }
health:
  startup: { path: /up, tries: 60, interval: 2 }
  readiness: { path: /up }
  liveness: { path: /up }
queue:
  default: "./{binary} queue:work --queue={queues}"
  keep_awake_for_workflows: true
scheduler:
  command: "./{binary} schedule:work"
```

## Appendix B — Deploy state machine

```
queued → building → build_failed
                 ↘ deploying → deploy_failed
                             ↘ health_checking → health_failed
                                             ↘ live → post_deploying → succeeded
                                                                   ↘ post_deploy_failed
any → cancelled
live → superseded (new release)
```

Invariants:

- Only one active deployment per environment.
- Traffic switches exactly once, after all readiness checks pass.
- Old release is never removed before the new one is healthy.
- Post-deploy never blocks traffic switch.
- Every terminal state emits a webhook and an audit event.
- A failed deployment never mutates the live release.

## Appendix C — Env var resolution algorithm

```
1. Start with injected vars for attached resources (lowest priority).
2. Merge linked secrets (key must be unique per env).
3. Merge custom vars (highest priority).
4. Resolve ${NAME} / $NAME references:
   - only vars in the merged map defined before this key
   - secrets are not referenceable
   - unknown → empty string
   - literal $ → keep (API/CLI), or single-quote (dashboard)
5. For Laravel Rust: set the resolved values on the process env at deploy (no `.env` file at runtime).
6. Snapshot the resolved map with the release (encrypted).
```

## Appendix D — What we deliberately reuse

| Need | Reuse | License |
|---|---|---|
| Container builds | BuildKit | Apache-2.0 |
| TLS/reverse proxy | cert-manager + Rust gateway | Apache-2.0 |
| K8s Postgres | CloudNativePG | Apache-2.0 |
| WebSockets | Laravel Reverb | MIT |
| Error tracking | GlitchTip | MIT |
| Object storage | SeaweedFS | Apache-2.0 |
| WAF | Coraza | Apache-2.0 |
| Metrics/logs/traces | Prometheus, Loki, Tempo, Grafana | Apache-2.0/AGPL (Grafana) |
| Secrets crypto | libsodium | ISC |
| Auth | Laravel Fortify/Sanctum/Socialite | MIT |
| CLI prompts | @clack/prompts | MIT |
| E2E | Playwright | Apache-2.0 |

Build the glue, the state machine, the UX, and the Laravel semantics. Reuse everything else.
