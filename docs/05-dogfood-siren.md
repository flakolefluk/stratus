# Dogfood #1: deploying Siren (Laravel Rust)

> Siren is a Laravel Rust status-page / incident-communications app at `../laravel-rust`. It is a Phase 0 spike (31 tests, `laravel-rust 0.2.0` beta) whose remaining gate is **E7: cloud deploy + observe**. It is the ideal first real app for the platform: small enough to debug, demanding enough to force the right features early.

---

## 1. Why Siren is the right first dogfood

Siren exercises almost every hard part of the platform in one app:

| Siren behavior | Platform capability it forces |
|---|---|
| Public status page, mostly idle, 100x spike during incidents | Scale-to-zero + fast wake + edge/gateway cache |
| ETag + `Cache-Control` + 304 revalidation | Gateway must preserve conditional requests, not blindly cache |
| Postgres 17 + pgvector, HNSW search | Bundled Postgres must support extensions, not just vanilla PG |
| Redis queue, 10k fan-out, concurrency 4/8 | Queue service + worker autoscaling + visibility/retry |
| Durable workflows with sleeps and approvals | Workers must stay awake or be managed independently of web scale-to-zero |
| Reverb public + private channels, 1k subscribers | Managed Reverb, Pusher env injection, WebSocket passthrough |
| `./siren migrate --force` | Deploy commands on a one-off instance before traffic switch |
| `./siren queue:work --queue=notifications,default` | Background processes / worker clusters |
| `./siren schedule:work` (or cron) | Scheduler + wake-on-schedule |
| `/up` health endpoint | Startup/readiness/liveness probes |
| Rust release build, 62 MB binary, 2m09s | Rust runtime spec, Cargo cache, build node disk |
| Laravel Rust `0.2.0` beta | Version pinning and upgrade contract tests |
| Public page at `/siren`, console at `/app/...` | Multi-path routing and auth, no special platform work |

It also gives us a real user: closing Siren's E7 gate is the platform's first success metric.

---

## 2. Deployment contract

These are the exact values the platform must support. They become the `laravel-rust` runtime spec and the Siren E2E fixture.

### 2.1 Build

```bash
# in the repo root
npm ci
npm run build
cargo build --release
```

- Toolchain: Rust 1.99+ (Siren `rust-version = "1.99"`; Phase 0 used 1.100.1), Node 22/24/26.
- Output: `target/release/siren` (the package name).
- Frontend: Vite Plus (`vp build`) via `npm run build`; assets land in `public/build/`.
- Cache: `~/.cargo/registry`, `~/.cargo/git`, and `target/` must be BuildKit cache mounts. Phase 0 saw **5.8 GB** of shared cache; set a per-app cache quota and a GC job.
- Build isolation: rootless BuildKit, no socket, no host mounts, egress allowlist (crates.io, npm).
- Build timeout: 15 min default; cold Rust builds may exceed it. Allow a per-app override up to 30 min for Rust, or a dedicated build queue.

### 2.2 Runtime

```bash
./siren
```

- Workdir: `/workspace` (the directory containing `public/`, `resources/`, `storage/`).
- Listen: `SERVER_HOST=0.0.0.0`, `SERVER_PORT=8080` (or set `PORT=8080` and map it).
- Health: `GET /up` → 200.
- Graceful shutdown: `SIGTERM`; `SERVER_SHUTDOWN_TIMEOUT=20` by default; platform grace 30 s.
- Non-root user; read-only root where possible; writable `storage/` on an ephemeral volume.
- Binary is 62 MB; image should be slim (distroless/Debian slim + CA certs + tzdata).

### 2.3 Deploy command

```bash
./siren migrate --force
```

- Runs once per deploy, on a one-off instance built from the new image, before traffic switch.
- Must not run on every replica.
- If it fails, the deployment fails and the old release keeps serving.

### 2.4 Queue worker

```bash
./siren queue:work --queue=notifications,default
```

- Runs on a worker cluster or managed queue, **not** on the web replicas.
- **Must stay awake**: Siren's durable workflows use sleeps, leases, and waits. If the worker scales to zero mid-workflow, the workflow stalls until the next wake.
- v0.1: always-on worker cluster (1 replica) is acceptable. v0.2: managed queue with depth-based autoscaling, min 1 for `notifications`.
- Graceful shutdown: finish the current job, then exit; 90 s minimum.

### 2.5 Scheduler

```bash
./siren schedule:work
```

- Or the platform's cron equivalent if Laravel Rust exposes `schedule:list`.
- Must wake a sleeping environment, or run on the always-on worker cluster.
- Siren's workflows are queue-driven, so the scheduler is mostly housekeeping; still required for parity.

### 2.6 Environment

Minimum production env:

