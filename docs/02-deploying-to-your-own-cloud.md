# Deploying to your own cloud (without changing your app)

> Short answer: **yes, that tracks.** Laravel Cloud is two things — a control plane and a data plane. Laravel operates both. Stratus lets you operate both on infrastructure you own. Your application doesn't know the difference.
>
> **v0.1 scope note:** Stratus v0.1 supports **Laravel Rust applications only**. The PHP/Laravel compatibility matrix below describes the post-v0.1 contract; the same principles apply to Rust. The PHP runtime implementation plan is `docs/37-laravel-php-runtime-plan.md` (v0.3).

---

## 1. The mental model

Every PaaS has two halves:

| Half | What it is | Examples |
|---|---|---|
| **Control plane** | The brain. Dashboard, API, database, queue, scheduler, deploy state machine. Decides *what should run*. | `cloud.laravel.com`, the Go App Operator, the internal API |
| **Data plane** | The muscle. Servers, containers, volumes, network, load balancers. *Where it runs.* | Laravel's AWS accounts, EKS clusters, EC2 nodes, EBS volumes |

Laravel Cloud:

```
your browser → Laravel's control plane (Laravel-operated servers)
                        │
                        ▼
              Laravel's AWS accounts
              EKS + EC2 + ECR + SQS + EBS + Cloudflare
```

Your app runs in **Laravel's** data plane. You never see the AWS account. (Unless you buy Private Cloud, which gives you a dedicated AWS account/VPC/EKS operated by Laravel.)

Stratus:

```
your browser → your control plane (your VPS, your K8s, or a hosted instance)
                        │ outbound only
                        ▼
              your infrastructure
              your VPS / your K8s / your AWS account / your datacenter
```

Your app runs in **your** data plane. Same contract, same env vars, same build/deploy loop.

**The application contract is identical in both cases:**

- a Git repository and a commit
- a build command
- a start command (or framework default)
- environment variables
- a port
- a health endpoint (optional)
- external state (database, cache, object storage)

That's why "no app changes" is possible: the app was already written against that contract, not against AWS.

---

## 2. What "my own cloud" can mean

"Cloud" is just someone else's computer. "Your own cloud" can be any of these. The platform should support all of them eventually; v0.1 picks the simplest.

| Option | What you provide | What Stratus runs | When |
|---|---|---|---|
| **A. One VPS / bare metal** | A Linux box (Hetzner, OVH, DigitalOcean, a Mac mini) | Control plane + agent + gateway + buildkit + app containers | **v0.1** |
| **B. A few servers** | 2–10 Linux boxes | Control plane (one box or HA pair) + an agent per box + shared registry | v1.0 |
| **C. Your Kubernetes** | k3s, EKS, GKE, AKS, Talos, on-prem | Control plane + operator + Helm chart; workloads as Deployments/StatefulSets | v1.0 |
| **D. Your AWS/GCP/Azure account** | An account, IAM role, VPC CIDR, region | Control plane provisions the cluster and resources *into your account* | post-1.0 |
| **E. Your datacenter** | Hardware, network, storage | Same as C, plus private networking | post-1.0 |

Important distinction:

- **A–C are "run Stratus on your infra."** You install the control plane and the data plane.
- **D is "bring your own cloud account."** The control plane (wherever it runs) calls your cloud API to create the data plane. This is closer to Laravel Private Cloud or Vapor: cross-account IAM role, Terraform/CloudFormation, VPC peering, node groups, RDS/S3.
- **Hybrid** is the best long-term shape: the control plane lives wherever you want (your VPS, your K8s, or a vendor), and agents live in each cloud account. Agents connect **outbound only**, so you never expose inbound management ports.

Recommended sequence: **A → C → D**. Single VPS proves the deploy loop; Kubernetes proves multi-node; BYO cloud account proves enterprise.

---

## 3. The "no app changes" contract

This is the requirement that matters most, so make it explicit and test it.

Laravel Cloud already has a compatibility contract. It is not magic; it is 12-factor:

- build once into an image
- config from environment variables
- stateless processes
- external backing services (DB, cache, object storage)
- logs to stdout/stderr or a known file
- graceful shutdown on `SIGTERM`
- no persistent local disk assumption

If an app violates that contract, **neither** Laravel Cloud nor Stratus can run it unchanged. If it follows it, **both** can.

### 3.1 Change levels

| Level | Meaning | Examples | Frequency |
|---|---|---|---|
| **L0 — none** | Repo, code, config untouched | Standard Laravel app, committed lockfiles, no local uploads | Common |
| **L1 — environment/config only** | `.env`, build/deploy commands, driver choices | `DB_CONNECTION`, `CACHE_STORE`, `SESSION_DRIVER`, `QUEUE_CONNECTION`, `APP_URL`, `LOG_CHANNEL` | Very common |
| **L2 — small code/config change** | A package or a few lines | S3 disk for uploads, Octane package, Reverb package, Inertia SSR build, custom `/up`, `TrustProxies` | Sometimes |
| **L3 — not supported without refactor** | Architectural mismatch | SQLite, persistent local disk, host daemons, unsupported PHP extension, Docker-in-Docker, privileged networking | Rare |

