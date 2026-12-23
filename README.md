# Stratus

**An open-source Laravel Cloud.** Environments, previews, managed resources, scale-to-zero, and a first-class CLI/API/MCP — on infrastructure you own.

> Status: **v0.5.0 release prepared** (2026-12-23; tag/Release pending owner approval) with Laravel Rust, Laravel PHP, and Laravel Go as the three supported runtimes. Adds external database/cache provider presets, prebuilt deploy warnings, certificate cleanup on environment/preview deletion, and build-cache/Images fixes. Siren (Laravel Rust) deploys, serves, broadcasts through a control-plane-provisioned Reverb server, and uses managed Postgres/Valkey/queues; previews, backups, roles, audit, autoscaling, SSO, importers, and a dashboard are wired end to end. Real-host acceptance passed for Laravel Rust (v0.1.0/v0.2.0/v0.3.0), Laravel PHP (v0.2.0), and Laravel Go (main images and published v0.4.0). Multi-arch runtime, PHP, and Go base images publish to `ghcr.io/flakolefluk/stratus/*` from the public repository's `Images` workflow. Git-source builds run in an in-cluster Job with a shared BuildKit cache. Remaining hardening: shared Reverb presence, public DNS-01 on an owner domain, and real-cloud metadata denial.

---

## Why

Laravel Cloud nailed the Laravel deployment experience: push code, get a production environment with TLS, a database, a cache, queues, a scheduler you can run on demand, readiness/uptime history, per-environment security headers, IP allowlists, rate limits and HTTPS redirects, and observability. But it is a managed SaaS, priced per usage, and runs only on Laravel's AWS.

Coolify and Dokploy are excellent self-hosted panels, but they are generic Docker orchestrators. They don't understand environments, Laravel env semantics, Octane, Horizon, previews, or scale-to-zero.

Stratus is the missing middle: **Laravel Cloud's developer experience, self-hosted, Apache-2.0.**

**"Self-hosted" means your infrastructure, not a simulated cloud.** Laravel Cloud is a control plane plus a data plane; Laravel operates both on AWS. Stratus runs the same control plane on your VPS, your Kubernetes cluster, or your own cloud account, and deploys your app there. Your app keeps its repo, build commands, deploy commands, and env keys. See [`docs/02-deploying-to-your-own-cloud.md`](docs/02-deploying-to-your-own-cloud.md). For running external agent fleets against Stratus, see [`docs/14-agent-fleet-operations.md`](docs/14-agent-fleet-operations.md); the system view and threat model are in [`docs/15-architecture-and-threat-model.md`](docs/15-architecture-and-threat-model.md), with copy-paste recipes in [`docs/21-agent-workflow-cookbook.md`](docs/21-agent-workflow-cookbook.md) and a vocabulary in [`docs/22-glossary.md`](docs/22-glossary.md); the v1.0 gate is [`docs/23-launch-checklist.md`](docs/23-launch-checklist.md), and common questions are answered in [`docs/24-faq.md`](docs/24-faq.md), and and the L0-L4 policy ladder is in [`docs/25-autonomy-ladder.md`](docs/25-autonomy-ladder.md). The operational security checklist is [`docs/26-security-checklist.md`](docs/26-security-checklist.md) and retention/backup rules are in [`docs/27-data-retention-and-backups.md`](docs/27-data-retention-and-backups.md), and upgrades are covered by [`docs/28-upgrade-guide.md`](docs/28-upgrade-guide.md), publishing and releases by [`docs/38-releasing-and-publishing.md`](docs/38-releasing-and-publishing.md), with fixes in [`docs/29-troubleshooting.md`](docs/29-troubleshooting.md); the runtime/feature table is [`docs/30-support-matrix.md`](docs/30-support-matrix.md), the plan is [`docs/31-roadmap.md`](docs/31-roadmap.md), telemetry is cataloged in [`docs/32-metrics-and-telemetry.md`](docs/32-metrics-and-telemetry.md), and rehearsed failure recovery is in [`docs/36-operations-runbook.md`](docs/36-operations-runbook.md), and decisions are indexed in [`docs/33-decision-log.md`](docs/33-decision-log.md); the one-page pass summary is [`docs/34-pass-summary.md`](docs/34-pass-summary.md); per-cluster capacity sizing is in [`docs/35-capacity-plan.md`](docs/35-capacity-plan.md). every HTTP operation, MCP tool, resource, and prompt is listed in [`docs/16-interface-reference.md`](docs/16-interface-reference.md).

---