```ini
APP_ENV=production
APP_DEBUG=false
APP_KEY=base64:...            # generated per environment
APP_URL=https://siren.example.com
DATABASE_URL=postgres://...    # injected
REDIS_URL=rediss://...         # injected
QUEUE_CONNECTION=redis         # or database; managed queue later
CACHE_STORE=redis              # for multi-replica
SESSION_DRIVER=database        # or redis
BROADCAST_CONNECTION=reverb
REVERB_APP_ID=...              # injected
REVERB_APP_KEY=...
REVERB_APP_SECRET=...
REVERB_HOST=...
REVERB_PORT=443
REVERB_SCHEME=https
MAIL_MAILER=resend             # or smtp
RESEND_API_KEY=...             # secret
FILESYSTEM_DISK=local          # Siren does not rely on uploads; move to S3 if it does
SEARCH_ENGINE=database         # pgvector
```

Platform-injected vars: `DATABASE_URL`, `REDIS_URL`, `REVERB_*`, `APP_URL`, `APP_KEY` (if absent). Custom overrides win.

### 2.7 Postgres + pgvector

- Engine: Postgres 17.
- Extension: `vector` (pgvector), plus HNSW index support.
- CloudNativePG: use an image with pgvector, or an extension image; verify `CREATE EXTENSION vector` works before marking the cluster ready.
- This is a hard requirement for Siren's `search` feature. Vanilla Postgres is not enough.
- Connection pool: PgBouncer for web + workers; Siren's workers hold connections, so size accordingly.

### 2.8 Redis / Valkey

- Siren's Phase 0 used Redis 7; Valkey is protocol-compatible.
- Queue + cache + sessions can share one instance for v0.1, with separate logical DBs (`REDIS_DB`, `REDIS_CACHE_DB`).
- If Siren uses the `sqs` feature, that's an optional adapter later; v0.1 uses `redis`.
- Max message size and eviction policy: `noeviction` or `allkeys-lru`; jobs must not be evicted. Use a dedicated queue DB/instance for production.

### 2.9 Reverb

- Siren currently runs Reverb locally; production is "Laravel Cloud's managed Reverb."
- The platform must provide a Reverb cluster and inject `REVERB_*` + `VITE_REVERB_*`.
- WebSocket passthrough at the gateway; sticky sessions are not required for Reverb's Pusher protocol, but the gateway must support long-lived connections and `Upgrade`.
- Allowed origins: the app's domains.
- Capacity: Siren tested 1,000 concurrent subscribers; size the Reverb tier accordingly.

### 2.10 Proxy / trusted proxies

Laravel Rust needs to trust the platform proxy for correct `request.ip()` and HTTPS URL generation:

```rust
// src/app.rs
.with_middleware(|middleware, _| {
    middleware.trust_proxies(["10.0.0.0/8"]);
})
```

This is an **L2 change** (one line). Options:

1. Document it as a requirement for Laravel Rust behind the gateway.
2. Have the platform set `APP_URL` to the HTTPS URL and forward `X-Forwarded-*`; this fixes generated URLs but not `request.ip()`.
3. Provide a build-time patch? No — never mutate user code.

Recommendation: document the one-liner in the Laravel Rust deploy guide and detect it in `stratus doctor`.

### 2.11 Gateway cache and ETag

- Siren's public page sends `ETag` + `Cache-Control` and expects 304 revalidation.
- The gateway must:
  - preserve `ETag` and `Last-Modified`;
  - forward `If-None-Match` / `If-Modified-Since`;
  - return 304 without a body when appropriate;
  - not cache authenticated `/app/*` or `/api/*` responses;
  - respect `Set-Cookie` (no cache) and `Authorization`.
- Edge cache TTL defaults are fine for static assets; the public status page's `Cache-Control` wins.

### 2.12 Filesystem

- `FILESYSTEM_DISK=local` is fine for Siren's spike (no user uploads).
- If Siren later stores assets, switch to S3-compatible storage; `storage/` is ephemeral and per-replica.
- `storage/logs` is writable; logs are also captured from stdout/stderr (`LOG_CHANNEL=stderr`).

---

## 3. What this changes in the plan

### 3.1 v0.1 runtime scope: Laravel Rust only

**Decided:** v0.1 supports Laravel Rust applications only. No PHP, Node, Python, Ruby, or Go runtime in v0.1. Siren is the first tenant and the acceptance target. The runtime spec is `packages/runtime-specs/laravel-rust.yaml`.

Revised v0.1 acceptance:

> Deploy Siren (Laravel Rust) to a k3s VPS. It gets TLS, logs, env injection, migrations, a worker, Reverb, Postgres+pgvector, and zero-downtime redeploy.

This is a stronger, more honest walking skeleton: one runtime, one real app, every hard service exercised.

### 3.2 Postgres service: extension support is table stakes

The Postgres resource must support extensions (at least `vector`). Add to the Postgres service acceptance tests:

- `CREATE EXTENSION vector` succeeds.
- HNSW index creation works.
- PgBouncer handles web + worker connections.
- Backup/restore preserves extensions.

### 3.3 Queue service: durable workflows need always-on workers

Scale-to-zero applies to **web**, not to workflow workers. The queue service must support:

