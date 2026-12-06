# Laravel Cloud — Complete Teardown

> Snapshot: December 2026. Based on Laravel Cloud docs (`cloud.laravel.com/docs`), the Laravel engineering blog post on Cloud's architecture, and the public pricing page. Links in [Source map](#source-map).
>
> Purpose: extract the product model, the implicit contracts, and the hard parts so we can build a credible open-source equivalent without guessing.

---

## 0. TL;DR

1. **Laravel Cloud is a multi-tenant PaaS**, not a hosting panel. The unit of work is an *environment*, not a server or a container.
2. **Hierarchy:** Organization → Application → Environment → Instances (App, Worker, Managed Queue, WebSocket) + attached Resources (DB, cache, bucket, Reverb app, email).
3. **Deploy = build an image from your repo + your build commands, run deploy commands, roll out with health checks, switch traffic, then run post-deploy commands.** Zero downtime is the default contract.
4. **Compute is Kubernetes on EKS**, but customers never see Kubernetes. A Go operator reconciles desired state from an internal API; a `cloud-init` process bootstraps containers and supervises customer background processes.
5. **Scale to zero is the signature feature**: cold start under 500 ms on new Flex sizes, with compute + DB + cache sleeping and waking together.
6. **The environment is the configuration boundary**: env vars, build/deploy commands, domains, resources, health checks, autoscaling. Changes are *staged* until you deploy.
7. **Managed resources are first-party and opinionated**: Laravel MySQL (Flex/Pro, scale-to-zero), Serverless Postgres (Neon, autoscaling, PITR, pgbouncer), Valkey (Redis-compatible), R2-backed object storage, Reverb WebSockets, managed SQS-style queues.
8. **The edge is Cloudflare**: Tunnel origin, DDoS/WAF, static asset cache, rate limiting, path blocking, security headers. Compute is private; only the edge is public.
9. **The product surface is large but the primitives are few**: git source, build commands, start command, env, port, health checks, replicas, resources, domains.
10. **The moat is not Kubernetes.** It is the Laravel-specific ergonomics: framework detection, `.env` semantics, Octane, Horizon/queues, scheduler introspection, preview environments, and a very tight deploy loop.

---

## 1. Product model

### 1.1 Hierarchy

```
Organization
├── members, roles, billing, secrets, API tokens, source control connections
├── Applications            (one region, one repo, one root directory)
│   └── Environments        (branch, settings, compute, resources, domains)
│       ├── App cluster     (HTTP, scale-to-zero, scheduler, bg processes)
│       ├── Worker clusters (optional, no HTTP)
│       ├── Managed queues  (optional, isolated workers)
│       ├── Attached resources (DB, cache, bucket, Reverb, email)
│       ├── Domains         (platform + custom, TLS)
│       └── Deployments     (build → deploy → live → post-deploy)
└── Resources               (DB clusters, caches, buckets, WebSocket clusters)
```

Key rules:

- An **application** is pinned to **one region** at creation and cannot be moved without a migration.
- An application cannot be transferred between organizations.
- Deleting an application deletes its environments but **not** shared resources.
- Environments attach to a **database**, not a database cluster. A cluster can hold many databases ("schemas").
- Resources must be in the **same region** as the environment that attaches them.
- An environment has **one** app cluster but may have many worker clusters and managed queues, bounded by plan.

### 1.2 Lifecycle

```
create app → create env → connect git → configure build/start → attach resources
→ set env vars → deploy → verify health → attach domain → iterate
```

Every setting change is staged. The deploy is the commit point. This is the core UX invariant: **the running environment always corresponds to a deployment**, and a deployment captures code + config + resources at that moment.

### 1.3 Plans (commercial packaging)

| | Starter | Growth | Business | Enterprise |
|---|---|---|---|---|
| Price | $5/mo + usage | $20/mo + usage | $200/mo + usage | Custom |
| Usage credit | $5/mo | $5/mo | $5/mo | Custom |
| Autoscaling | 1x (none) | 1–10x | Unlimited | Custom |
| App/DB/cache sizes | Flex | Flex + Pro | Flex + Pro | Custom |
| Managed queues / env | 1 | 10 | 50 | 50 |
| Queue workers / queue | 3 | 100 | 500 | 1,000 |
| Preview automations | 1 per org | Unlimited | Unlimited | Unlimited |
| Custom domains / org | 10 | 50 | 250 | Custom |
| Log/metrics retention | 1 day | 7 days | 30 days | Custom |
| RBAC | Admin, Developer | Team roles | Custom + scoped | Custom + scoped |
| SSO | — | — | SAML | SAML |
| WAF | — | Basic | Advanced | Custom |
| Postgres max CU | 1 | 4 | 10 | Custom |

---

## 2. Feature surface

