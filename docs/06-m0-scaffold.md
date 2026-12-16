# M0 scaffold — what exists, what is stubbed

> M0 is the foundation, not a working platform. It proves the shape of the code
> and the contracts; M1 makes Siren run on k3s.

## What is implemented

### Domain (tested)

`crates/domain` is dependency-free and has **37 passing tests**:

- `deploy.rs` — deployment state machine, terminal states, webhook events.
- `orchestrator.rs` — executable deploy run with event-driven transitions and history.
- `env.rs` — precedence (custom > secret > injected), `${REF}` resolution,
  secret non-referenceability, literal `$`.
- `autoscale.rs` — CPU threshold, desired replicas, PHP-FPM estimate,
  requests-per-vCPU table, scale-up/scale-down steps.
- `build.rs` — deterministic Dockerfile/build plan for Laravel Rust.
- `build_job.rs` — git-source builds as Kubernetes Jobs (clone, generated
  Dockerfile ConfigMap, ephemeral rootless BuildKit, log/digest capture,
  cleanup).
- `preview.rs` — preview environment names and hostnames shared by the
  control plane and operator.

The gateway has **47 passing tests** for routing, CR-based routes (Environment + Reverb), wake, WebSocket upgrades, connection tracking, event fan-out, sticky endpoint selection, the handshake key, response caching, blocked path prefixes, and `www.`→apex redirects.

Run it:

```sh
make test
```

### Control plane (scaffolded)

`apps/control-plane` is a Laravel Rust app:

- `app.rs` — application configuration, routing, Inertia middleware, `/up`.
- models — `Organization`, `Application`, `Environment`, `Deployment`, `Domain`, `Preview`.
- handlers — dashboard + applications/environments/deployments (web + JSON).
- migrations — framework tables (cache/queue/session/workflow) + Stratus tables.
- actions/jobs/workflows/console — the deploy seams.
- `services/build.rs` — BuildKit backend behind a `BuildBackend` trait, with a fake.
- `services/build_job.rs` — in-cluster git build backend: Job manifest, naming,
  clone URLs, mode selection, and digest parsing.
- `services/snapshots.rs` — AES-256-GCM sealing for deployment snapshots, with
  legacy plaintext pass-through and previous-key fallback.
- `services/log_archive.rs` — incremental container-log capture into
  `log_archives`, with per-chunk truncation and retention pruning.
- `jobs/deploy.rs` — `DeployJob` traversal with a `DeploymentStore` and `DeployTarget`.
- Inertia pages — Dashboard, Applications/Show, Environments/Show, Deployments/Show.

It **compiles and is clippy-clean** (`cargo clippy -- -D warnings`). Twelve unit
tests cover slug generation, build plans, BuildKit arguments/digest parsing, retained-log truncation, and a
fake `buildctl` run, the git build Job manifest and naming, plus the deploy job;
the deploy state machine itself is tested in `crates/domain`.

All crates compile:

```sh
make check-light   # CLI, MCP, gateway
make check-heavy   # control plane + operator
```

### Data plane (scaffolded)

- `services/operator` — `kube-rs` controller with CRDs for `App`, `Environment`,
  `Release`, `Domain`, `Database`, `Cache`, `Queue`, `Preview`, `Reverb`;
  reconciles an `Environment` and `Reverb` into Deployment + Service, and
  `Database`/`Cache` into their managed resources.
- `services/gateway` — `axum` proxy with dynamic routes from `Environment` CRs
  and a wake registry.
- `services/wake-proxy` — TCP proxy that sleeps idle databases/caches and wakes them on connect.
- `services/resource-manager` — heartbeat loop; M2 adds DB/cache lifecycle.

### Clients (scaffolded)

- `apps/cli` — `clap` CLI: `status`, `apps`, `envs`, `env-create`, `env-update`,
  `env-delete`, `previews`, `preview-create`, `preview-delete`, `logs`,
  `databases`, `database-create`, `database-delete`, `database-backup`,
  `database-backups`, `database-restore`, `database-backup-delete`, `caches`, `cache-create`,
  `cache-delete`, `queues`, `queue-create`, `queue-delete`, `deploy`,
  `deployment`, `deployment-cancel`, `rollback`, `restart`, `domains`,
  `domain-add`, `domain-remove`, `app-update`, `app-delete`, `metrics`,
  `audit`, `resource-activity`, `org-activity`, `audit-subscriptions`,
  `audit-subscription-create`, `audit-subscription-redeliver`,
  `audit-subscription-update`, `audit-subscription-delete`,
  `audit-subscription-test`, `audit-subscription-dispatch`,
  `schedules-retention-preview`, `audit-subscription-deliveries`,
  `database-user-rotate`, `cache-auto-upsize`, `certificates-alerts`,
  `health-alerts`, `queues-alerts-states`, `releases`,
  `env-clone`, `auth`, `ship` (real API calls).
- `apps/mcp` — stdio MCP server: status, applications, environments, previews,
  deployments, logs, create/delete preview, deploy.

### Deploy (scaffolded)

- `deploy/helm/stratus` — chart + 9 CRDs + control plane/operator/gateway/
  Postgres (CNPG)/Valkey/Zot/BuildKit/ingress. The control-plane pod runs
  `migrate --force` in a `migrate` init container, so installs and
  `helm upgrade` rollouts apply migrations before the app starts.
- `deploy/install/k3s.sh` — one-command k3s install.
- `deploy/compose/docker-compose.yml` — local dependencies.

### Contracts

- `packages/runtime-specs/laravel-rust.yaml` — the only v0.1 runtime.
- `packages/api/openapi.yaml` — M0 API.
- `docs/05-dogfood-siren.md` — the M1 acceptance contract.

