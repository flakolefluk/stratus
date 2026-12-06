# Stratus

**An open-source Laravel Cloud.** Environments, previews, managed resources, scale-to-zero, and a first-class CLI/API/MCP — on infrastructure you own.

> Status: **M1 dogfood** on a local kind cluster. Siren (Laravel Rust) deploys, serves, broadcasts, and uses managed Postgres/Valkey/queues; previews, backups, roles, audit, autoscaling, and a dashboard are wired end to end. Remaining hardening: shared Reverb presence, full Siren BuildKit builds, and a publicly trusted ACME issuer. v0.1 is Laravel Rust only.

---

## Why

Laravel Cloud nailed the Laravel deployment experience: push code, get a production environment with TLS, a database, a cache, queues, a scheduler, and observability. But it is a managed SaaS, priced per usage, and runs only on Laravel's AWS.

Coolify and Dokploy are excellent self-hosted panels, but they are generic Docker orchestrators. They don't understand environments, Laravel env semantics, Octane, Horizon, previews, or scale-to-zero.

Stratus is the missing middle: **Laravel Cloud's developer experience, self-hosted, Apache-2.0.**

**"Self-hosted" means your infrastructure, not a simulated cloud.** Laravel Cloud is a control plane plus a data plane; Laravel operates both on AWS. Stratus runs the same control plane on your VPS, your Kubernetes cluster, or your own cloud account, and deploys your app there. Your app keeps its repo, build commands, deploy commands, and env keys. See [`docs/02-deploying-to-your-own-cloud.md`](docs/02-deploying-to-your-own-cloud.md).

---

## What it will do

- Deploy Laravel Rust apps from Git with zero downtime. (Other runtimes later.)
- Model applications as **environments** with compute, workers, queues, databases, caches, buckets, domains, and previews.
- Provision managed MySQL, Postgres, Valkey, S3-compatible storage, and Reverb WebSockets.
- Scale to zero when idle; autoscale on CPU, memory, and in-flight requests.
- Inject env vars and org secrets safely; stage config until deploy.
- Give every app custom domains and automatic TLS.
- Expose everything through a dashboard, CLI, JSON:API, and MCP server.
- Run on a single VPS with k3s, or on any Kubernetes cluster with Helm.

---

## Repository layout

```
apps/control-plane/     Laravel Rust app (HTTP, Inertia/React, jobs, workflows)
apps/cli/               Rust CLI (clap)
apps/mcp/               Rust MCP server (stdio)
services/operator/      Rust Kubernetes operator (kube-rs) + CRDs
services/gateway/       Rust edge proxy (axum) + wake skeleton
services/wake-proxy/    Rust TCP proxy: idle database/cache sleep + wake on connect
services/resource-manager/  Rust DB/cache lifecycle + backups
crates/domain/          Dependency-free domain logic (state machine, env, autoscale)
packages/runtime-specs/ laravel-rust.yaml
packages/api/           OpenAPI spec
deploy/helm/            Kubernetes chart + CRDs
deploy/install/         k3s one-command installer
deploy/compose/         Local dependencies (Postgres, Valkey, Zot, BuildKit)
.agents/skills/         Laravel Rust skills (copied from Siren)
docs/                   Teardown, plan, ADRs, Siren contract
```

## M0 status