| Domain | Capabilities |
|---|---|
| **Source** | GitHub (App), GitLab, Bitbucket; starter kits; monorepo root directory; read-only per-deploy tokens; push-to-deploy; deploy hooks; manual deploy |
| **Build** | Custom build commands; 15 min timeout; dynamic env vars; base images per runtime; build add-ons (FFmpeg, Chromium, LibreOffice, etc.); private Composer auth |
| **Deploy** | Custom deploy commands (15 min); post-deploy commands (on a short-lived instance, no rollback); zero-downtime; release history; rollback |
| **Compute** | App cluster, worker clusters, Flex/Pro sizes, fixed/custom/unlimited autoscaling, scheduled autoscaling, scale-to-zero, manual wake interval, background processes |
| **Runtime** | PHP/Laravel/Symfony, Node/Bun/Deno (Next, Nuxt, TanStack, Express, Hono, NestJS), Go, Python (Django, FastAPI, Flask), Ruby/Rails, Rust (Laravel Rust, axum, Actix, Rocket, warp) |
| **Config** | Env vars with `${REF}` resolution, injected resource vars, precedence rules, staged changes, per-runtime delivery (`.env` vs process env) |
| **Secrets** | Org-level, encrypted client-side (libsodium sealed box), linked to envs (max 30), write-once/read-never, masked in logs |
| **Database** | Laravel MySQL (Flex/Pro, scale-to-zero, auto-upsize, backups, users, public endpoint, credential rotation), Serverless Postgres (Neon, CU autoscaling, pgbouncer, PITR), RDS/ElastiCache (Private Cloud) |
| **Cache** | Valkey, 250 MB–large, 10k connections, eviction policies, scale-to-zero with snapshot/restore, auto-upsize |
| **Storage** | S3-compatible buckets on R2, public/private, jurisdiction + location hint, CORS automation, access keys, disk names, default disk |
| **Queues** | Managed standard + FIFO queues, Flex/Pro workers, autoscaling by depth, failed-job dashboard, retry/delete, pause/purge, scheduled autoscaling, at-least-once delivery |
| **WebSockets** | Reverb clusters, Pusher protocol, connection tiers, multiple apps per cluster, allowed origins, metrics |
| **Scheduled tasks** | Framework scheduler toggle (Laravel/Rust/Go/Symfony) or dashboard commands for other stacks; UTC cron; 30 min cap; wakes sleeping envs; failure alerts |
| **Networking** | Platform domain, custom domains, wildcard, www redirect, ACME/DCV, verification states, health checks, edge cache, purge on deploy, security headers, WAF, bot categories, rate limiting, path blocking, under-attack mode |
| **Observability** | CPU/memory/replica metrics, traffic metrics, request analytics, queue metrics, DB/cache/WebSocket/bucket metrics, logs (app/access/scheduled), log drains, Issues (error tracking, beta), notifications (email/Slack) |
| **Identity** | Orgs, invitations, Admin/Manager/Developer/Finance/Viewer/Restricted, custom roles, app/env scoping, SAML SSO, 2FA, API tokens with permissions + resource scoping |
| **DX** | Dashboard + infrastructure canvas, console (15 min idle), one-off commands, `cloud` CLI, JSON:API, OpenAPI, MCP server, deployment webhooks, `tinker` |
| **Enterprise** | Private Cloud (dedicated AWS account/VPC/EKS), private networking, static egress IPs, dedicated edge, IAM roles, RDS/ElastiCache, self-hosted GitLab, SOC 2 Type II, HIPAA |

---

## 3. Build & deploy pipeline

This is the heart of the product. The exact order matters.

```
trigger (push | deploy hook | manual | CLI | API | preview event)
  │
  ├─ resolve commit (branch head, or commit_hash query param)
  ├─ create Deployment record (queued if resources are still provisioning)
  ├─ clone repo with short-lived, read-only token (if enabled)
  ├─ BUILD
  │   ├─ select base image for runtime + version
  │   ├─ install build add-ons into the image
  │   ├─ write env to .env (PHP/Symfony) or export vars
  │   ├─ run build commands            [15 min timeout]
  │   └─ produce + push image          [ECR / registry]
  ├─ DEPLOY
  │   ├─ run deploy commands on new image [15 min timeout, ephemeral FS]
  │   ├─ start new release replicas
  │   ├─ startup check → readiness check → (optional) liveness window
  │   ├─ switch traffic (only if checks pass)
  │   └─ gracefully terminate old release (SIGTERM, 30 s default)
  ├─ POST-DEPLOY
  │   ├─ run once on a separate short-lived instance
  │   ├─ failure does NOT roll back; emits `deployment.post_deploy_failed`
  │   └─ new deployment cancels a still-running post-deploy
  └─ WEBHOOKS: deployment.live | succeeded | failed | post_deploy_failed
```

Failure semantics:

- Build failure → deployment fails, previous release keeps serving.
- Deploy command failure → deployment fails, previous release keeps serving.
- Health check failure → deployment fails, previous release keeps serving.
- Post-deploy failure → deployment is already live; marked failed; no rollback.
- Deployment succeeds as soon as traffic switches; post-deploy is a separate phase.

Deploy triggers:

- **Push to deploy** (default on).
- **Deploy hook**: `POST <hook>?commit_hash=...`; CI sends it; Cloud still builds.
- **Manual**: dashboard button, CLI, API.
- **Preview automation**: PR opened/reopened against target branch (not forks).
- Queued deployments when an environment's resources are still provisioning.