The promise should be: **"If it runs on Laravel Cloud, it runs on Stratus with the same env and the same build/deploy commands."** L0–L1 must be true; L2 must be documented; L3 must fail loudly with a fix suggestion, not silently.

### 3.2 Concern-by-concern matrix

| Concern | Stock Laravel | What the platform does | What you change |
|---|---|---|---|
| **PHP version** | 8.2–8.5 | Base image per version | Choose version (env/setting) |
| **Document root** | `public/` | Nginx config points at `public/` | Nothing |
| **App key** | required | Generate if absent, inject `APP_KEY` | Nothing (or provide yours) |
| **App URL** | `APP_URL` | Inject `APP_URL=https://your-domain` | Nothing |
| **HTTPS behind proxy** | needs scheme detection | Terminate TLS at gateway; set `HTTPS=on` + `X-Forwarded-*` for PHP | Nothing for standard apps; `trustProxies` only if you need client IP / `isSecure()` |
| **Database** | MySQL/Postgres | Inject `DB_*` (PHP) or `DATABASE_URL` (others) | `DB_CONNECTION` if you used SQLite locally (env) |
| **Cache** | `file` by default | Inject `REDIS_*`; you choose the store | `CACHE_STORE=redis` for multi-replica (env) |
| **Sessions** | `file` by default | Same as cache | `SESSION_DRIVER=redis` or `database` for multi-replica (env) |
| **Queues** | `database` or `redis` | Worker process or managed queue | `QUEUE_CONNECTION` (env); managed queue needs the SDK package (L2) |
| **Scheduler** | `schedule:run` | Cron every minute, or framework scheduler toggle | `onOneServer()` if multiple replicas (code, L2) |
| **Logs** | `storage/logs/laravel.log` | Tail the file and capture stdout; optional `LOG_CHANNEL=stderr` | Nothing, or env for stdout |
| **File uploads** | `local`/`public` disk | Ephemeral disk; object storage bucket | Switch disk to S3 (config + code if you build URLs, L2) |
| **Assets** | `npm run build` | Build step in image | Nothing; `ASSET_URL` only for a CDN |
| **Octane** | optional package | Toggle; FrankenPHP runtime | `composer require laravel/octane` (L2) |
| **WebSockets** | Reverb/Pusher | Managed Reverb; inject `REVERB_*` | `composer require laravel/reverb` (L2) |
| **Inertia SSR** | optional | Toggle; build `npm run build:ssr` | Build command (L1) |
| **Health checks** | Laravel 11+ has `/up` | Default checks; optional endpoint | Nothing |
| **Maintenance mode** | `file` driver | Cache/database driver recommended | `APP_MAINTENANCE_DRIVER=cache` (env) |
| **Migrations** | `php artisan migrate` | Deploy command | Nothing (or add `--force`) |
| **Config cache** | `php artisan optimize` | Build command | Nothing |
| **File permissions** | `storage`, `bootstrap/cache` | Handled in image | Nothing |
| **PHP extensions** | common list | Base image includes many; add-ons for extras | Add-on or custom image (L2/L3) |
| **Binary tools** | ffmpeg, chromium | Build add-ons | Select add-on (L1) |
| **Mail** | SMTP | Inject SMTP/Resend credentials | Provider env (L1) |
| **Cron** | `schedule:run` | Scheduler | Nothing |
| **Timezone** | `APP_TIMEZONE` | Inject | Nothing |
| **Trusted proxies** | none by default | Gateway forwards headers; PHP gets `HTTPS=on` | `trustProxies` only for IP/secure edge cases (L2) |
| **SQLite** | works locally | Not supported for production | Move to MySQL/Postgres (L2/L3) |

### 3.3 The one real gotcha: uploads

The most common "my app broke" case on any PaaS is **persistent local files**. Laravel's `local` and `public` disks write to `storage/app`, which is ephemeral and per-replica. On Laravel Cloud this is explicit: filesystems are ephemeral, and you should use object storage.

So "no app changes" is true for **stateless** apps. For apps that store uploads locally, the change is: point the disk at S3-compatible storage. That's usually a config change (L2), sometimes a code change if the app builds URLs manually. We should detect it and say so up front.

### 3.4 A compatibility doctor

Ship `stratus doctor` (and a pre-deploy check) that scans a repo and reports:

- Laravel/PHP version vs supported base images
- committed `composer.lock` / `package-lock.json`
- SQLite usage
- `local`/`public` disk usage and `storage:link`
- missing `APP_KEY` / `APP_URL`
- `file` cache/session drivers with replicas > 1
- queue driver vs worker configuration
- `onOneServer` with replicas > 1
- required PHP extensions not in the base image
- required binaries not in the base image
- Octane/Reverb packages when those features are enabled
- health endpoint presence
- build/deploy command presence and duration