- Domain crate: **37 passing tests** (`make test`).
- Gateway: **34 passing tests** (routes, Environment + Reverb CR mapping, wake registry, WebSocket upgrade detection + handshake, Pusher event fan-out, sticky endpoint selection, rate limiting, response caching). TLS termination is configuration, verified live.
- Wake proxy: **4 passing tests**; scales idle databases/caches to zero and wakes them on connect through a per-resource proxy.
- Control plane: compiles, clippy-clean, 36 tests (slug, build plans, base/command overrides, BuildKit args/digest + fake buildctl, deploy job, webhook signatures, env variable validation, password comparison, token scopes/expiry, branch URLs).
- Operator: compiles, clippy-clean, 22 tests; reconciles `Environment`, `Reverb`, `Preview`, `Database`, `Cache`, `Queue`, and scheduler CronJobs.
- CLI: **2 passing tests**; real API calls for scoped auth/tokens, status, apps + notifications, envs, env clone, env vars/secrets, env status, previews + pruning/updates, logs, databases/caches/queues with updates, backup cleanup/cross-database restore, releases, deployments + retry, rollback, restart, cancel, domains, filtered audit, metrics, ship, delete, and deploy.
- MCP: **4 passing tests**; 121 tools plus resources and prompts.
- CRDs: `App`, `Environment`, `Release`, `Domain`, `Database`, `Cache`, `Queue`, `Preview`, `Reverb`.
- Helm chart: `helm lint` + `helm template` pass.
- M1 cluster validation: kind + Postgres/pgvector + Valkey + operator + **Siren deployed and serving through dynamic gateway routes** (`/up`, `/siren`, ETag/304, incident fan-out, pgvector search, **Reverb WebSocket broadcasts**, **WebSocket upgrades through the gateway**, **3-replica Reverb with gateway event fan-out and sticky presence routing**, **managed Postgres/Valkey/Queue reconciliation**, **scheduler CronJobs**, **environment secrets**, **environment variable management**, **secret key management**, **environment status**, **queue updates**, **preview pruning**, **preview updates**, **database retention/cleanup**, **cache updates**, **deployment retry**, **filtered audit**, **token scopes**, **token expiry**, **deployment notifications**, **cross-database restore**, **custom health checks**, **scheduled database backups**, **database extensions**, **list pagination**, **audit retention**, **preview database branches**, **organization API**, **application overview**, **organization overview**, **application moves**, **preview lifecycle notifications**, **audit actors**, **deployment build logs**, **environment pod status**, **application delete cascades previews and branches**, **resource detail endpoints**, **organization quotas**, **backup downloads**, **queue depth**, **notification delivery logs**, **backup schedule status**, **environment metrics**, **cascade cleanup**, **scheduled audit retention**, **gateway rate limits, security headers, request IDs, response cache, TLS termination**, **scheduled preview cleanup**, **preview branch refresh**, **organization force delete**, **token rotation**, **domain verification**, **database/cache pause and resume**, **idle database/cache sleep with wake-on-connect**, **point-in-time recovery**, **queue autoscaling**, **dashboard pages and actions (app overview, resources with edit forms, orgs with members, audit, logs, metrics, backups download/restore, previews, protection, deploy, restart, rollback, retry)**, **audit CSV export**, **environment password protection**, **per-domain TLS (SNI)**, **automated per-domain certificate issuance from a local CA**, **.env import/export**, **users, dashboard login, membership-scoped views, org roles, and token binding**, **application access lists (viewer/developer/admin) with scoped dashboard and API enforcement**, **hourly usage metering (compute, storage, cache, queue) with dashboard/API/CLI/MCP reports**, **environment-level access grants (viewer/developer/admin) that elevate over application roles**, **zero-downtime rolling deployments with rollout status**, **database/cache/queue grants (viewer/developer/admin) that elevate over application roles**, **persistent caches (PVC + Valkey AOF) across pause, sleep, and resume**, **usage-based organization quotas (30-day compute/storage/cache/queue caps) shown in the dashboard and enforced on deploy/create**, **backup verification drills (restore into a scratch database and count tables), scheduled daily at 04:00**, **one-shot deploy commands (migrate) before traffic switches**, **cert-manager issuer bridge for domain certificates**, **external S3-compatible bucket attachments with env injection**, **PgBouncer connection pooling per database (`poolSize`)**, **database read replicas with streaming replication (`readReplicas`, `DATABASE_REPLICA_URL`)**, **environment instance sizing (CPU/memory requests and limits)**, **one active deployment per environment (409 on overlap) with abandoned-deployment recovery**, **email invitations with one-time accept links and org membership**, **one-off environment commands (Jobs with env/secrets and logs)**, **S3 bucket object browser (paginated list, text+binary upload/download/delete over SigV4)**, **gateway Prometheus metrics on :9090**, **database backup uploads to attached buckets**, **live environment log streaming (Kubernetes log follow + dashboard button)**, **gateway maintenance mode with a custom message**, **post-deploy commands (one-shot Jobs after the new image is live)**, **environment pause/resume with a gateway paused page**, **database users (read-only/read-write roles with credentials)**, **deploy lock (409 on deploy/rollback/retry/promote)**, **safe environment clones (reset pause/lock/maintenance/canary, optional secret copy)**, **canary deployments (header/cookie and weighted traffic) with promote and abort**, **log tailing with case-insensitive grep and time windows in API/CLI/MCP/dashboard**, **usage CSV export**, **Kubernetes events timeline per environment**, **UTC awake windows for environments (off-hours scale-to-zero)**, **dashboard user management (create users, set passwords, delete)**, **usage threshold webhooks at 80% of an organization quota**, **audit log date-range filters**, **dashboard API token create/rotate/revoke with one-time secret display**, **environment linked-resource editor**, **application settings editor (repository, branch, notifications)**, **audit CSV download from the filtered dashboard page**, **authenticated `/api/health` with database probe**, **MCP usage/current/organization/bucket/events/log resources and an inspect-usage prompt**, **automatic rollback to the previous image when a rollout fails health checks**, **CPU autoscaling**, **API tokens/auth**, **password-gated dashboard sessions**, **release history + environment clone**, **deployment failure reasons**, **resource APIs + CLI + MCP**, **linked resource secrets**, **backups + restore + retention/cleanup**, **deployment details, rollback (latest or a chosen release), restart, cancel**, **custom domains**, **GitHub + GitLab preview webhooks**, **MCP resources/prompts**, **application delete**, **Prometheus metrics**, **Inertia dashboard**, **API BuildKit build → registry → Deployment**, **self-service environment provisioning**, **scale-to-zero wake in 3.13s**, **preview environments create/serve/delete**).