- `min_workers >= 1` for queues with long-running/durable work.
- Graceful shutdown that finishes the current job.
- Visibility timeout extension (Siren's workflows can sleep).
- A "keep awake" flag per queue.

This is a product requirement, not an optimization.

### 3.4 Build service: Rust cache and timeouts

- Cargo cache mounts + quota + GC.
- Per-runtime build timeout override (Rust cold builds).
- Build node disk monitoring (5.8 GB cache is normal).
- Optional remote cache (sccache) later.

### 3.5 Gateway: conditional requests and WebSockets

- ETag/304 passthrough is an acceptance test.
- WebSocket `Upgrade` passthrough for Reverb.
- No caching of `/app/*` or `/api/*`.

### 3.6 Doctor rules for Laravel Rust

`stratus doctor` detects (implemented, loop 372):

- `Cargo.toml` + `laravel-rust` dependency → Rust runtime.
- Missing `trust_proxies` when behind the gateway (warning, L2).
- `SERVER_HOST` not `0.0.0.0` in production (warning).
- `APP_DEBUG=true` (blocker).
- `QUEUE_CONNECTION=database` with multiple replicas (warning: use Redis).
- `FILESYSTEM_DISK=local` with uploads (warning: ephemeral).
- `BROADCAST_CONNECTION=log` when Reverb is attached (warning).
- `SEARCH_ENGINE=database` without pgvector (blocker for Siren).
- Missing `APP_KEY` (platform generates).
- Cargo cache size estimate (info).

---

## 4. Siren E2E acceptance scenario

This becomes the platform's flagship end-to-end test.

1. Connect `../laravel-rust` to a k3s target.
2. Create app + `production` environment; attach Postgres (pgvector) + Valkey + Reverb.
3. Set env: `APP_ENV=production`, `APP_DEBUG=false`, `QUEUE_CONNECTION=redis`, `BROADCAST_CONNECTION=reverb`, `SEARCH_ENGINE=database`.
4. Deploy: build Rust + assets, run `./siren migrate --force`, start web + worker.
5. Verify:
   - `GET /up` → 200.
   - `GET /siren` → 200, ETag present, `If-None-Match` → 304.
   - `GET /api/version` → 200.
   - Login + `/app/incidents/{id}` scoped by tenant.
   - Declare an incident; subscriber fan-out jobs process; deliveries row count matches.
   - Reverb: public + private channel receives `IncidentUpdated`.
   - pgvector: keyword/semantic/hybrid search returns results.
6. Redeploy a no-op commit: zero dropped requests.
7. Enable scale-to-zero on web; idle; first request wakes in ≤3 s (publish actual).
8. Keep the worker awake; confirm workflows continue while web sleeps.
9. Preview env for a PR; destroy on merge.
10. Roll back to the previous release; verify migrations/env snapshot behavior
    (deployments now snapshot config and rollback restores it; loop 375).

If this passes, the platform can credibly claim "Laravel Cloud's DX, on your own cloud" for Laravel Rust — and the same contract can extend to other runtimes later.

---

## 5. Work breakdown for Siren support

| Task | Effort |
|---|---|
| `laravel-rust` runtime spec + base image (Rust 1.99+, Node, cargo cache) | 1 wk |
| BuildKit Cargo cache + quota + GC | 0.5 wk |
| Postgres pgvector (CNPG image/extension) | 0.5 wk |
| Queue worker cluster + keep-awake flag + graceful shutdown | 1 wk |
| Reverb resource + env injection + gateway WebSocket | 1 wk |
| Laravel Rust deploy/doctor docs + `trust_proxies` detection | 0.5 wk |
| Siren fixture + E2E suite | 1 wk |
| **Total** | **~5.5 wks** |

This is the cost of making Siren the first dogfood. It is also the cost of proving the polyglot story early, which de-risks the whole plan.

---

## 6. Open questions

1. **Is Siren the first dogfood app, or just a later supported framework?** Recommendation: first dogfood, v0.1 acceptance.
2. **Does Siren need SQS parity?** Phase 0 used database/Redis queues; SQS is a Cloud gate. Recommendation: Redis first, SQS adapter later.
3. **Does Siren need Inertia SSR?** Phase 0 has `INERTIA_SSR=false`. Recommendation: defer.
4. **Does Siren need object storage?** Not for the spike. Recommendation: external S3 adapter, no uploads yet.
5. **Where does Siren run?** A k3s VPS is enough for the pilot; the same chart scales to EKS later.

---

## Where the contract stands (loop 469)

Every contract item above is exercised live on the local kind cluster: GitHub /
GitLab / Bitbucket source + webhooks, previews with database branching, staged
secrets and sealed at-rest values, managed Postgres/Valkey/queues, Reverb,
scale-to-zero wake, scheduler runs, backups/PITR, audit with client IP, SSO,
and the provider importers. The remaining blockers for the same experience on a
real VPS are install/publishing (signed multi-arch images, Helm OCI), public
ACME/DNS, SAML, and multi-node HA validation.
