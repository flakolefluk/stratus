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
- `preview.rs` — preview environment names and hostnames shared by the
  control plane and operator.

The gateway has **30 passing tests** for routing, CR-based routes (Environment + Reverb), wake, WebSocket upgrades, connection tracking, event fan-out, sticky endpoint selection, the handshake key, and response caching.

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
- `jobs/deploy.rs` — `DeployJob` traversal with a `DeploymentStore` and `DeployTarget`.
- Inertia pages — Dashboard, Applications/Show, Environments/Show, Deployments/Show.

It **compiles and is clippy-clean** (`cargo clippy -- -D warnings`). Twelve unit
tests cover slug generation, build plans, BuildKit arguments/digest parsing and a
fake `buildctl` run, plus the deploy job; the deploy state machine itself is
tested in `crates/domain`.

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
- `services/resource-manager` — heartbeat loop; M2 adds DB/cache lifecycle.

### Clients (scaffolded)

- `apps/cli` — `clap` CLI: `status`, `apps`, `envs`, `env-create`, `env-update`,
  `env-delete`, `previews`, `preview-create`, `preview-delete`, `logs`,
  `databases`, `database-create`, `database-delete`, `database-backup`,
  `database-backups`, `database-restore`, `database-backup-delete`, `caches`, `cache-create`,
  `cache-delete`, `queues`, `queue-create`, `queue-delete`, `deploy`,
  `deployment`, `deployment-cancel`, `rollback`, `restart`, `domains`,
  `domain-add`, `domain-remove`, `app-update`, `app-delete`, `metrics`,
  `audit`, `releases`, `env-clone`, `auth`, `ship` (real API calls).
- `apps/mcp` — stdio MCP server: status, applications, environments, previews,
  deployments, logs, create/delete preview, deploy.

### Deploy (scaffolded)

- `deploy/helm/stratus` — chart + 9 CRDs + control plane/operator/gateway/
  Postgres (CNPG)/Valkey/Zot/BuildKit/ingress.
- `deploy/install/k3s.sh` — one-command k3s install.
- `deploy/compose/docker-compose.yml` — local dependencies.

### Contracts

- `packages/runtime-specs/laravel-rust.yaml` — the only v0.1 runtime.
- `packages/api/openapi.yaml` — M0 API.
- `docs/05-dogfood-siren.md` — the M1 acceptance contract.

## What is deliberately stubbed

| Area | Stub | M1/M2 |
|---|---|---|
| Build service | BuildKit backend runs live from the deploy API (smoke context) | Full Siren build → Zot |
| Operator | Reconciles Environment, Reverb, Database, Cache, Queue, Preview | App/build path, backups |
| Gateway | Host routing, CR routes, wake, HTTP + WebSocket proxy, response cache, TLS termination | — |
| Deploy orchestrator | `DeployJob` is wired to a DB store + operator target for prebuilt images | BuildKit path trigger |
| Auth/RBAC | Not wired | Sessions, policies, tokens |
| Resources | CRDs only | CNPG/Valkey lifecycle, backups |
| Observability | None | Metrics/logs/usage |
| CLI/MCP | CLI and MCP call the control-plane API, including resources | `ship`, richer MCP schemas |

## Verify

```sh
make test         # 33 domain tests
make check-light  # CLI, MCP, gateway (gateway tests included)
make check-heavy  # control plane + operator
make yaml         # parse deploy/ + packages/ YAML
make helm-lint    # if helm is installed
sh -n deploy/install/k3s.sh
```

## Next (M1)

Done: Siren is deployed on kind and serving; migrations, seed, incident fan-out,
worker, pgvector search, dynamic gateway routes, and Reverb broadcasts pass. Remaining:

1. Shared Reverb presence state / Redis scaling.
2. Full Siren BuildKit build once more disk is available.
3. PITR (same- and cross-database restores now work).
4. Idle-based DB/cache scale-to-zero and pre-warming (manual pause/resume shipped).
5. Per-resource policies and dashboard user login (users, org roles, token binding, and org/app/member enforcement shipped).
6. Shared Reverb presence state across nodes (sticky routing works).