```sh
make test         # domain crate, offline, no external deps
make check-light  # CLI, MCP, gateway
make check-heavy  # control plane, operator
make yaml         # parse deploy/ and packages/ YAML
make helm-lint    # requires helm
```

---

## Read the plan

| Document | What it covers |
|---|---|
| [`docs/00-laravel-cloud-teardown.md`](docs/00-laravel-cloud-teardown.md) | Everything we learned about Laravel Cloud: product model, features, deploy pipeline, autoscaling math, resources, networking, pricing, and the underlying AWS/EKS/Cloudflare architecture. |
| [`docs/01-open-source-plan.md`](docs/01-open-source-plan.md) | The build plan: principles, scope, architecture, data model, API, security, milestones, risks, and decisions. |
| [`docs/02-deploying-to-your-own-cloud.md`](docs/02-deploying-to-your-own-cloud.md) | What "deploy to my own cloud" means, the control-plane/data-plane split, the no-app-changes compatibility contract, and the migration path from Laravel Cloud. |
| [`docs/03-under-the-hood-and-portable-stack.md`](docs/03-under-the-hood-and-portable-stack.md) | What Laravel Cloud actually runs (EKS, ECR, SQS, Neon, R2, Cloudflare, own MySQL/Valkey operators) and how to map each piece to portable open-source defaults. |
| [`docs/04-service-by-service-clone.md`](docs/04-service-by-service-clone.md) | The infrastructure clone blueprint: 22 services, dependency order, the six hard services, effort estimates, and what not to clone. |
| [`docs/05-dogfood-siren.md`](docs/05-dogfood-siren.md) | Deploying Siren (the Laravel Rust status-page app) as the first dogfood: exact build/run/migrate/worker/env contract, pgvector, Reverb, and the platform changes it forces. |
| [`docs/06-m0-scaffold.md`](docs/06-m0-scaffold.md) | What the M0 scaffold implements, what is deliberately stubbed, how to verify it, and what M1 makes real. |
| [`docs/07-m1-cluster-validation.md`](docs/07-m1-cluster-validation.md) | What actually ran on kind: migrations, control plane, operator reconcile, smoke Deployment/Service, and the Siren Linux-build blocker. |
| [`docs/08-current-state.md`](docs/08-current-state.md) | Current running state, URLs, auth token, restart recipe, implemented inventory, pending tasks, and handoff notes. |
| [`docs/adr/0001-control-plane-in-laravel.md`](docs/adr/0001-control-plane-in-laravel.md) | Superseded: the original Laravel PHP control-plane decision. |
| [`docs/adr/0002-runtime-provider-abstraction.md`](docs/adr/0002-runtime-provider-abstraction.md) | The `RuntimeProvider` seam that keeps the domain substrate-agnostic (default substrate updated by ADR-0004). |
| [`docs/adr/0003-build-isolation.md`](docs/adr/0003-build-isolation.md) | Why builds are untrusted and how we isolate them. |
| [`docs/adr/0004-kubernetes-first.md`](docs/adr/0004-kubernetes-first.md) | Why Kubernetes (k3s by default) replaces Docker as the primary substrate. |
| [`docs/adr/0005-control-plane-in-laravel-rust.md`](docs/adr/0005-control-plane-in-laravel-rust.md) | Why the control plane and platform services are Laravel Rust/Rust, and why v0.1 is Laravel Rust only. |