## What it will do

- Deploy Laravel Rust, Laravel PHP, and Laravel Go apps from Git with zero downtime.
- Model applications as **environments** with compute, workers, queues, databases, caches, buckets, domains, and previews.
- Provision managed MySQL, Postgres, Valkey, S3-compatible storage, and Reverb WebSockets.
- Scale to zero when idle; autoscale on CPU, memory, and in-flight requests.
- Inject env vars and org secrets safely; stage config until deploy.
- Give every app custom domains and automatic TLS.
- Expose everything through a dashboard, CLI, JSON:API, and MCP server (stdio and remote Streamable HTTP).
- Treat external agents as first-class principals: scoped tokens with budgets and client pins, digest- and body-bound approvals that a human decides, MCP tool profiles, fleet usage attribution, and signed webhooks.
- Run on a single VPS with k3s, or on any Kubernetes cluster with Helm.

---

## Repository layout

```
apps/control-plane/     Laravel Rust app (HTTP, Inertia/React, jobs, workflows)
apps/cli/               Rust CLI (clap)
apps/mcp/               Rust MCP server (stdio + remote Streamable HTTP)
services/operator/      Rust Kubernetes operator (kube-rs) + CRDs
services/gateway/       Rust edge proxy (axum) + wake skeleton
services/wake-proxy/    Rust TCP proxy: idle database/cache sleep + wake on connect
services/resource-manager/  Rust DB/cache lifecycle + backups
crates/domain/          Dependency-free domain logic (state machine, env, autoscale)
packages/runtime-specs/ laravel-{rust,php,go}.yaml
packages/api/           OpenAPI spec
deploy/helm/            Kubernetes chart + CRDs
deploy/install/         k3s one-command installer
deploy/compose/         Local dependencies (Postgres, Valkey, Zot, BuildKit)
.agents/skills/         Laravel Rust skills (copied from Siren)
docs/                   Teardown, plan, ADRs, Siren contract
```

## Release notes

See [`docs/18-release-notes.md`](docs/18-release-notes.md) for the agent-first
fleet pass (loops 634-706): identity, approvals, usage, webhooks, discovery,
compatibility notes, and what is not included.

## Changelog

See [`CHANGELOG.md`](CHANGELOG.md) for the generated commit history and
[`docs/07-m1-cluster-validation.md`](docs/07-m1-cluster-validation.md) for the
per-loop verification record and [`docs/19-verification-index.md`](docs/19-verification-index.md)
for its index, and [`docs/20-testing-and-verification.md`](docs/20-testing-and-verification.md)
for the test layers and live harness.

## Status

- Domain crate: **78 passing tests** (`make test`).
- Gateway: **47 passing tests** (routes, Environment + Reverb CR mapping, wake registry, WebSocket upgrade detection + handshake, Pusher event fan-out, sticky endpoint selection, rate limiting, response caching with host/tag/URL purge, blocked path prefixes and request body limits, `www.`→apex canonical redirects). TLS termination is configuration, verified live.
- Wake proxy: **4 passing tests**; scales idle databases/caches to zero and wakes them on connect through a per-resource proxy.
- Control plane: compiles, clippy-clean, **426 tests** (slug, build plans, BuildKit args/digest, git build Jobs, deploy job, config staging and snapshots, doctor rules, hook rate limits, cache masking, webhook signatures, env validation, token scopes/expiry/budgets/rotation, approval digests and notifications, usage attribution and spikes, audit clients).
- Operator: compiles, clippy-clean, **31 tests**; reconciles `Environment`, `Reverb`, `Preview`, `Database`, `Cache`, `Queue`, and scheduler CronJobs.
- CLI: **6 passing tests**; `.stratus` repo defaults; real API calls for scoped auth/tokens, status, apps + notifications, envs, env clone, env vars/secrets, env status, previews + pruning/updates, logs, databases/caches/queues with updates, backup cleanup/cross-database restore, releases, deployments + retry, deployment comparison, rollback, restart, cancel, domains, filtered audit, audit webhook subscriptions, metrics, ship, delete, and deploy.
- MCP: **7 passing tests**; **291 tools** plus resources (applications, usage, usage environments/API/series/spikes, tokens, approvals, organizations) and prompts (deploy, preview, usage, approvals, token hygiene, fleet review).
- CRDs: `App`, `Environment`, `Release`, `Domain`, `Database`, `Cache`, `Queue`, `Preview`, `Reverb`.
- Helm chart: `helm lint` + `helm template` pass.
- M1 cluster validation on kind: Siren deploys, serves, broadcasts, and uses managed Postgres/Valkey/queues; previews, TLS, backups, roles, audit, autoscaling, canaries, and the dashboard are verified live. The generated Laravel Rust image carries `SERVER_HOST`/`SERVER_PORT` so it binds `0.0.0.0:8080`.