Output: **blockers** (L3), **warnings** (L2), **suggestions** (L1). This is the feature that makes "no app changes" trustworthy instead of a slogan.

---

## 4. Migrating from Laravel Cloud without app changes

The app doesn't change; the platform config moves.

1. **Inventory** the app: repo, branch, root directory, build/deploy/post-deploy commands, PHP version, resources, domains, env keys, scheduler, workers, queues.
2. **Create the app** in Stratus from the same repo/branch, same root directory.
3. **Copy commands** (build, deploy, post-deploy) verbatim.
4. **Provision resources**: MySQL/Postgres, Valkey, bucket. Same engine/version where possible.
5. **Dump/restore** the database. For MySQL, `migrate` is not enough; use `mysqldump`/`mydumper` or logical replication. Test on a staging env first.
6. **Set env vars and secrets.** Values of org secrets are write-only on Laravel Cloud; re-enter them. Platform-injected vars (`DB_*`, `REDIS_*`, `AWS_*`) are regenerated.
7. **Deploy to the platform domain** first. Run the compatibility doctor. Fix L2 items (uploads, Octane, Reverb).
8. **Verify** health, logs, queues, scheduler, emails, websockets, background jobs.
9. **Cut DNS** with a low TTL. Keep the old environment running until the new one is stable.
10. **Decommission** after the DNS TTL window.

Cutover gotchas:

- **In-flight queue jobs**: drain or pause the old queue; managed queues are per-platform. Don't run two schedulers against the same DB.
- **Sessions**: users may be logged out if the session store changes. Use a shared Redis or database store before cutover.
- **Object storage URLs**: if old files live in Laravel Cloud's R2 bucket, copy them to your bucket or keep the old bucket readable during migration.
- **Secrets**: re-entry is unavoidable by design (client-side encrypted, read-never).
- **DNS/TLS**: issue the new cert before switching; use pre-verification to avoid a gap.
- **Webhooks**: update third-party callback URLs.
- **Cron duplication**: disable the old scheduler at cutover, not before, and not after both run.

---

## 5. What this changes in the plan

The plan already had the right shape, but this requirement sharpens it. Additions:

### 5.1 A `Target` entity

A **Target** is a place workloads can run. Every environment is pinned to one target.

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

- v0.1: one implicit Docker target (the host).
- v0.3: multiple Docker targets.
- v1.0: Kubernetes targets.
- post-1.0: BYO cloud account targets (control plane provisions the cluster via Terraform/Pulumi).

### 5.2 A compatibility test suite

Every commit deploys fixture apps for each supported framework and asserts:

- HTTP 200 on `/`
- env vars present and resolved
- DB connectivity + migrations
- cache read/write
- queue dispatch + process
- scheduler runs
- asset URLs are HTTPS
- logs appear
- zero-downtime redeploy
- rollback

Fixtures: stock Laravel, Laravel + Octane, Laravel + Horizon, Laravel + Reverb, Symfony, Next.js, Django, Rails, Go, Rust.

### 5.3 A migration importer

`stratus import laravel-cloud --token=...` reads the Laravel Cloud API and creates apps/envs/resources. Secrets and env values that are write-only must be re-entered. This is a killer onboarding feature and it is legally straightforward (it's your own account data).

### 5.4 A "no changes" promise in the README

> Bring a Laravel app that runs on Laravel Cloud. Keep your build commands, your deploy commands, and your env keys. Stratus gives you the same environment on your own infrastructure.

With the caveat: stateless apps, external storage for uploads, and the L2 list above.

---

## 6. Bottom line

- **Does it track?** Yes. "Deploy to my own cloud" is exactly the point.
- **Is Laravel Cloud hosted on AWS?** Yes, in AWS accounts Laravel operates. Standard customers never get their own account; Private Cloud does.
- **Do I need app changes?** For a standard stateless Laravel app, no — same code, same build/deploy commands. You may need env/config changes (DB, cache, session, queue, URL, log). Local file uploads and SQLite are the two common exceptions; both are exceptions on Laravel Cloud too.
- **What do I run?** The control plane (dashboard/API/DB/scheduler) and an agent/gateway on each target. One VPS is enough to start.
- **What's the long-term shape?** Control plane anywhere, agents in your cloud accounts, outbound-only connections. Same software, your infrastructure.

---

## Current implementation notes (loop 468)

The contract above is implemented for the single-cluster, Laravel Rust path:
the control plane, operator, gateway, wake proxy, registry, Postgres/Valkey, and
BuildKit run on one kind cluster; environments/domains/TLS/scale-to-zero,
previews, managed resources, SSO, importers, and the CLI/API/MCP are live. The
control plane is the only component operators interact with; the data plane is
replaceable through the CRDs.

What remains before the contract holds on an arbitrary host: publishing signed
multi-arch images and a Helm OCI chart, a first install on a real VPS, public
ACME/DNS and multi-node HA validation. Until then, `docs/08` lists the
exact local topology and restart recipe.