Build environment details:

- Build and deploy run on a *build* instance, not the customer's runtime replicas.
- The filesystem is ephemeral; only the image persists.
- Build commands can read env vars directly, but child scripts need `export`.
- PHP builds get a `.env`; other runtimes get process env only.
- Build timeout 15 min, deploy timeout 15 min.

Image/runtime details:

- App runs from `/workspace` (legacy `/var/www/html` symlink).
- PHP web server listens on `8080` (Nginx → PHP-FPM, or FrankenPHP/Caddy for Octane).
- Non-PHP apps listen on `PORT` (`3000` default) and must bind `::` (IPv6).
- Each replica has its own ephemeral disk: **512 MB per 1 GB RAM**.
- No persistent local disk; use object storage, DB, or cache.

---

## 4. Compute

### 4.1 Cluster types

| Cluster | Serves HTTP | Scale to zero | Runs scheduler | Background processes | Notes |
|---|---|---|---|---|---|
| App | Yes | Yes (Flex) | Yes | Yes | Primary compute; replicas behind load balancer |
| Worker | No | Optional (follow app or stay awake) | Yes | Yes | Same repo/runtime/env/resources as app; independent size |
| Managed queue | No | Yes (Flex) | No | Queue worker only | Isolated per queue; own memory + autoscaling |
| WebSocket | N/A | No | No | Reverb | Connection-tier pricing |

Important: a background process configured to run *N* times runs on **every replica**. A 5-replica cluster with 10 processes = 50 processes.

### 4.2 Sizes

- **Flex**: lightweight, cost-efficient, scale-to-zero, wake < 500 ms (new sizes).
- **Pro**: larger, always-on, sustained/heavy workloads.
- CPU/RAM sizes vary by region. Billing per second, capped at 28 days (2,419,200 s) per replica per billing period.
- Disk is proportional to RAM (512 MB per GB).

### 4.3 Autoscaling

Three strategies: **None**, **Custom** (min/max), **Unlimited** (plan-gated).

Signals:

1. **CPU** (default threshold 60% of *usable* vCPUs).
2. **Memory** (customer threshold).
3. **HTTP in-flight requests** (App clusters only).

CPU threshold adjustment for single-process runtimes:

```
cpu_threshold = round(60 × usable_vcpus / instance_vcpus)
```

Examples of usable vCPUs:

- Node/Bun: 1 (Deno: one per `DENO_JOBS`, or all vCPUs if unset).
- Rails: one per `WEB_CONCURRENCY`, or 1 if unset.
- PHP, Go, Rust, Python: all vCPUs (with framework caveats).

HTTP autoscaling:

```
desired_replicas = ceil(peak_in_flight_requests_last_minute / requests_per_replica)
```

Capacity per replica:

- **PHP-FPM / memory estimate**: `workers = floor(memory_mb / 30)`, `requests_per_replica = floor(workers × 0.7)`.
- **Octane**: one request per worker; default workers = ⅓ of PHP-FPM worker count; override `LARAVEL_CLOUD_OCTANE_WORKERS`.
- **Gunicorn**: `WEB_CONCURRENCY × GUNICORN_THREADS`.
- **Puma**: `WEB_CONCURRENCY × RAILS_MAX_THREADS` (defaults 1 × 3).
- **Event-loop runtimes** (load-tested requests per vCPU): Laravel Rust 373, Laravel Go 348, Go 348, Rust 374, FastAPI 145, Node 181, Bun 348, Deno 275. Node uses 1 vCPU; others use all.

Scale-up: up to 10 replicas or 3× current per 15 s, whichever is larger.
Scale-down: wait 5 min, then remove one replica per minute.
Disable HTTP autoscaling with `HTTP_AUTOSCALING_DISABLED=true` (useful for SSE/long polling).

Scheduled autoscaling (Business+): one-time or recurring overrides (daily, weekday, weekend, weekly), each with timezone, changing min/max/CPU/memory. Most specific wins; one-time beats recurring; day-of-week beats weekday/weekend beats daily. Applied within ~1 min.

### 4.4 Scale to zero

- Trigger: no inbound request to the app on port 8080 for `sleep_timeout`.
- App + Flex DB + Flex cache sleep together; storage stays mounted.
- Wake: < 500 ms for current Flex; legacy 5–20 s.
- Gateway answers health checks while asleep; does not restart sleeping instances.
- **Scheduled tasks wake the app** (Laravel/Rust/Go; Symfony does not).
- **Queued jobs do not wake the app.** Use managed queues or an always-awake worker cluster.
- Manual wake interval can keep an env periodically awake.
- Worker cluster can follow app sleep or stay awake.
- If a job is still running when the sleep timeout hits, it is interrupted.
- Do not schedule tasks more frequently than the sleep timeout, or the env never sleeps.
- Laravel scheduler wake times come from `php artisan schedule:list` captured **at deploy time**.

### 4.5 Health checks

Three probes, each `path`, `port`, `delay`, `interval`, `timeout`, `tries`.