### Feature areas

- **Delivery** — zero-downtime rollouts with automatic rollback; staged configuration (variables, secrets, resources, commands, probes, sizing) applied by the deploy with an encrypted per-release snapshot (masked in the API/UI) and config-aware rollback; canaries with weighted traffic, automatic error-rate rollback, and opt-in auto-promote; deploy and post-deploy commands; one active deployment per environment (409) with abandoned-deployment recovery; deploy lock; deployment approvals (approve/reject, approver email); release history; deployment comparison in the dashboard; rollback/retry/cancel/restart; commit-pinned git-source builds in a Job with a shared BuildKit cache and optional per-application remote builder, commit-pinned deploy hooks, BuildKit, and prebuilt images; duplicate applications; live log streaming, retained log archives (hourly capture, daily retention), an S3 sink, and sink retention.
- **Environments** — create/update/clone (optionally copying secrets); scale-to-zero; CPU autoscaling; scheduled daily replica scaling; UTC awake windows; pause/resume; maintenance mode; CPU/memory sizing; health probes; env vars, secrets, and `.env` import/export; linked resources.
- **Canaries** — header/cookie and weighted traffic splits, promote, abort.
- **Previews** — pull-request previews from GitHub/GitLab/Bitbucket webhooks, optional PR comments with the preview URL, TTL cleanup, and per-application database branching with branch/shared status.
- **Data** — Postgres with point-in-time recovery, backups/verify/retention/clone, S3 uploads, read replicas with promotion, PgBouncer pooling, extra users, extension lists, live stats, table sizes, active queries with terminate, VACUUM/ANALYZE, slow-query rankings/reset, pod restarts, and idle sleep/wake; persistent Valkey caches with live stats, memory/key history, key browsing/value preview, bounded pattern delete, and flush; external database/cache attachments with provider presets (`aws-rds`, `aws-aurora`, `neon`, `planetscale`, `azure-flexible-server`, `gcp-cloud-sql`, `digitalocean`, `aws-elasticache`, `upstash`, `azure-redis`, `gcp-memorystore`, `digitalocean`) that validate URLs and default TLS; queue workers with depth, sampled history, backlog alerts, autoscaling, min/max bounds, pause/resume, backlog purge, and failed-job visibility/retry, including workers attached to an external SQS queue (`--backend sqs`, no provisioning; credentials stored in `<queue>-sqs`).
- **Storage** — attach S3-compatible buckets; browse objects with pagination, upload text or binary files, download, and delete.
- **API** — JSON:API at `/api` with a browsable reference at `/docs` and the raw document at `/docs/openapi.yaml`.
- **Traffic** — dynamic host routing from CRs with an allowlisted PostgreSQL parameter editor with change history, a filterable, paginated global route table (TLS/domain status, per-host certificate issue and removal) in the dashboard/API/CLI/MCP, per-domain TLS (local CA or cert-manager) with issuer/expiry status and DNS verification in the dashboard, Basic auth, rate limits (global gateway per-host/client ceiling with per-env tightening), gzip compression, response caching with per-host, per-tag, and per-URL purge (manual and on deploy), WebSocket/Reverb fan-out, and Prometheus metrics, including per-host request counts, 5xx counts, last-request times, wake latency, 24h traffic sparklines, wake history, CSV traffic export, threshold alerts with test sends, delivery history, and dedupe-window visibility and admin clearing in the route table.
- **Access** — users and dashboard sessions with "sign out everywhere"; organization, application, environment, and resource roles/grants; OIDC SSO (PKCE, provisioning, group→role); application/environment-scoped API tokens; email invitations with one-time links, resend, and mail delivery (log locally, Resend in production).
- **Security** — sensitive values masked by default with audited reveal; staged secrets and organization-wide secrets live in Kubernetes Secrets; release snapshots, CR env values, and staged Postgres settings are sealed with AES-256-GCM and rotatable via `maintenance:reseal-secrets`; `stratus doctor` flags spec secrets and one action promotes them.
- **Operations** — log drains to an external HTTP endpoint, deployment notifications to email/HMAC webhooks/Slack, usage metering, 30-day quotas, CSV export, daily-average/30-day forecasts, configurable-threshold webhook/email alerts, backup-failure alerts, and a daily usage digest (also triggerable from CLI/MCP); deployment webhook and email notifications with optional HMAC webhook signing, a test button and a filterable, paginated delivery log with signature-preserving stored-payload retry and CSV export; audit log with action/actor/subject/IP/date filters and CSV (client IP/user agent recorded), plus organization audit webhook subscriptions with per-action filters and HMAC-signed payloads; Kubernetes events; notification deliveries; backup drills; retained environment logs with capture/list/read/prune across API, CLI, and MCP; certificate renewal and expiry alerts; environment health alerts; preview and deployment-history cleanup with a combined dry-run retention preview; deployment recovery; a portable application export with credential redaction, application duplication, and a daily usage/audit CSV upload to an S3 bucket (`STRATUS_EXPORT_BUCKET`), plus per-organization usage exports to each organization's configured bucket, with the latest export history on the organization page.
- **Interfaces** — Inertia/React dashboard, JSON:API, Rust CLI, MCP server (291 tools, resources, prompts; stdio and remote HTTP), and an OpenAPI contract.
- **Agent fleet** — tokens record actor (`human`/`agent`), capability scopes (`read`/`deploy`/`manage`/`admin`), lifetime and per-minute budgets, client pins, and approval requirements; destructive calls need `X-Stratus-Confirm`, an approved action request (`X-Stratus-Approval`), or dry-run; approvals are bound to method/path/body, expire, are single-use, and only humans decide them (including via signed no-login links); API usage is attributed per token/client with shares, cost, daily series, spike alerts, CSV exports, and organization budget warnings; approval, budget, spike, and token-expiry events go to organization webhooks through a retrying delivery log with optional HMAC signing.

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
- **Resources:** CloudNativePG (Postgres), bundled MySQL (provisioning, stats, users, tuning, backups, Prometheus sidecar), Valkey, external S3-compatible storage, Reverb.
- **Clients:** Rust CLI, OpenAPI SDKs, Rust MCP server.
- **Agents:** Laravel Rust skills in `.agents/skills/` (copied from Siren).