## What is deliberately stubbed

| Area | Stub | M1/M2 |
|---|---|---|
| Build service | Git repositories build in a per-deployment Job (clone + generated Dockerfile + ephemeral BuildKit) and deploy → Zot; GitHub tokens connect per organization (manual or OAuth App, loops 421/429) for repository picks and private clones; prebuilt images still deploy without a build; build Jobs share a BuildKit cache PVC (loop 426) and CycloneDX SBOMs are generated in CI (loop 504) plus attached with secret-scan reports to chart/provider releases (loop 770) | Remote builders, cosign signing |
| Operator | Reconciles Environment, Reverb, Database, Cache, Queue, Preview | App/build path, backups |
| Gateway | Host routing, CR routes, wake, HTTP + WebSocket proxy, response cache with per-host, per-tag, and per-URL purge, TLS termination, blocked path prefixes (458), request body limits (460) | WAF/cache rules |
| Identity | Password login, password reset, two-step email codes, OIDC SSO with PKCE/provisioning (loop 428), owner/admin/manager/developer/member/finance/restricted/viewer roles (loops 481/482), SCIM 2.0 user provisioning and role groups (loops 483/484), SAML 2.0 SP (Redirect/POST), IdP-initiated login, SP/IdP single logout, and replay protection (loops 485-490), named custom roles with explicit permission sets (loops 491/502), per-resource preview policies (loop 493), organization-scoped tokens (loop 494) | — |
| Secrets | Organization-wide secrets injected into every environment (lowest priority) and managed from the org page; sensitive variable values masked by default; reveal needs manage access and is audited; staged secrets live in the Kubernetes Secret (only key names in the database); the doctor flags spec secrets and one action promotes them into the Secret; release snapshots, sensitive CR env values, and staged Postgres settings are sealed at rest, with an idempotent rotation/reseal pass (loops 408/414/417/418); the key can be a mounted file or a Vault Transit ciphertext unwrapped at boot (loop 501) | Sealed box |
| Staged config | Variables, resources, commands, probes, and sizing wait for the next deploy; scaling and edge switches apply now; deploy applies image + config in one patch, discard available | Staged secrets/domain changes |
| Environment doctor | Spec-level blockers/warnings/info from the runtime rules, dashboard/CLI/MCP | App introspection (e.g. verifying `trust_proxies` in code) |
| Previews | GitHub/GitLab webhooks, preview environments with their own host, optional pull-request comments, TTL cleanup, per-application database branching | Per-resource cache/queue policies |
| Deploy hooks | Per-environment public webhook with rotate/revoke, rate limiting, optional commit pinning, CLI/MCP/dashboard | — |
| Deploy orchestrator | `DeployJob` drives an in-cluster git build Job, local BuildKit, or prebuilt images through the operator; deploys and hooks can pin a commit, git builds record the resolved commit, built images roll out, health-check, use the plan deploy command, snapshot the applied config so rollbacks restore it, and diff configuration between releases | — |
| Reverb provisioning | Operator reconciles a `Reverb` CR and the gateway routes it; the control plane creates `<env>-reverb` on enable, removes it on disable/destroy, sweeps orphans hourly, provisions clones with unique hosts, and rejects host conflicts, injects `PUSHER_*`, supports allowed origins, and is carried through export/import (ADR-0006) | Shared presence/Redis scaling |
| Auth/RBAC | Done: sessions, roles, grants, tokens | Multi-tenant SSO |
| Resources | Done: operator lifecycle, backups, PITR | More engines |
| Audit | Done: filterable audit log and CSV export behind `audit:read`, admin-only pruning | — |
| Observability | Done: metrics, live logs, retained log archives with a dashboard panel, search, NDJSON export, and an S3 sink, events, usage, email/HMAC/Slack notifications, log drains, OTLP tracing, Sentry error tracking | Sink lifecycle rules |
| CLI/MCP | Done: full API surface | More prompts |
| API docs | `/docs` reference rendered from the embedded OpenAPI, `/docs/openapi.yaml`, generated TypeScript client, generated Rust client with typed response models (loop 506) | — |

## Verify

```sh
make preflight    # check a cluster before installing Stratus
make dev          # start the local control plane/operator against the dev cluster
make dev-stop     # stop what `make dev` started
make doctor       # check the local cluster, process, URL, and disk state
make ci           # run the same checks as the CI workflow locally
make test         # 37 domain tests
make check-light  # CLI, MCP, gateway (gateway tests included)
make check-heavy  # control plane + operator
make yaml         # parse deploy/ + packages/ YAML
make sbom         # write and validate dist/sbom.cdx.json
make secret-scan  # scan tracked files for committed credentials
make chart-publish # package with SBOM/scan/manifest/bundle and push the chart
make chart-sign   # sign the published chart with cosign and verify it
make helm-lint    # if helm is installed
sh -n deploy/install/k3s.sh
```

## Next (post-M1)

Done: Siren is deployed on kind and serving; migrations, seed, incident fan-out,
worker, pgvector search, dynamic gateway routes, Reverb broadcasts, and automated
per-domain certificates pass. Remaining:

1. Shared Reverb presence state / Redis scaling (sticky routing works).
2. Full Siren git build once more disk is available (the Job path is proven
   with a tiny app; a cold Rust build needs ~12 GB).
3. A publicly trusted ACME issuer (the cert-manager bridge ships; dev uses a local CA ClusterIssuer).
4. Multi-node/HA validation (single-node kind today).
5. ~~Automatic canary analysis/rollback~~ (done: gateway per-canary counters, analysis on the canary card, and a minute task that aborts a regressing canary).