Defaults:

| Probe | Default | Delay | Interval | Timeout | Tries |
|---|---|---|---|---|---|
| Startup | PHP: platform web server responds; others: TCP to app `PORT` | 0 s | 1 s | 5 s | 15 |
| Readiness | platform web server responds | 0 s | 30 s | 5 s | 3 |
| Liveness | TCP to platform web server | 0 s | 10 s | 5 s | 4 |

Rules:

- `2xx`/`3xx` pass.
- Startup `delay + interval × tries ≤ 600 s`.
- Readiness failure after start → deployment fails after 3 min (or the check window).
- Liveness adds one full window before traffic; ≤ 295 s; default adds ~50 s per deploy.
- Health check changes apply on next deployment.
- Liveness must not depend on DB/cache (restart loops).
- Framework detection pre-fills `/up` for Laravel 11+, Rails 7.1+, Laravel Rust/Go.

### 4.6 Maintenance mode

- Laravel `file` driver doesn't persist across deploys/replicas.
- Set `APP_MAINTENANCE_DRIVER=cache`, `APP_MAINTENANCE_STORE=database` (or Valkey).

---

## 5. Runtimes

| Runtime | Versions | Detection | Build | Start |
|---|---|---|---|---|
| PHP | 8.2, 8.3, 8.4, 8.5 | `composer.json` / framework | custom | Nginx + PHP-FPM; Octane = FrankenPHP/Caddy |
| Node | 22, 24, 26 | `package-lock.json` | custom | `next start`, `node`, etc. on `$PORT` |
| Bun | 1.3, 1.4 | `bun.lock`, `bun.lockb`, `bunfig.toml` | custom | on `$PORT` |
| Deno | 2.9 | `deno.json`, `deno.lock` | custom | on `$PORT` |
| Go | 1.25, 1.26, 1.27 | `go.mod`; Laravel Go if `go.laravel.com` | `go build` | compiled binary |
| Python | 3.10–3.14 | `pyproject.toml`, `requirements.txt`, `Pipfile`, `setup.py` | pip/uv/poetry/pipenv | gunicorn/uvicorn on `$PORT` |
| Ruby | 3.3, 3.4, 4.0 | `Gemfile`; Rails detection | bundler + assets | puma on `$PORT`, bind `::` |
| Rust | stable (or `rust-toolchain.toml`) | `Cargo.toml` | `cargo build --release` | binary from `/var/www/bin` |

Base images:

- Debian-based, multi-arch, with git/curl/certs, archives, Nginx, Postgres client (and MySQL/MSSQL for PHP).
- PHP images: Composer, Node/npm/Yarn, ImageMagick 7 (source), Ghostscript, Poppler, many extensions.
- Node image: npm/Yarn/pnpm, native build tools.
- Bun/Deno: include Node + other runtimes, `vercel`, `create-hono`, `create-elysia`.
- Python: uv/Poetry/Pipenv installed on demand; DB headers.
- Ruby: libvips, jemalloc, Spinel, Bun/Deno, Corepack.
- Rust: rustup, Clippy, rustfmt, cmake, TLS/DB headers.
- Static sites: build in language image, serve from Nginx (Node base), only web root carries over.

Build add-ons by plan: ImageMagick/GnuPG (Starter); Puppeteer/FFmpeg/wkhtmltopdf/LibreOffice/MuPDF/qpdf/c2patool/Valkey Glide (Growth); Datadog/Kafka/Oracle (Business); ClamAV (Enterprise).

---

## 6. Configuration & secrets

### 6.1 Delivery per runtime

| Runtime | How vars arrive |
|---|---|
| Laravel, Symfony | written to `.env` in app root before start; framework loader resolves `${REF}` |
| JS, Go, Python, Ruby, Rust | set on the process env; `${REF}` resolved by Cloud before injection; no `.env` at runtime |

During builds: PHP/Symfony get `.env`; others get exported process vars.

### 6.2 Reference resolution

- `${NAME}` or `$NAME` (uppercase) resolves.
- Only injected vars and custom vars **defined above** resolve; everything else → empty string.
- Secrets cannot be referenced.
- Literal `$` needs single quotes in the dashboard; API/CLI values are literal unless `${...}`.
- Name charset: `A-Z`, digits, `_`.

### 6.3 Precedence

```
custom env var  >  linked secret  >  Cloud-injected resource var
```

Custom vars override injected ones (e.g., override `DB_HOST`).
Secrets merge into the generated env at deploy time.

### 6.4 Secrets manager

- Org-level key/value + notes.
- Values encrypted **client-side** with the org public key (libsodium sealed box), base64.
- Server stores ciphertext; decrypts only to validate and at deploy.
- Write-once/read-never in UI.
- Max 30 linked secrets per env; keys 255 chars; values 7,500; notes 500.
- Keys need not be unique across org, but an env cannot link two secrets with the same key.
- Masked in deployment logs.
- Each deployment keeps the secret values it was deployed with; rollback uses old values.

### 6.5 Staged changes