---

## Shape of the system

```
Dashboard / CLI / API / MCP
            │
   Control plane (Laravel Rust)
   Postgres · Valkey · jobs · scheduler
            │ Kubernetes API / CRDs
      Operator (Rust/kube-rs)
      ┌─────┴──────┐
  BuildKit      Gateway (Rust + wake + cache)
      │             │
   Registry      App pods · Postgres · Valkey
```

- **Control plane:** Laravel Rust, Inertia + React, Postgres, Valkey.
- **Data plane:** Rust operator (`kube-rs`) + CRDs on Kubernetes (k3s by default), Rust gateway, BuildKit, Zot.
- **Resources:** CloudNativePG (Postgres), Percona/MySQL Operator (later), Valkey, external S3-compatible storage, Reverb.
- **Clients:** Rust CLI, OpenAPI SDKs, Rust MCP server.
- **Agents:** Laravel Rust skills in `.agents/skills/` (copied from Siren).

---

## Roadmap at a glance

| Release | Theme | Outcome |
|---|---|---|
| **v0.1** | Walking skeleton | Deploy **Siren (Laravel Rust)** from GitHub to a k3s VPS with TLS, logs, Postgres+pgvector, Redis, Reverb, and a Rust CLI. |
| **v0.2** | Real environment | Workers, scheduler, Postgres/Valkey, env vars/secrets, health checks, rollback, previews. |
| **v0.3** | Scale | Autoscaling, scale-to-zero, managed queues, metrics, RBAC, API/MCP. |
| **v1.0** | Multi-target | Multi-cluster K8s, external adapters, HA Postgres, SSO, importers, Terraform. |

Detailed milestones and acceptance criteria are in the plan.

---

## Principles

1. Environment-first, not server-first.
2. Deploy is the transaction; config is staged.
3. Laravel-native, Laravel Rust first.
4. Runs anywhere: one VPS to Kubernetes.
5. No lock-in: Apache-2.0, OCI, standard Postgres/MySQL/Valkey/S3.
6. Secure by default: builds and tenants are untrusted.
7. Boring infrastructure, excellent glue.
8. CLI/API/MCP are first-class clients.
9. Small core, pluggable edges.
10. Ship a walking skeleton before a platform.

---

## Decisions we still need

1. Substrate: **Kubernetes-first, k3s default** (decided; see ADR-0004).
2. Control plane: **Laravel Rust** (decided; see ADR-0005).
3. v1 runtime scope: **Laravel Rust only in v0.1**, other runtimes later (decided).
4. License: **Apache-2.0** (decided).
5. Data services: **bundle Postgres + Valkey; external MySQL and object storage in v0.1** (recommended).

See [§19 of the plan](docs/01-open-source-plan.md#19-decisions-needed-before-coding) for the full list.

---

## Contributing

M0 is scaffolded; M1 is next (Siren on k3s). The most useful contribution right now is review: read the teardown and the plan, run `make test`, and tell us what is wrong, missing, or over-scoped.

When code contributions open:

- `make test` runs the dependency-free domain suite offline.
- `make dev` targets a kind cluster + the full stack.
- Siren lives in `tests/fixtures` as the reference app (sibling checkout, not a copy).
- Every feature ships with unit, integration, and (where possible) end-to-end tests.
- ADRs are required for irreversible architecture decisions.
- Use the skills in `.agents/skills/` and the installed Laravel Rust docs.

---

## License

Apache-2.0. See [`LICENSE`](LICENSE).

The core is complete open source: no open-core feature gates, no per-seat requirement, no vendor account required to self-host. A hosted control plane and commercial support may exist later, but they are optional conveniences, not the price of admission.