---

## Roadmap at a glance

| Release | Theme | Outcome |
|---|---|---|
| **v0.1** | Walking skeleton | Deploy **Siren (Laravel Rust)** from GitHub to a k3s VPS with TLS, logs, Postgres+pgvector, Redis, Reverb, and a Rust CLI. |
| **v0.2** | Real environment | Workers, scheduler, Postgres/Valkey, env vars/secrets, health checks, rollback, previews. |
| **v0.3** | Second runtime | Laravel PHP (FPM/Octane), cost model, scaled exports, retention tiers. |
| **v0.4** | Third runtime | Laravel Go (Go 1.27+, single binary, Inertia/Vite, queues, scheduler, previews). Released 2026-12-22. |
| **v0.5** | External providers | External DB/cache provider presets, deploy warnings, certificate cleanup, build-cache PVC fix — release prepared 2026-12-23; tag/Release pending owner approval. |
| **v1.0** | Multi-target | Multi-cluster K8s, HA Postgres, SSO, importers, Terraform (external provider presets shipped). |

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
5. Data services: **bundle Postgres, MySQL (provisioning first), and Valkey; external object storage in v0.1** (recommended).

See [§19 of the plan](docs/01-open-source-plan.md#19-decisions-needed-before-coding) for the full list.

---

## Contributing

M0 is scaffolded; M1 is next (Siren on k3s). The most useful contribution right now is review: read the teardown and the plan, run `make test`, and tell us what is wrong, missing, or over-scoped.

When code contributions open:

- `make test` runs the dependency-free domain suite offline.
- `make dev` starts the control plane and operator against the local dev cluster (`make dev-stop` stops them).
- Siren lives in `tests/fixtures` as the reference app (sibling checkout, not a copy).
- Every feature ships with unit, integration, and (where possible) end-to-end tests.
- ADRs are required for irreversible architecture decisions.
- Use the skills in `.agents/skills/` and the installed Laravel Rust docs.
- Read [`CONTRIBUTING.md`](CONTRIBUTING.md) for the workflow and
  [`SECURITY.md`](SECURITY.md) before reporting a vulnerability. The project
  follows the [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md).

---

## License

Apache-2.0. See [`LICENSE`](LICENSE).

The core is complete open source: no open-core feature gates, no per-seat requirement, no vendor account required to self-host. A hosted control plane and commercial support may exist later, but they are optional conveniences, not the price of admission.