Any config change (var, resource, domain, compute) marks the env as having pending changes. Deploy applies them atomically. This is both a UX feature and a consistency guarantee.

---

## 7. Managed resources

### 7.1 Laravel MySQL

- MySQL 8.x; Flex/Pro; storage 5–1,000 GB; same region as env.
- Cluster → many databases; env attaches to one database (`DB_DATABASE`).
- Compute resize restarts (under a minute); storage only grows, once per 6 h.
- Auto-upsize at 90% used: +50% rounded to 5 GB, max size configurable, at most once per 6 h.
- Backups: daily automatic (retention 1–30 days; presets Dev 1 / Prod 7 / Scale 14); manual snapshots; restore **to a new cluster**; 3-hour window 3–6 AM EDT.
- Backup storage billed separately at storage rate.
- Connection limit ≈ `RAM_MB / 10` (512 MB → 51 … 32 GB → 3,264); proxy multiplexes reads up to 10k, writes count.
- Users: read-only / read-write, optional DB scoping; generated password shown once; default user cannot be edited; rotation is staged (rotate → redeploy → finalize).
- Public endpoint optional; TLS via public CA (Let's Encrypt); app uses `/etc/ssl/certs/ca-certificates.crt`.
- Binary logs: ~8 days retention, emergency cleanup at 90% disk; storage figure includes binlogs.
- Maintenance window (30 min, UTC) for critical patches; brief unavailability.

### 7.2 Serverless Postgres (Neon)

- Postgres 17, 18, 19.
- Compute units: .25 (1 GB), .5 (2 GB), 1 (4 GB), 2 (8 GB), 4 (16 GB), 8 (32 GB), 10 (40 GB), 16 (64 GB).
- Autoscale range; max at most 8 CU above min.
- Scale to zero after 60 s–7 days; wake in a few hundred ms; any open connection keeps it awake.
- pgbouncer pooler: `-pooler` in first host segment; up to 10k connections.
- PITR 0–30 days; presets 1/7/14; history billed as storage.
- Up to 500 databases per cluster.
- Storage autoscales; no size config.

### 7.3 Laravel Valkey

- Redis-compatible; 250 MB+; 10k connections.
- Eviction policies: `allkeys-lru` default, plus LFU/random/volatile variants/noeviction.
- Flex scale-to-zero: snapshot to disk before sleep, restore on wake.
- Auto-upsize on command/message limits, no downtime.
- TLS + SNI required.
- Max message size enforced by force-closing the connection (protocol violation).
- Injects `REDIS_HOST/PORT/PASSWORD` for PHP, `REDIS_URL` (`rediss://`) for others.

### 7.4 Object storage (R2)

- S3-compatible; bucket-level public/private; no per-object ACLs.
- Jurisdiction (Automatic/EU/US) + location hint (immutable).
- Disk name for Laravel `Storage::disk('name')`; optional default disk.
- CORS auto-managed: env domains + custom origins; methods GET/POST/PUT/DELETE/HEAD; all headers.
- Rejects `.html`/`.htm` (auto-deleted).
- Access keys: read-write or read-only, immutable.
- Injects `AWS_BUCKET`, `AWS_ENDPOINT_URL`, `AWS_REGION`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, optional `AWS_URL`.
- Pricing: $0.02/GB-mo; Class A $0.005/1k; Class B $0.0005/1k; egress free.

### 7.5 WebSockets (Reverb)

- Pusher protocol; private/presence channels, client events.
- Cluster sized by max concurrent connections: 100/$5, 200/$10, 500/$25, 2k/$100, 5k/$200.
- Message allowances per day; message size 10 KB.
- Multiple apps per cluster, split capacity.
- Injects `REVERB_*` for Laravel/Symfony/Rust/Go; `PUSHER_*` for Node/Python/Go/Ruby/Java/other PHP.
- Rails needs `laravel-cloud-rails` gem + Action Cable adapter.

### 7.6 Managed queues

- Standard (at-least-once, best-effort order, 15 min delay) or FIFO (ordered, dedup, no delay, `.fifo` suffix).
- Flex: 256 MiB–2 GiB, ≤1 vCPU, ≤90 s job; Pro: 256 MiB–8 GiB, ≤4 vCPU, no fixed limit.
- Autoscale min/max workers by queue depth + job duration; scale to zero; scheduled autoscaling.
- Long-poll delivery; no polling interval; visibility timeout extended in 3-min increments; at-least-once.
- Graceful shutdown: Flex 90 s, Pro 1 h.
- Ephemeral disk 512 MiB per GiB RAM.
- Failed jobs UI/API: list, retry, delete; pause/purge.
- `QUEUE_CONNECTION=cloud`; Laravel 11.55+/12.63+/13.19+ + `aws/aws-sdk-php`; Symfony `laravel/laravel-cloud-symfony`; Rails `laravel-cloud-rails`.
- Horizon and `queue:failed/retry/clear` don't support managed queues.
- Pricing: $1/1M standard ops, $1.10/1M FIFO; polling baseline ~$0.13/queue/month.

### 7.7 Other

- **Email**: Resend integration; attach to env, sending key, sender domain; injects Resend key.
- **Model gateway**: one key for many AI providers, prepaid credits, per-key budget, OpenAI-compatible endpoint.
- **Log drains**: forward logs to external destinations (paid).
- **Nightwatch**: first-party Laravel observability; injects `NIGHTWATCH_TOKEN`, log stack.
- **Issues**: native Laravel error tracking (beta, free); captures exceptions, request/job/command context, stack traces, users; group/merge/status; redaction.

---

## 8. Networking & edge

Two layers:

```
User → Cloudflare edge (335 cities) → Cloudflare Tunnel → cluster ingress (Nginx)
     → env router → app (Nginx/PHP-FPM or Caddy/FrankenPHP)
```

- **Edge**: DDoS, WAF (OWASP Core Ruleset), cache, bot categories, rate limiting, path blocking, security headers, under-attack mode.
- **Compute**: private VPC, multi-AZ, load balanced across replicas; public only via edge.
- **Tunnel**: one `cloudflared` per cluster; no inbound ports; origin for platform + custom domains.

Caching:

- Long cache lifespan for static extensions (list in docs).
- Purge on deploy by default.
- Respect `Cache-Control`/`Expires`; `Set-Cookie` blocks cache; `Authorization` blocks unless `must-revalidate`/`public`/`s-maxage`.
- Default TTL by status: 200/206/301 = 120 min; 302/303 = 20 min; 404/410 = 3 min.

Headers:

- `X-Frame-Options: DENY` (configurable SAMEORIGIN/none).
- `X-Content-Type-Options: nosniff` (can be unset at edge; app can set but not unset if edge sets).
- HSTS off by default; max-age 1 year; `includeSubDomains`, `preload` optional.
- `X-Robots-Tag: noindex, nofollow` on `*.laravel.cloud` only.
- Markdown for Agents (Accept: text/markdown) via Cloudflare.

Domains:

- Platform domain: `<app>-<env>.laravel.cloud`; auto-created after first successful deploy; changes on rename require redeploy.
- Custom: wildcard support, www redirect, downtime preference, Cloudflare DNS detection.
- Verification: ownership TXT (`_cf-custom-hostname`), SSL DCV (`_acme-challenge` TXT/CNAME), origin A/CNAME.
- States: verifying ownership → verifying → connected / timed out (retries ~12 h).
- Hourly origin checks; disconnected + certificate issue alerts.
- Edge rules apply only to custom domains, not platform domains.
- Limits: 10/50/250/custom domains per org; $0.25/domain/mo overage.

Rate limiting:

- Basic: >100 req/min per IP → challenge/throttle/ban for 5 min.
- Advanced: custom threshold; block >30 4xx/min for 10 min; block >5 429s for 10 min.
- Path blocking: dotfiles, env files, secrets, logs, infra files, framework internals, other platforms, PHP tools, AI/scanner probes; PHP probes blocked except plain PHP apps. Always on for platform domains.
- Under Attack Mode: JS challenge, 24 h auto-expiry.

IPs: published per region; `/api/ip`; stable egress for allowlisting.

---

## 9. Observability

- **Metrics**: traffic (requests/visits/views), requests (busiest pages, errors, response times), compute (CPU avg, memory busiest replica, replicas, web workers), queues (volume, duration, memory, workers, failed), DB (CPU, memory, storage, connections, compute), cache (throughput, hit/miss, storage, bandwidth), WebSocket (message rate, connections), bucket (ops, errors, egress, size).
- **Logs**: application, access, exception, error, system; search/filter; scheduled command output with exit code; log drains.
- **Issues**: error grouping, occurrences, stack traces with source at commit, affected users, environments, merge, statuses (open/pending deploy/closed/ignored), redaction.
- **Notifications**: email + Slack per environment/category; domain alerts; scheduled command failure (max 1/24 h); issue opened/reopened.
- **Retention**: 1/7/30 days by plan.

---

## 10. Identity & access

Roles:

| Role | Scope |
|---|---|
| Admin | Everything, incl. billing, members, org deletion |
| Manager | Everything except org deletion + billing |
| Developer | Apps/envs/resources; no org settings/billing/tokens |
| Finance | Billing + usage only |
| Viewer | Read-only; cannot see env vars or credentials |
| Restricted | No default access; explicit app/env grants (Advanced RBAC) |

Advanced RBAC (Business+): custom roles, app/env-level access, Restricted role. Preview envs inherit access from the parent scope.

API tokens:

- Bearer token, org-scoped, optional **permissions** (endpoint-level) and **resource scoping** (apps/envs).
- Expiry: 1 day, 7 days, 1 month, 6 months, 1 year.
- Not tied to the creating user's role; explicit scope only.
- Revocation immediate; shown once.

SSO: SAML (Business+), OIDC; SCIM "coming soon".

---

## 11. API, CLI, MCP

**API**: `https://cloud.laravel.com/api`, JSON:API, bearer auth, OpenAPI at `/api-docs/api.json`, rate limits, `Idempotency-Key` support. Resources mirror the domain model: applications, environments, instances, deployments, domains, database clusters/databases/users/snapshots/restores, caches, buckets/keys, websocket clusters/apps, secrets, organizations/domains/DNS, edge networks/rules, model gateway, usage, metrics, commands, scheduled commands, background processes, webhook endpoints.

Notable API semantics:

- `POST /environments/{id}/deployments` returns 202 + queued deployment if resources are provisioning.
- `POST /environments/{id}/stop` fails if a deployment is in progress.
- Secrets API accepts only sealed values; public key endpoint.
- Domain create returns required DNS records; verify endpoint.
- Idempotency keys prevent duplicate agent retries.
- One-off commands: non-interactive, ≤30 min.
- Cursor pagination, per-page limits.

**CLI** (`cloud`, Node 22+):

- Auth: browser, `LARAVEL_CLOUD_TOKEN`, saved tokens in `~/.config/cloud/config.json`; `.cloud/config.json` per repo.
- `ship`, `new`, `deploy`, `deploy:monitor`, `deployment:list/get/logs`.
- CRUD for every resource; `--json`, `--show-sensitive`, `--force` for destructive non-interactive.
- `command:run`, `tinker` (interactive, editor mode, `--code`), `environment:logs`, `environment:metrics`, `usage`.
- `environment:purge-edge-cache`, `environment:vanity-domain`, `environment:primary-domain`.
- `skills:install` for AI agents.
- JSON output masks secrets by default; destructive commands require `--force` in CI.

**MCP**: exposes apps, envs, deploys, logs, metrics, issues, resources to AI agents. This is a real distribution channel in 2026, not a gimmick.

---

## 12. Pricing mechanics (useful for metering design)

- Compute: per second, per replica, capped at 28 days/billing period.
- Bandwidth: per-instance allowance accrued per second; shared org-wide; $0.10/GB overage; internal Cloud traffic excluded.
- MySQL: compute per second + storage $0.10/GB-mo (US) / $0.12 (other) + backup storage.
- Postgres: per second active + storage + PITR history.
- Valkey: per second (Flex) / flat (Pro).
- Object storage: $0.02/GB-mo + ops, free egress.
- Reverb: flat tiers.
- Managed queues: worker-seconds + $1/1M ops ($1.10 FIFO).
- Custom domains: included tiers, $0.25/domain/mo overage.
- $5 monthly credit; spending limits with optional compute shutdown.
- Example totals: side project ~$0.40/mo; small blog ~$5.70; medium SaaS ~$53.90; high-traffic ~$219.50 (US East, 30 days).

Implication for an OSS clone: **metering is a first-class subsystem** even if billing is not. Usage data drives quotas, alerts, and cost visibility.

---

## 13. Underlying architecture (what Laravel published)

- **AWS + EKS**. Compute = EC2 (Graviton), pods = customer apps.
- **Account sharding**: one AWS account per EKS cluster + ancillary accounts per region (networking, tooling, logging, builds). Avoids quotas; limits blast radius.
- **Networking**: VPC in a separate account, shared via Resource Access Manager; IPv6 to avoid IP exhaustion; Transit Gateway/VPC peering for dedicated VPCs.
- **Edge**: Cloudflare. They built a custom routing layer (NLBs + Nginx ASG + KV hostname map) and replaced it with **Cloudflare Tunnel**: `cloudflared` per cluster, private origin, no inbound ports. Internal Nginx router forwards to app.
- **Control → data plane**: dashboard enqueues a job on **SQS FIFO**; a **Go Kubernetes operator** ("App Operator") picks it up, clones, builds, pushes to **ECR**, fetches desired state from an internal API, generates a Deployment, applies it. A reconcile loop keeps cluster state in sync.
- **Container bootstrap**: a small Go `cloud-init` process starts the app and supervises customer background processes.
- **Autoscaling / scale-to-zero**: event-driven from app traffic; CPU/memory thresholds; idle HTTP tracking; Kubernetes re-provisions on wake.
- **Databases**: MySQL operator on Kubernetes, EBS volumes, daily/manual snapshots, PITR planned; Postgres via Neon.
- **Private Cloud**: dedicated AWS account, VPC, EKS, 3 AZ nodes, static egress IPs, 48 h provisioning, SOC 2 Type II, HIPAA BAA.

Takeaways:

- They deliberately **did not use Lambda** (execution limits, file uploads, queue drivers, long-running processes).
- They **did not expose Kubernetes**; the operator hides it.
- They chose **boring, managed primitives** (EKS, ECR, SQS, EBS, Cloudflare) and wrote the glue.
- The hard engineering is in **reconciliation, isolation, routing, and the build/deploy state machine** — not in the CRUD dashboard.

---

## 14. Implicit design principles (inferred)

1. **Environment is the contract.** Everything is scoped to an environment; resources are attached, not owned.
2. **Deploy is the transaction.** Config changes are staged; a deployment is immutable and reproducible.
3. **Zero downtime is non-negotiable.** Health checks gate traffic; old release stays until new is ready.
4. **Sensible defaults, escape hatches.** Framework detection, default commands, default health checks; every default is overridable.
5. **Managed > configurable.** They choose the database engine, proxy, cache, edge; customers choose size and knobs.
6. **Per-second economics.** Scale-to-zero and per-second billing are product features, not billing details.
7. **Private by default.** Compute is private; only the edge is public; credentials are injected, not stored in code.
8. **Progressive disclosure.** Canvas → cluster → settings; simple first deploy, deep knobs later.
9. **One CLI/API/MCP surface.** The dashboard is a client; automation is first-class.
10. **Opinionated for Laravel, generic enough for polyglot.** Laravel gets extra magic; other frameworks get correct defaults.

---

## 15. Where the moat is (and what is genuinely hard)

| Hard thing | Why it's hard |
|---|---|
| **Build isolation** | Customer build commands are arbitrary code. Running them safely on shared hosts is the #1 security problem for Coolify-style tools. |
| **Zero-downtime state machine** | Build → deploy → health → traffic switch → post-deploy, with rollback and cancellation semantics, is full of edge cases. |
| **Scale-to-zero < 1 s** | Requires warm images, fast scheduling, connection holding, and DB/cache wake coordination. |
| **Multi-tenant networking** | Wildcard TLS, custom domains, per-env routing, cache purging, WAF/rate limits, IPv6. |
| **Managed data** | Backups, PITR, connection pooling, storage autoscaling, credential rotation, maintenance windows. |
| **Framework semantics** | `.env` vs process env, Octane, Horizon, scheduler introspection, queue drivers, asset builds, monorepo roots. |
| **Preview environments** | Full env replication with resource isolation, lifecycle, and cost control. |
| **Reconciliation** | Keeping desired state, actual state, and the UI in sync without drift. |
| **Cost metering** | Per-second, per-resource, per-op metering that is accurate enough to bill or quota. |

The CRUD dashboard is the easy 20%. The platform is the other 80%.

---

## 16. Gaps and OSS opportunities

1. **No credible open-source Laravel-native PaaS.** Coolify/Dokploy are generic Docker panels; Forge/Ploi are server managers; Vapor is AWS-locked. Nobody owns "Laravel Cloud, but self-hosted."
2. **Scale-to-zero is rare in OSS.** Coolify/Dokploy don't do sub-second wake. A credible implementation is a differentiator.
3. **Managed queues with a failed-job UI** are absent from generic panels.
4. **Preview environments** exist in Coolify but are not resource-isolated or Laravel-aware.
5. **Environment model** (app → env → resources) is more expressive than "project → service".
6. **CLI/API/MCP parity** is weak in OSS competitors.
7. **Migration path**: an importer from Laravel Cloud/Forge/Heroku would lower switching cost dramatically.
8. **Trust**: self-hosted, Apache-2.0, no vendor account, no per-seat pricing, data stays in your cloud.

Positioning: **"Laravel Cloud's developer experience, on infrastructure you own."** Not "another Docker panel."

---

## Source map

- Intro / feature overview: https://laravel.com/cloud/docs/intro
- Architecture blog: https://laravel.com/blog/one-minute-or-less-how-we-built-laravel-clouds-architecture
- Compute: https://laravel.com/cloud/docs/compute
- Environments: https://laravel.com/cloud/docs/environments
- Deployments: https://laravel.com/cloud/docs/deployments
- Health checks: https://laravel.com/cloud/docs/health-checks
- Runtimes: https://laravel.com/cloud/docs/runtimes
- Base images: https://laravel.com/cloud/docs/base-images
- Build add-ons: https://laravel.com/cloud/docs/build-add-ons
- Queues: https://laravel.com/cloud/docs/queues
- Workers: https://laravel.com/cloud/docs/workers
- Scheduled tasks: https://laravel.com/cloud/docs/scheduled-tasks
- Preview environments: https://laravel.com/cloud/docs/preview-environments
- Secrets: https://laravel.com/cloud/docs/secrets
- Domains: https://laravel.com/cloud/docs/domains
- Network: https://laravel.com/cloud/docs/network
- MySQL: https://laravel.com/cloud/docs/resources/databases/laravel-mysql
- Postgres: https://laravel.com/cloud/docs/resources/databases/postgres
- Valkey: https://laravel.com/cloud/docs/resources/caches/valkey
- Object storage: https://laravel.com/cloud/docs/resources/object-storage
- WebSockets: https://laravel.com/cloud/docs/resources/websockets
- Issues: https://laravel.com/cloud/docs/issues
- Observability: https://laravel.com/cloud/docs/observability
- RBAC: https://laravel.com/cloud/docs/rbac
- Organizations: https://laravel.com/cloud/docs/organizations
- API: https://laravel.com/cloud/docs/api/introduction
- API auth: https://laravel.com/cloud/docs/api/authentication
- CLI: https://laravel.com/cloud/docs/api/cli
- Pricing: https://laravel.com/cloud/docs/pricing
- Private Cloud: https://laravel.com/cloud/docs/private-cloud
- Docs index: https://cloud.laravel.com/docs/llms.txt
- OpenAPI: https://cloud.laravel.com/api-docs/api.json
